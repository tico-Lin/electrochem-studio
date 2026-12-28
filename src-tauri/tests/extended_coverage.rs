use electrochem_studio_lib::analysis::cv_kinetics::{
    auto_pick_peaks, pick_peak_by_point, pick_peaks_by_box, pick_peaks_by_line, run_dunns_method,
    run_laviron, CvCurveInput,
};
use electrochem_studio_lib::analysis::transient::{
    analyze_ca_cp_ocv, analyze_pitt, CottrellParams,
};
use electrochem_studio_lib::analysis::FARADAY_C_MOL;
use electrochem_studio_lib::ingest::biologic::write_synthetic_mpr;
use electrochem_studio_lib::ingest::load_dataset;
use electrochem_studio_lib::ir::{ElectrochemDataset, Technique};
use std::f64::consts::PI;
use std::fs;
use tempfile::tempdir;

#[test]
fn cv_interactive_pickers_and_validity_guards() {
    let mut curves = Vec::new();
    for &sr in &[0.01f64, 0.05, 0.10] {
        let mut v = Vec::new();
        let mut i = Vec::new();
        // Deliberately shift peak potential strongly with scan rate to test polarization diagnostic
        let shift = 0.20 * (sr / 0.01).ln();
        for k in 0..=200 {
            let e = k as f64 / 200.0;
            v.push(e);
            let p1 = 0.01 * sr.sqrt() * (-((e - (0.30 + shift * 0.2)) / 0.04).powi(2)).exp();
            let p2 = 0.008 * sr.sqrt() * (-((e - (0.75 + shift * 0.2)) / 0.04).powi(2)).exp();
            i.push(0.002 * sr + p1 + p2);
        }
        for k in 1..=200 {
            let e = 1.0 - k as f64 / 200.0;
            v.push(e);
            let p1 = -0.01 * sr.sqrt() * (-((e - 0.25) / 0.04).powi(2)).exp();
            i.push(-0.002 * sr + p1);
        }
        curves.push(CvCurveInput {
            id: format!("cv_{sr}"),
            scan_rate_v_s: sr,
            cycle_number: None,
            potential_v: v,
            current_a: i,
        });
    }

    // Auto peak picking finds distinct groups A and B
    let auto_p = auto_pick_peaks(&curves, 0.08);
    assert!(auto_p.iter().any(|p| p.group == "A"));
    assert!(auto_p.iter().any(|p| p.group == "B"));

    // Point snap picker
    let snapped = pick_peak_by_point(&curves[0], 0.30, 0.001, "A").unwrap();
    assert!((snapped.potential_v - 0.30).abs() < 0.03);

    // Box ROI picker
    let boxed = pick_peaks_by_box(&curves, 0.20, 0.45, 0.0, 0.05, "A");
    assert_eq!(boxed.len(), curves.len());

    // Line intersection picker
    let lined = pick_peaks_by_line(&curves, 0.28, 0.0, 0.42, 0.005, "A");
    assert!(!lined.is_empty());

    // Dunn's method polarization guard triggers warning when peaks shift strongly
    let dunn = run_dunns_method(&curves, 100, 5).unwrap();
    assert!(
        dunn.diagnostics.iter().any(|d| {
            d.code == "diag.DUNN_LOW_R2_POLARIZATION" || d.code == "diag.DUNN_OVER_100_PCT"
        }),
        "Expected Dunn polarization/over-100% guard diagnostic, got {:?}",
        dunn.diagnostics
    );

    // Laviron delta_Ep <= 200/n mV validity guard
    let small_dep = vec![(0.01, 0.54, 0.46), (0.05, 0.56, 0.44)]; // dEp = 80, 120 mV <= 200 mV
    let lav = run_laviron(&small_dep, 1.0, 298.15).unwrap();
    assert!(!lav.delta_ep_valid);
    assert!(lav
        .diagnostics
        .iter()
        .any(|d| d.code == "diag.LAVIRON_DELTA_EP_BELOW_200MV"));
}

#[test]
fn pitt_cottrell_and_ocv_stability_accuracy() {
    // 1. Cottrell CA test: I(t) = n * F * A * C * sqrt(D / (pi * t))
    let n_e = 1.0;
    let area = 1.0;
    let conc = 1e-5; // 10 mM = 1e-5 mol/cm^3
    let true_d = 4.0e-6; // cm^2/s
    let coeff = n_e * FARADAY_C_MOL * area * conc * (true_d / PI).sqrt();

    let mut ds_ca = ElectrochemDataset::new("ca_test", "ca.mpt");
    ds_ca.metadata.technique = Technique::CA;
    for k in 1..=100 {
        let t = k as f64 * 0.1;
        ds_ca.time_s.push(t);
        ds_ca.e_we_v.push(0.5 + 1e-5 * t); // gentle drift: 36 mV/h (< 60 mV/h stable)
        ds_ca.current_a.push(coeff / t.sqrt());
    }
    let ca_res = analyze_ca_cp_ocv(
        &ds_ca,
        &CottrellParams {
            n_electrons: n_e,
            electrode_area_cm2: area,
            concentration_mol_cm3: conc,
        },
    )
    .unwrap();
    let d_est = ca_res.cottrell_d_cm2_s.unwrap();
    assert!(((d_est - true_d) / true_d).abs() < 1e-4);
    assert!(ca_res.ocv_is_stable);
    assert!(ca_res.total_charge_c > 0.0);

    // 2. PITT long-time exponential decay: I(t) = I0 * exp(-pi^2 * D * t / (4 * L^2))
    let l_cm = 1e-3;
    let true_pitt_d = 1.2e-10;
    let decay = (PI * PI * true_pitt_d) / (4.0 * l_cm * l_cm);
    let mut ds_pitt = ElectrochemDataset::new("pitt_test", "pitt.mpt");
    for k in 0..100 {
        let t = k as f64 * 50.0;
        ds_pitt.time_s.push(t);
        ds_pitt.e_we_v.push(3.8);
        ds_pitt.current_a.push(1e-3 * (-decay * t).exp());
    }
    let pitt_res = analyze_pitt(&ds_pitt, l_cm).unwrap();
    assert!(((pitt_res.d_chem_cm2_s - true_pitt_d) / true_pitt_d).abs() < 1e-4);
}

#[test]
fn remaining_vendors_and_multitechnique_mps_pairing() {
    let dir = tempdir().unwrap();

    // Multi-technique .mps auto-pairing: <base>_01_OCV_C01.mpr & <base>_02_CV_C01.mpr -> <base>.mps
    let mps = dir.path().join("cellA.mps");
    let mpr1 = dir.path().join("cellA_01_OCV_C01.mpr");
    let mpr2 = dir.path().join("cellA_02_CV_C01.mpr");
    fs::write(
        &mps,
        "EC-LAB SETTING FILE\nCharacteristic mass : 0.003 g\nTechnique : 1\nOpen Circuit Voltage\nTechnique : 2\nCyclic Voltammetry\ndE/dt : 15.0 mV/s\n",
    )
    .unwrap();
    write_synthetic_mpr(&mpr1, false, 0x0B, &[4, 6], &[(0, vec![0.0, 3.2]), (0, vec![1.0, 3.21])], &[]).unwrap();
    write_synthetic_mpr(&mpr2, false, 0x06, &[4, 6, 8], &[(0, vec![0.0, 0.1, 1.0]), (0, vec![1.0, 0.2, 2.0])], &[]).unwrap();

    let ds2 = load_dataset(&mpr2, None).unwrap();
    assert_eq!(ds2.linked_files.len(), 2);
    assert!((ds2.metadata.scan_rate_v_s.unwrap() - 0.015).abs() < 1e-9);

    // CHI ASCII .txt
    let chi = dir.path().join("chi_cv.txt");
    fs::write(
        &chi,
        "Cyclic Voltammetry\nInit E (V) = 0\nScan Rate (V/s) = 0.05\nPotential/V, Current/A\n0.0, 1.0e-4\n0.5, 5.0e-4\n",
    )
    .unwrap();
    let ds_chi = load_dataset(&chi, None).unwrap();
    assert_eq!(ds_chi.metadata.instrument, "CH Instruments");
    assert_eq!(ds_chi.row_count(), 2);

    // Ivium .idf
    let idf = dir.path().join("ivium_cv.idf");
    fs::write(
        &idf,
        "Scanrate\n50\nprimary_data\n3\n2\n0.0 0.001 0.1\n1.0 0.002 0.2\n",
    )
    .unwrap();
    let ds_idf = load_dataset(&idf, None).unwrap();
    assert_eq!(ds_idf.metadata.instrument, "Ivium Technologies");
    assert_eq!(ds_idf.row_count(), 2);

    // Zahner .ism ASCII
    let ism = dir.path().join("zahner.ism");
    fs::write(
        &ism,
        "Freq/Hz\tRe(Z)/Ohm\tIm(Z)/Ohm\n1000\t12.0\t-5.0\n100\t22.0\t-14.0\n",
    )
    .unwrap();
    let ds_ism = load_dataset(&ism, None).unwrap();
    assert_eq!(ds_ism.metadata.instrument, "Zahner-Elektrik");
    assert_eq!(ds_ism.row_count(), 2);

    // Autolab .nox XML
    let nox = dir.path().join("autolab.nox");
    fs::write(
        &nox,
        r#"<Nova><Signal name="Time (s)"><Values>0.0, 1.0</Values></Signal><Signal name="Potential (V)"><Values>0.1, 0.2</Values></Signal><Signal name="Current (A)"><Values>0.01, 0.02</Values></Signal></Nova>"#,
    )
    .unwrap();
    let ds_nox = load_dataset(&nox, None).unwrap();
    assert_eq!(ds_nox.metadata.instrument, "Metrohm Autolab (NOVA)");
    assert_eq!(ds_nox.row_count(), 2);

    // Landt .txt
    let landt = dir.path().join("landt_cycle.txt");
    fs::write(
        &landt,
        "Record\tTestTime/s\tCurrent/mA\tVoltage/V\tCapacity/mAh\n1\t0\t10\t3.2\t0.0\n2\t10\t10\t3.4\t0.027\n",
    )
    .unwrap();
    let ds_landt = load_dataset(&landt, None).unwrap();
    assert_eq!(ds_landt.metadata.instrument, "Landt Instruments");
    assert_eq!(ds_landt.row_count(), 2);
}
