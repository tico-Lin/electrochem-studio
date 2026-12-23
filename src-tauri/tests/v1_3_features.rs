use std::f64::consts::PI;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use electrochem_studio_lib::analysis::eis::{parse_circuit, run_drt};
use electrochem_studio_lib::ingest::biologic::{
    write_synthetic_mpr_with_params, MprTechParams,
};
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::instrument::autolab_bridge::{
    detect_pe_is_32bit, discover_hardware_setups, select_powershell_executable,
    AutolabBridgeManager, ConnectionMode, LiveMeasurementConfig,
};
use electrochem_studio_lib::ir::{ElectrochemDataset, ParamSource, Technique};
use electrochem_studio_lib::WorkspaceState;

// =========================================================================
// 1. BioLogic .mpr Poisoning Immunity & >20% Signal Cross-Validation
// =========================================================================

#[test]
fn mpr_random_bytes_at_offset_620_never_poison_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let mpr_path = dir.path().join("real_eclab_tail_C01.mpr");

    // Craft adversarial bytes at offset >= 620 (NO `VTP1` magic) that WOULD decode as
    // scan_rate = 999.0 V/s (unit_code=0), E1=-5.0, E2=12.0 if blind reading existed!
    let mut poison_tail = vec![0xAAu8; 64];
    poison_tail[4..8].copy_from_slice(&999.0f32.to_le_bytes());
    poison_tail[8] = 0u8; // would be V/s
    poison_tail[9..13].copy_from_slice(&(-5.0f32).to_le_bytes());
    poison_tail[13..17].copy_from_slice(&12.0f32.to_le_bytes());

    // Actual physical waveform: clean 40 mV/s (0.04 V/s) ramp over [0.0, 0.8] V
    let true_sr = 0.04;
    let rows: Vec<(u8, Vec<f64>)> = (0..120)
        .map(|i| {
            let t = i as f64 * 0.25;
            let phase = (t * true_sr) % 1.6;
            let e = if phase <= 0.8 { phase } else { 1.6 - phase };
            (0u8, vec![t, e, 1.5])
        })
        .collect();

    write_synthetic_mpr_with_params(
        &mpr_path,
        true,
        0x06,
        &[4, 6, 8],
        &rows,
        &[],
        Some(&MprTechParams {
            raw_tail_bytes: Some(poison_tail),
            ..Default::default()
        }),
    )
    .unwrap();

    let ds = load_dataset(&mpr_path, None).unwrap();
    // Fixed verified header fields (active mass 5 mg, area 1.5 cm2, Ag/AgCl) MUST still parse
    assert!((ds.metadata.active_mass_g.unwrap() - 0.005).abs() < 1e-6);
    assert!((ds.metadata.electrode_area_cm2.unwrap() - 1.5).abs() < 1e-6);
    assert_eq!(ds.metadata.reference_electrode.as_deref(), Some("Ag/AgCl"));

    // Technique params MUST NOT be poisoned by offset>=620 bytes; instead recovered physically!
    let sr = ds.metadata.scan_rate_v_s.expect("inferred scan rate");
    assert!(
        (sr - true_sr).abs() / true_sr < 0.01,
        "Expected physical scan rate ~0.04 V/s, got {sr} (poisoned!)"
    );
    assert_eq!(
        ds.metadata.param_sources.get("scan_rate_v_s"),
        Some(&ParamSource::SignalInferred)
    );
    assert!((ds.metadata.potential_min_v.unwrap() - 0.0).abs() < 0.02);
    assert!((ds.metadata.potential_max_v.unwrap() - 0.8).abs() < 0.02);
}

#[test]
fn mpr_header_vs_signal_deviation_over_20pct_triggers_mismatch_and_trusts_signal() {
    let dir = tempfile::tempdir().unwrap();

    // Case 1: CV companion .mps says 100 mV/s (0.10 V/s), actual signal ramps at 20 mV/s (0.02 V/s)
    let cv_mpr = dir.path().join("mismatch_cv_C01.mpr");
    let cv_mps = dir.path().join("mismatch_cv.mps");
    let true_sr = 0.02;
    let cv_rows: Vec<(u8, Vec<f64>)> = (0..100)
        .map(|i| {
            let t = i as f64 * 0.5;
            let phase = (t * true_sr) % 2.0;
            let e = if phase <= 1.0 { phase } else { 2.0 - phase };
            (0u8, vec![t, e, 0.8])
        })
        .collect();
    write_synthetic_mpr_with_params(&cv_mpr, true, 0x06, &[4, 6, 8], &cv_rows, &[], None).unwrap();
    fs::write(
        &cv_mps,
        "EC-LAB SETTING FILE\nTechnique : 1\nCyclic Voltammetry\ndE/dt               100.0\ndE/dt unit          mV/s\n",
    )
    .unwrap();

    let ds_cv = load_dataset(&cv_mpr, None).unwrap();
    assert!(
        (ds_cv.metadata.scan_rate_v_s.unwrap() - true_sr).abs() / true_sr < 0.01,
        "Should adopt measured 0.02 V/s over mismatched 0.10 V/s .mps"
    );
    assert_eq!(
        ds_cv.metadata.param_sources.get("scan_rate_v_s"),
        Some(&ParamSource::SignalInferred)
    );
    let diag_cv = ds_cv
        .ingest_diagnostics
        .iter()
        .find(|d| d.code == "diag.PARAM_HEADER_MISMATCH")
        .expect("Expected diag.PARAM_HEADER_MISMATCH diagnostic for CV scan rate");
    assert_eq!(diag_cv.params.get("param").and_then(|v| v.as_str()), Some("scan_rate"));
    assert!(diag_cv.params.contains_key("header_value"));
    assert!(diag_cv.params.contains_key("signal_value"));
    assert!(diag_cv.params.get("diff_pct").and_then(|v| v.as_f64()).unwrap() > 20.0);

    // Case 2: GCD companion .mps says 20.0 mA, actual galvanostatic signal is ±4.0 mA
    let gcd_mpr = dir.path().join("mismatch_gcd_C01.mpr");
    let gcd_mps = dir.path().join("mismatch_gcd.mps");
    let gcd_rows: Vec<(u8, Vec<f64>)> = (0..120)
        .map(|i| {
            let is_chg = (i / 30) % 2 == 0;
            let curr_ma = if is_chg { 4.0 } else { -4.0 };
            let e = if is_chg {
                0.03 * (i % 30) as f64
            } else {
                0.9 - 0.03 * (i % 30) as f64
            };
            (0u8, vec![i as f64 * 0.5, e, curr_ma])
        })
        .collect();
    write_synthetic_mpr_with_params(&gcd_mpr, true, 0x04, &[4, 6, 8], &gcd_rows, &[], None)
        .unwrap();
    fs::write(
        &gcd_mps,
        "EC-LAB SETTING FILE\nTechnique : 1\nGalvanostatic Cycling with Potential Limitation\nIs                  20.0\nunit Is             mA\n",
    )
    .unwrap();

    let ds_gcd = load_dataset(&gcd_mpr, None).unwrap();
    assert!(
        (ds_gcd.metadata.applied_current_a.unwrap() - 0.004).abs() / 0.004 < 0.01,
        "Should adopt measured 4.0 mA over mismatched 20.0 mA .mps"
    );
    assert_eq!(
        ds_gcd.metadata.param_sources.get("applied_current_a"),
        Some(&ParamSource::SignalInferred)
    );
    let diag_gcd = ds_gcd
        .ingest_diagnostics
        .iter()
        .find(|d| d.code == "diag.PARAM_HEADER_MISMATCH")
        .expect("Expected diag.PARAM_HEADER_MISMATCH diagnostic for GCD current");
    assert_eq!(
        diag_gcd.params.get("param").and_then(|v| v.as_str()),
        Some("applied_current")
    );
}

#[test]
fn mpr_trust_hierarchy_prefers_companion_mps_over_native_header() {
    let dir = tempfile::tempdir().unwrap();
    let mpr_path = dir.path().join("priority_cv_C01.mpr");
    let mps_path = dir.path().join("priority_cv.mps");

    // Actual signal is 50 mV/s (0.05 V/s)
    let rows: Vec<(u8, Vec<f64>)> = (0..80)
        .map(|i| {
            let t = i as f64 * 0.2;
            (0u8, vec![t, 0.05 * t, 1.0])
        })
        .collect();
    // NativeHeader VTP1 says 48 mV/s (within 20%), CompanionMps says 50 mV/s -> CompanionMps wins!
    write_synthetic_mpr_with_params(
        &mpr_path,
        true,
        0x06,
        &[4, 6, 8],
        &rows,
        &[],
        Some(&MprTechParams {
            scan_rate_val: Some((48.0, 1)),
            ..Default::default()
        }),
    )
    .unwrap();
    fs::write(
        &mps_path,
        "EC-LAB SETTING FILE\nTechnique : 1\nCyclic Voltammetry\ndE/dt               50.0\ndE/dt unit          mV/s\n",
    )
    .unwrap();

    let ds = load_dataset(&mpr_path, None).unwrap();
    assert!((ds.metadata.scan_rate_v_s.unwrap() - 0.05).abs() < 1e-6);
    assert_eq!(
        ds.metadata.param_sources.get("scan_rate_v_s"),
        Some(&ParamSource::CompanionMps)
    );
}

// =========================================================================
// 2. EIS DRT High-Frequency Inductive Filtering & 10% Boundary Artifact Guard
// =========================================================================

#[test]
fn eis_drt_filters_inductive_points_and_flags_warburg_boundary_artifacts() {
    let circuit = parse_circuit("R0-p(C1,R1-W1)").unwrap();
    // 1 physical semicircle at f = 1/(2*pi*50*1e-4) ≈ 31.8 Hz + strong Warburg tail
    let params = [10.0, 1e-4, 50.0, 28.0];
    let mut freqs: Vec<f64> = Vec::new();
    let mut z_re: Vec<f64> = Vec::new();
    let mut z_im: Vec<f64> = Vec::new();

    // Inject 3 high-frequency inductive points (Im(Z) > 0)
    for (f, zi_ind) in [(1_000_000.0, 4.2), (500_000.0, 2.1), (250_000.0, 0.8)] {
        freqs.push(f);
        z_re.push(10.0);
        z_im.push(zi_ind);
    }

    // Add 50 capacitive + Warburg points from 10 kHz down to 0.05 Hz
    for i in 0..50 {
        let f = 10f64.powf(4.0 - 5.3 * (i as f64) / 49.0);
        let z = circuit.eval_impedance(2.0 * PI * f, &params);
        freqs.push(f);
        z_re.push(z.re);
        z_im.push(z.im);
    }

    let drt = run_drt(&freqs, &z_re, &z_im, 80, 1e-2).unwrap();
    assert_eq!(
        drt.inductive_points_filtered, 3,
        "Must filter all 3 high-freq inductive (Im(Z) > 0) points"
    );
    assert_eq!(drt.freq_hz.len(), 50);
    assert!(
        drt.diagnostics
            .iter()
            .any(|d| d.code == "diag.DRT_INDUCTIVE_FILTERED"),
        "Expected diag.DRT_INDUCTIVE_FILTERED diagnostic"
    );

    // Warburg low-freq tail creates a rising edge at ln_tau_max which MUST be flagged as boundary artifact
    let boundary_peaks: Vec<_> = drt.peaks.iter().filter(|p| p.is_boundary_artifact).collect();
    assert!(
        !boundary_peaks.is_empty(),
        "Expected Warburg tail edge peak to be flagged with is_boundary_artifact = true, peaks = {:?}",
        drt.peaks
    );
    assert!(
        drt.diagnostics
            .iter()
            .any(|d| d.code == "diag.DRT_BOUNDARY_ARTIFACTS"),
        "Expected diag.DRT_BOUNDARY_ARTIFACTS diagnostic"
    );

    // effective_peak_count MUST exclude boundary artifacts
    let manual_effective = drt.peaks.iter().filter(|p| !p.is_boundary_artifact).count();
    assert_eq!(drt.effective_peak_count, manual_effective);
    assert!(drt.effective_peak_count >= 1);
    let det_diag = drt
        .diagnostics
        .iter()
        .find(|d| d.code == "diag.DRT_PEAKS_DETECTED")
        .unwrap();
    assert_eq!(
        det_diag.params.get("count").and_then(|v| v.as_u64()),
        Some(drt.effective_peak_count as u64)
    );
}

// =========================================================================
// 3. Metrohm Autolab SDK HardwareSetup Discovery, PE 32-bit/SysWOW64 & Batching
// =========================================================================

fn make_minimal_pe_header(is_64bit: bool) -> Vec<u8> {
    let mut buf = vec![0u8; 256];
    buf[0..2].copy_from_slice(b"MZ");
    let pe_off: u32 = 0x80;
    buf[0x3c..0x40].copy_from_slice(&pe_off.to_le_bytes());
    let p = pe_off as usize;
    buf[p..p + 4].copy_from_slice(b"PE\0\0");
    let machine: u16 = if is_64bit { 0x8664 } else { 0x014C };
    let opt_magic: u16 = if is_64bit { 0x020B } else { 0x010B };
    buf[p + 4..p + 6].copy_from_slice(&machine.to_le_bytes());
    buf[p + 20..p + 22].copy_from_slice(&96u16.to_le_bytes()); // SizeOfOptionalHeader
    buf[p + 24..p + 26].copy_from_slice(&opt_magic.to_le_bytes());
    buf
}

#[test]
fn autolab_pe_bitness_powershell_selection_and_hardware_setup_discovery() {
    // 3A. PE header detection
    let pe32 = make_minimal_pe_header(false);
    let pe64 = make_minimal_pe_header(true);
    assert_eq!(detect_pe_is_32bit(&pe32), Some(true));
    assert_eq!(detect_pe_is_32bit(&pe64), Some(false));
    assert_eq!(detect_pe_is_32bit(b"not a dll"), None);

    // 3B. SysWOW64 PowerShell selection for 32-bit DLL or Program Files (x86)
    let ps_32 = select_powershell_executable(
        Path::new(r"C:\Program Files\Metrohm Autolab\autolabsdk\EcoChemie.Autolab.Sdk.dll"),
        Some(true),
        Some(r"C:\Windows"),
    );
    assert_eq!(
        ps_32,
        r"C:\Windows\SysWOW64\WindowsPowerShell\v1.0\powershell.exe"
    );

    let ps_x86_dir = select_powershell_executable(
        Path::new(r"C:\Program Files (x86)\Metrohm Autolab\autolabsdk\EcoChemie.Autolab.Sdk.dll"),
        None,
        Some(r"D:\WinNT"),
    );
    assert_eq!(
        ps_x86_dir,
        r"D:\WinNT\SysWOW64\WindowsPowerShell\v1.0\powershell.exe"
    );

    let ps_64 = select_powershell_executable(
        Path::new(r"C:\Program Files\Metrohm Autolab\autolabsdk\EcoChemie.Autolab.Sdk.dll"),
        Some(false),
        Some(r"C:\Windows"),
    );
    assert_eq!(ps_64, "powershell.exe");

    // 3C. HardwareSetup*.xml recursive discovery
    let dir = tempfile::tempdir().unwrap();
    let hw_a = dir.path().join("Hardware Setup Files/PGSTAT302N");
    let hw_b = dir.path().join("Hardware Setup Files/PGSTAT204");
    fs::create_dir_all(&hw_a).unwrap();
    fs::create_dir_all(&hw_b).unwrap();
    let f1 = hw_a.join("HardwareSetup.FRA32M.xml");
    let f2 = hw_b.join("HardwareSetup.xml");
    let f3 = dir.path().join("HardwareSetup.Default.xml");
    let unrelated = hw_a.join("Readme.xml");
    for f in [&f1, &f2, &f3, &unrelated] {
        fs::write(f, "<HardwareSetup/>").unwrap();
    }

    let setups = discover_hardware_setups(dir.path());
    assert_eq!(setups.len(), 3, "Should discover 3 HardwareSetup*.xml files, got {setups:?}");
    assert!(setups.iter().any(|s| s.ends_with("HardwareSetup.FRA32M.xml")));
    assert!(setups.iter().any(|s| s.ends_with("HardwareSetup.xml")));
    assert!(setups.iter().any(|s| s.ends_with("HardwareSetup.Default.xml")));
    assert!(!setups.iter().any(|s| s.ends_with("Readme.xml")));
}

#[test]
fn autolab_bridge_returns_canonical_error_codes_and_in_place_batching_works() {
    let ws = Arc::new(WorkspaceState::default());
    let bridge = AutolabBridgeManager::default();

    // Starting before connecting returns canonical code `instErr.CONNECT_FIRST`
    let err_start = bridge
        .start_measurement(LiveMeasurementConfig::default(), Arc::clone(&ws), |_| {})
        .unwrap_err();
    assert_eq!(err_start, "instErr.CONNECT_FIRST");

    #[cfg(not(target_os = "windows"))]
    {
        let err_sdk = bridge
            .connect(ConnectionMode::AutolabSdk, None)
            .unwrap_err();
        assert_eq!(err_sdk, "instErr.SDK_WINDOWS_ONLY");
    }

    // Verify O(N) in-place batched appends for both CV and EIS
    let mut ds_cv = ElectrochemDataset::new("batch_cv", "batch_cv.nox");
    ds_cv.metadata.technique = Technique::CV;
    ws.upsert_by_id(ds_cv);
    let s1 = ws
        .append_live_cv_batch("batch_cv", &[0.0, 0.1], &[0.0, 0.05], &[0.001, 0.002])
        .unwrap();
    assert_eq!(s1.row_count, 2);
    let s2 = ws
        .append_live_cv_batch("batch_cv", &[0.2, 0.3], &[0.10, 0.15], &[0.003, 0.004])
        .unwrap();
    assert_eq!(s2.row_count, 4);

    let mut ds_eis = ElectrochemDataset::new("batch_eis", "batch_eis.nox");
    ds_eis.metadata.technique = Technique::PEIS;
    ws.upsert_by_id(ds_eis);
    let e1 = ws
        .append_live_eis_batch(
            "batch_eis",
            &[0.0, 0.2],
            &[10000.0, 1000.0],
            &[10.0, 18.0],
            &[-1.0, -9.0],
        )
        .unwrap();
    assert_eq!(e1.row_count, 2);
}
