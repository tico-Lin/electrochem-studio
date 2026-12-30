use std::fs;
use std::path::{Path, PathBuf};

use electrochem_studio_lib::ingest::biologic::{parse_mps_metadata, parse_mps_sequence};
use electrochem_studio_lib::instrument::biologic_bridge::{
    classify_stop_channel_outcome, extract_olecom_status_code, format_mps_duration,
    generate_biologic_mps_for_device, normalize_windows_com_path, sanitize_mps_ascii,
    StopChannelOutcome,
};
use electrochem_studio_lib::instrument::hal::{
    ExperimentSequence, ExperimentStep, RECIPE_SCHEMA_VERSION,
};
use electrochem_studio_lib::ir::PhysicalMetadata;

fn make_seq(name: &str, steps: Vec<ExperimentStep>) -> ExperimentSequence {
    ExperimentSequence {
        schema_version: RECIPE_SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        description: String::new(),
        preset_id: None,
        category: None,
        steps,
        created_at_iso8601: String::new(),
    }
}

#[test]
fn mps_all_six_techniques_strict_crlf_ascii_eclab_11_61_format() {
    let dir = tempfile::tempdir().unwrap();
    let mps_path = dir.path().join("eclab_11_61_all.mps");
    let seq = make_seq(
        "測試 – 電池→阻抗 µA cm²",
        vec![
            ExperimentStep::Ocv {
                duration_s: 30.0,
                sample_interval_s: 0.5,
                advanced: Default::default(),
            },
            ExperimentStep::Cv {
                e_start_v: 0.0,
                e_vertex1_v: 0.8,
                e_vertex2_v: -0.2,
                e_end_v: 0.0,
                scan_rate_v_s: 0.05,
                cycles: 3,
                vs_eoc: None,
                reverse_scan: None,
                advanced: Default::default(),
            },
            ExperimentStep::Lsv {
                e_start_v: 0.0,
                e_end_v: 1.0,
                scan_rate_v_s: 0.01,
                vs_eoc: None,
                advanced: Default::default(),
            },
            ExperimentStep::Gcd {
                current_a: 0.002,
                e_min_v: 0.0,
                e_max_v: 1.0,
                cycles: 5,
                rest_s: 2.0,
                advanced: Default::default(),
            },
            ExperimentStep::Peis {
                dc_potential_v: 0.0,
                amplitude_mv: 10.0,
                f_start_hz: 100_000.0,
                f_end_hz: 0.1,
                points_per_decade: 10,
                vs_eoc: None,
                advanced: Default::default(),
            },
            ExperimentStep::Geis {
                dc_current_a: 0.0,
                amplitude_a: 0.001,
                f_start_hz: 50_000.0,
                f_end_hz: 1.0,
                points_per_decade: 8,
                advanced: Default::default(),
            },
        ],
    );

    let returned = generate_biologic_mps_for_device(
        &seq,
        1,
        &mps_path,
        Some("SP-50e (SN 78020)"),
        Some("11.61"),
    )
    .unwrap();
    assert!(!returned.starts_with(r"\\?\"));

    let raw_bytes = fs::read(&mps_path).unwrap();
    assert!(
        !raw_bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
        "MPS must NOT start with UTF-8 BOM"
    );
    assert!(
        raw_bytes.iter().all(|b| b.is_ascii()),
        "MPS must contain strictly ASCII bytes for Windows-1252 EC-Lab 11.61"
    );

    // Every LF must be preceded by CR (strict CRLF).
    let text = String::from_utf8(raw_bytes).unwrap();
    assert!(text.ends_with("\r\n"), "MPS must end with CRLF");
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            assert!(
                idx > 0 && text.as_bytes()[idx - 1] == b'\r',
                "Bare LF found at byte offset {idx}"
            );
        }
    }

    // Required EC-Lab 11.61 header fields
    for required in [
        "EC-LAB SETTING FILE\r\n",
        "Number of linked techniques : 6\r\n",
        "EC-LAB for windows v11.61 (software)\r\n",
        "Internet server v11.61 (firmware)\r\n",
        "Command interpretor v11.61 (firmware)\r\n",
        "Filename : ",
        "Device : SP-50e\r\n",
        "Electrode connection : standard\r\n",
        "Potential control : Ewe\r\n",
        "Ewe ctrl range : min = -10.00 V, max = 10.00 V\r\n",
        "Safety Limits :\r\n",
        "\tDo not start on E overload\r\n",
        "Cycle Definition : Charge/Discharge alternance\r\n",
        "Turn to OCV between techniques\r\n",
        "Open Circuit Voltage\r\n",
        "00:00:30.0000",
        "dER/dt (mV/h)",
        "dtR (s)",
        "Cyclic Voltammetry\r\n",
        "Linear Sweep Voltammetry\r\n",
        "Galvanostatic Cycling with Potential Limitation\r\n",
        "Potentio Electrochemical Impedance Spectroscopy\r\n",
        "Galvano Electrochemical Impedance Spectroscopy\r\n",
        "Bandwidth",
    ] {
        assert!(
            text.contains(required),
            "Missing required EC-Lab 11.61 field: {required:?}"
        );
    }

    // Never emit 300-series-only bandwidths (8 or 9).
    for line in text.split("\r\n") {
        if line.starts_with("Bandwidth") {
            let vals: Vec<&str> = line
                .split_whitespace()
                .skip(1)
                .collect();
            assert!(!vals.is_empty());
            for v in vals {
                assert_eq!(v, "5", "SP-50e compatible bandwidth must be 5, got {v}");
            }
        }
        // Parameter lines (excluding the single indented Safety Limits line) must use spaces, never tabs.
        if line != "\tDo not start on E overload" {
            assert!(
                !line.contains('\t'),
                "Unexpected tab character in EC-Lab .mps line: {line:?}"
            );
        }
    }

    // Verify Unicode punctuation sanitized cleanly
    assert!(text.contains("->"));
    assert!(text.contains("uA"));
    assert!(text.contains("cm2"));

    // Verify parser round-trip
    let (count, specs) = parse_mps_sequence(&mps_path).unwrap();
    assert_eq!(count, 6);
    assert_eq!(specs.len(), 6);

    let mut meta = PhysicalMetadata::default();
    parse_mps_metadata(&mps_path, Some(4), &mut meta);
    let current = meta
        .applied_current_a
        .expect("GCD current parsed from 2-step .mps");
    assert!((current - 0.002).abs() < 1e-6);
}

#[test]
fn mps_generator_rejects_empty_sequence_and_normalizes_ocv() {
    let dir = tempfile::tempdir().unwrap();
    let empty_path = dir.path().join("empty.mps");
    let empty = make_seq("Empty", vec![]);
    assert!(generate_biologic_mps_for_device(&empty, 1, &empty_path, Some("SP-50e"), None).is_err());

    let ocv_path = dir.path().join("nested").join("dir").join("ocv_only.mps");
    let ocv = make_seq(
        "OCV Quick Check",
        vec![ExperimentStep::Ocv {
            duration_s: 10.0,
            sample_interval_s: 0.5,
            advanced: Default::default(),
        }],
    );
    generate_biologic_mps_for_device(&ocv, 1, &ocv_path, Some("SP-50e"), Some("11.61")).unwrap();
    let text = fs::read_to_string(&ocv_path).unwrap();
    assert!(text.contains("Number of linked techniques : 1\r\n"));
    assert!(text.contains("tR (h:m:s)          00:00:10.0000"));
    assert!(text.contains("dER/dt (mV/h)       0.0"));
    assert!(text.contains("record              Ewe"));
    assert!(text.contains("dER (mV)            0.00"));
    assert!(text.contains("dtR (s)             0.5000"));
    assert!(text.contains("E range min (V)     -10.000"));
    assert!(text.contains("E range max (V)     10.000"));
    assert!(!text.contains("\r\ntR (s)"));
}

#[test]
fn normalize_windows_com_path_strips_extended_prefixes_and_slashes() {
    assert_eq!(
        normalize_windows_com_path(Path::new(r"\\?\C:\Users\Lab\test.mps")).unwrap(),
        r"C:\Users\Lab\test.mps"
    );
    assert_eq!(
        normalize_windows_com_path(Path::new(r"\\?\UNC\server\share\test.mps")).unwrap(),
        r"\\server\share\test.mps"
    );
    assert_eq!(
        normalize_windows_com_path(Path::new("C:/Temp/ec/run.mpr")).unwrap(),
        r"C:\Temp\ec\run.mpr"
    );
    assert!(normalize_windows_com_path(Path::new("")).is_err());
    assert!(normalize_windows_com_path(Path::new("C:\\bad\npath.mps")).is_err());

    let rel = normalize_windows_com_path(Path::new("sub/file.mps")).unwrap();
    assert!(PathBuf::from(&rel).is_absolute());
}

#[test]
fn format_mps_duration_and_sanitize_ascii_edge_cases() {
    assert_eq!(format_mps_duration(0.0), "00:00:00.0000");
    assert_eq!(format_mps_duration(-5.0), "00:00:00.0000");
    assert_eq!(format_mps_duration(f64::NAN), "00:00:00.0000");
    assert_eq!(format_mps_duration(60.0), "00:01:00.0000");
    assert_eq!(format_mps_duration(3661.5), "01:01:01.5000");
    assert_eq!(format_mps_duration(59.99999), "00:01:00.0000");

    let cleaned = sanitize_mps_ascii("  CV–EIS → 10 µA\r\ncm² / cm³  ");
    assert_eq!(cleaned, "CV-EIS -> 10 uA cm2 / cm3");
    assert!(cleaned.is_ascii());
}

#[test]
fn olecom_status_code_and_stop_channel_outcome_logic() {
    // Explicit 1 in either retval or out_last must count as success (handles Delphi HResult(0) + out FunctionResult=1).
    assert_eq!(extract_olecom_status_code(Some(0), Some(1)), 1);
    assert_eq!(extract_olecom_status_code(Some(1), Some(0)), 1);
    assert_eq!(extract_olecom_status_code(Some(1), None), 1);
    assert_eq!(extract_olecom_status_code(None, Some(1)), 1);
    assert_eq!(extract_olecom_status_code(Some(0), Some(0)), 0);
    assert_eq!(extract_olecom_status_code(None, None), 0);

    // StopChannel returning 0 when channel is already stopped (0/4/5) must NOT be fatal.
    assert_eq!(
        classify_stop_channel_outcome(1, Some(1)),
        Ok(StopChannelOutcome::Stopped)
    );
    assert_eq!(
        classify_stop_channel_outcome(0, Some(0)),
        Ok(StopChannelOutcome::AlreadyStopped)
    );
    assert_eq!(
        classify_stop_channel_outcome(0, Some(4)),
        Ok(StopChannelOutcome::AlreadyStopped)
    );
    assert_eq!(
        classify_stop_channel_outcome(0, Some(5)),
        Ok(StopChannelOutcome::AlreadyStopped)
    );
    // StopChannel returning 0 while still Running (1) or unknown status IS an error.
    assert_eq!(classify_stop_channel_outcome(0, Some(1)), Err(0));
    assert_eq!(classify_stop_channel_outcome(0, Some(2)), Err(0));
    assert_eq!(classify_stop_channel_outcome(0, None), Err(0));
}

#[test]
fn source_tree_has_zero_unwraps_v1_6_5() {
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
