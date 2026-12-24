use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use electrochem_studio_lib::analysis::gcd_battery::{
    analyze_gcd, GcdParams, MAX_GCD_CURVE_POINTS,
};
use electrochem_studio_lib::instrument::watcher::WatchFolderManager;
use electrochem_studio_lib::ir::{ElectrochemDataset, Technique};
use electrochem_studio_lib::logger::{AppLogger, LogCategory, LogLevel};
use electrochem_studio_lib::WorkspaceState;

// =========================================================================
// 1. Large 2,000-Cycle GCD Performance & 600-Point IPC Curve Decimation Cap
// =========================================================================

#[test]
fn gcd_2000_cycles_performance_and_600_point_curve_cap() {
    // Part A: 2,000 realistic GCD cycles (~40,000 points total)
    let n_cycles = 2_000usize;
    let pts_per_half = 10usize;
    let total_pts = n_cycles * pts_per_half * 2 + 1;
    let mut ds = ElectrochemDataset::new("gcd_2000", "long_life_2000_cycles.csv");
    ds.metadata.technique = Technique::GCD;
    ds.metadata.active_mass_g = Some(1.0e-3);
    ds.metadata.electrode_area_cm2 = Some(1.0);
    ds.metadata.applied_current_a = Some(2.0e-3);
    ds.time_s = Vec::with_capacity(total_pts);
    ds.e_we_v = Vec::with_capacity(total_pts);
    ds.current_a = Vec::with_capacity(total_pts);

    let mut t = 0.0f64;
    let i_app = 2.0e-3;
    for cyc in 0..n_cycles {
        let fade = 1.0 - 0.15 * (cyc as f64 / n_cycles as f64);
        let dt_half = 20.0 * fade;
        // Charge ramp 0.0 -> 1.0 V
        for k in 0..pts_per_half {
            let frac = k as f64 / pts_per_half as f64;
            ds.time_s.push(t + frac * dt_half);
            ds.e_we_v.push(frac * 1.0);
            ds.current_a.push(i_app);
        }
        t += dt_half;
        // Discharge ramp 0.98 -> 0.0 V (20 mV IR drop)
        for k in 0..pts_per_half {
            let frac = k as f64 / pts_per_half as f64;
            ds.time_s.push(t + frac * dt_half);
            ds.e_we_v.push(0.98 * (1.0 - frac));
            ds.current_a.push(-i_app);
        }
        t += dt_half;
    }
    ds.time_s.push(t);
    ds.e_we_v.push(0.0);
    ds.current_a.push(-i_app);

    let t0 = Instant::now();
    let res = analyze_gcd(&ds, &GcdParams::default()).expect("2,000-cycle GCD analysis must succeed");
    let elapsed = t0.elapsed();
    assert!(
        res.cycles.len() >= 1_990,
        "Expected ~2,000 segmented cycles, got {}",
        res.cycles.len()
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "2,000-cycle GCD analysis took too long: {elapsed:?}"
    );
    assert!(res.plateau_curves.len() <= 10);
    assert!(res.dqdv_curves.len() <= 10);

    // Part B: High-density cycle (2,500 pts per half-cycle) must cap every branch to <= 600 points
    let mut dense = ElectrochemDataset::new("gcd_dense", "dense_cycle.csv");
    dense.metadata.technique = Technique::GCD;
    dense.metadata.active_mass_g = Some(1.0e-3);
    dense.metadata.applied_current_a = Some(1.0e-3);
    let half_n = 2_500usize;
    for k in 0..half_n {
        let frac = k as f64 / half_n as f64;
        dense.time_s.push(frac * 100.0);
        dense.e_we_v.push(0.05 + 0.95 * frac + 0.02 * (frac * std::f64::consts::TAU).sin());
        dense.current_a.push(1.0e-3);
    }
    for k in 0..=half_n {
        let frac = k as f64 / half_n as f64;
        dense.time_s.push(100.0 + frac * 100.0);
        dense.e_we_v.push(0.98 * (1.0 - frac) + 0.015 * (frac * std::f64::consts::TAU).sin());
        dense.current_a.push(-1.0e-3);
    }

    let dense_res = analyze_gcd(&dense, &GcdParams::default()).expect("dense GCD analysis");
    assert_eq!(dense_res.cycles.len(), 1);
    assert!(!dense_res.plateau_curves.is_empty());
    assert!(!dense_res.dqdv_curves.is_empty());

    for pc in &dense_res.plateau_curves {
        assert!(
            pc.charge_q_mah_g.len() <= MAX_GCD_CURVE_POINTS,
            "plateau charge branch {} exceeds cap {}",
            pc.charge_q_mah_g.len(),
            MAX_GCD_CURVE_POINTS
        );
        assert!(
            pc.discharge_q_mah_g.len() <= MAX_GCD_CURVE_POINTS,
            "plateau discharge branch {} exceeds cap {}",
            pc.discharge_q_mah_g.len(),
            MAX_GCD_CURVE_POINTS
        );
    }
    for dc in &dense_res.dqdv_curves {
        assert!(
            dc.charge_v.len() <= MAX_GCD_CURVE_POINTS,
            "dQ/dV charge branch {} exceeds cap {}",
            dc.charge_v.len(),
            MAX_GCD_CURVE_POINTS
        );
        assert!(
            dc.discharge_v.len() <= MAX_GCD_CURVE_POINTS,
            "dQ/dV discharge branch {} exceeds cap {}",
            dc.discharge_v.len(),
            MAX_GCD_CURVE_POINTS
        );
    }
}

// =========================================================================
// 2. Thread-Safe Ring-Buffer Logger (2,000 Cap, Duration Telemetry & Export)
// =========================================================================

#[test]
fn app_logger_ring_buffer_capacity_duration_telemetry_and_export() {
    let logger = AppLogger::with_capacity(2_000);
    let sink_hits = Arc::new(AtomicUsize::new(0));
    let sink_hits_cb = sink_hits.clone();
    logger.set_sink(move |_entry| {
        sink_hits_cb.fetch_add(1, Ordering::Relaxed);
    });

    for idx in 1..=2_350u64 {
        let cat = match idx % 4 {
            0 => LogCategory::Gcd,
            1 => LogCategory::Ingest,
            2 => LogCategory::Watcher,
            _ => LogCategory::Instrument,
        };
        let lvl = if idx % 500 == 0 {
            LogLevel::Error
        } else {
            LogLevel::Info
        };
        logger.record(
            lvl,
            cat,
            Some((idx % 100) as f64 + 1.5),
            format!("Operation #{idx}"),
            if idx == 2_350 {
                Some("path=/lab/cell_C01.mpr".to_string())
            } else {
                None
            },
        );
    }

    assert_eq!(sink_hits.load(Ordering::Relaxed), 2_350);
    let snap = logger.snapshot();
    assert_eq!(snap.len(), 2_000, "Ring buffer must retain exact capacity 2,000");
    assert_eq!(snap.first().unwrap().id, 351);
    assert_eq!(snap.last().unwrap().id, 2_350);
    assert!(snap.last().unwrap().duration_ms.is_some());

    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("diagnostic.log");
    logger.export_to_file(&log_path, "1.5.1").unwrap();
    let report = fs::read_to_string(&log_path).unwrap();
    assert!(report.contains("ElectroChem Studio"));
    assert!(report.contains("1.5.1"));
    assert!(report.contains("Performance Summary (Timed Operations)"));
    assert!(report.contains("Operation #2350"));
    assert!(report.contains("path=/lab/cell_C01.mpr"));

    logger.clear();
    assert!(logger.is_empty());
}

// =========================================================================
// 3. Watch Folder Immediate Pickup of Recent Active File (< 10 min)
// =========================================================================

#[test]
fn watch_folder_start_immediately_picks_up_recent_active_file() {
    let dir = tempfile::tempdir().unwrap();
    let older_file = dir.path().join("older_run_C01.csv");
    let newest_file = dir.path().join("active_live_C02.csv");

    fs::write(
        &older_file,
        "Time (s),Potential applied (V),WE(1).Current (A)\n0.0,0.10,0.001\n1.0,0.20,0.002\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(60));
    fs::write(
        &newest_file,
        "Time (s),Potential applied (V),WE(1).Current (A)\n0.0,0.35,0.004\n1.0,0.45,0.005\n2.0,0.55,0.006\n",
    )
    .unwrap();

    let ws = Arc::new(WorkspaceState::default());
    let watcher = WatchFolderManager::default();
    let seen_events = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let ev_cb = seen_events.clone();

    let st = watcher
        .start(dir.path().to_path_buf(), ws.clone(), 180, move |ev, _ds| {
            ev_cb
                .lock()
                .unwrap()
                .push((ev.action.clone(), ev.dataset_name.clone()));
        })
        .unwrap();

    // Immediately upon start(), the newest recent file MUST already be loaded & visible in channels!
    assert!(st.active);
    assert_eq!(st.watched_files_count, 2);
    assert_eq!(
        st.channels.len(),
        1,
        "Expected newest recent file immediately picked up on watch start"
    );
    assert_eq!(st.channels[0].channel_key, "ch_02");
    assert_eq!(st.channels[0].dataset_name, "active_live_C02.csv");
    assert_eq!(st.channels[0].point_count, 3);
    assert!((st.channels[0].current_e_we_v.unwrap() - 0.55).abs() < 1e-6);

    {
        let map = ws.datasets.lock().unwrap();
        assert_eq!(map.len(), 1);
        assert_eq!(map.values().next().unwrap().name, "active_live_C02.csv");
    }

    // Subsequent tail append on that picked-up file must emit 'updated' incrementally
    std::thread::sleep(Duration::from_millis(80));
    {
        let mut f = OpenOptions::new().append(true).open(&newest_file).unwrap();
        f.write_all(b"3.0,0.65,0.007\n").unwrap();
        f.flush().unwrap();
    }

    for _ in 0..25 {
        if seen_events
            .lock()
            .unwrap()
            .iter()
            .any(|(act, _)| act == "updated")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        seen_events
            .lock()
            .unwrap()
            .iter()
            .any(|(act, name)| act == "updated" && name == "active_live_C02.csv"),
        "Expected incremental 'updated' event on initially picked-up live file, got {:?}",
        seen_events.lock().unwrap()
    );

    let _ = watcher.stop();
}
