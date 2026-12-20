use electrochem_studio_lib::cli::{execute_cli_command, CliAnalysisModule, CliFormat, Commands};
use electrochem_studio_lib::ingest::biologic::write_synthetic_mpr;
use electrochem_studio_lib::ingest::load_dataset;
use std::fs;
use tempfile::tempdir;

#[test]
fn cli_convert_analyze_and_batch_end_to_end() {
    let dir = tempdir().unwrap();
    let in_dir = dir.path().join("raw");
    let out_dir = dir.path().join("batch_out");
    fs::create_dir_all(&in_dir).unwrap();

    // Generate synthetic GCD .mpr file inside raw/
    let mpr_path = in_dir.join("cell_gcd_C01.mpr");
    let mut rows = Vec::new();
    for k in 0..=100 {
        let f = k as f64 / 100.0;
        rows.push((0u8, vec![f * 50.0, f * 1.0, 2.0])); // charge at +2 mA
    }
    for k in 1..=100 {
        let f = k as f64 / 100.0;
        rows.push((0u8, vec![50.0 + f * 49.0, 0.96 * (1.0 - f), -2.0])); // discharge at -2 mA
    }
    write_synthetic_mpr(&mpr_path, true, 0x04, &[1, 4, 6, 8], &rows, &[]).unwrap();

    // 1. CLI `convert` -> FAIR flat HDF5
    let h5_out = dir.path().join("converted.h5");
    execute_cli_command(Commands::Convert {
        input: mpr_path.clone(),
        output: h5_out.clone(),
        format: CliFormat::H5,
        profile: None,
    })
    .unwrap();
    let reloaded = load_dataset(&h5_out, None).unwrap();
    assert_eq!(reloaded.row_count(), rows.len());

    // 2. CLI `analyze` -> GCD JSON report
    let json_out = dir.path().join("gcd_report.json");
    execute_cli_command(Commands::Analyze {
        inputs: vec![mpr_path.clone()],
        module: CliAnalysisModule::Gcd,
        output: Some(json_out.clone()),
        mass_mg: Some(2.0),
        area_cm2: Some(1.0),
        circuit: "randles_cpe_warburg".into(),
        rs_ohm: 0.0,
    })
    .unwrap();
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&json_out).unwrap()).unwrap();
    assert_eq!(report["cycles"].as_array().unwrap().len(), 1);

    // 3. CLI `batch` -> parallel directory export to Parquet
    execute_cli_command(Commands::Batch {
        input_dir: in_dir,
        output_dir: out_dir.clone(),
        format: CliFormat::Parquet,
    })
    .unwrap();
    assert!(out_dir.join("cell_gcd_C01.parquet").exists());
}
