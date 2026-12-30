use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use electrochem_studio_lib::instrument::{
    biologic_probe_execution_count, detect_default_eclab_data_dir_in_home,
    evaluate_channel_transition, invalidate_biologic_probe_cache, is_ignored_temp_watch_file,
    map_eclab_technique_code, probe_biologic_environment_cached, ChannelCapabilities,
    ExperimentSequence, ExperimentStep, InstrumentState, SafetyInterlock, WatchFolderManager,
};
use electrochem_studio_lib::WorkspaceState;

fn make_temp_dir(prefix: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), nanos));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn transition_running_to_stopped_emits_completed_once() {
    // Running (1) -> Stopped (0) transitions to Completed and flags just_completed=true
    let (next, just_done) = evaluate_channel_transition(InstrumentState::Running, Some(0), Some(0));
    assert_eq!(next, InstrumentState::Completed);
    assert!(just_done);

    // Armed (1) -> Stopped (4) transitions to Completed and flags just_completed=true
    let (next2, just_done2) = evaluate_channel_transition(InstrumentState::Armed, Some(4), Some(0));
    assert_eq!(next2, InstrumentState::Completed);
    assert!(just_done2);

    // Paused (2) -> Stopped (5) transitions to Completed
    let (next3, just_done3) = evaluate_channel_transition(InstrumentState::Paused, Some(5), Some(0));
    assert_eq!(next3, InstrumentState::Completed);
    assert!(just_done3);

    // Staying Stopped once Completed does NOT re-trigger just_completed
    let (next4, just_done4) =
        evaluate_channel_transition(InstrumentState::Completed, Some(0), Some(0));
    assert_eq!(next4, InstrumentState::Completed);
    assert!(!just_done4);

    // Idle staying Stopped stays Idle
    let (next5, just_done5) = evaluate_channel_transition(InstrumentState::Idle, Some(0), Some(0));
    assert_eq!(next5, InstrumentState::Idle);
    assert!(!just_done5);

    // Connection lost (conn=1) overrides to Disconnected
    let (next6, just_done6) =
        evaluate_channel_transition(InstrumentState::Running, Some(1), Some(1));
    assert_eq!(next6, InstrumentState::Disconnected);
    assert!(!just_done6);
}

#[test]
fn map_eclab_technique_codes_match_manual() {
    assert_eq!(map_eclab_technique_code(11), Some("OCV"));
    assert_eq!(map_eclab_technique_code(6), Some("CV"));
    assert_eq!(map_eclab_technique_code(29), Some("PEIS"));
    assert_eq!(map_eclab_technique_code(30), Some("GEIS"));
    assert_eq!(map_eclab_technique_code(108), Some("LSV"));
    assert_eq!(map_eclab_technique_code(127), Some("MB"));
    assert_eq!(map_eclab_technique_code(4), Some("GCD"));
    assert_eq!(map_eclab_technique_code(9999), None);
}

#[test]
fn safety_interlock_allows_starting_after_completed() {
    let ch = ChannelCapabilities {
        channel_id: 1,
        label: "C01".to_string(),
        e_min_v: -10.0,
        e_max_v: 10.0,
        i_max_a: 1.0,
        has_eis: false,
        state: InstrumentState::Completed,
        active_dataset_id: None,
        current_step_index: None,
        points_streamed: 42,
        progress_pct: 100.0,
        device_index: Some(0),
        hardware_channel_index: Some(0),
        device_model: Some("SP-50e".to_string()),
        device_serial: Some("78020".to_string()),
        channel_serial: Some("78020".to_string()),
        is_online: Some(true),
        active_technique: Some("OCV".to_string()),
        active_file_path: None,
        current_e_we_v: Some(0.12),
        current_i_a: Some(0.0),
        current_q_mah: None,
        elapsed_s: 10.0,
        current_cycle: None,
        safety_flag: None,
        telemetry_source: Some("com+file".to_string()),
        completed_at_iso8601: Some("2026-12-29T00:00:00Z".to_string()),
    };

    let seq = ExperimentSequence {
        schema_version: "1.5.0".to_string(),
        name: "OCV".to_string(),
        description: "Test".to_string(),
        preset_id: Some("ocv_rest".to_string()),
        category: Some("basic".to_string()),
        steps: vec![ExperimentStep::Ocv {
            duration_s: 10.0,
            sample_interval_s: 0.5,
            advanced: Default::default(),
        }],
        created_at_iso8601: String::new(),
    };

    let report = SafetyInterlock::preflight_check(&ch, &seq, false);
    assert!(report.ok, "Completed channel must be ready for next run");
    assert!(report.violations.is_empty());
}

#[test]
fn temp_eclab_mps_files_are_filtered_out_of_watch_folder() {
    assert!(is_ignored_temp_watch_file(Path::new(
        "C:\\EC-Lab\\Data\\electrochem_d0_c0_123456.mps"
    )));
    assert!(is_ignored_temp_watch_file(Path::new(
        "/tmp/ELECTROCHEM_D1_C2_999.MPS"
    )));
    assert!(is_ignored_temp_watch_file(Path::new("/tmp/.hidden.mpr")));
    assert!(is_ignored_temp_watch_file(Path::new("/tmp/~lock.mpr")));
    assert!(is_ignored_temp_watch_file(Path::new("/tmp/foo.tmp")));

    // Real EC-Lab output files must NOT be ignored
    assert!(!is_ignored_temp_watch_file(Path::new(
        "C:\\Users\\lab\\Documents\\EC-Lab\\Data\\261229\\0003_DUSB-4412_C01.mpr"
    )));
    assert!(!is_ignored_temp_watch_file(Path::new(
        "/tmp/sample_A_ocv_C01.mpr"
    )));
    assert!(!is_ignored_temp_watch_file(Path::new("/tmp/user_chain.mps")));
}

#[test]
fn watch_folder_lock_to_file_and_force_sync_capture_real_output() {
    let dir = make_temp_dir("ec_v170_watch");
    let real_csv = dir.join("0003_DUSB-4412_C01.csv");
    fs::write(
        &real_csv,
        "time/s,Ewe/V,I/mA\n0.0,0.10,0.0\n0.5,0.11,0.0\n1.0,0.12,0.0\n",
    )
    .expect("write csv");

    // Temp .mps sitting next to it should be ignored on force_sync_file
    let temp_mps = dir.join("electrochem_d0_c0_123.mps");
    fs::write(&temp_mps, "EC-LAB SETTING FILE\r\n").expect("write temp mps");

    let ws = Arc::new(WorkspaceState::default());
    let watcher = WatchFolderManager::default();

    let status = watcher
        .lock_to_file(real_csv.clone(), ws.clone(), 500, |_, _| {})
        .expect("lock_to_file");
    assert!(status.active);
    assert_eq!(
        status.locked_file_path.as_deref(),
        Some(real_csv.to_string_lossy().as_ref())
    );
    assert_eq!(electrochem_studio_lib::error::lock_unpoisoned(&ws.datasets).len(), 1);

    let ignored = watcher
        .force_sync_file(&temp_mps, &ws)
        .expect("force_sync temp mps");
    assert!(ignored.is_none());

    // Append final row and force_sync_file captures it immediately
    fs::write(
        &real_csv,
        "time/s,Ewe/V,I/mA\n0.0,0.10,0.0\n0.5,0.11,0.0\n1.0,0.12,0.0\n1.5,0.15,0.0\n",
    )
    .expect("append csv");
    let outcome = watcher
        .force_sync_file(&real_csv, &ws)
        .expect("force_sync updated csv")
        .expect("outcome present");
    assert_eq!(outcome.summary.row_count, 4);

    let stopped = watcher.stop();
    assert!(!stopped.active);
    assert!(stopped.locked_file_path.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn biologic_probe_cache_deduplicates_calls_and_force_refresh_reruns() {
    invalidate_biologic_probe_cache();
    let before = biologic_probe_execution_count();

    let _ = probe_biologic_environment_cached(None, None, false);
    let after_first = biologic_probe_execution_count();
    assert_eq!(after_first, before + 1);

    // Second and third calls with same args reuse cache
    let _ = probe_biologic_environment_cached(None, None, false);
    let _ = probe_biologic_environment_cached(None, None, false);
    assert_eq!(biologic_probe_execution_count(), after_first);

    // Explicit force_refresh=true re-runs probe
    let _ = probe_biologic_environment_cached(None, None, true);
    assert_eq!(biologic_probe_execution_count(), after_first + 1);

    // Cache invalidation forces re-run on next call
    invalidate_biologic_probe_cache();
    let _ = probe_biologic_environment_cached(None, None, false);
    assert_eq!(biologic_probe_execution_count(), after_first + 2);
}

#[test]
fn default_eclab_data_dir_prefers_latest_yymmdd_subdir() {
    let home = make_temp_dir("ec_v170_home");
    let data_root = home.join("Documents").join("EC-Lab").join("Data");
    let older = data_root.join("261201");
    let newer = data_root.join("261229");
    let non_date = data_root.join("Archive");
    fs::create_dir_all(&older).expect("older");
    fs::create_dir_all(&newer).expect("newer");
    fs::create_dir_all(&non_date).expect("non_date");

    let detected = detect_default_eclab_data_dir_in_home(&home).expect("detected dir");
    assert_eq!(detected, newer);

    let _ = fs::remove_dir_all(&home);
}
