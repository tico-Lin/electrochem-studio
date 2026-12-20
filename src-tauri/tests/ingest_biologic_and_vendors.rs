use electrochem_studio_lib::ingest::biologic::{
    write_synthetic_mpr, BioDtype, MprMmapHandle,
};
use electrochem_studio_lib::ingest::generic_text::CustomImportProfile;
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::ir::Technique;
use std::collections::BTreeMap;
use std::fs;
use tempfile::tempdir;

#[test]
fn mpr_32bit_and_64bit_roundtrip_bit_exact() {
    let dir = tempdir().unwrap();

    // Known test rows: (flags, [time/s (f64), Ewe/V (f32), I/mA (f32), Unknown_Col_999 (f32)])
    // flags: mode=2 (bits 0..1), ox/red=1 (bit 2 => 0x04), error=0, Ns_change=1 (bit 5 => 0x20) -> 0x26
    let rows: Vec<(u8, Vec<f64>)> = (0..64)
        .map(|k| {
            let t = k as f64 * 0.25;
            let e = -0.5f32 as f64 + (k as f32 * 0.02f32) as f64;
            let i_ma = (1.5f32 * ((k as f32) * 0.1f32).sin()) as f64;
            let unk = (100.0f32 + k as f32) as f64;
            let flag = if k % 2 == 0 { 0x26u8 } else { 0x01u8 };
            (flag, vec![t, e, i_ma, unk])
        })
        .collect();

    for use_64bit in [false, true] {
        let mpr_path = dir.path().join(if use_64bit {
            "sample_64bit_C01.mpr"
        } else {
            "sample_32bit_C01.mpr"
        });

        // Column IDs: 1=mode, 2=ox/red, 31=Ns changes (flags), 4=time/s, 6=Ewe/V, 8=I/mA
        let col_ids: Vec<u16> = vec![1, 2, 31, 4, 6, 8];
        let unknown_spec = if use_64bit {
            vec![(999u16, BioDtype::F32)]
        } else {
            vec![(249u16, BioDtype::F32)]
        };

        write_synthetic_mpr(&mpr_path, use_64bit, 0x06, &col_ids, &rows, &unknown_spec).unwrap();

        // Create matching .mps file to verify auto-pairing
        let mps_path = dir.path().join(if use_64bit {
            "sample_64bit.mps"
        } else {
            "sample_32bit.mps"
        });
        fs::write(
            &mps_path,
            "EC-LAB SETTING FILE\nElectrode surface area : 2.5 cm2\nTechnique : 1\nCyclic Voltammetry\ndE/dt : 20.0 mV/s\n",
        )
        .unwrap();

        let ds = load_dataset(&mpr_path, None).unwrap();
        assert_eq!(ds.row_count(), rows.len());
        assert_eq!(ds.metadata.technique, Technique::CV);
        assert!(ds.paired_mps_path.is_some());
        assert!((ds.metadata.electrode_area_cm2.unwrap() - 2.5).abs() < 1e-6);
        assert!((ds.metadata.scan_rate_v_s.unwrap() - 0.02).abs() < 1e-9);

        // Verify bit-exact recovery of time (f64), Ewe (f32), I (f32 -> A), flags, and Rosetta unknown col
        let mode_col = ds.extra_columns.get("mode").unwrap();
        let oxred_col = ds.extra_columns.get("ox/red").unwrap();
        let ns_col = ds.extra_columns.get("Ns changes").unwrap();
        let unk_key = if use_64bit {
            "Unknown_Col_999"
        } else {
            "Unknown_Col_249"
        };
        let unk_col = ds.extra_columns.get(unk_key).unwrap();

        for (k, (flag, vals)) in rows.iter().enumerate() {
            assert_eq!(ds.time_s[k].to_bits(), vals[0].to_bits());
            assert_eq!((ds.e_we_v[k] as f32).to_bits(), (vals[1] as f32).to_bits());
            assert!(
                (ds.current_a[k] - (vals[2] as f32 as f64 * 1e-3)).abs() < 1e-12,
                "current mismatch at row {k}"
            );
            assert_eq!(mode_col[k] as u8, flag & 0x03);
            assert_eq!(oxred_col[k] as u8, (flag & 0x04) >> 2);
            assert_eq!(ns_col[k] as u8, (flag & 0x20) >> 5);
            assert_eq!((unk_col[k] as f32).to_bits(), (vals[3] as f32).to_bits());
        }

        // Also test zero-copy mmap handle streaming preview directly
        let handle = MprMmapHandle::open(&mpr_path).unwrap();
        let prev = handle.stream_lttb_preview("e_we_v", "current_a", 32).unwrap();
        assert_eq!(prev.original_count, rows.len());
        assert!(prev.rendered_count <= 36);
    }
}

#[test]
fn multi_vendor_and_custom_profile_ingestion() {
    let dir = tempdir().unwrap();

    // 1. Gamry .dta
    let gamry = dir.path().join("gamry_cv.dta");
    fs::write(
        &gamry,
        "EXPLAIN\nTAG\tCV\nAREA\tQUANT\t1.5\nSCANRATE\tQUANT\t50\nCURVE\tTABLE\n\tPt\tT\tVf\tIm\n\t#\ts\tV\tA\n\t0\t0.0\t0.1\t0.001\n\t1\t0.1\t0.2\t0.002\n\t2\t0.2\t0.3\t0.003\n",
    )
    .unwrap();
    let ds_g = load_dataset(&gamry, None).unwrap();
    assert_eq!(ds_g.metadata.technique, Technique::CV);
    assert_eq!(ds_g.row_count(), 3);
    assert!((ds_g.metadata.electrode_area_cm2.unwrap() - 1.5).abs() < 1e-9);
    assert!((ds_g.metadata.scan_rate_v_s.unwrap() - 0.05).abs() < 1e-9);

    // 2. ZView .z
    let zview = dir.path().join("eis_test.z");
    fs::write(
        &zview,
        "ZPlot2 Data File: Version 3.5\nEnd Comments\n1000.0\t0.01\t0\t1.0\t10.5\t-4.2\t0\t0\t0\n100.0\t0.01\t0\t2.0\t25.0\t-18.3\t0\t0\t0\n",
    )
    .unwrap();
    let ds_z = load_dataset(&zview, None).unwrap();
    assert_eq!(ds_z.metadata.technique, Technique::PEIS);
    assert_eq!(ds_z.freq_hz.as_ref().unwrap(), &[1000.0, 100.0]);
    assert_eq!(ds_z.z_re_ohm.as_ref().unwrap(), &[10.5, 25.0]);
    assert_eq!(ds_z.z_im_ohm.as_ref().unwrap(), &[-4.2, -18.3]);

    // 3. PalmSens .pssession JSON
    let ps = dir.path().join("palm.pssession");
    fs::write(
        &ps,
        r#"{"Measurements":[{"Title":"Cyclic Voltammetry","DataSet":{"Values":[
            {"Description":"Time","Unit":{"Type":"s"},"DataValues":[{"V":0.0},{"V":1.0}]},
            {"Description":"Potential","Unit":{"Type":"V"},"DataValues":[{"V":0.2},{"V":0.4}]},
            {"Description":"Current","Unit":{"Type":"uA"},"DataValues":[{"V":100.0},{"V":250.0}]}
        ]}}]}"#,
    )
    .unwrap();
    let ds_ps = load_dataset(&ps, None).unwrap();
    assert_eq!(ds_ps.row_count(), 2);
    assert!((ds_ps.current_a[1] - 250e-6).abs() < 1e-12);

    // 4. European comma-decimal TSV + Custom YAML import profile
    let eu = dir.path().join("eu_custom.txt");
    fs::write(
        &eu,
        "# Instrument: CustomBench\nidx;sec;mV;uA\n1;0,0;100,0;50,0\n2;0,5;200,5;120,0\n",
    )
    .unwrap();
    let mut col_map = BTreeMap::new();
    col_map.insert("time_s".into(), "sec".into());
    col_map.insert("e_we_v".into(), "mV".into());
    col_map.insert("current_a".into(), "uA".into());
    let mut scales = BTreeMap::new();
    scales.insert("e_we_v".into(), 1e-3);
    scales.insert("current_a".into(), 1e-6);

    let prof = CustomImportProfile {
        profile_name: "EU_Custom".into(),
        delimiter: Some(";".into()),
        decimal_separator: Some(','),
        encoding: Some("utf-8".into()),
        skip_lines: Some(1),
        has_header: true,
        hdf5_group_path: None,
        column_mapping: col_map,
        unit_scales: scales,
        technique_override: Some(Technique::LSV),
        active_mass_g: Some(0.002),
        electrode_area_cm2: Some(1.0),
        scan_rate_v_s: Some(0.01),
    };
    // Verify YAML preset round-trip
    let yaml = prof.to_yaml().unwrap();
    let prof_rt = CustomImportProfile::from_yaml(&yaml).unwrap();
    let ds_eu = load_dataset(&eu, Some(&prof_rt)).unwrap();
    assert_eq!(ds_eu.row_count(), 2);
    assert!((ds_eu.e_we_v[1] - 0.2005).abs() < 1e-9);
    assert!((ds_eu.current_a[1] - 120e-6).abs() < 1e-12);
}
