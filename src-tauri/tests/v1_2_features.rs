use std::fs::{self, File};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use electrochem_studio_lib::analysis::cv_kinetics::{
    run_kinetics_analysis, CvPeak, KineticsParams, PeakPolarity,
};
use electrochem_studio_lib::analysis::eis::{
    estimate_circuit_initial_guess, fit_equivalent_circuit, parse_circuit, recommend_eis_circuit,
    run_lin_kk, CircuitNode,
};
use electrochem_studio_lib::analysis::gcd_battery::{
    analyze_gcd, GcdParams, IrDropMode, RetentionBaseMode,
};
use electrochem_studio_lib::analysis::lsv_tafel::{analyze_lsv_tafel, LsvTafelParams};
use electrochem_studio_lib::ingest::biologic::{
    write_synthetic_mpr_with_params, MprTechParams,
};
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::instrument::autolab_bridge::{
    AutolabBridgeManager, ConnectionMode, LiveMeasurementConfig,
};
use electrochem_studio_lib::instrument::watcher::WatchFolderManager;
use electrochem_studio_lib::ir::{ElectrochemDataset, ParamSource, PhysicalMetadata, Technique};
use electrochem_studio_lib::WorkspaceState;

// =========================================================================
// 1. BioLogic .mpr 3-Tier Experimental Parameter Extraction Pipeline
// =========================================================================

#[test]
fn biologic_mpr_tier1_native_vmp_set_cv_gcd_peis() {
    let dir = tempfile::tempdir().unwrap();

    // 1A. CV with native VMP Set VTP1 scan rate (25 mV/s -> 0.025 V/s) & potential window [-0.2, 0.8] V
    let cv_path = dir.path().join("native_cv_C01.mpr");
    let rows: Vec<(u8, Vec<f64>)> = (0..100)
        .map(|i| {
            let t = i as f64 * 0.4;
            let e = -0.2 + 0.025 * t;
            (0u8, vec![t, e, 1.5])
        })
        .collect();
    write_synthetic_mpr_with_params(
        &cv_path,
        true,
        0x06,
        &[4, 6, 8],
        &rows,
        &[],
        Some(&MprTechParams {
            scan_rate_val: Some((25.0, 1)), // unit 1 = mV/s
            potential_bounds_v: Some((-0.2, 0.8)),
            ..Default::default()
        }),
    )
    .unwrap();

    let ds_cv = load_dataset(&cv_path, None).unwrap();
    assert_eq!(ds_cv.metadata.technique, Technique::CV);
    assert!(
        (ds_cv.metadata.scan_rate_v_s.unwrap() - 0.025).abs() < 1e-6,
        "Expected 0.025 V/s, got {:?}",
        ds_cv.metadata.scan_rate_v_s
    );
    assert_eq!(
        ds_cv.metadata.param_sources.get("scan_rate_v_s"),
        Some(&ParamSource::NativeHeader)
    );
    assert!((ds_cv.metadata.potential_min_v.unwrap() - (-0.2)).abs() < 1e-4);
    assert!((ds_cv.metadata.potential_max_v.unwrap() - 0.8).abs() < 1e-4);
    assert_eq!(
        ds_cv.metadata.param_sources.get("potential_window"),
        Some(&ParamSource::NativeHeader)
    );

    // 1B. GCD/CP with native applied current (5.0 mA -> 0.005 A)
    let gcd_path = dir.path().join("native_gcd_C01.mpr");
    let gcd_rows: Vec<(u8, Vec<f64>)> = (0..60)
        .map(|i| (0u8, vec![i as f64, 0.01 * i as f64, 5.0]))
        .collect();
    write_synthetic_mpr_with_params(
        &gcd_path,
        true,
        0x04,
        &[4, 6, 8],
        &gcd_rows,
        &[],
        Some(&MprTechParams {
            potential_bounds_v: Some((0.0, 1.0)),
            applied_current_val: Some((5.0, 1)), // unit 1 = mA
            ..Default::default()
        }),
    )
    .unwrap();
    let ds_gcd = load_dataset(&gcd_path, None).unwrap();
    assert!((ds_gcd.metadata.applied_current_a.unwrap() - 0.005).abs() < 1e-7);
    assert_eq!(
        ds_gcd.metadata.param_sources.get("applied_current_a"),
        Some(&ParamSource::NativeHeader)
    );

    // 1C. PEIS with native frequency range (100 kHz .. 10 mHz) & AC amplitude (10 mV)
    let eis_path = dir.path().join("native_peis_C01.mpr");
    let eis_rows: Vec<(u8, Vec<f64>)> = (0..10)
        .map(|i| (0u8, vec![i as f64, 0.2, 0.0]))
        .collect();
    write_synthetic_mpr_with_params(
        &eis_path,
        true,
        0x1D,
        &[4, 6, 8],
        &eis_rows,
        &[],
        Some(&MprTechParams {
            eis_freq_range: Some((100.0, 1, 10.0, 3)), // 100 kHz to 10 mHz
            eis_amplitude_mv: Some(10.0),
            ..Default::default()
        }),
    )
    .unwrap();
    let ds_eis = load_dataset(&eis_path, None).unwrap();
    assert!((ds_eis.metadata.eis_freq_min_hz.unwrap() - 0.01).abs() < 1e-5);
    assert!((ds_eis.metadata.eis_freq_max_hz.unwrap() - 100_000.0).abs() < 1.0);
    assert!((ds_eis.metadata.eis_amplitude_v.unwrap() - 0.01).abs() < 1e-6);
    assert_eq!(
        ds_eis.metadata.param_sources.get("eis_freq_range"),
        Some(&ParamSource::NativeHeader)
    );
    assert_eq!(
        ds_eis.metadata.param_sources.get("eis_amplitude_v"),
        Some(&ParamSource::NativeHeader)
    );
}

#[test]
fn biologic_mpr_tier2_companion_mps_explicit_units_never_blind_guess() {
    let dir = tempfile::tempdir().unwrap();

    // Case A: dE/dt = 0.5 with explicit `dE/dt unit = mV/s` -> MUST be 0.0005 V/s (not 0.5 V/s!)
    let mpr_a = dir.path().join("slow_cv_C01.mpr");
    let mps_a = dir.path().join("slow_cv.mps");
    let slow_rows: Vec<(u8, Vec<f64>)> = (0..30)
        .map(|i| (0u8, vec![i as f64, 0.1 + 0.0005 * i as f64, 0.2]))
        .collect();
    write_synthetic_mpr_with_params(&mpr_a, false, 0x06, &[4, 6, 8], &slow_rows, &[], None)
        .unwrap();
    fs::write(
        &mps_a,
        "EC-LAB SETTING FILE\n\
Technique : 1\n\
Cyclic Voltammetry\n\
dE/dt               0.500\n\
dE/dt unit          mV/s\n\
E1 (V)              -0.300\n\
E2 (V)              0.900\n",
    )
    .unwrap();

    let ds_a = load_dataset(&mpr_a, None).unwrap();
    assert!(
        (ds_a.metadata.scan_rate_v_s.unwrap() - 0.0005).abs() < 1e-7,
        "0.5 mV/s must parse as 0.0005 V/s, got {:?}",
        ds_a.metadata.scan_rate_v_s
    );
    assert_eq!(
        ds_a.metadata.param_sources.get("scan_rate_v_s"),
        Some(&ParamSource::CompanionMps)
    );
    assert!((ds_a.metadata.potential_min_v.unwrap() - (-0.3)).abs() < 1e-5);
    assert!((ds_a.metadata.potential_max_v.unwrap() - 0.9).abs() < 1e-5);

    // Case B: dE/dt = 2.0 with explicit `dE/dt unit = V/s` -> MUST be 2.0 V/s (not 0.002 V/s!)
    let mpr_b = dir.path().join("fast_cv_C01.mpr");
    let mps_b = dir.path().join("fast_cv.mps");
    let fast_rows: Vec<(u8, Vec<f64>)> = (0..30)
        .map(|i| {
            let t = i as f64 * 0.01;
            (0u8, vec![t, 0.1 + 2.0 * t, 0.25])
        })
        .collect();
    write_synthetic_mpr_with_params(&mpr_b, false, 0x06, &[4, 6, 8], &fast_rows, &[], None)
        .unwrap();
    fs::write(
        &mps_b,
        "EC-LAB SETTING FILE\n\
Technique : 1\n\
Cyclic Voltammetry\n\
dE/dt               2.000\n\
dE/dt unit          V/s\n\
Is                  250.0\n\
unit Is             uA\n",
    )
    .unwrap();

    let ds_b = load_dataset(&mpr_b, None).unwrap();
    assert!(
        (ds_b.metadata.scan_rate_v_s.unwrap() - 2.0).abs() < 1e-6,
        "2.0 V/s must parse as 2.0 V/s, got {:?}",
        ds_b.metadata.scan_rate_v_s
    );
    assert!((ds_b.metadata.applied_current_a.unwrap() - 250e-6).abs() < 1e-9);
    assert_eq!(
        ds_b.metadata.param_sources.get("applied_current_a"),
        Some(&ParamSource::CompanionMps)
    );
}

#[test]
fn biologic_mpr_tier3_signal_inferred_fallback_recovers_physics_and_emits_diagnostic() {
    let dir = tempfile::tempdir().unwrap();

    // CV without VTP1 and without .mps: true triangle wave at 0.05 V/s across [0.0, 1.0] V
    let mpr_cv = dir.path().join("inferred_cv_C01.mpr");
    let true_v_s = 0.05;
    let dt = 0.1;
    let mut rows = Vec::new();
    for i in 0..400 {
        let t = i as f64 * dt;
        let phase = (t * true_v_s) % 2.0;
        let e = if phase <= 1.0 { phase } else { 2.0 - phase };
        let curr_ma = if phase <= 1.0 { 1.2 } else { -1.2 };
        rows.push((0u8, vec![t, e, curr_ma]));
    }
    write_synthetic_mpr_with_params(&mpr_cv, true, 0x06, &[4, 6, 8], &rows, &[], None).unwrap();

    let ds = load_dataset(&mpr_cv, None).unwrap();
    let sr = ds.metadata.scan_rate_v_s.expect("inferred scan rate");
    let rel_err = (sr - true_v_s).abs() / true_v_s;
    assert!(
        rel_err < 0.005,
        "Inferred scan rate {sr} should match {true_v_s} within 0.5%"
    );
    assert_eq!(
        ds.metadata.param_sources.get("scan_rate_v_s"),
        Some(&ParamSource::SignalInferred)
    );
    assert!((ds.metadata.potential_min_v.unwrap() - 0.0).abs() < 0.01);
    assert!((ds.metadata.potential_max_v.unwrap() - 1.0).abs() < 0.01);
    assert!(
        ds.ingest_diagnostics
            .iter()
            .any(|d| d.code == "diag.PARAM_INFERRED_FROM_SIGNAL" && !d.params.is_empty()),
        "Expected structured diag.PARAM_INFERRED_FROM_SIGNAL diagnostic"
    );

    // GCD without VTP1 and without .mps: constant ±3.5 mA steps
    let mpr_gcd = dir.path().join("inferred_gcd_C01.mpr");
    let mut gcd_rows = Vec::new();
    for i in 0..200 {
        let t = i as f64 * 0.5;
        let is_chg = (i / 50) % 2 == 0;
        let curr_ma = if is_chg { 3.5 } else { -3.5 };
        let e = if is_chg {
            0.02 * (i % 50) as f64
        } else {
            1.0 - 0.02 * (i % 50) as f64
        };
        gcd_rows.push((0u8, vec![t, e, curr_ma]));
    }
    write_synthetic_mpr_with_params(&mpr_gcd, true, 0x04, &[4, 6, 8], &gcd_rows, &[], None)
        .unwrap();

    let ds_g = load_dataset(&mpr_gcd, None).unwrap();
    let i_est = ds_g.metadata.applied_current_a.expect("inferred current");
    assert!(
        (i_est - 0.0035).abs() / 0.0035 < 0.005,
        "Inferred current {i_est} A should match 0.0035 A"
    );
    assert_eq!(
        ds_g.metadata.param_sources.get("applied_current_a"),
        Some(&ParamSource::SignalInferred)
    );
}

// =========================================================================
// 2. EIS Circuit AST <-> Formula Round-Trip, Auto-Recommend & Initial Guess
// =========================================================================

#[test]
fn eis_circuit_ast_roundtrip_and_serde_contract() {
    for expr in [
        "R0-Q1",
        "R0-p(C1,R1)",
        "R0-p(Q1,R1-W1)",
        "R0-p(Q1,R1)-p(Q2,R2)",
        "L0-R0-p(Q1,R1)-p(Q2,R2-W1)",
    ] {
        let parsed = parse_circuit(expr).unwrap();
        let formatted = parsed.root.to_expression();
        assert_eq!(formatted, expr, "AST -> expression must be lossless");

        // Verify serde tag/content JSON contract matches TypeScript CircuitNode
        let json = serde_json::to_string(&parsed.root).unwrap();
        assert!(json.contains("\"type\":\"Series\""));
        let decoded: CircuitNode = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.to_expression(), expr);
    }
}

#[test]
fn eis_auto_recommend_and_geometric_initial_guess() {
    let freqs: Vec<f64> = (0..60)
        .map(|i| 10f64.powf(5.0 - 7.0 * i as f64 / 59.0))
        .collect();

    // A. Blocking electrode (R0-Q1 with n = 0.92)
    let c_block = parse_circuit("R0-Q1").unwrap();
    let p_block = vec![8.0, 2e-4, 0.92];
    let (zr_b, zi_b): (Vec<f64>, Vec<f64>) = freqs
        .iter()
        .map(|&f| {
            let z = c_block.eval_impedance(2.0 * std::f64::consts::PI * f, &p_block);
            (z.re, z.im)
        })
        .unzip();
    let rec_b = recommend_eis_circuit(&freqs, &zr_b, &zi_b).unwrap();
    assert_eq!(rec_b.reason_code, "blocking_electrode");
    assert_eq!(rec_b.circuit, "R0-Q1");
    assert_eq!(
        rec_b.diagnostics[0].code,
        "diag.EIS_CIRCUIT_RECOMMENDED"
    );

    // B. Randles + CPE + Warburg (R0-p(Q1,R1-W1))
    let c_rw = parse_circuit("R0-p(Q1,R1-W1)").unwrap();
    let p_rw = vec![12.0, 3e-5, 0.88, 65.0, 18.0];
    let (zr_rw, zi_rw): (Vec<f64>, Vec<f64>) = freqs
        .iter()
        .map(|&f| {
            let z = c_rw.eval_impedance(2.0 * std::f64::consts::PI * f, &p_rw);
            (z.re, z.im)
        })
        .unzip();
    let rec_rw = recommend_eis_circuit(&freqs, &zr_rw, &zi_rw).unwrap();
    assert_eq!(rec_rw.reason_code, "randles_warburg");
    assert_eq!(rec_rw.circuit, "R0-p(Q1,R1-W1)");

    let guess = estimate_circuit_initial_guess("R0-p(Q1,R1-W1)", &freqs, &zr_rw, &zi_rw).unwrap();
    assert!((guess.rs_est_ohm - 12.0).abs() / 12.0 < 0.25);
    assert!((guess.rct_est_ohm - 65.0).abs() / 65.0 < 0.35);

    // Passing geometric initial guess into CNLS fit converges accurately (< 0.5% RMS)
    let fit = fit_equivalent_circuit(
        "R0-p(Q1,R1-W1)",
        &freqs,
        &zr_rw,
        &zi_rw,
        Some(&guess.values),
    )
    .unwrap();
    assert!(
        fit.rms_rel_error_pct < 0.5,
        "Fit with geometric guess should converge tightly, got {}%",
        fit.rms_rel_error_pct
    );

    // C. Dual time-constant (well-separated SEI + CT semicircles)
    let c_dual = parse_circuit("R0-p(Q1,R1)-p(Q2,R2)").unwrap();
    let p_dual = vec![5.0, 1e-6, 0.95, 40.0, 2e-3, 0.92, 90.0];
    let (zr_d, zi_d): (Vec<f64>, Vec<f64>) = freqs
        .iter()
        .map(|&f| {
            let z = c_dual.eval_impedance(2.0 * std::f64::consts::PI * f, &p_dual);
            (z.re, z.im)
        })
        .unzip();
    let rec_d = recommend_eis_circuit(&freqs, &zr_d, &zi_d).unwrap();
    assert_eq!(rec_d.reason_code, "dual_semicircle");
    assert_eq!(rec_d.circuit, "R0-p(Q1,R1)-p(Q2,R2)");
}

// =========================================================================
// 3. Structured Diagnostics (`diag.*` Codes + Typed `params`)
// =========================================================================

#[test]
fn structured_diagnostics_emit_canonical_codes_and_params() {
    // Lin-KK valid spectrum
    let freqs: Vec<f64> = (0..35)
        .map(|i| 10f64.powf(4.0 - 5.0 * i as f64 / 34.0))
        .collect();
    let c = parse_circuit("R0-p(C1,R1)").unwrap();
    let (zr, zi): (Vec<f64>, Vec<f64>) = freqs
        .iter()
        .map(|&f| {
            let z = c.eval_impedance(2.0 * std::f64::consts::PI * f, &[10.0, 1e-4, 50.0]);
            (z.re, z.im)
        })
        .unzip();
    let lk = run_lin_kk(&freqs, &zr, &zi, None, 1e-6).unwrap();
    assert_eq!(lk.diagnostics[0].code, "diag.LINKK_VALID");
    assert!(lk.diagnostics[0].params.contains_key("rms_re"));
    assert!(lk.diagnostics[0].params.contains_key("rms_im"));
    assert!(lk.diagnostics[0].params.contains_key("max_res"));

    // GCD CE > 105% and low retention
    let mut time_s = Vec::new();
    let mut e_we_v = Vec::new();
    let mut current_a = Vec::new();
    let mut t = 0.0;
    for cyc in 0..4 {
        let chg_pts = 40;
        // Cycle 0 has abnormally long discharge (CE > 105%), cycle 3 decays strongly (retention < 80%)
        let dis_pts = match cyc {
            0 => 50,
            3 => 15,
            _ => 40,
        };
        for k in 0..chg_pts {
            time_s.push(t);
            e_we_v.push(k as f64 / chg_pts as f64);
            current_a.push(0.002);
            t += 1.0;
        }
        for k in 0..dis_pts {
            time_s.push(t);
            e_we_v.push(1.0 - k as f64 / dis_pts as f64);
            current_a.push(-0.002);
            t += 1.0;
        }
    }
    let mut gcd_ds = ElectrochemDataset::new("diag_gcd", "diag_gcd.mpr");
    gcd_ds.time_s = time_s;
    gcd_ds.e_we_v = e_we_v;
    gcd_ds.current_a = current_a;
    gcd_ds.metadata = PhysicalMetadata {
        technique: Technique::GCD,
        active_mass_g: Some(0.001),
        ..PhysicalMetadata::default()
    };
    let gcd_res = analyze_gcd(
        &gcd_ds,
        &GcdParams {
            active_mass_g: 0.001,
            electrode_area_cm2: 1.0,
            applied_current_a: Some(0.002),
            ir_drop_mode: IrDropMode::Auto,
            dqdv_smooth_window: 7,
            dqdv_poly_order: 2,
            retention_base_mode: RetentionBaseMode::Cycle1,
            retention_custom_cycle: None,
        },
    )
    .unwrap();
    assert!(
        gcd_res
            .diagnostics
            .iter()
            .any(|d| d.code == "diag.GCD_CE_OVER_105" && d.params.contains_key("ce_pct")),
        "Expected diag.GCD_CE_OVER_105 with params, got {:?}",
        gcd_res.diagnostics
    );
    assert!(
        gcd_res
            .diagnostics
            .iter()
            .any(|d| d.code == "diag.GCD_LOW_RETENTION" && d.params.contains_key("retention_pct")),
        "Expected diag.GCD_LOW_RETENTION with params, got {:?}",
        gcd_res.diagnostics
    );

    // CV group kinetics diagnostic codes
    let peaks: Vec<CvPeak> = [0.01, 0.02, 0.05, 0.1]
        .iter()
        .map(|&v| CvPeak {
            curve_id: format!("cv_{v}"),
            scan_rate_v_s: v,
            cycle_number: None,
            group: "A".to_string(),
            polarity: PeakPolarity::Anodic,
            potential_v: 0.45 + 0.05 * v.ln(),
            raw_current_a: 0.01 * v.powf(0.55),
            baseline_current_a: 0.0,
            corrected_current_a: 0.01 * v.powf(0.55),
            baseline_slope: 0.0,
            baseline_intercept: 0.0,
        })
        .collect();
    let kin = run_kinetics_analysis(&peaks, &KineticsParams::default()).unwrap();
    assert!(kin[0]
        .diagnostics
        .iter()
        .any(|d| d.code == "diag.KINETIC_MODEL_RECOMMENDATION" && d.params.contains_key("avg_b")));

    // LSV iR compensation diagnostic
    let lsv_t: Vec<f64> = (0..100).map(|i| i as f64 * 0.1).collect();
    let lsv_e: Vec<f64> = (0..100).map(|i| 1.2 + 0.005 * i as f64).collect();
    let lsv_i: Vec<f64> = lsv_e
        .iter()
        .map(|&e| 1e-5 * ((e - 1.23) / 0.05).exp())
        .collect();
    let mut lsv_ds = ElectrochemDataset::new("diag_lsv", "diag_lsv.mpr");
    lsv_ds.time_s = lsv_t;
    lsv_ds.e_we_v = lsv_e;
    lsv_ds.current_a = lsv_i;
    lsv_ds.metadata = PhysicalMetadata {
        technique: Technique::LSV,
        ..PhysicalMetadata::default()
    };
    let lsv_res = analyze_lsv_tafel(
        &lsv_ds,
        &LsvTafelParams {
            electrode_area_cm2: 1.0,
            uncompensated_r_ohm: 4.5,
            ir_compensation_fraction: 0.85,
            equilibrium_potential_v: 1.23,
            tafel_j_min_ma_cm2: None,
            tafel_j_max_ma_cm2: None,
        },
    )
    .unwrap();
    assert!(lsv_res
        .diagnostics
        .iter()
        .any(|d| d.code == "diag.LSV_IR_COMPENSATED" && d.params.contains_key("rs_ohm")));
}

// =========================================================================
// 4. Metrohm Ecosystem Parsers (NOVA .nox/.txt/.csv, VIONIC/INTELLO, DropSens)
// =========================================================================

#[test]
fn metrohm_nova_txt_csv_and_nox_archive_parse_cleanly() {
    let dir = tempfile::tempdir().unwrap();

    // 4A. NOVA CV .txt export with Scan column
    let nova_cv = dir.path().join("autolab_cv.txt");
    let mut txt = String::from("Potential applied (V);Time (s);WE(1).Current (A);Scan\n");
    for scan in 1..=3 {
        for k in 0..20 {
            let t = ((scan - 1) * 20 + k) as f64 * 0.1;
            let e = -0.2 + 0.05 * k as f64;
            let i = 0.0012 * (scan as f64 * 0.1 + 1.0);
            txt.push_str(&format!("{e:.4};{t:.3};{i:.6};{scan}\n"));
        }
    }
    fs::write(&nova_cv, txt).unwrap();
    let ds_nova_cv = load_dataset(&nova_cv, None).unwrap();
    assert!(ds_nova_cv.metadata.instrument.contains("Metrohm"));
    assert_eq!(ds_nova_cv.row_count(), 60);
    assert_eq!(ds_nova_cv.summary().cycles, vec![1, 2, 3]);

    // 4B. NOVA EIS .csv export with -Z'' (Ω) inverted to canonical z_im_ohm < 0
    let nova_eis = dir.path().join("autolab_eis.csv");
    fs::write(
        &nova_eis,
        "Frequency (Hz),Z' (Ω),-Z'' (Ω),Phase (°)\n\
10000,10.2,1.5,-8.3\n\
1000,15.8,12.4,-38.1\n\
100,42.0,24.1,-29.8\n\
10,60.5,11.2,-10.5\n\
1,68.0,15.0,-12.4\n",
    )
    .unwrap();
    let ds_nova_eis = load_dataset(&nova_eis, None).unwrap();
    assert!(ds_nova_eis.metadata.instrument.contains("Metrohm"));
    assert_eq!(ds_nova_eis.metadata.technique, Technique::PEIS);
    let z_im = ds_nova_eis.z_im_ohm.as_ref().expect("z_im_ohm populated");
    assert!(
        z_im.iter().all(|&v| v < 0.0),
        "NOVA -Z'' positive values must map to canonical z_im_ohm < 0, got {z_im:?}"
    );

    // 4C. NOVA .nox ZIP archive with embedded CSV payload
    let nox_path = dir.path().join("procedure_run.nox");
    {
        let file = File::create(&nox_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("measurement_data.csv", opts).unwrap();
        zip.write_all(
            b"Potential applied (V);Time (s);WE(1).Current (A);Scan\n\
0.0;0.0;0.001;1\n\
0.1;1.0;0.002;1\n\
0.2;2.0;0.003;1\n\
0.1;3.0;-0.001;2\n",
        )
        .unwrap();
        zip.finish().unwrap();
    }
    let ds_nox = load_dataset(&nox_path, None).unwrap();
    assert!(ds_nox.metadata.instrument.contains("NOVA"));
    assert_eq!(ds_nox.row_count(), 4);
}

#[test]
fn metrohm_vionic_intello_csv_xlsx_and_dropsens_parse_cleanly() {
    let dir = tempfile::tempdir().unwrap();

    // 4D. Metrohm VIONIC / INTELLO CSV export
    let intello_csv = dir.path().join("vionic_cv.csv");
    fs::write(
        &intello_csv,
        "Instrument,Metrohm VIONIC powered by INTELLO\n\
Procedure,Cyclic Voltammetry\n\
Time (s),WE(1).Potential (V),WE(1).Current (A),Cycle\n\
0.0,0.00,0.0005,1\n\
0.5,0.05,0.0011,1\n\
1.0,0.10,0.0018,1\n\
1.5,0.05,-0.0012,1\n",
    )
    .unwrap();
    let ds_ic = load_dataset(&intello_csv, None).unwrap();
    assert!(ds_ic.metadata.instrument.contains("INTELLO"));
    assert_eq!(ds_ic.row_count(), 4);

    // 4E. Metrohm VIONIC / INTELLO XLSX export (generated cleanly with rust_xlsxwriter)
    let intello_xlsx = dir.path().join("vionic_eis.xlsx");
    {
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("INTELLO Export").unwrap();
        ws.write_string(0, 0, "Instrument").unwrap();
        ws.write_string(0, 1, "Metrohm VIONIC INTELLO").unwrap();
        ws.write_string(2, 0, "Frequency (Hz)").unwrap();
        ws.write_string(2, 1, "Z' (Ohm)").unwrap();
        ws.write_string(2, 2, "-Z'' (Ohm)").unwrap();
        for (idx, (f, zr, nzi)) in [
            (10000.0, 11.0, 1.2),
            (1000.0, 22.0, 14.5),
            (100.0, 50.0, 18.0),
            (10.0, 62.0, 8.0),
        ]
        .iter()
        .enumerate()
        {
            let r = (3 + idx) as u32;
            ws.write_number(r, 0, *f).unwrap();
            ws.write_number(r, 1, *zr).unwrap();
            ws.write_number(r, 2, *nzi).unwrap();
        }
        wb.save(&intello_xlsx).unwrap();
    }
    let ds_ix = load_dataset(&intello_xlsx, None).unwrap();
    assert!(ds_ix.metadata.instrument.contains("INTELLO"));
    assert_eq!(ds_ix.metadata.technique, Technique::PEIS);
    assert_eq!(ds_ix.row_count(), 4);
    assert!(ds_ix.z_im_ohm.as_ref().unwrap()[1] < 0.0);

    // 4F. Metrohm DropSens (DropView 8400M) text export with uA current scaling & preamble metadata
    let dropsens_txt = dir.path().join("dropsens_cv.txt");
    fs::write(
        &dropsens_txt,
        "Metrohm DropSens - DropView 8400M\n\
Technique: Cyclic Voltammetry\n\
Scan rate: 50 mV/s\n\
E begin: -0.4 V\n\
E end: 0.6 V\n\
Potential (V)\tCurrent (uA)\tTime (s)\n\
-0.40\t12.5\t0.0\n\
0.10\t45.0\t10.0\n\
0.60\t22.0\t20.0\n\
0.10\t-38.0\t30.0\n",
    )
    .unwrap();
    let ds_ds = load_dataset(&dropsens_txt, None).unwrap();
    assert!(ds_ds.metadata.instrument.contains("DropSens"));
    assert!((ds_ds.metadata.scan_rate_v_s.unwrap() - 0.05).abs() < 1e-6);
    assert!((ds_ds.metadata.potential_min_v.unwrap() - (-0.4)).abs() < 1e-6);
    assert!((ds_ds.metadata.potential_max_v.unwrap() - 0.6).abs() < 1e-6);
    // 45.0 uA -> 45e-6 A
    assert!((ds_ds.current_a[1] - 45e-6).abs() < 1e-9);
}

// =========================================================================
// 5. Watch Folder Live Auto-Import & Autolab Bridge Graceful Fallback + Mock Simulator
// =========================================================================

#[test]
fn watch_folder_detects_new_and_overwritten_exports() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(WorkspaceState::default());
    let watcher = WatchFolderManager::default();
    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let ev_clone = Arc::clone(&events);

    let st = watcher
        .start(dir.path().to_path_buf(), Arc::clone(&ws), 80, move |ev, _| {
            ev_clone.lock().unwrap().push(ev.action);
        })
        .unwrap();
    assert!(st.active);

    // 1. Write new NOVA CSV file
    let export_file = dir.path().join("live_nova.csv");
    fs::write(
        &export_file,
        "Potential applied (V),Time (s),WE(1).Current (A),Scan\n\
0.0,0.0,0.001,1\n\
0.2,1.0,0.002,1\n\
0.4,2.0,0.003,1\n",
    )
    .unwrap();

    for _ in 0..30 {
        if !events.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        events.lock().unwrap().iter().any(|a| a == "created"),
        "Expected 'created' watch event, got {:?}",
        events.lock().unwrap()
    );
    {
        let map = ws.datasets.lock().unwrap();
        assert_eq!(map.len(), 1);
        assert_eq!(map.values().next().unwrap().row_count(), 3);
    }

    // 2. Overwrite file with additional rows (size + mtime change)
    std::thread::sleep(Duration::from_millis(120));
    fs::write(
        &export_file,
        "Potential applied (V),Time (s),WE(1).Current (A),Scan\n\
0.0,0.0,0.001,1\n\
0.2,1.0,0.002,1\n\
0.4,2.0,0.003,1\n\
0.6,3.0,0.004,1\n\
0.8,4.0,0.005,1\n",
    )
    .unwrap();

    for _ in 0..30 {
        if events.lock().unwrap().iter().any(|a| a == "updated") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        events.lock().unwrap().iter().any(|a| a == "updated"),
        "Expected 'updated' watch event, got {:?}",
        events.lock().unwrap()
    );
    // In-place upsert: still 1 dataset, now with 5 rows
    {
        let map = ws.datasets.lock().unwrap();
        assert_eq!(map.len(), 1);
        assert_eq!(map.values().next().unwrap().row_count(), 5);
    }

    let stopped = watcher.stop();
    assert!(!stopped.active);
}

#[test]
fn autolab_bridge_graceful_fallback_and_mock_simulator_streaming() {
    let probe = AutolabBridgeManager::probe_sdk(None);
    #[cfg(not(target_os = "windows"))]
    {
        assert!(!probe.sdk_supported_platform);
        assert!(!probe.sdk_available);
        assert_eq!(probe.fallback_mode, "offline_and_watch");
    }
    #[cfg(target_os = "windows")]
    {
        assert!(probe.sdk_supported_platform);
        assert!(probe.usb_release_notice_required);
    }

    let ws = Arc::new(WorkspaceState::default());
    let bridge = AutolabBridgeManager::default();

    let st_conn = bridge.connect(ConnectionMode::MockSimulator, None).unwrap();
    assert!(st_conn.connected);
    assert_eq!(st_conn.mode, Some(ConnectionMode::MockSimulator));

    let updates = Arc::new(Mutex::new(0usize));
    let up_clone = Arc::clone(&updates);

    let cfg = LiveMeasurementConfig {
        technique: "EIS".to_string(),
        nox_procedure_path: None,
        hardware_setup_path: None,
        e_min_v: -0.2,
        e_max_v: 0.6,
        scan_rate_v_s: 0.1,
        cycles: 1,
        f_start_hz: 10000.0,
        f_end_hz: 1.0,
        amplitude_mv: 10.0,
    };
    bridge
        .start_measurement(cfg, Arc::clone(&ws), move |u| {
            if u.dataset.is_some() {
                *up_clone.lock().unwrap() += 1;
            }
        })
        .unwrap();

    // Wait briefly for simulated streaming batches
    for _ in 0..40 {
        if *updates.lock().unwrap() >= 2 && !ws.datasets.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        *updates.lock().unwrap() >= 1,
        "Mock simulator must stream dataset updates"
    );
    assert!(!ws.datasets.lock().unwrap().is_empty());

    let st_stop = bridge.stop_measurement();
    assert!(!st_stop.running);
    let st_disc = bridge.disconnect();
    assert!(!st_disc.connected);
}

#[test]
fn all_rust_diag_codes_exist_in_all_four_locale_json_files() {
    use std::collections::BTreeSet;
    use std::path::Path;

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_dir = manifest_dir.join("src");
    let re = regex::Regex::new(r#""(diag\.[A-Z0-9_]+)""#).unwrap();

    fn walk_rs(dir: &Path, re: &regex::Regex, out: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk_rs(&p, re, out);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                let text = fs::read_to_string(&p).unwrap();
                for cap in re.captures_iter(&text) {
                    out.insert(cap[1].to_string());
                }
            }
        }
    }

    let mut codes = BTreeSet::new();
    walk_rs(&src_dir, &re, &mut codes);
    assert!(
        codes.len() >= 20,
        "Expected >= 20 canonical diag.* codes in Rust src, found {}",
        codes.len()
    );

    let locales_dir = manifest_dir.parent().unwrap().join("src/i18n/locales");
    for locale in ["en-US", "zh-TW", "zh-CN", "ja-JP"] {
        let json_text = fs::read_to_string(locales_dir.join(format!("{locale}.json"))).unwrap();
        let map: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&json_text).unwrap();
        for code in &codes {
            let msg_key = format!("{code}.msg");
            let hint_key = format!("{code}.hint");
            assert!(
                map.get(&msg_key)
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty()),
                "Missing or empty {msg_key} in {locale}.json"
            );
            assert!(
                map.get(&hint_key)
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty()),
                "Missing or empty {hint_key} in {locale}.json"
            );
        }
    }
}
