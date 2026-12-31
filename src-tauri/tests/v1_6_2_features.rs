use std::fs;
use std::path::Path;

use electrochem_studio_lib::instrument::biologic_bridge::{
    build_olecom_capabilities_from_discovery, extract_server_exe_path, register_biologic_olecom,
    validate_eclab_exe_path, virtual_potentiostat_capabilities, OleComDiscoveredChannel,
    OleComDiscoveredDevice, OleComDiscoveryPayload,
};
use electrochem_studio_lib::instrument::hal::{DriverKind, InstrumentState};
use electrochem_studio_lib::instrument::hub::{HalConnectRequest, InstrumentHubManager};

#[test]
fn olecom_discovery_single_channel_sp50e_returns_exact_one_channel() {
    let payload = OleComDiscoveryPayload {
        ok: true,
        error: None,
        devices: vec![OleComDiscoveredDevice {
            device_index: 0,
            device_type: Some("SP-50e".to_string()),
            device_serial: Some("4201".to_string()),
            is_online: true,
            channels: vec![OleComDiscoveredChannel {
                channel_index: 0,
                channel_serial: Some("9001".to_string()),
                status_code: Some(0), // Stop -> Idle
                eis_code: Some(1),    // 1 = EIS capable (verified on real SP-50e SN 78020)
                connection_code: Some(0),
            }],
        }],
    };
    let caps = build_olecom_capabilities_from_discovery(&payload).unwrap();
    assert_eq!(caps.channels.len(), 1, "Single-channel SP-50e must report exactly 1 channel");
    assert_eq!(caps.model, "SP-50e (EC-Lab OLE-COM)");
    assert_eq!(caps.serial_number.as_deref(), Some("4201"));

    let ch = &caps.channels[0];
    assert_eq!(ch.channel_id, 1);
    assert_eq!(ch.device_index, Some(0));
    assert_eq!(ch.hardware_channel_index, Some(0));
    assert_eq!(ch.device_model.as_deref(), Some("SP-50e"));
    assert_eq!(ch.device_serial.as_deref(), Some("4201"));
    assert_eq!(ch.channel_serial.as_deref(), Some("9001"));
    assert!(ch.has_eis);
    assert_eq!(ch.state, InstrumentState::Idle);
    assert_eq!(ch.is_online, Some(true));
}

#[test]
fn olecom_discovery_multi_device_status_mapping_running_stopped_paused_disconnected() {
    let payload = OleComDiscoveryPayload {
        ok: true,
        error: None,
        devices: vec![
            OleComDiscoveredDevice {
                device_index: 0,
                device_type: Some("VMP-300".to_string()),
                device_serial: Some("1001".to_string()),
                is_online: true,
                channels: vec![
                    OleComDiscoveredChannel {
                        channel_index: 0,
                        channel_serial: Some("2001".to_string()),
                        status_code: Some(1), // Run
                        eis_code: Some(1),    // 1 = EIS capable
                        connection_code: Some(0),
                    },
                    OleComDiscoveredChannel {
                        channel_index: 1,
                        channel_serial: Some("2002".to_string()),
                        status_code: Some(2), // Pause
                        eis_code: Some(0),    // 0 = No EIS
                        connection_code: Some(0),
                    },
                ],
            },
            OleComDiscoveredDevice {
                device_index: 1,
                device_type: Some("SP-50e".to_string()),
                device_serial: None,
                is_online: false,
                channels: vec![OleComDiscoveredChannel {
                    channel_index: 0,
                    channel_serial: None,
                    status_code: Some(0),
                    eis_code: Some(0),
                    connection_code: Some(1), // Disconnected
                }],
            },
        ],
    };

    let caps = build_olecom_capabilities_from_discovery(&payload).unwrap();
    assert_eq!(caps.channels.len(), 3);
    assert_eq!(caps.channels[0].state, InstrumentState::Running);
    assert!(caps.channels[0].has_eis);
    assert_eq!(caps.channels[0].device_index, Some(0));
    assert_eq!(caps.channels[0].hardware_channel_index, Some(0));

    assert_eq!(caps.channels[1].state, InstrumentState::Paused);
    assert!(!caps.channels[1].has_eis);
    assert_eq!(caps.channels[1].device_index, Some(0));
    assert_eq!(caps.channels[1].hardware_channel_index, Some(1));

    assert_eq!(caps.channels[2].state, InstrumentState::Disconnected);
    assert_eq!(caps.channels[2].is_online, Some(false));
    assert_eq!(caps.channels[2].device_index, Some(1));
    assert_eq!(caps.channels[2].hardware_channel_index, Some(0));
}

#[test]
fn olecom_discovery_zero_channels_returns_explicit_error_never_fake_fallback() {
    let empty_devs = OleComDiscoveryPayload {
        ok: true,
        error: None,
        devices: vec![],
    };
    let err = build_olecom_capabilities_from_discovery(&empty_devs).unwrap_err();
    assert!(err.starts_with("instErr.OLECOM_NO_CHANNELS"), "got: {err}");

    let failed = OleComDiscoveryPayload {
        ok: false,
        error: Some("COM server unreachable".to_string()),
        devices: vec![],
    };
    let err2 = build_olecom_capabilities_from_discovery(&failed).unwrap_err();
    assert!(err2.starts_with("instErr.OLECOM_UNAVAILABLE"), "got: {err2}");
}

#[test]
fn validate_eclab_exe_path_rejects_non_eclab_and_injection_attempts() {
    let dir = tempfile::tempdir().unwrap();
    let valid_upper = dir.path().join("EClab.exe");
    fs::write(&valid_upper, b"stub").unwrap();
    assert!(validate_eclab_exe_path(&valid_upper.to_string_lossy()).is_ok());

    let lower_dir = tempfile::tempdir().unwrap();
    let valid_lower = lower_dir.path().join("eclab.exe");
    fs::write(&valid_lower, b"stub").unwrap();
    assert!(validate_eclab_exe_path(&valid_lower.to_string_lossy()).is_ok());

    // Wrong executable names must be strictly rejected
    for bad_name in ["cmd.exe", "powershell.exe", "EClab.exe.bat", "EClab_fake.exe"] {
        let p = dir.path().join(bad_name);
        fs::write(&p, b"stub").unwrap();
        let err = validate_eclab_exe_path(&p.to_string_lossy()).unwrap_err();
        assert!(
            err.starts_with("instErr.OLECOM_INVALID_EXE_PATH"),
            "{bad_name} must be rejected, got: {err}"
        );
    }

    // Directories, missing paths, and shell/control injection attempts must be rejected
    assert!(validate_eclab_exe_path(&dir.path().to_string_lossy()).is_err());
    assert!(validate_eclab_exe_path("").is_err());
    assert!(validate_eclab_exe_path(&dir.path().join("missing/EClab.exe").to_string_lossy()).is_err());
    assert!(validate_eclab_exe_path(&format!("{} & calc.exe", valid_upper.display())).is_err());
    assert!(validate_eclab_exe_path(&format!("{}\nwhoami", valid_upper.display())).is_err());

    // LocalServer32 parser extracts clean exe path
    assert_eq!(
        extract_server_exe_path(r#""C:\Program Files (x86)\EC-Lab\EClab.exe" /Automation"#),
        Some(r"C:\Program Files (x86)\EC-Lab\EClab.exe".to_string())
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn register_biologic_olecom_non_windows_graceful_response() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("EClab.exe");
    fs::write(&exe, b"stub").unwrap();
    let res = register_biologic_olecom(&exe.to_string_lossy(), false);
    assert!(!res.ok);
    assert!(!res.cancelled_by_user);
    assert_eq!(res.message_code, "instErr.OLECOM_WINDOWS_ONLY");
    assert!(!res.probe.olecom_supported_platform);
    assert!(!res.probe.olecom_registered);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn hub_olecom_connect_never_fabricates_channels_on_unavailable_env() {
    let hub = InstrumentHubManager::default();
    let err = hub
        .connect(&HalConnectRequest {
            driver_kind: Some(DriverKind::BioLogicOleCom),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(err, "instErr.OLECOM_WINDOWS_ONLY");
    let st = hub.status();
    assert!(!st.connected);
    assert!(st.capabilities.is_none());
}

#[test]
fn virtual_potentiostat_clearly_marked_as_offline_demo() {
    let caps = virtual_potentiostat_capabilities();
    assert!(caps.model.contains("Offline Demo Simulator"));
    assert!(caps.vendor.contains("Offline Demo"));
    assert_eq!(caps.channels.len(), 2);
}

#[test]
fn source_tree_has_zero_unwraps_v1_6_2() {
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
