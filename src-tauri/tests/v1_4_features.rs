use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

use electrochem_studio_lib::analysis::cv_kinetics::{
    run_dunns_method, run_kinetics_analysis, CvCurveInput, KineticsParams,
};
use electrochem_studio_lib::analysis::eis::{
    fit_equivalent_circuit, parse_circuit, run_drt, run_lin_kk,
};
use electrochem_studio_lib::analysis::gcd_battery::{
    analyze_gcd, GcdParams, IrDropMode, RetentionBaseMode,
};
use electrochem_studio_lib::analysis::lsv_tafel::{analyze_lsv_tafel, LsvTafelParams};
use electrochem_studio_lib::analysis::transient::{analyze_gitt, GittParams};
use electrochem_studio_lib::export::wysiwyg::{save_wysiwyg_export, WysiwygFormat};
use electrochem_studio_lib::export::{export_batch_datasets, ExportFormat, ExportOptions};
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::ir::{ElectrochemDataset, ParamSource, PhysicalMetadata, Technique};
use electrochem_studio_lib::project::{
    load_project_file, relocate_project_dataset, save_project_file, ProjectDatasetEntry,
    ProjectFile, PROJECT_SCHEMA_VERSION,
};
use electrochem_studio_lib::WorkspaceState;

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn make_tiny_png() -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, 4, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        let pixels = [120u8, 180, 240, 255].repeat(16);
        writer.write_image_data(&pixels).expect("png pixels");
    }
    buf
}

fn build_synthetic_multi_rate_gcd(rates_a_g: &[(f64, usize, f64)]) -> ElectrochemDataset {
    let mass_g = 2e-3; // 2 mg
    let area_cm2 = 1.0;
    let mut ds = ElectrochemDataset::new("gcd_rate", "Rate_Capability.csv");
    ds.metadata.technique = Technique::GCD;
    ds.metadata.active_mass_g = Some(mass_g);
    ds.metadata.electrode_area_cm2 = Some(area_cm2);

    let mut t = 0.0f64;
    let v_min = 0.0f64;
    let v_max = 1.0f64;
    let r_esr = 2.0f64;
    let pts_per_half = 40usize;

    for &(rate_a_g, n_cycles, cap_f_g) in rates_a_g {
        let i_a = rate_a_g * mass_g;
        let dt_half = (cap_f_g * mass_g * (v_max - v_min)) / i_a;
        let ir = i_a * r_esr;
        for _ in 0..n_cycles {
            // Charge leg (+I)
            for k in 0..pts_per_half {
                let frac = k as f64 / pts_per_half as f64;
                ds.time_s.push(t + frac * dt_half);
                ds.e_we_v.push(v_min + frac * (v_max - v_min));
                ds.current_a.push(i_a);
            }
            t += dt_half;
            // Discharge leg (-I) with small realistic IR drop
            for k in 0..pts_per_half {
                let frac = k as f64 / pts_per_half as f64;
                let v = if k == 0 {
                    v_max
                } else {
                    (v_max - ir) - frac * ((v_max - ir) - v_min)
                };
                ds.time_s.push(t + frac * dt_half);
                ds.e_we_v.push(v.max(v_min));
                ds.current_a.push(-i_a);
            }
            t += dt_half;
        }
    }
    ds.ensure_segments();
    ds
}

#[test]
fn ecproj_save_restore_missing_file_degradation_and_relocate() {
    let dir = tempdir().expect("tempdir");
    let file_a = dir.path().join("cv_sample.csv");
    let file_b = dir.path().join("gcd_sample.csv");
    let file_b_moved = dir.path().join("gcd_sample_moved.csv");
    let proj_path = dir.path().join("session.ecproj");

    fs::write(
        &file_a,
        "time/s,Ewe/V,I/mA\n0.0,0.0,0.5\n1.0,0.5,1.2\n2.0,1.0,0.8\n3.0,0.5,-1.0\n4.0,0.0,-0.4\n",
    )
    .expect("write csv a");
    fs::write(
        &file_b,
        "time/s,Ewe/V,I/mA\n0.0,0.0,2.0\n10.0,1.0,2.0\n11.0,0.9,-2.0\n20.0,0.0,-2.0\n",
    )
    .expect("write csv b");

    let mut meta_a = PhysicalMetadata {
        active_mass_g: Some(0.0042),
        ..Default::default()
    };
    meta_a
        .param_sources
        .insert("active_mass_g".to_string(), ParamSource::UserOverride);

    let mut meta_b = PhysicalMetadata {
        electrode_area_cm2: Some(2.5),
        ..Default::default()
    };
    meta_b
        .param_sources
        .insert("electrode_area_cm2".to_string(), ParamSource::UserOverride);

    let mut cycle_map = BTreeMap::new();
    cycle_map.insert("ds_a".to_string(), serde_json::json!(1));
    cycle_map.insert("ds_b".to_string(), serde_json::json!("all"));

    let proj = ProjectFile {
        schema_version: PROJECT_SCHEMA_VERSION.to_string(),
        saved_at_iso8601: String::new(),
        active_dataset_id: Some("ds_a".to_string()),
        active_module: Some("cv".to_string()),
        active_sub_tab: Some("raw".to_string()),
        datasets: vec![
            ProjectDatasetEntry {
                dataset_id: "ds_a".to_string(),
                name: "cv_sample.csv".to_string(),
                source_path: Some(file_a.to_string_lossy().to_string()),
                source_sha256: None,
                metadata: meta_a,
                active_cycle: Some(serde_json::json!(1)),
                selected: true,
            },
            ProjectDatasetEntry {
                dataset_id: "ds_b".to_string(),
                name: "gcd_sample.csv".to_string(),
                source_path: Some(file_b.to_string_lossy().to_string()),
                source_sha256: None,
                metadata: meta_b,
                active_cycle: Some(serde_json::json!("all")),
                selected: true,
            },
        ],
        active_cycle_by_dataset: cycle_map,
        cv_peaks: Vec::new(),
        cv_custom_groups: vec!["A".to_string(), "B".to_string(), "Redox1".to_string()],
        eis_circuit_expr: Some("R0-p(Q1,R1-W1)".to_string()),
        eis_initial_guess: Some(vec![8.0, 1e-5, 0.88, 40.0, 10.0]),
        display_units: None,
    };

    let saved = save_project_file(&proj_path, &proj).expect("save_project_file");
    assert!(Path::new(&saved).exists());

    // Simulate user moving file_b to a new path before reopening the project
    fs::rename(&file_b, &file_b_moved).expect("move file_b");

    let ws = WorkspaceState::default();
    let loaded = load_project_file(&proj_path, &ws).expect("load_project_file");

    // Must NOT fail the whole workspace: ds_a loads cleanly with its metadata override; ds_b is flagged missing
    assert_eq!(loaded.loaded_datasets.len(), 1);
    assert_eq!(loaded.loaded_datasets[0].id, "ds_a");
    assert!((loaded.loaded_datasets[0].metadata.active_mass_g.unwrap_or(0.0) - 0.0042).abs() < 1e-9);
    assert_eq!(loaded.missing_files.len(), 1);
    assert_eq!(loaded.missing_files[0].dataset_id, "ds_b");
    assert_eq!(loaded.project.cv_custom_groups.len(), 3);

    // Relocate the missing file and confirm its dataset_id & metadata override are preserved
    let relocated =
        relocate_project_dataset(&loaded.missing_files[0], &file_b_moved, &ws).expect("relocate");
    assert_eq!(relocated.id, "ds_b");
    assert!((relocated.metadata.electrode_area_cm2.unwrap_or(0.0) - 2.5).abs() < 1e-9);
}

#[test]
fn parallel_batch_export_dedupes_filenames_and_reports_failures() {
    let dir = tempdir().expect("tempdir");
    let mut ds1 = ElectrochemDataset::new("d1", "Sample.mpr");
    ds1.time_s = vec![0.0, 1.0, 2.0];
    ds1.e_we_v = vec![0.0, 0.5, 1.0];
    ds1.current_a = vec![1e-3, 2e-3, 1e-3];
    ds1.ensure_segments();

    // Intentional duplicate display name to verify collision-safe parallel filenames
    let mut ds2 = ds1.clone();
    ds2.id = "d2".to_string();

    let mut ds3 = ds1.clone();
    ds3.id = "d3".to_string();
    ds3.name = "Sample_Third.mpr".to_string();

    let opts = ExportOptions {
        format: ExportFormat::OriginTsv,
        ..ExportOptions::default()
    };
    let report = export_batch_datasets(&[&ds1, &ds2, &ds3], dir.path(), &opts).expect("batch");
    assert_eq!(report.total, 3);
    assert_eq!(report.succeeded, 3);
    assert_eq!(report.failed, 0);
    assert_eq!(report.exported_paths.len(), 3);
    for p in &report.exported_paths {
        assert!(Path::new(p).exists(), "missing batch file: {p}");
    }

    // Exporting non-EIS datasets to ZView .z should report per-file failure without crashing
    let z_opts = ExportOptions {
        format: ExportFormat::ZViewZ,
        ..ExportOptions::default()
    };
    let z_dir = dir.path().join("zview_fail");
    let fail_report = export_batch_datasets(&[&ds1], &z_dir, &z_opts).expect("batch fail report");
    assert_eq!(fail_report.total, 1);
    assert_eq!(fail_report.failed, 1);
    assert_eq!(fail_report.failures.len(), 1);
}

#[test]
fn wysiwyg_svg_png600_and_pdf_exports_are_valid() {
    let dir = tempdir().expect("tempdir");
    let svg_path = dir.path().join("view.svg");
    let png_path = dir.path().join("view.png");
    let pdf_path = dir.path().join("view.pdf");

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="#ffffff"/></svg>"##;
    save_wysiwyg_export(&svg_path, WysiwygFormat::Svg, Some(svg), None, Some("Test"))
        .expect("svg wysiwyg");
    assert!(fs::read_to_string(&svg_path).expect("read svg").starts_with("<svg"));

    let tiny_png = make_tiny_png();
    let png_b64 = format!("data:image/png;base64,{}", encode_base64(&tiny_png));

    save_wysiwyg_export(
        &png_path,
        WysiwygFormat::Png600,
        None,
        Some(&png_b64),
        Some("Test 600DPI"),
    )
    .expect("png600 wysiwyg");
    let png_out = fs::read(&png_path).expect("read png");
    assert!(png_out.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(
        png_out.windows(4).any(|w| w == b"pHYs"),
        "600 DPI PNG must contain pHYs chunk"
    );

    save_wysiwyg_export(
        &pdf_path,
        WysiwygFormat::Pdf,
        None,
        Some(&png_b64),
        Some("Publication View"),
    )
    .expect("pdf wysiwyg");
    let pdf_out = fs::read(&pdf_path).expect("read pdf");
    assert!(pdf_out.starts_with(b"%PDF-1.4"));
    assert!(pdf_out.windows(15).any(|w| w == b"/Subtype /Image"));
    assert!(pdf_out.windows(5).any(|w| w == b"%%EOF"));
}

#[test]
fn gcd_multi_rate_capability_clustering_and_single_rate_suppression() {
    // 1 -> 2 -> 5 -> 10 -> 1 A/g (3 cycles per rate), returning to 1 A/g at 96% capacity
    let multi_ds = build_synthetic_multi_rate_gcd(&[
        (1.0, 3, 200.0),
        (2.0, 3, 180.0),
        (5.0, 3, 150.0),
        (10.0, 3, 120.0),
        (1.0, 3, 192.0),
    ]);
    let params = GcdParams {
        active_mass_g: 2e-3,
        electrode_area_cm2: 1.0,
        applied_current_a: None,
        ir_drop_mode: IrDropMode::Auto,
        dqdv_smooth_window: 5,
        dqdv_poly_order: 2,
        retention_base_mode: RetentionBaseMode::MaxFirst5,
        retention_custom_cycle: None,
    };
    let res = analyze_gcd(&multi_ds, &params).expect("multi-rate gcd");
    assert_eq!(res.rate_steps.len(), 5, "expected 5 rate stages");
    assert!((res.rate_steps[0].rate_a_g - 1.0).abs() < 0.15);
    assert!((res.rate_steps[1].rate_a_g - 2.0).abs() < 0.25);
    assert!((res.rate_steps[2].rate_a_g - 5.0).abs() < 0.5);
    assert!((res.rate_steps[3].rate_a_g - 10.0).abs() < 1.0);
    assert!((res.rate_steps[4].rate_a_g - 1.0).abs() < 0.15);
    assert!(res.rate_steps[0].recovery_pct.is_none());
    assert!(res.rate_steps[3].recovery_pct.is_none());
    let rec = res.rate_steps[4].recovery_pct.expect("return stage must compute recovery_pct");
    assert!(
        (90.0..=102.0).contains(&rec),
        "expected ~96% recovery on return to 1 A/g, got {rec:.2}%"
    );

    // Single-rate file MUST return empty rate_steps (zero UI clutter)
    let single_ds = build_synthetic_multi_rate_gcd(&[(1.0, 5, 200.0)]);
    let single_res = analyze_gcd(&single_ds, &params).expect("single-rate gcd");
    assert!(
        single_res.rate_steps.is_empty(),
        "single-rate cycling should produce empty rate_steps"
    );
}

#[test]
fn zero_panic_fuzzing_on_corrupted_empty_and_nan_inputs() {
    let dir = tempdir().expect("tempdir");

    // 1. Corrupt / truncated / empty files across all major vendor extensions
    let payloads: &[(&str, &[u8])] = &[
        ("empty.mpr", b""),
        ("trunc.mpr", b"BIO-LOGIC MODULAR FILE\x00\x00MODULE"),
        (
            "garbage_mod.mpr",
            b"BIO-LOGIC MODULAR FILE                                      MODULEVMP data  \xFF\xFF\xFF\xFF\x00",
        ),
        ("bad_chi.bin", &[0u8, 1, 2, 3, 4, 5]),
        ("bad_ism.ism", &[0, 1, 0, 0, 0, 10, 0xFF, 0xFF]),
        ("bad_nda.nda", b"NEWARE\x55\x00\x01\x02"),
        ("empty.csv", b""),
        ("nan.csv", b"time/s,Ewe/V,I/mA\nNaN,Inf,-Inf\n"),
    ];
    for (fname, bytes) in payloads {
        let p = dir.path().join(fname);
        fs::write(&p, bytes).expect("write fuzz file");
        let _ = load_dataset(&p, None); // Must never panic!
    }

    // 2. Corrupt .ecproj must return Err, never panic
    let bad_proj = dir.path().join("corrupt.ecproj");
    fs::write(&bad_proj, b"{ not valid json").expect("write bad proj");
    let ws = WorkspaceState::default();
    assert!(load_project_file(&bad_proj, &ws).is_err());

    // 3. Empty & NaN datasets across every analysis module must return Err or safe Ok, NEVER panic
    let mut empty_ds = ElectrochemDataset::new("empty", "empty.csv");
    empty_ds.ensure_segments();
    let _ = analyze_gcd(&empty_ds, &GcdParams::default());
    let _ = run_lin_kk(&[], &[], &[], None, 1e-6);
    let _ = run_lin_kk(&[f64::NAN], &[f64::INFINITY], &[f64::NEG_INFINITY], None, 1e-6);
    let _ = parse_circuit("");
    let _ = parse_circuit("p(R0,");
    let _ = fit_equivalent_circuit("R0-p(Q1,R1-W1)", &[], &[], &[], None);
    let _ = fit_equivalent_circuit(
        "R0-p(Q1,R1-W1)",
        &[f64::NAN],
        &[f64::INFINITY],
        &[f64::NEG_INFINITY],
        None,
    );
    let _ = run_drt(&[], &[], &[], 30, 1e-2);
    let _ = run_drt(&[f64::NAN], &[f64::NAN], &[f64::NAN], 30, 1e-2);
    let _ = analyze_lsv_tafel(&empty_ds, &LsvTafelParams::default());
    let _ = analyze_gitt(&empty_ds, &GittParams::default());
    let _ = run_dunns_method(
        &[CvCurveInput {
            id: "empty".to_string(),
            scan_rate_v_s: 0.01,
            cycle_number: None,
            potential_v: vec![f64::NAN],
            current_a: vec![f64::INFINITY],
        }],
        50,
        5,
    );
    let _ = run_kinetics_analysis(&[], &KineticsParams::default());
}

#[test]
fn production_rust_sources_contain_zero_unwrap_calls() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    fn scan(dir: &Path, hits: &mut Vec<String>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    scan(&p, hits);
                } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                    if let Ok(content) = fs::read_to_string(&p) {
                        for (idx, line) in content.lines().enumerate() {
                            let trimmed = line.trim();
                            if trimmed.starts_with("//") {
                                continue;
                            }
                            if trimmed.contains(".unwrap(") {
                                hits.push(format!("{}:{}: {}", p.display(), idx + 1, trimmed));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut hits = Vec::new();
    scan(&src_dir, &mut hits);
    assert!(
        hits.is_empty(),
        "Found risky .unwrap() calls in production Rust code:\n{}",
        hits.join("\n")
    );
}
