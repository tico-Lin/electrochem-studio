use std::fs;
use std::path::{Path, PathBuf};

use electrochem_studio_lib::instrument::biologic_bridge::{
    build_olecom_capabilities_from_discovery, filter_plugged_channel_serials,
    is_virtual_eclab_device, push_executable_candidates, OleComDiscoveredChannel,
    OleComDiscoveredDevice, OleComDiscoveryPayload,
};
use electrochem_studio_lib::instrument::hal::{
    ExperimentSequence, ExperimentStep, InstrumentState, SafetyInterlock, RECIPE_SCHEMA_VERSION,
};

#[test]
fn sp50e_real_78020_plus_15_empty_slots_returns_single_idle_dc_channel_and_passes_interlock() {
    // Reproduces real EC-Lab 11.61 SP-50e output: dev_sn = 0, ModuleSNArray = [78020, 0..0].
    let mut raw_slots = [0i32; 16];
    raw_slots[0] = 78020;

    let plugged = filter_plugged_channel_serials(&raw_slots);
    assert_eq!(
        plugged,
        vec![(0u32, "78020".to_string())],
        "Must unconditionally filter out all 15 empty slots even when dev_sn == 0"
    );

    let payload = OleComDiscoveryPayload {
        ok: true,
        error: None,
        devices: vec![OleComDiscoveredDevice {
            device_index: 0,
            device_type: Some("SP-50e".to_string()),
            device_serial: None, // dev_sn was 0 on real hardware
            is_online: false,    // even if upstream device flag was false, valid ch S/N proves online
            channels: vec![OleComDiscoveredChannel {
                channel_index: plugged[0].0,
                channel_serial: Some(plugged[0].1.clone()),
                status_code: Some(0),     // Stop -> Idle
                eis_code: Some(0),        // 0 = DC Only (No EIS)
                connection_code: Some(0), // Ok
            }],
        }],
    };

    let caps = build_olecom_capabilities_from_discovery(&payload).unwrap();
    assert_eq!(caps.channels.len(), 1);
    assert_eq!(caps.serial_number.as_deref(), Some("78020"));

    let ch = &caps.channels[0];
    assert_eq!(ch.channel_id, 1);
    assert_eq!(ch.device_index, Some(0));
    assert_eq!(ch.hardware_channel_index, Some(0));
    assert_eq!(ch.channel_serial.as_deref(), Some("78020"));
    assert_eq!(ch.is_online, Some(true));
    assert_eq!(ch.state, InstrumentState::Idle);
    assert!(!ch.has_eis);

    // CV sequence must pass SafetyInterlock (Start Experiment unlocked).
    let cv_seq = ExperimentSequence {
        schema_version: RECIPE_SCHEMA_VERSION.to_string(),
        name: "SP-50e CV".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps: vec![ExperimentStep::Cv {
            e_start_v: 0.0,
            e_vertex1_v: 0.5,
            e_vertex2_v: -0.2,
            e_end_v: 0.0,
            scan_rate_v_s: 0.05,
            cycles: 2,
            vs_eoc: None,
            reverse_scan: None,
            advanced: Default::default(),
        }],
        created_at_iso8601: String::new(),
    };
    let report = SafetyInterlock::preflight_check(ch, &cv_seq, false);
    assert!(
        report.ok,
        "SP-50e C01 (Idle, DC Only) must allow starting CV; violations={:?}",
        report.violations
    );

    // PEIS must be blocked by default when eis_code == 0, and allowed with explicit OLE-COM override.
    let peis_seq = ExperimentSequence {
        schema_version: RECIPE_SCHEMA_VERSION.to_string(),
        name: "PEIS".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps: vec![ExperimentStep::Peis {
            dc_potential_v: 0.0,
            amplitude_mv: 10.0,
            f_start_hz: 10000.0,
            f_end_hz: 1.0,
            points_per_decade: 5,
            vs_eoc: None,
            advanced: Default::default(),
        }],
        created_at_iso8601: String::new(),
    };
    let peis_report = SafetyInterlock::preflight_check(ch, &peis_seq, false);
    assert!(!peis_report.ok);
    assert!(peis_report
        .violations
        .iter()
        .any(|v| v.code == "instErr.SAFETY_EIS_UNSUPPORTED"));

    let override_report =
        SafetyInterlock::preflight_check_with_options(ch, &peis_seq, false, true);
    assert!(
        override_report.ok,
        "Explicit OLE-COM EIS override must pass preflight; got {:?}",
        override_report.violations
    );

    // E-STOP must still block even when EIS override is enabled.
    let estop_report =
        SafetyInterlock::preflight_check_with_options(ch, &peis_seq, true, true);
    assert!(!estop_report.ok);
    assert!(estop_report
        .violations
        .iter()
        .any(|v| v.code == "instErr.ESTOP_ACTIVE"));
}

#[test]
fn sp50e_real_eis_code_one_is_detected_as_eis_capable() {
    let payload = OleComDiscoveryPayload {
        ok: true,
        error: None,
        devices: vec![OleComDiscoveredDevice {
            device_index: 0,
            device_type: Some("SP-50e".to_string()),
            device_serial: None,
            is_online: true,
            channels: vec![OleComDiscoveredChannel {
                channel_index: 0,
                channel_serial: Some("78020".to_string()),
                status_code: Some(0),
                eis_code: Some(1), // Verified real SP-50e SN 78020: idx3_eis=1
                connection_code: Some(0),
            }],
        }],
    };
    let caps = build_olecom_capabilities_from_discovery(&payload).unwrap();
    assert_eq!(caps.channels.len(), 1);
    assert!(
        caps.channels[0].has_eis,
        "Real SP-50e reporting MeasureStatus[3]=1 MUST be detected as has_eis=true"
    );
    assert_eq!(caps.channels[0].state, InstrumentState::Idle);
    assert!(electrochem_studio_lib::instrument::biologic_bridge::parse_measure_status_has_eis(None));
    assert!(!electrochem_studio_lib::instrument::biologic_bridge::parse_measure_status_has_eis(Some(0)));
    assert!(electrochem_studio_lib::instrument::biologic_bridge::parse_measure_status_has_eis(Some(1)));
}

#[test]
fn all_zero_and_negative_slots_filtered_and_virtual_detection_accurate() {
    assert!(filter_plugged_channel_serials(&[0i32; 16]).is_empty());
    assert!(filter_plugged_channel_serials(&[-1, 0, -42]).is_empty());
    assert_eq!(
        filter_plugged_channel_serials(&[-5, 0, 78020, 0, 81234]),
        vec![(2u32, "78020".to_string()), (4u32, "81234".to_string())]
    );

    assert!(is_virtual_eclab_device(Some("Virtual SP-300")));
    assert!(is_virtual_eclab_device(Some("EC-Lab Demo Device")));
    assert!(is_virtual_eclab_device(Some("Sim-MPG2")));
    assert!(!is_virtual_eclab_device(Some("SP-50e")));
    assert!(!is_virtual_eclab_device(Some("VMP-300")));
    assert!(!is_virtual_eclab_device(None));
}

#[test]
fn executable_candidates_never_append_exe_or_dll_twice() {
    let mut exe_list: Vec<PathBuf> = Vec::new();
    push_executable_candidates(&mut exe_list, r"C:\PROGRA~2\EC-Lab\EClab.exe", "EClab.exe");
    assert_eq!(exe_list.len(), 1);
    assert_eq!(exe_list[0], PathBuf::from(r"C:\PROGRA~2\EC-Lab\EClab.exe"));

    let mut dir_list: Vec<PathBuf> = Vec::new();
    push_executable_candidates(&mut dir_list, r"C:\PROGRA~2\EC-Lab", "EClab.exe");
    assert_eq!(dir_list.len(), 2);
    assert_eq!(dir_list[0], PathBuf::from(r"C:\PROGRA~2\EC-Lab"));
    assert_eq!(
        dir_list[1],
        PathBuf::from(r"C:\PROGRA~2\EC-Lab").join("EClab.exe")
    );

    let mut dll_list: Vec<PathBuf> = Vec::new();
    push_executable_candidates(&mut dll_list, r"C:\BioLogic\EClib64.DLL", "EClib64.dll");
    assert_eq!(dll_list.len(), 1);
}

#[test]
fn source_tree_has_zero_unwraps_v1_6_4() {
    fn walk(dir: &Path, hits: &mut Vec<String>) {
        if let Ok(rd) = fs::read_dir(dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, hits);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let content = fs::read_to_string(&p).unwrap_or_default();
                    let code_part = content.split("#[cfg(test)]").next().unwrap_or(&content);
                    for (idx, line) in code_part.lines().enumerate() {
                        let trimmed = line.trim();
                        if trimmed.starts_with("//") {
                            continue;
                        }
                        if trimmed.contains(".unwrap()") {
                            hits.push(format!("{}:{}: {}", p.display(), idx + 1, trimmed));
                        }
                    }
                }
            }
        }
    }
    let mut hits = Vec::new();
    walk(Path::new("src"), &mut hits);
    assert!(
        hits.is_empty(),
        "Production Rust code must contain zero .unwrap() calls, found:\n{}",
        hits.join("\n")
    );
}
