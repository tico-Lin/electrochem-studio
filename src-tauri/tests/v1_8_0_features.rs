use std::collections::HashSet;
use std::path::Path;

use electrochem_studio_lib::instrument::{
    builtin_recipe_presets, collect_olecom_devices, generate_biologic_mps_for_device,
    inspect_mps_template, ChannelCapabilities, ExperimentSequence, ExperimentStep,
    InstrumentState, ModuloBatSegment, OleComDiscoveredDevice, SafetyInterlock,
    StepAdvancedConfig,
};
use electrochem_studio_lib::updater::{
    build_windows_silent_update_script, parse_sha256sums_for_asset,
};

fn all_17_native_steps() -> Vec<ExperimentStep> {
    let adv = StepAdvancedConfig {
        i_range: Some("10 mA".to_string()),
        bandwidth: Some(5),
        vs_eoc: Some(true),
        e_safety_min_v: Some(-2.0),
        e_safety_max_v: Some(2.5),
        i_safety_max_a: Some(0.05),
    };
    vec![
        ExperimentStep::Ocv {
            duration_s: 10.0,
            sample_interval_s: 0.5,
            advanced: adv.clone(),
        },
        ExperimentStep::Cv {
            e_start_v: 0.0,
            e_vertex1_v: 1.0,
            e_vertex2_v: -0.2,
            e_end_v: 0.0,
            scan_rate_v_s: 0.02,
            cycles: 2,
            vs_eoc: Some(true),
            reverse_scan: Some(true),
            advanced: adv.clone(),
        },
        ExperimentStep::Lsv {
            e_start_v: 0.0,
            e_end_v: 1.2,
            scan_rate_v_s: 0.005,
            vs_eoc: Some(false),
            advanced: adv.clone(),
        },
        ExperimentStep::Gcd {
            current_a: 0.002,
            e_min_v: 0.0,
            e_max_v: 1.0,
            cycles: 3,
            rest_s: 1.0,
            advanced: adv.clone(),
        },
        ExperimentStep::Peis {
            dc_potential_v: 0.0,
            amplitude_mv: 10.0,
            f_start_hz: 100_000.0,
            f_end_hz: 0.1,
            points_per_decade: 8,
            vs_eoc: Some(true),
            advanced: adv.clone(),
        },
        ExperimentStep::Geis {
            dc_current_a: 0.0,
            amplitude_a: 0.001,
            f_start_hz: 100_000.0,
            f_end_hz: 0.1,
            points_per_decade: 8,
            advanced: adv.clone(),
        },
        ExperimentStep::Ca {
            e_step_v: 0.5,
            duration_s: 20.0,
            sample_interval_s: 0.2,
            e_step2_v: Some(0.1),
            duration2_s: Some(15.0),
            advanced: adv.clone(),
        },
        ExperimentStep::Cp {
            current_a: 0.001,
            duration_s: 20.0,
            sample_interval_s: 0.2,
            e_min_v: Some(-0.5),
            e_max_v: Some(1.5),
            advanced: adv.clone(),
        },
        ExperimentStep::ModuloBat {
            segments: vec![
                ModuloBatSegment {
                    mode: "CC".to_string(),
                    value: 0.002,
                    cutoff_v: Some(1.0),
                    duration_s: 30.0,
                },
                ModuloBatSegment {
                    mode: "REST".to_string(),
                    value: 0.0,
                    cutoff_v: None,
                    duration_s: 5.0,
                },
                ModuloBatSegment {
                    mode: "CV".to_string(),
                    value: 1.0,
                    cutoff_v: Some(1.0),
                    duration_s: 15.0,
                },
            ],
            cycles: 5,
            advanced: adv.clone(),
        },
        ExperimentStep::Gitt {
            current_a: 0.001,
            pulse_duration_s: 60.0,
            relax_duration_s: 180.0,
            e_min_v: 0.0,
            e_max_v: 1.0,
            cycles: 4,
            sample_interval_s: 1.0,
            advanced: adv.clone(),
        },
        ExperimentStep::Pitt {
            e_start_v: 0.0,
            e_end_v: 0.8,
            step_v: 0.1,
            step_duration_s: 60.0,
            i_cutoff_a: 0.0001,
            relax_duration_s: 30.0,
            advanced: adv.clone(),
        },
        ExperimentStep::Zir {
            dc_potential_v: 0.0,
            amplitude_mv: 10.0,
            freq_hz: 100_000.0,
            comp_level_pct: 85.0,
            average_n: 5,
            advanced: adv.clone(),
        },
        ExperimentStep::MottSchottky {
            e_start_v: -0.4,
            e_end_v: 0.4,
            step_count: 9,
            f_start_hz: 10_000.0,
            f_end_hz: 100.0,
            amplitude_mv: 10.0,
            points_per_decade: 4,
            advanced: adv.clone(),
        },
        ExperimentStep::Dpv {
            e_start_v: -0.2,
            e_end_v: 0.6,
            pulse_height_mv: 50.0,
            pulse_width_ms: 50.0,
            step_height_mv: 5.0,
            step_time_ms: 200.0,
            advanced: adv.clone(),
        },
        ExperimentStep::Swv {
            e_start_v: -0.2,
            e_end_v: 0.6,
            pulse_height_mv: 25.0,
            pulse_width_ms: 25.0,
            step_height_mv: 4.0,
            advanced: adv.clone(),
        },
        ExperimentStep::Tafel {
            e_start_vs_ocv_v: -0.25,
            e_end_vs_ocv_v: 0.25,
            scan_rate_v_s: 0.001,
            advanced: adv.clone(),
        },
        ExperimentStep::Wait {
            duration_s: 5.0,
            advanced: adv,
        },
    ]
}

#[test]
fn all_native_techniques_generate_strict_crlf_ascii_mps_and_roundtrip_inspect() {
    let dir = std::env::temp_dir().join("ecstudio_v180_mps_test");
    let _ = std::fs::create_dir_all(&dir);
    let mps_path = dir.join("all_techniques_v180.mps");

    let steps = all_17_native_steps();
    let seq = ExperimentSequence {
        schema_version: "1.8.0".to_string(),
        name: "Full Technique Matrix".to_string(),
        description: "Verify all 17 native techniques".to_string(),
        preset_id: None,
        category: Some("basic".to_string()),
        steps: steps.clone(),
        created_at_iso8601: String::new(),
    };

    let res = generate_biologic_mps_for_device(
        &seq,
        1,
        &mps_path,
        Some("SP-50e"),
        Some("11.61"),
    );
    assert!(res.is_ok(), "mps generation failed: {:?}", res.err());

    let bytes = std::fs::read(&mps_path).expect("read generated mps");
    assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "must not contain UTF-8 BOM");
    assert!(bytes.is_ascii(), "must be pure ASCII for EC-Lab 11.61");

    let text = String::from_utf8(bytes).expect("ascii is utf8");
    assert!(text.contains("\r\n"), "must use CRLF line endings");
    assert!(
        !text.replace("\r\n", "").contains('\n'),
        "must not contain bare LF line endings"
    );
    assert!(text.contains("I Range"));
    assert!(text.contains("Bandwidth"));
    assert!(text.contains("Safety Limits"));
    assert!(text.contains("Chronoamperometry"));
    assert!(text.contains("Chronopotentiometry"));
    assert!(text.contains("Modulo Bat"));
    assert!(text.contains("ZIR"));
    assert!(text.contains("Mott-Schottky"));
    assert!(text.contains("Differential Pulse Voltammetry"));
    assert!(text.contains("Square Wave Voltammetry"));
    assert!(text.contains("Linear Polarization"));

    let summary = inspect_mps_template(&mps_path).expect("inspect_mps_template must succeed");
    assert_eq!(summary.declared_count, steps.len());
    assert_eq!(summary.techniques.len(), steps.len());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn safety_interlock_enforces_custom_mps_advanced_limits_and_eis_techniques() {
    let dc_ch = ChannelCapabilities {
        channel_id: 1,
        label: "C01".to_string(),
        e_min_v: -10.0,
        e_max_v: 10.0,
        i_max_a: 1.0,
        has_eis: false,
        state: InstrumentState::Idle,
        active_dataset_id: None,
        current_step_index: None,
        points_streamed: 0,
        progress_pct: 0.0,
        device_index: Some(0),
        hardware_channel_index: Some(0),
        device_model: Some("SP-50e".to_string()),
        device_serial: Some("78020".to_string()),
        channel_serial: Some("78020".to_string()),
        is_online: Some(true),
        active_technique: None,
        active_file_path: None,
        current_e_we_v: None,
        current_i_a: None,
        current_q_mah: None,
        elapsed_s: 0.0,
        current_cycle: None,
        safety_flag: None,
        telemetry_source: None,
        completed_at_iso8601: None,
    };

    // 1. ZIR & MOTT_SCHOTTKY require EIS
    for step in [
        ExperimentStep::Zir {
            dc_potential_v: 0.0,
            amplitude_mv: 10.0,
            freq_hz: 1000.0,
            comp_level_pct: 85.0,
            average_n: 3,
            advanced: StepAdvancedConfig::default(),
        },
        ExperimentStep::MottSchottky {
            e_start_v: -0.2,
            e_end_v: 0.2,
            step_count: 5,
            f_start_hz: 1000.0,
            f_end_hz: 100.0,
            amplitude_mv: 10.0,
            points_per_decade: 4,
            advanced: StepAdvancedConfig::default(),
        },
    ] {
        let seq = ExperimentSequence {
            schema_version: "1.8.0".to_string(),
            name: "EIS Check".to_string(),
            description: String::new(),
            preset_id: None,
            category: None,
            steps: vec![step],
            created_at_iso8601: String::new(),
        };
        let report = SafetyInterlock::preflight_check(&dc_ch, &seq, false);
        assert!(!report.ok);
        assert!(report
            .violations
            .iter()
            .any(|v| v.code == "instErr.SAFETY_EIS_UNSUPPORTED"));
    }

    // 2. StepAdvancedConfig tighter voltage clamp blocks out-of-range CV
    let clamped_seq = ExperimentSequence {
        schema_version: "1.8.0".to_string(),
        name: "Clamped CV".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps: vec![ExperimentStep::Cv {
            e_start_v: 0.0,
            e_vertex1_v: 2.0,
            e_vertex2_v: 0.0,
            e_end_v: 0.0,
            scan_rate_v_s: 0.05,
            cycles: 1,
            vs_eoc: Some(false),
            reverse_scan: Some(false),
            advanced: StepAdvancedConfig {
                e_safety_max_v: Some(1.5),
                ..Default::default()
            },
        }],
        created_at_iso8601: String::new(),
    };
    let report = SafetyInterlock::preflight_check(&dc_ch, &clamped_seq, false);
    assert!(!report.ok);
    assert!(report
        .violations
        .iter()
        .any(|v| v.code == "instErr.SAFETY_VOLTAGE_LIMIT"));

    // 3. Invalid CustomMps path rejected
    let bad_mps_seq = ExperimentSequence {
        schema_version: "1.8.0".to_string(),
        name: "Bad Template".to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps: vec![ExperimentStep::CustomMps {
            template_path: "/tmp/nonexistent_template.txt".to_string(),
            summary_techniques: Vec::new(),
            advanced: StepAdvancedConfig::default(),
        }],
        created_at_iso8601: String::new(),
    };
    let report = SafetyInterlock::preflight_check(&dc_ch, &bad_mps_seq, false);
    assert!(!report.ok);
}

#[test]
fn collect_olecom_devices_discovers_multi_sp50e_and_stops_after_consecutive_misses() {
    let mut probed = Vec::new();
    let found = collect_olecom_devices(8, 2, |dev| {
        probed.push(dev);
        match dev {
            0 => Some(OleComDiscoveredDevice {
                device_index: 0,
                device_type: Some("SP-50e".to_string()),
                device_serial: Some("78020".to_string()),
                is_online: true,
                channels: Vec::new(),
            }),
            2 => Some(OleComDiscoveredDevice {
                device_index: 2,
                device_type: Some("SP-50e".to_string()),
                device_serial: Some("78021".to_string()),
                is_online: true,
                channels: Vec::new(),
            }),
            _ => None,
        }
    });

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].device_index, 0);
    assert_eq!(found[1].device_index, 2);
    // dev=0 hit (miss=0), dev=1 miss (1), dev=2 hit (reset miss=0), dev=3 miss (1), dev=4 miss (2 -> break!)
    assert_eq!(probed, vec![0, 1, 2, 3, 4]);
}

#[test]
fn updater_sha256sums_parser_and_silent_windows_script_builder() {
    let sums = "\
# Release checksums\n\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  ElectroChem.Studio_1.8.0_x64_en-US.msi\n\
ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789 *ElectroChem.Studio_1.8.0_x64-setup.exe\n";
    let matched = parse_sha256sums_for_asset(sums, "ElectroChem.Studio_1.8.0_x64-setup.exe");
    assert_eq!(
        matched.as_deref(),
        Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
    );
    assert!(parse_sha256sums_for_asset(sums, "missing.exe").is_none());

    let script = build_windows_silent_update_script(
        4242,
        Path::new("C:\\Users\\lab's pc\\Temp\\setup.exe"),
        Path::new("C:\\Users\\lab's pc\\AppData\\Local\\ElectroChem Studio\\ElectroChem Studio.exe"),
    )
    .expect("build script must succeed");

    assert!(script.contains("4242"));
    assert!(script.contains("'/S'"));
    assert!(script.contains("lab''s pc"), "single quotes must be escaped for PowerShell");
    assert!(script.contains("ElectroChem Studio.exe"));
    assert!(script.contains("Start-Process"));
}

#[test]
fn builtin_recipe_presets_cover_13_recipes_across_all_4_categories() {
    let presets = builtin_recipe_presets();
    assert_eq!(presets.len(), 13);
    let cats: HashSet<String> = presets
        .iter()
        .filter_map(|p| p.category.clone())
        .collect();
    for expected in ["basic", "storage", "impedance", "catalysis"] {
        assert!(cats.contains(expected), "missing category {expected}");
    }
}

#[test]
fn zero_unwrap_calls_in_production_rust_source() {
    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut violations = Vec::new();
    let mut stack = vec![src_root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let content = std::fs::read_to_string(&path).expect("read rs file");
                let mut in_test_mod = false;
                for (ln, line) in content.lines().enumerate() {
                    let trimmed = line.trim();
                    if trimmed.contains("#[cfg(test)]") {
                        in_test_mod = true;
                    }
                    if in_test_mod || trimmed.starts_with("//") {
                        continue;
                    }
                    let code_part = trimmed.split("//").next().unwrap_or("");
                    if code_part.contains(".unwrap(") {
                        violations.push(format!("{}:{}: {}", path.display(), ln + 1, trimmed));
                    }
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "found forbidden .unwrap() in production code:\n{}",
        violations.join("\n")
    );
}
