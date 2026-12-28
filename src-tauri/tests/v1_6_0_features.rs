use electrochem_studio_lib::analysis::chain::analyze_experiment_chain;
use electrochem_studio_lib::analysis::cv_kinetics::{
    auto_pick_peaks_with_options, CvCurveInput, CvPeakSearchOptions,
};
use electrochem_studio_lib::analysis::gcd_battery::{analyze_gcd, GcdParams};
use electrochem_studio_lib::ingest::biologic::{
    match_mps_sequence_files, parse_mps_sequence, ExperimentChain, ExperimentChainNode,
};
use electrochem_studio_lib::ir::{ElectrochemDataset, ParamSource, Technique};
use electrochem_studio_lib::project::{ProjectDatasetEntry, ProjectFile, PROJECT_SCHEMA_VERSION};
use electrochem_studio_lib::updater::{
    compare_semver, parse_github_release_json, parse_latest_json_manifest, UpdaterConfigStore,
};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("electrochem_v160_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn updater_semver_manifest_api_and_token_isolation() {
    // Semver comparisons
    assert_eq!(compare_semver("1.5.1", "1.6.0"), Ordering::Greater);
    assert_eq!(compare_semver("v1.5.1", "v1.6.0"), Ordering::Greater);
    assert_eq!(compare_semver("1.6.0", "1.6.0"), Ordering::Equal);
    assert_eq!(compare_semver("1.6.0", "1.5.1"), Ordering::Less);
    assert_eq!(compare_semver("1.6.0-rc.1", "1.6.0"), Ordering::Greater);

    // Parse latest.json manifest
    let manifest_json = r#"{
        "version": "1.6.0",
        "notes": "Auto-updater & Experiment Chain",
        "pub_date": "2026-12-28T06:00:00Z",
        "platforms": {
            "windows-x86_64": {
                "url": "https://github.com/tico-Lin/electrochem-studio/releases/download/v1.6.0/ElectroChem.Studio_1.6.0_x64-setup.exe",
                "signature": "sig-abc123",
                "sha256": "deadbeef"
            }
        }
    }"#;
    let m_res = parse_latest_json_manifest("1.5.1", manifest_json).expect("parse latest.json");
    assert!(m_res.update_available);
    assert_eq!(m_res.latest_version.as_deref(), Some("1.6.0"));
    assert!(m_res.has_in_place_signature);
    assert_eq!(m_res.asset_sha256.as_deref(), Some("deadbeef"));

    // Parse GitHub Releases API JSON
    let api_json = r#"{
        "tag_name": "v1.6.0",
        "body": "Release notes for v1.6.0",
        "published_at": "2026-12-28T06:00:00Z",
        "html_url": "https://github.com/tico-Lin/electrochem-studio/releases/tag/v1.6.0",
        "assets": [
            {
                "name": "ElectroChem.Studio_1.6.0_x64-setup.exe",
                "browser_download_url": "https://github.com/tico-Lin/electrochem-studio/releases/download/v1.6.0/ElectroChem.Studio_1.6.0_x64-setup.exe",
                "url": "https://api.github.com/repos/tico-Lin/electrochem-studio/releases/assets/123"
            },
            {
                "name": "latest.json",
                "browser_download_url": "https://github.com/tico-Lin/electrochem-studio/releases/download/v1.6.0/latest.json",
                "url": "https://api.github.com/repos/tico-Lin/electrochem-studio/releases/assets/124"
            }
        ]
    }"#;
    let api_res = parse_github_release_json("1.5.1", api_json).expect("parse github release");
    assert!(api_res.update_available);
    assert_eq!(
        api_res.asset_name.as_deref(),
        Some("ElectroChem.Studio_1.6.0_x64-setup.exe")
    );
    assert!(api_res.asset_api_url.is_some());
    assert!(api_res.manifest_url.is_some());

    // Local-only token store is completely isolated from .ecproj files
    let dir = temp_test_dir("updater_store");
    let store = UpdaterConfigStore::new(&dir);
    assert!(!store.get_settings("1.6.0").has_token);

    let saved = store
        .save_settings(Some("ghp_test_secret_token_999".to_string()), false, false, "1.6.0")
        .expect("save settings");
    assert!(saved.has_token);
    assert!(!saved.auto_check_on_startup);
    assert_eq!(store.get_token().as_deref(), Some("ghp_test_secret_token_999"));

    // Verify ProjectFile JSON never contains any token fields
    let proj = ProjectFile {
        schema_version: PROJECT_SCHEMA_VERSION.to_string(),
        saved_at_iso8601: "2026-12-28T06:00:00Z".to_string(),
        active_dataset_id: None,
        active_module: Some("gcd".to_string()),
        active_sub_tab: Some("raw".to_string()),
        datasets: vec![ProjectDatasetEntry {
            dataset_id: "d1".to_string(),
            name: "test.mpr".to_string(),
            source_path: None,
            source_sha256: None,
            metadata: Default::default(),
            active_cycle: None,
            selected: true,
        }],
        active_cycle_by_dataset: BTreeMap::new(),
        cv_peaks: Vec::new(),
        cv_custom_groups: vec!["A".to_string()],
        eis_circuit_expr: None,
        eis_initial_guess: None,
        display_units: None,
    };
    let proj_json = serde_json::to_string(&proj).expect("serialize project");
    assert!(!proj_json.contains("token"));
    assert!(!proj_json.contains("ghp_"));
    assert_eq!(PROJECT_SCHEMA_VERSION, "1.6.0");

    let cleared = store.save_settings(None, true, true, "1.6.0").expect("clear token");
    assert!(!cleared.has_token);
    assert!(store.get_token().is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gcd_area_normalization_metrics_are_consistent() {
    let mut ds = ElectrochemDataset::new("gcd_area_test".to_string(), "GCD_Area.mpr".to_string());
    ds.metadata.technique = Technique::GCD;
    ds.metadata.active_mass_g = Some(2.0e-3); // 2 mg
    ds.metadata.electrode_area_cm2 = Some(4.0); // 4 cm^2
    ds.metadata.applied_current_a = Some(0.004); // 4 mA -> 2 A/g, 1 mA/cm^2

    // 4 ideal linear triangular cycles (10 s charge, 10 s discharge, 0..1 V)
    let mut t = 0.0;
    for _cyc in 0..4 {
        for s in 0..20 {
            let v = s as f64 / 20.0;
            ds.time_s.push(t);
            ds.e_we_v.push(v);
            ds.current_a.push(0.004);
            t += 0.5;
        }
        for s in 0..20 {
            let v = 1.0 - s as f64 / 20.0;
            ds.time_s.push(t);
            ds.e_we_v.push(v);
            ds.current_a.push(-0.004);
            t += 0.5;
        }
    }
    ds.ensure_segments();

    let params = GcdParams {
        active_mass_g: 2.0e-3,
        electrode_area_cm2: 4.0,
        applied_current_a: Some(0.004),
        ..Default::default()
    };
    let res = analyze_gcd(&ds, &params).expect("analyze gcd");
    assert_eq!(res.active_mass_g, 2.0e-3);
    assert_eq!(res.electrode_area_cm2, 4.0);
    assert!(res.retention_base_q_mah_cm2 > 0.0);

    let c0 = &res.cycles[0];
    let expected_e_uwh_cm2 = c0.energy_wh_kg * 2.0e-3 * 1e3 / 4.0;
    assert!(
        (c0.energy_uwh_cm2 - expected_e_uwh_cm2).abs() < 1e-6,
        "energy_uwh_cm2 mismatch: {} vs {}",
        c0.energy_uwh_cm2,
        expected_e_uwh_cm2
    );
    let expected_p_mw_cm2 = c0.power_w_kg * 2.0e-3 / 4.0;
    assert!(
        (c0.power_mw_cm2 - expected_p_mw_cm2).abs() < 1e-6,
        "power_mw_cm2 mismatch: {} vs {}",
        c0.power_mw_cm2,
        expected_p_mw_cm2
    );
    assert!(c0.q_charge_mah_cm2 > 0.0);
    assert!(!res.plateau_curves.is_empty());
    assert!(!res.plateau_curves[0].discharge_q_mah_cm2.is_empty());
    assert!(!res.dqdv_curves.is_empty());
    assert!(!res.dqdv_curves[0].discharge_dq_dv_mah_cm2_v.is_empty());
}

#[test]
fn biologic_mps_autocomp_modulo_bat_and_sequence_matching() {
    let dir = temp_test_dir("mps_seq");
    let mps_path = dir.join("CellA.mps");
    let mps_content = "\
EC-Lab SETTING FILE
Number of linked techniques : 4
Characteristic mass : 2.50 mg
Electrode surface area : 1.50 cm2

Technique : 1
ZIR - Ohmic Drop Determination
Rcmp                5.25
Ohm
Comp. level (%)     85
I Range             10 mA
Bandwidth           5
corr                1

Technique : 2
Potentio Electrochemical Impedance Spectroscopy
fi                  100.0
unit fi             kHz
ff                  0.100
unit ff             Hz

Technique : 3
Modulo Bat
ctrl_type           CC        CC
ctrl1_val           2.0       -2.0
ctrl1_val_unit      mA        mA
lim1_type           Ewe       Ewe
lim1_value          0.450     -0.350
lim1_value_unit     V         V
ctrl_repeat         0         1000

Technique : 4
Potentio Electrochemical Impedance Spectroscopy
fi                  100.0
unit fi             kHz
ff                  0.100
unit ff             Hz
";
    fs::write(&mps_path, mps_content).expect("write mps");
    // Create sibling .mpr and .mpt files (verify .mpr wins over .mpt for technique 2)
    fs::write(dir.join("CellA_01_ZIR_C01.mpr"), b"").expect("stub");
    fs::write(dir.join("CellA_02_PEIS_C01.mpr"), b"").expect("stub");
    fs::write(dir.join("CellA_02_PEIS_C01.mpt"), b"").expect("stub");
    fs::write(dir.join("CellA_03_MB_C01.mpr"), b"").expect("stub");
    fs::write(dir.join("CellA_04_PEIS_C01.mpt"), b"").expect("stub");

    let (count, specs) = parse_mps_sequence(&mps_path).expect("parse sequence");
    assert_eq!(count, 4);
    assert_eq!(specs.len(), 4);

    // Technique 1: ZIR auto-comp fields
    let zir = &specs[0];
    assert_eq!(zir.technique, Technique::ZIR);
    assert!((zir.metadata.ir_comp_r_ohm.unwrap_or(0.0) - 5.25).abs() < 1e-6);
    assert!((zir.metadata.ir_comp_pct.unwrap_or(0.0) - 85.0).abs() < 1e-6);
    assert_eq!(zir.metadata.i_range.as_deref(), Some("10 mA"));
    assert_eq!(zir.metadata.bandwidth.as_deref(), Some("5"));
    assert_eq!(zir.metadata.drift_correction, Some(true));

    // Technique 3: Modulo Bat multi-column Ns table
    let mb = &specs[2];
    assert_eq!(mb.metadata.target_cycles, Some(1000));
    assert!(mb.metadata.modulo_bat_steps.len() >= 2);
    assert!((mb.metadata.modulo_bat_steps[0].ctrl1_val.unwrap_or(0.0) - 2.0).abs() < 1e-6);
    assert!((mb.metadata.modulo_bat_steps[0].current_a.unwrap_or(0.0) - 0.002).abs() < 1e-6);
    assert!((mb.metadata.modulo_bat_steps[0].lim1_val.unwrap_or(0.0) - 0.450).abs() < 1e-6);
    assert!((mb.metadata.modulo_bat_steps[0].cutoff_v.unwrap_or(0.0) - 0.450).abs() < 1e-6);
    assert!((mb.metadata.modulo_bat_steps[1].cutoff_v.unwrap_or(0.0) - (-0.350)).abs() < 1e-6);

    // Matching prefers .mpr over .mpt
    let matched = match_mps_sequence_files(&mps_path, &specs);
    assert_eq!(matched.len(), 4);
    let peis_before_file = matched[1].1.as_ref().expect("peis before file");
    assert_eq!(peis_before_file.extension().and_then(|e| e.to_str()), Some("mpr"));
    let peis_after_file = matched[3].1.as_ref().expect("peis after file");
    assert_eq!(peis_after_file.extension().and_then(|e| e.to_str()), Some("mpt"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn experiment_chain_compares_before_after_eis_and_propagates_rs() {
    let make_eis = |id: &str, name: &str, rs: f64, rct: f64| -> ElectrochemDataset {
        let mut ds = ElectrochemDataset::new(id.to_string(), name.to_string());
        ds.metadata.technique = Technique::PEIS;
        let freqs: Vec<f64> = (0..32)
            .map(|k| 10f64.powf(5.0 - 6.0 * (k as f64 / 31.0)))
            .collect();
        let q = 1e-4f64;
        let n_cpe = 0.9f64;
        let mut zr = Vec::with_capacity(freqs.len());
        let mut zi = Vec::with_capacity(freqs.len());
        for &f in &freqs {
            let omega = 2.0 * PI * f;
            // Y_cpe = Q * (j*omega)^n = Q * omega^n * (cos(n*pi/2) + j*sin(n*pi/2))
            let mag = q * omega.powf(n_cpe);
            let angle = n_cpe * PI * 0.5;
            let y_re = mag * angle.cos() + 1.0 / rct;
            let y_im = mag * angle.sin();
            let denom = y_re * y_re + y_im * y_im;
            zr.push(rs + y_re / denom);
            zi.push(-y_im / denom);
        }
        ds.time_s = (0..freqs.len()).map(|i| i as f64).collect();
        ds.e_we_v = vec![0.0; freqs.len()];
        ds.current_a = vec![0.0; freqs.len()];
        ds.freq_hz = Some(freqs);
        ds.z_re_ohm = Some(zr);
        ds.z_im_ohm = Some(zi);
        ds
    };

    let mut gcd_ds = ElectrochemDataset::new("step2_gcd".to_string(), "Cell_02_MB.mpr".to_string());
    gcd_ds.metadata.technique = Technique::GCD;
    gcd_ds.metadata.active_mass_g = Some(1e-3);
    gcd_ds.metadata.electrode_area_cm2 = Some(1.0);
    gcd_ds.metadata.applied_current_a = Some(0.002);
    let mut t = 0.0;
    for cyc in 0..5 {
        let dt_scale = 1.0 - cyc as f64 * 0.04;
        for s in 0..20 {
            gcd_ds.time_s.push(t);
            gcd_ds.e_we_v.push(s as f64 / 20.0);
            gcd_ds.current_a.push(0.002);
            t += 0.5 * dt_scale;
        }
        for s in 0..20 {
            gcd_ds.time_s.push(t);
            gcd_ds.e_we_v.push((1.0 - s as f64 / 20.0) - (0.01 + cyc as f64 * 0.004));
            gcd_ds.current_a.push(-0.002);
            t += 0.5 * dt_scale;
        }
    }
    gcd_ds.ensure_segments();

    let eis_before = make_eis("step1_eis", "Cell_01_PEIS.mpr", 5.0, 20.0);
    let eis_after = make_eis("step3_eis", "Cell_03_PEIS.mpr", 8.0, 35.0);

    let mut map = HashMap::new();
    map.insert(eis_before.id.clone(), eis_before);
    map.insert(gcd_ds.id.clone(), gcd_ds);
    map.insert(eis_after.id.clone(), eis_after);

    let chain = ExperimentChain {
        id: "chain_cell".to_string(),
        name: "Cell.mps".to_string(),
        mps_path: "Cell.mps".to_string(),
        linked_technique_count: 3,
        nodes: vec![
            ExperimentChainNode {
                technique_index: 1,
                raw_name: "PEIS".to_string(),
                technique: Technique::PEIS,
                file_path: Some("Cell_01_PEIS.mpr".to_string()),
                file_name: Some("Cell_01_PEIS.mpr".to_string()),
                dataset_id: Some("step1_eis".to_string()),
                row_count: 32,
                has_data: true,
                ir_comp_method: None,
                ir_comp_r_ohm: None,
                target_cycles: None,
            },
            ExperimentChainNode {
                technique_index: 2,
                raw_name: "Modulo Bat".to_string(),
                technique: Technique::GCD,
                file_path: Some("Cell_02_MB.mpr".to_string()),
                file_name: Some("Cell_02_MB.mpr".to_string()),
                dataset_id: Some("step2_gcd".to_string()),
                row_count: 200,
                has_data: true,
                ir_comp_method: None,
                ir_comp_r_ohm: None,
                target_cycles: Some(1000),
            },
            ExperimentChainNode {
                technique_index: 3,
                raw_name: "PEIS".to_string(),
                technique: Technique::PEIS,
                file_path: Some("Cell_03_PEIS.mpr".to_string()),
                file_name: Some("Cell_03_PEIS.mpr".to_string()),
                dataset_id: Some("step3_eis".to_string()),
                row_count: 32,
                has_data: true,
                ir_comp_method: None,
                ir_comp_r_ohm: None,
                target_cycles: None,
            },
        ],
    };

    let res = analyze_experiment_chain(&chain, &map, true).expect("analyze chain");
    let cmp = res.eis_comparison.expect("before/after eis");
    assert!(cmp.delta_rs_ohm > 2.5, "expected Rs rise ~3 ohm, got {}", cmp.delta_rs_ohm);
    assert!(cmp.delta_rct_ohm > 12.0, "expected Rct rise ~15 ohm, got {}", cmp.delta_rct_ohm);
    assert!(res.cycling_bridge.is_some());
    assert_eq!(res.rs_propagations.len(), 1);
    assert_eq!(res.rs_propagations[0].target_dataset_id, "step2_gcd");
    assert!(res.diagnostics.iter().any(|d| d.code == "diag.CHAIN_OHMIC_GROWTH"));
    assert!(res
        .diagnostics
        .iter()
        .any(|d| d.code == "diag.CHAIN_INTERFACIAL_DEGRADATION"));
    assert!(res.diagnostics.iter().any(|d| d.code == "diag.CHAIN_RS_PROPAGATED"));
    let _ = ParamSource::LinkedTechnique;
}

#[test]
fn cv_auto_peaks_respects_cycle_number_window_and_min_distance() {
    let mut v = Vec::new();
    let mut i = Vec::new();
    // Forward sweep 0..1 V with two anodic peaks at 0.35 V and 0.42 V (70 mV apart) and one at 0.78 V
    for k in 0..=200 {
        let e = k as f64 / 200.0;
        let p1 = 0.010 * (-((e - 0.35) / 0.025).powi(2)).exp();
        let p2 = 0.008 * (-((e - 0.42) / 0.025).powi(2)).exp();
        let p3 = 0.012 * (-((e - 0.78) / 0.030).powi(2)).exp();
        v.push(e);
        i.push(0.001 + p1 + p2 + p3);
    }
    // Reverse sweep 1..0 V
    for k in 1..=200 {
        let e = 1.0 - k as f64 / 200.0;
        v.push(e);
        i.push(-0.001);
    }

    let curve = CvCurveInput {
        id: "cv_10mVs".to_string(),
        scan_rate_v_s: 0.01,
        cycle_number: Some(3),
        potential_v: v,
        current_a: i,
    };

    // Restrict window to [0.25, 0.55] and min peak distance = 120 mV -> keeps only strongest peak at 0.35 V
    let peaks = auto_pick_peaks_with_options(
        &[curve],
        &CvPeakSearchOptions {
            prominence_frac: Some(0.08),
            e_min_v: Some(0.25),
            e_max_v: Some(0.55),
            min_peak_distance_mv: Some(120.0),
        },
    );
    assert_eq!(peaks.len(), 1, "expected 1 merged peak, got {:?}", peaks);
    assert_eq!(peaks[0].cycle_number, Some(3));
    assert!((peaks[0].potential_v - 0.35).abs() < 0.03);
}
