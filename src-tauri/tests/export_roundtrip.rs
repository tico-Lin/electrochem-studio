use electrochem_studio_lib::export::{
    export_dataset, ExportFormat, ExportOptions, PublicationPreset,
};
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::ir::{ElectrochemDataset, Technique};
use hdf5_pure::File as H5File;
use std::fs;
use tempfile::tempdir;

fn make_eis_and_iv_dataset() -> ElectrochemDataset {
    let mut ds = ElectrochemDataset::new("roundtrip_sample", "roundtrip_sample.mpr");
    ds.metadata.technique = Technique::PEIS;
    ds.metadata.instrument = "BioLogic SP-300".into();
    ds.metadata.active_mass_g = Some(0.0025);
    ds.metadata.electrode_area_cm2 = Some(1.25);
    ds.metadata.scan_rate_v_s = Some(0.02);
    ds.metadata.electrolyte = Some("1 M KOH".into());
    ds.metadata.reference_electrode = Some("Hg/HgO".into());
    ds.metadata.source_sha256 = "deadbeefcafebabe".into();

    let mut freq = Vec::new();
    let mut zr = Vec::new();
    let mut zi = Vec::new();
    for k in 0..25 {
        let t = k as f64 * 0.5;
        let v = 0.1 + k as f64 * 0.02;
        let i_a = 1e-3 * (0.5 + (k as f64 * 0.2).sin());
        let f = 10f64.powf(4.0 - 5.0 * (k as f64 / 24.0));
        ds.time_s.push(t);
        ds.e_we_v.push(v);
        ds.current_a.push(i_a);
        freq.push(f);
        zr.push(10.0 + k as f64 * 1.5);
        zi.push(-(2.0 + (k as f64 * 0.25).sin().abs() * 15.0));
    }
    ds.freq_hz = Some(freq);
    ds.z_re_ohm = Some(zr);
    ds.z_im_ohm = Some(zi);
    ds.ensure_segments();
    ds
}

fn assert_datasets_close(a: &ElectrochemDataset, b: &ElectrochemDataset, tol: f64) {
    assert_eq!(a.row_count(), b.row_count(), "row count mismatch");
    for k in 0..a.row_count() {
        if !a.time_s.is_empty() && !b.time_s.is_empty() {
            assert!((a.time_s[k] - b.time_s[k]).abs() <= tol, "time_s[{k}]");
        }
        if !a.e_we_v.is_empty() && !b.e_we_v.is_empty() {
            assert!((a.e_we_v[k] - b.e_we_v[k]).abs() <= tol, "e_we_v[{k}]");
        }
        if !a.current_a.is_empty() && !b.current_a.is_empty() {
            assert!((a.current_a[k] - b.current_a[k]).abs() <= tol, "current_a[{k}]");
        }
        if let (Some(fa), Some(fb)) = (&a.freq_hz, &b.freq_hz) {
            assert!((fa[k] - fb[k]).abs() <= tol * fa[k].abs().max(1.0), "freq[{k}]");
        }
        if let (Some(za), Some(zb)) = (&a.z_re_ohm, &b.z_re_ohm) {
            assert!((za[k] - zb[k]).abs() <= tol * za[k].abs().max(1.0), "z_re[{k}]");
        }
        if let (Some(za), Some(zb)) = (&a.z_im_ohm, &b.z_im_ohm) {
            assert!((za[k] - zb[k]).abs() <= tol * za[k].abs().max(1.0), "z_im[{k}]");
        }
    }
}

#[test]
fn export_and_lossless_reimport_all_formats() {
    let dir = tempdir().unwrap();
    let ds = make_eis_and_iv_dataset();

    // 1. BioLogic .mpt (check exact Nb header lines + lossless re-import)
    let mpt_path = dir.path().join("out.mpt");
    export_dataset(
        &ds,
        &mpt_path,
        &ExportOptions {
            format: ExportFormat::BioLogicMpt,
            ..Default::default()
        },
    )
    .unwrap();
    let mpt_text = fs::read_to_string(&mpt_path).unwrap();
    let lines: Vec<&str> = mpt_text.lines().collect();
    let nb_line = lines[1];
    let nb_val: usize = nb_line.split(':').nth(1).unwrap().trim().parse().unwrap();
    assert!(lines[nb_val - 1].starts_with("time/s"), "Header line mismatch: {}", lines[nb_val - 1]);
    let rt_mpt = load_dataset(&mpt_path, None).unwrap();
    assert_datasets_close(&ds, &rt_mpt, 1e-6);

    // 2. Pure tabular .txt & .csv & Origin 3-row .tsv
    for (fname, fmt) in [
        ("out.txt", ExportFormat::Txt),
        ("out.csv", ExportFormat::Csv),
        ("origin_3row.tsv", ExportFormat::OriginTsv),
    ] {
        let p = dir.path().join(fname);
        export_dataset(
            &ds,
            &p,
            &ExportOptions {
                format: fmt,
                ..Default::default()
            },
        )
        .unwrap();
        let rt = load_dataset(&p, None).unwrap();
        assert_datasets_close(&ds, &rt, 1e-6);
    }

    // 3. FAIR Flat HDF5 (.h5) — verify /raw, /segments, /analysis, NO Range_0001_1000, NO _ZH keys, lossless re-import
    let h5_path = dir.path().join("fair.h5");
    export_dataset(
        &ds,
        &h5_path,
        &ExportOptions {
            format: ExportFormat::Hdf5Fair,
            analysis_module: Some("eis".into()),
            analysis_json: Some(serde_json::json!({"r_s": 10.0, "rms_pct": 0.12})),
            ..Default::default()
        },
    )
    .unwrap();
    let h5_check = H5File::open(&h5_path).unwrap();
    let root_groups = h5_check.root().groups().unwrap();
    assert!(root_groups.contains(&"raw".to_string()));
    assert!(root_groups.contains(&"segments".to_string()));
    assert!(root_groups.contains(&"analysis".to_string()));
    assert!(!root_groups.iter().any(|g| g.starts_with("Range_")));
    let root_attrs = h5_check.root().attrs().unwrap();
    assert!(!root_attrs.keys().any(|k| k.ends_with("_EN") || k.ends_with("_ZH")));
    let rt_h5 = load_dataset(&h5_path, None).unwrap();
    assert_datasets_close(&ds, &rt_h5, 1e-12);
    assert_eq!(rt_h5.segments.len(), ds.segments.len());

    // 4. Apache Parquet (.parquet) lossless re-import
    let pq_path = dir.path().join("data.parquet");
    export_dataset(
        &ds,
        &pq_path,
        &ExportOptions {
            format: ExportFormat::Parquet,
            ..Default::default()
        },
    )
    .unwrap();
    let rt_pq = load_dataset(&pq_path, None).unwrap();
    assert_datasets_close(&ds, &rt_pq, 1e-12);

    // 5. NetCDF4 (.nc) lossless re-import
    let nc_path = dir.path().join("data.nc");
    export_dataset(
        &ds,
        &nc_path,
        &ExportOptions {
            format: ExportFormat::NetCdf4,
            ..Default::default()
        },
    )
    .unwrap();
    let rt_nc = load_dataset(&nc_path, None).unwrap();
    assert_datasets_close(&ds, &rt_nc, 1e-12);

    // 6. ZView .z lossless re-import
    let z_path = dir.path().join("eis.z");
    export_dataset(
        &ds,
        &z_path,
        &ExportOptions {
            format: ExportFormat::ZViewZ,
            ..Default::default()
        },
    )
    .unwrap();
    let rt_z = load_dataset(&z_path, None).unwrap();
    assert_eq!(rt_z.row_count(), ds.row_count());
    assert!((rt_z.z_re_ohm.as_ref().unwrap()[0] - ds.z_re_ohm.as_ref().unwrap()[0]).abs() < 1e-5);
    assert!((rt_z.z_im_ohm.as_ref().unwrap()[0] - ds.z_im_ohm.as_ref().unwrap()[0]).abs() < 1e-5);

    // 7. Excel .xlsx + Origin .xlsx + MATLAB v5/v7.3 + Publication SVG/PDF/EPS/PNG600/TIFF600/HTML/JSON/YAML
    let extra_exports: &[(&str, ExportFormat, &[u8])] = &[
        ("report.xlsx", ExportFormat::ExcelXlsx, b"PK\x03\x04"),
        ("origin.xlsx", ExportFormat::OriginXlsx, b"PK\x03\x04"),
        ("mat_v5.mat", ExportFormat::MatlabV5, b"MATLAB 5.0"),
        ("mat_v73.mat", ExportFormat::MatlabV73, b"\x89HDF\r\n\x1a\n"),
        ("fig_origin.svg", ExportFormat::Svg, b"<?xml"),
        ("fig_nature.pdf", ExportFormat::Pdf, b"%PDF-1.4"),
        ("fig_acs.eps", ExportFormat::Eps, b"%!PS-Adobe-3.0"),
        ("fig_600.png", ExportFormat::Png600, b"\x89PNG\r\n\x1a\n"),
        ("fig_600.tiff", ExportFormat::Tiff600, b"II*\x00"),
        ("report.html", ExportFormat::HtmlReport, b"<!DOCTYPE html>"),
        ("manifest.json", ExportFormat::FairJson, b"{"),
        ("manifest.yaml", ExportFormat::FairYaml, b"schema:"),
    ];

    for (fname, fmt, magic) in extra_exports {
        let p = dir.path().join(fname);
        export_dataset(
            &ds,
            &p,
            &ExportOptions {
                format: *fmt,
                publication_preset: PublicationPreset::NatureScience,
                analysis_module: Some("eis".into()),
                analysis_json: Some(serde_json::json!({"ok": true})),
                ..Default::default()
            },
        )
        .unwrap();
        let bytes = fs::read(&p).unwrap();
        assert!(
            bytes.starts_with(magic),
            "Magic mismatch for {fname}: got {:?}",
            &bytes[..bytes.len().min(12)]
        );
        // Ensure no leftover .tmp atomic file
        let mut tmp_os = p.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        assert!(!std::path::Path::new(&tmp_os).exists());
    }
}
