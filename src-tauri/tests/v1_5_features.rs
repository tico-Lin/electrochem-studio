use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use electrochem_studio_lib::ingest::biologic::{
    parse_mps_metadata, write_synthetic_mpr_with_params,
};
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::instrument::biologic_bridge::{
    generate_biologic_mps, virtual_potentiostat_capabilities,
};
use electrochem_studio_lib::instrument::hal::{
    builtin_recipe_presets, load_recipe_file, save_recipe_file, DriverKind, ExperimentSequence,
    ExperimentStep, InstrumentState, SafetyInterlock, RECIPE_SCHEMA_VERSION,
};
use electrochem_studio_lib::instrument::hub::{HalConnectRequest, InstrumentHubManager};
use electrochem_studio_lib::instrument::plugin_driver::discover_driver_plugins;
use electrochem_studio_lib::instrument::watcher::{
    compute_live_channel_diagnostics, extract_channel_identity, retry_with_backoff,
    IncrementalReader,
};
use electrochem_studio_lib::ir::{ElectrochemDataset, PhysicalMetadata, Technique};
use electrochem_studio_lib::WorkspaceState;

// =========================================================================
// 1. Scheme A: .mpr & ASCII Incremental Tail Reader + Lock-Backoff Retries
// =========================================================================

#[test]
fn mpr_incremental_tail_matches_full_load_and_skips_partial_row() {
    let dir = tempfile::tempdir().unwrap();
    let mpr_path = dir.path().join("live_supercap_C01.mpr");
    let full_ref_path = dir.path().join("full_ref_C01.mpr");

    // Initial 15 rows written by EC-Lab
    let all_rows: Vec<(u8, Vec<f64>)> = (0..25)
        .map(|i| {
            let t = i as f64 * 0.5;
            let e = 0.04 * t;
            let i_ma = 1.2 + 0.05 * (i as f64);
            (0u8, vec![t, e, i_ma])
        })
        .collect();

    write_synthetic_mpr_with_params(
        &mpr_path,
        true,
        0x06,
        &[4, 6, 8],
        &all_rows[..15],
        &[],
        None,
    )
    .unwrap();
    write_synthetic_mpr_with_params(
        &full_ref_path,
        true,
        0x06,
        &[4, 6, 8],
        &all_rows,
        &[],
        None,
    )
    .unwrap();

    let ws = WorkspaceState::default();
    let mut reader = IncrementalReader::new();

    // First discovery: full load of 15 rows
    let first = reader.sync_file(&mpr_path, &ws).unwrap();
    assert!(!first.used_tail);
    assert_eq!(first.rows_added, 15);
    assert_eq!(first.summary.row_count, 15);
    assert_eq!(first.snapshot.channel_key, "ch_01");
    assert_eq!(first.snapshot.channel_label, "Ch01");

    // Simulate EC-Lab appending 10 complete rows (rows 15..25) PLUS 5 half-written trailing bytes
    let full_bytes = fs::read(&full_ref_path).unwrap();
    let initial_bytes = fs::read(&mpr_path).unwrap();
    assert!(full_bytes.len() > initial_bytes.len());
    let delta_rows_bytes = &full_bytes[initial_bytes.len()..];

    {
        let mut f = OpenOptions::new().append(true).open(&mpr_path).unwrap();
        f.write_all(delta_rows_bytes).unwrap();
        // Half-written incomplete trailing row (5 bytes < 17-byte row stride)
        f.write_all(&[0x01, 0x02, 0x03, 0x04, 0x05]).unwrap();
        f.flush().unwrap();
    }

    let second = reader.sync_file(&mpr_path, &ws).unwrap();
    assert!(
        second.used_tail,
        "Second sync on growing .mpr must use zero-copy memmap2 tail reader"
    );
    assert_eq!(second.rows_added, 10, "Must append 10 complete rows and skip partial trailing bytes");
    assert_eq!(second.summary.row_count, 25);

    // Verify exact data parity against a fresh full load of the 25-row reference .mpr
    let inc_ds = ws.datasets.lock().unwrap().get(&first.summary.id).unwrap().clone();
    let ref_ds = load_dataset(&full_ref_path, None).unwrap();
    assert_eq!(inc_ds.time_s.len(), ref_ds.time_s.len());
    for i in 0..25 {
        assert!((inc_ds.time_s[i] - ref_ds.time_s[i]).abs() < 1e-12);
        assert!((inc_ds.e_we_v[i] - ref_ds.e_we_v[i]).abs() < 1e-6);
        assert!((inc_ds.current_a[i] - ref_ds.current_a[i]).abs() < 1e-9);
    }
}

#[test]
fn ascii_csv_incremental_tail_skips_incomplete_trailing_line() {
    let dir = tempfile::tempdir().unwrap();
    let csv_path = dir.path().join("nova_live_C02.csv");

    fs::write(
        &csv_path,
        "Time (s),Potential applied (V),WE(1).Current (A)\n0.0,0.10,0.001\n1.0,0.20,0.002\n2.0,0.30,0.003\n",
    )
    .unwrap();

    let ws = WorkspaceState::default();
    let mut reader = IncrementalReader::new();

    let first = reader.sync_file(&csv_path, &ws).unwrap();
    assert!(!first.used_tail);
    assert_eq!(first.summary.row_count, 3);
    assert_eq!(first.snapshot.channel_key, "ch_02");
    assert_eq!(first.snapshot.channel_label, "Ch02");

    // Append 2 complete lines + half-written trailing line without newline
    {
        let mut f = OpenOptions::new().append(true).open(&csv_path).unwrap();
        f.write_all(b"3.0,0.40,0.004\n4.0,0.50,0.005\n5.0,0.60").unwrap();
        f.flush().unwrap();
    }

    let second = reader.sync_file(&csv_path, &ws).unwrap();
    assert!(second.used_tail, "ASCII growth should use byte-offset tail reader");
    assert_eq!(second.rows_added, 2);
    assert_eq!(second.summary.row_count, 5);

    // Complete the half-written line
    {
        let mut f = OpenOptions::new().append(true).open(&csv_path).unwrap();
        f.write_all(b",0.006\n").unwrap();
        f.flush().unwrap();
    }

    let third = reader.sync_file(&csv_path, &ws).unwrap();
    assert!(third.used_tail);
    assert_eq!(third.rows_added, 1);
    assert_eq!(third.summary.row_count, 6);
    let ds = ws.datasets.lock().unwrap().get(&first.summary.id).unwrap().clone();
    assert!((ds.e_we_v[5] - 0.60).abs() < 1e-9);
    assert!((ds.current_a[5] - 0.006).abs() < 1e-12);
}

#[test]
fn lock_retry_backoff_handles_transient_lock_and_channel_diagnostics() {
    let counter = AtomicUsize::new(0);
    let ok = retry_with_backoff(3, Duration::from_millis(5), || {
        let n = counter.fetch_add(1, Ordering::Relaxed);
        if n < 2 {
            Err("sharing violation".to_string())
        } else {
            Ok(42usize)
        }
    });
    assert_eq!(ok.unwrap(), 42);
    assert_eq!(counter.load(Ordering::Relaxed), 3);

    let fail = retry_with_backoff(3, Duration::from_millis(2), || -> Result<(), String> {
        Err("still locked".to_string())
    });
    assert!(fail.is_err());

    // Channel identity grouping
    assert_eq!(
        extract_channel_identity(&PathBuf::from("/data/sample_01_CV_C03.mpr")),
        ("ch_03".to_string(), "Ch03".to_string())
    );
    let (gen_key, _) = extract_channel_identity(&PathBuf::from("/data/nova_custom_cell.csv"));
    assert!(!gen_key.is_empty());

    // Background live diagnostics: high OCV drift (>1 mV/min = >60 mV/h)
    let mut ocv = ElectrochemDataset::new("ocv1", "ocv_C01.csv");
    ocv.metadata.technique = Technique::OCV;
    ocv.time_s = vec![0.0, 15.0, 30.0, 45.0, 60.0];
    ocv.e_we_v = vec![0.200, 0.208, 0.215, 0.222, 0.230]; // 30 mV/min = 1800 mV/h drift
    ocv.current_a = vec![0.0; 5];
    let diags = compute_live_channel_diagnostics(&ocv);
    let ocv_diag = diags
        .iter()
        .find(|d| d.code == "diag.OCV_DRIFT_HIGH")
        .expect("Expected diag.OCV_DRIFT_HIGH for 30 mV/min drift");
    assert!(ocv_diag.params.contains_key("drift_mv_h"));
}

// =========================================================================
// 2. HAL SafetyInterlock & Strict State Machine
// =========================================================================

#[test]
fn hal_safety_interlock_enforces_voltage_current_eis_busy_and_estop() {
    let caps = virtual_potentiostat_capabilities();
    let ch1_eis = caps.channels[0].clone(); // [-5, +5] V, 1.0 A, has_eis = true
    let ch2_dc = caps.channels[1].clone(); // [-2.5, +2.5] V, 0.5 A, has_eis = false

    let mk_seq = |steps: Vec<ExperimentStep>| ExperimentSequence {
        schema_version: RECIPE_SCHEMA_VERSION.to_string(),
        name: "Test".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps,
        created_at_iso8601: String::new(),
    };

    // Valid sequence on Ch1 passes
    let ok_seq = mk_seq(vec![
        ExperimentStep::Ocv {
            duration_s: 2.0,
            sample_interval_s: 0.5,
            advanced: Default::default(),
        },
        ExperimentStep::Peis {
            dc_potential_v: 0.0,
            amplitude_mv: 10.0,
            f_start_hz: 10_000.0,
            f_end_hz: 1.0,
            points_per_decade: 5,
            vs_eoc: None,
            advanced: Default::default(),
        },
    ]);
    assert!(SafetyInterlock::enforce(&ch1_eis, &ok_seq, false).is_ok());

    // Overvoltage rejected
    let over_v = mk_seq(vec![ExperimentStep::Cv {
        e_start_v: 0.0,
        e_vertex1_v: 6.5, // exceeds +5.0 V
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.05,
        cycles: 1,
        vs_eoc: None,
        reverse_scan: None,
        advanced: Default::default(),
    }]);
    let err_v = SafetyInterlock::enforce(&ch1_eis, &over_v, false).unwrap_err();
    assert!(err_v.starts_with("instErr.SAFETY_VOLTAGE_LIMIT"), "got {err_v}");

    // Overcurrent rejected
    let over_i = mk_seq(vec![ExperimentStep::Gcd {
        current_a: 1.5, // exceeds 1.0 A
        e_min_v: 0.0,
        e_max_v: 1.0,
        cycles: 2,
        rest_s: 0.0,
        advanced: Default::default(),
    }]);
    let err_i = SafetyInterlock::enforce(&ch1_eis, &over_i, false).unwrap_err();
    assert!(err_i.starts_with("instErr.SAFETY_CURRENT_LIMIT"), "got {err_i}");

    // Non-EIS Ch2 rejects PEIS and GEIS
    let err_eis = SafetyInterlock::enforce(&ch2_dc, &ok_seq, false).unwrap_err();
    assert!(err_eis.starts_with("instErr.SAFETY_EIS_UNSUPPORTED"), "got {err_eis}");

    // Busy/Running channel rejects overwrite
    let mut busy_ch1 = ch1_eis.clone();
    busy_ch1.state = InstrumentState::Running;
    let err_busy = SafetyInterlock::enforce(&busy_ch1, &ok_seq, false).unwrap_err();
    assert!(err_busy.starts_with("instErr.CHANNEL_BUSY"), "got {err_busy}");

    // E-STOP latched rejects launch
    let err_estop = SafetyInterlock::enforce(&ch1_eis, &ok_seq, true).unwrap_err();
    assert!(err_estop.starts_with("instErr.ESTOP_ACTIVE"), "got {err_estop}");
}

// =========================================================================
// 3. VirtualPotentiostat Multi-Step Sequence Streaming & E-STOP
// =========================================================================

#[test]
fn virtual_potentiostat_multi_step_sequence_and_estop_abort() {
    let hub = InstrumentHubManager::default();
    let ws = Arc::new(WorkspaceState::default());

    let connected = hub
        .connect(&HalConnectRequest {
            driver_kind: Some(DriverKind::VirtualPotentiostat),
            ..Default::default()
        })
        .unwrap();
    assert!(connected.connected);
    assert_eq!(connected.capabilities.as_ref().unwrap().channels.len(), 2);

    // Multi-step sequence: OCV -> PEIS -> CV -> GCD
    let multi_seq = ExperimentSequence {
        schema_version: RECIPE_SCHEMA_VERSION.to_string(),
        name: "Full 4-Step".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps: vec![
            ExperimentStep::Ocv {
                duration_s: 2.0,
                sample_interval_s: 0.5,
                advanced: Default::default(),
            },
            ExperimentStep::Peis {
                dc_potential_v: 0.0,
                amplitude_mv: 10.0,
                f_start_hz: 10_000.0,
                f_end_hz: 1.0,
                points_per_decade: 4,
                vs_eoc: None,
                advanced: Default::default(),
            },
            ExperimentStep::Cv {
                e_start_v: 0.0,
                e_vertex1_v: 1.0,
                e_vertex2_v: 0.0,
                e_end_v: 0.0,
                scan_rate_v_s: 0.05,
                cycles: 1,
                vs_eoc: None,
                reverse_scan: None,
                advanced: Default::default(),
            },
            ExperimentStep::Gcd {
                current_a: 0.002,
                e_min_v: 0.0,
                e_max_v: 1.0,
                cycles: 1,
                rest_s: 0.0,
                advanced: Default::default(),
            },
        ],
        created_at_iso8601: String::new(),
    };

    let updates = Arc::new(AtomicUsize::new(0));
    let updates_cb = updates.clone();
    hub.start_sequence(1, multi_seq.clone(), ws.clone(), None, None, None, 1, move |_| {
        updates_cb.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    // Wait for fast 1ms-delay virtual sequence to finish (max 5s)
    let start = Instant::now();
    while hub.status().any_running && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let after = hub.status();
    assert!(!after.any_running, "Virtual 4-step sequence should complete");
    assert!(updates.load(Ordering::Relaxed) >= 4, "Expected streamed progress updates");
    assert!(
        !ws.datasets.lock().unwrap().is_empty(),
        "VirtualPotentiostat should populate streamed datasets into WorkspaceState"
    );

    // Start a slower run and trigger Global E-STOP mid-run
    hub.start_sequence(1, multi_seq.clone(), ws.clone(), None, None, None, 40, |_| {})
        .unwrap();
    std::thread::sleep(Duration::from_millis(30));

    // Overwrite while Running MUST be rejected
    let overwrite_err = hub
        .start_sequence(1, multi_seq.clone(), ws.clone(), None, None, None, 1, |_| {})
        .unwrap_err();
    assert!(overwrite_err.starts_with("instErr.CHANNEL_BUSY"));

    // Trigger E-STOP
    let estop_st = hub.trigger_estop("Unit test emergency stop");
    assert!(estop_st.estop_latched);
    assert_eq!(estop_st.estop_log.len(), 1);
    assert_eq!(
        estop_st.capabilities.as_ref().unwrap().channels[0].state,
        InstrumentState::Fault
    );

    // Launch blocked while latched
    let blocked = hub
        .start_sequence(1, multi_seq.clone(), ws.clone(), None, None, None, 1, |_| {})
        .unwrap_err();
    assert!(blocked.starts_with("instErr.ESTOP_ACTIVE"));

    // Reset E-STOP restores Idle
    let reset_st = hub.reset_estop();
    assert!(!reset_st.estop_latched);
    assert_eq!(
        reset_st.capabilities.as_ref().unwrap().channels[0].state,
        InstrumentState::Idle
    );
}

// =========================================================================
// 4. BioLogic .mps Generation Round-Trip & .ecrecipe.json Presets
// =========================================================================

#[test]
fn biologic_mps_generation_round_trips_and_recipes_save_load() {
    let dir = tempfile::tempdir().unwrap();
    let presets = builtin_recipe_presets();
    assert!(presets.len() >= 6, "Must ship at least 6 classic electrochemistry recipe presets");

    // Save & load `.ecrecipe.json` round-trip
    let recipe_path = dir.path().join("lab_share.ecrecipe.json");
    save_recipe_file(&recipe_path, &presets[0]).unwrap();
    let reloaded = load_recipe_file(&recipe_path).unwrap();
    assert_eq!(reloaded.name, presets[0].name);
    assert_eq!(reloaded.steps.len(), presets[0].steps.len());
    assert!(reloaded.estimated_total_duration_s() > 0.0);

    // Generate `.mps` from Battery GCD preset and verify parse_mps_metadata parses current accurately
    let mps_path = dir.path().join("auto_generated.mps");
    let gcd_preset = presets
        .iter()
        .find(|p| p.preset_id.as_deref() == Some("battery_gcd"))
        .expect("battery_gcd preset must exist");
    let _written = generate_biologic_mps(gcd_preset, 1, &mps_path).unwrap();
    let mps_text = fs::read_to_string(&mps_path).unwrap();
    assert!(mps_text.contains("EC-LAB SETTING FILE"));
    assert!(mps_text.contains("Galvanostatic Cycling with Potential Limitation"));

    let mut meta = PhysicalMetadata::default();
    parse_mps_metadata(&mps_path, Some(2), &mut meta);
    let current = meta.applied_current_a.expect("Parsed GCD current from generated .mps");
    assert!(
        (current - 0.002).abs() < 1e-6,
        "Expected 2 mA (0.002 A), got {current}"
    );
}

// =========================================================================
// 5. External JSON-RPC 2.0 Sidecar Driver Discovery & Real Python Execution
// =========================================================================

#[test]
fn external_json_rpc_manifest_and_sample_python_driver_e2e() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let examples_dir = repo_root.join("examples").join("drivers");
    let manifests = discover_driver_plugins(std::slice::from_ref(&examples_dir));
    assert!(
        manifests.iter().any(|m| m.id == "sample-python-driver"),
        "Must discover examples/drivers/sample_python.driver.json"
    );

    // Verify end-to-end execution of sample_python_driver.py via InstrumentHubManager
    let hub = InstrumentHubManager::default();
    let ws = Arc::new(WorkspaceState::default());

    let conn = hub
        .connect(&HalConnectRequest {
            driver_kind: Some(DriverKind::ExternalPlugin),
            plugin_id: Some("sample-python-driver".to_string()),
            plugin_dir: Some(examples_dir.to_string_lossy().to_string()),
            address: Some("USB0".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert!(conn.connected);
    assert_eq!(
        conn.capabilities.as_ref().unwrap().driver_id,
        "sample-python-driver"
    );

    let seq = ExperimentSequence {
        schema_version: RECIPE_SCHEMA_VERSION.to_string(),
        name: "Python Sidecar CV+PEIS".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps: vec![
            ExperimentStep::Cv {
                e_start_v: 0.0,
                e_vertex1_v: 0.8,
                e_vertex2_v: 0.0,
                e_end_v: 0.0,
                scan_rate_v_s: 0.05,
                cycles: 1,
                vs_eoc: None,
                reverse_scan: None,
                advanced: Default::default(),
            },
            ExperimentStep::Peis {
                dc_potential_v: 0.0,
                amplitude_mv: 10.0,
                f_start_hz: 10_000.0,
                f_end_hz: 0.1,
                points_per_decade: 5,
                vs_eoc: None,
                advanced: Default::default(),
            },
        ],
        created_at_iso8601: String::new(),
    };

    hub.start_sequence(1, seq, ws.clone(), None, None, None, 0, |_| {})
        .unwrap();

    let t0 = Instant::now();
    while hub.status().any_running && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }

    let final_st = hub.status();
    assert!(!final_st.any_running, "Python sidecar sequence should finish cleanly");
    assert_eq!(
        final_st.capabilities.as_ref().unwrap().channels[0].state,
        InstrumentState::Idle
    );
    let datasets = ws.datasets.lock().unwrap();
    assert!(!datasets.is_empty());
    let ds = datasets.values().next().unwrap();
    assert!(
        ds.time_s.len() >= 20,
        "Expected >= 20 points streamed from sample_python_driver.py, got {}",
        ds.time_s.len()
    );
    drop(datasets);

    let _ = hub.disconnect();
}
