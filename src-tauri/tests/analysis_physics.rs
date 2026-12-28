use electrochem_studio_lib::analysis::cv_kinetics::{
    fit_pre_onset_baseline, run_dunns_method, run_ecsa, run_kinetics_analysis, run_laviron,
    run_nicholson, run_trasatti, CvCurveInput, CvPeak, KineticsParams, PeakPolarity,
};
use electrochem_studio_lib::analysis::eis::{
    fit_equivalent_circuit, parse_circuit, run_drt, run_lin_kk, run_mott_schottky,
    MottSchottkyParams,
};
use electrochem_studio_lib::analysis::gcd_battery::{analyze_gcd, GcdParams, IrDropMode};
use electrochem_studio_lib::analysis::lsv_tafel::{analyze_lsv_tafel, LsvTafelParams};
use electrochem_studio_lib::analysis::transient::{analyze_gitt, GittParams};
use electrochem_studio_lib::analysis::{
    BOLTZMANN_J_K, ELEMENTARY_CHARGE_C, FARADAY_C_MOL, GAS_CONST_J_MOL_K, VACUUM_PERMITTIVITY_F_M,
};
use electrochem_studio_lib::ir::{ElectrochemDataset, Technique};
use std::f64::consts::PI;

fn rel_err(actual: f64, expected: f64) -> f64 {
    ((actual - expected) / expected.abs().max(1e-30)).abs()
}

/// 1. Synthetic CV dataset with known k1, k2, b, D, alpha, k0 -> recover all within < 0.1% error.
#[test]
fn cv_kinetics_recovers_dunn_b_randles_laviron_within_0_1_pct() {
    // A. Dunn's Method exact recovery: i(V, v) = k1(V) * v + k2(V) * v^(1/2)
    let true_k1 = 0.025; // F
    let true_k2 = 0.004; // A * s^(1/2) / V^(1/2)
    let scan_rates: [f64; 5] = [0.005, 0.01, 0.02, 0.05, 0.10];

    let mut dunn_curves = Vec::new();
    for &sr in &scan_rates {
        let mut v = Vec::new();
        let mut i = Vec::new();
        let n = 200usize;
        for k in 0..=n {
            let e = k as f64 / n as f64;
            v.push(e);
            i.push(true_k1 * sr + true_k2 * sr.sqrt());
        }
        for k in 1..=n {
            let e = 1.0 - k as f64 / n as f64;
            v.push(e);
            i.push(-(true_k1 * sr + true_k2 * sr.sqrt()));
        }
        dunn_curves.push(CvCurveInput {
            id: format!("cv_{sr}"),
            scan_rate_v_s: sr,
            cycle_number: None,
            potential_v: v,
            current_a: i,
        });
    }

    let dunn = run_dunns_method(&dunn_curves, 100, 0).unwrap();
    let mid = dunn.k1_anodic.len() / 2;
    assert!(
        rel_err(dunn.k1_anodic[mid], true_k1) < 1e-3,
        "k1 err: {}",
        dunn.k1_anodic[mid]
    );
    assert!(
        rel_err(dunn.k2_anodic[mid], true_k2) < 1e-3,
        "k2 err: {}",
        dunn.k2_anodic[mid]
    );
    for contrib in &dunn.contributions {
        let sr = contrib.scan_rate_v_s;
        let expected_cap_pct = (true_k1 * sr / (true_k1 * sr + true_k2 * sr.sqrt())) * 100.0;
        assert!(
            rel_err(contrib.capacitive_pct, expected_cap_pct) < 1e-3,
            "cap% err: got {}, expected {}",
            contrib.capacitive_pct,
            expected_cap_pct
        );
    }

    // B. True Pre-Onset Linear Baseline Subtraction
    // Capacitive foot I_base(V) = 0.002 * V + 0.001 + Gaussian redox peak of height 0.010 A at V = 0.6 V
    let vb: Vec<f64> = (0..=400).map(|k| k as f64 / 400.0).collect();
    let ib: Vec<f64> = vb
        .iter()
        .map(|&e| 0.002 * e + 0.001 + 0.010 * (-((e - 0.60) / 0.035).powi(2)).exp())
        .collect();
    let peak_idx = vb
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - 0.60).abs().total_cmp(&(b.1 - 0.60).abs()))
        .unwrap()
        .0;
    let (_, _, base_at_p, corr_ip) =
        fit_pre_onset_baseline(&vb, &ib, vb[peak_idx], ib[peak_idx], PeakPolarity::Anodic, 0.25);
    assert!(rel_err(base_at_p, 0.002 * 0.60 + 0.001) < 5e-3);
    assert!(rel_err(corr_ip, 0.010) < 5e-3);

    // C. b-value & Randles-Sevcik exact D recovery
    let n_e = 1.0;
    let temp_k = 298.15;
    let area_cm2 = 1.2;
    let conc_mol_cm3 = 5e-6; // 5 mM
    let true_d_cm2_s = 6.5e-6;
    let true_b = 0.5;
    let rs_coeff = 0.4463
        * n_e
        * FARADAY_C_MOL
        * area_cm2
        * conc_mol_cm3
        * (n_e * FARADAY_C_MOL * true_d_cm2_s / (GAS_CONST_J_MOL_K * temp_k)).sqrt();

    let peaks: Vec<CvPeak> = scan_rates
        .iter()
        .map(|&sr| {
            let ip = rs_coeff * sr.powf(true_b);
            CvPeak {
                curve_id: format!("rs_{sr}"),
                scan_rate_v_s: sr,
                cycle_number: None,
                group: "A".into(),
                polarity: PeakPolarity::Anodic,
                potential_v: 0.45,
                raw_current_a: ip,
                baseline_current_a: 0.0,
                corrected_current_a: ip,
                baseline_slope: 0.0,
                baseline_intercept: 0.0,
            }
        })
        .collect();

    let kin = run_kinetics_analysis(
        &peaks,
        &KineticsParams {
            n_electrons: n_e,
            temperature_k: temp_k,
            electrode_area_cm2: area_cm2,
            concentration_mol_cm3: conc_mol_cm3,
            diffusion_coeff_cm2_s: None,
            use_baseline_corrected: true,
        },
    )
    .unwrap();
    let b_fit = kin[0].b_anodic.as_ref().unwrap();
    let rs_fit = kin[0].randles_anodic.as_ref().unwrap();
    assert!(rel_err(b_fit.b, true_b) < 1e-4);
    assert!(
        rel_err(rs_fit.diffusion_coeff_cm2_s, true_d_cm2_s) < 1e-3,
        "D err: got {}, expected {}",
        rs_fit.diffusion_coeff_cm2_s,
        true_d_cm2_s
    );

    // D. Laviron exact alpha and k0 recovery (with delta_Ep > 200 mV validity check)
    let true_alpha = 0.42;
    let true_k0 = 0.15; // s^-1
    let true_e0 = 0.35; // V
    let rt_nf = (GAS_CONST_J_MOL_K * temp_k) / (n_e * FARADAY_C_MOL);
    let lav_rates = [0.2, 0.5, 1.0, 2.0, 5.0];
    let lav_pairs: Vec<(f64, f64, f64)> = lav_rates
        .iter()
        .map(|&v| {
            let epa = true_e0 + (rt_nf / (1.0 - true_alpha)) * ((1.0 - true_alpha) * v / (rt_nf * true_k0)).ln();
            let epc = true_e0 - (rt_nf / true_alpha) * (true_alpha * v / (rt_nf * true_k0)).ln();
            (v, epa, epc)
        })
        .collect();
    let lav = run_laviron(&lav_pairs, n_e, temp_k).unwrap();
    assert!(lav.delta_ep_valid);
    assert!(rel_err(lav.alpha_a, true_alpha) < 1e-4);
    assert!(rel_err(lav.alpha_c, true_alpha) < 1e-4);
    assert!(rel_err(lav.k0_s_inv, true_k0) < 1e-4);
    assert!(rel_err(lav.e0_formal_v, true_e0) < 1e-4);

    // E. Nicholson quasi-reversible & Trasatti & ECSA sanity checks
    let nich_pairs = vec![
        (0.01, 0.35 + 0.042, 0.35 - 0.042), // dEp = 84 mV -> psi = 1.0
        (0.04, 0.35 + 0.0525, 0.35 - 0.0525), // dEp = 105 mV -> psi = 0.5
        (0.16, 0.35 + 0.0705, 0.35 - 0.0705), // dEp = 141 mV -> psi = 0.25
    ];
    let nich = run_nicholson(&nich_pairs, 1.0, 298.15, 1e-5).unwrap();
    assert!(nich.r_squared > 0.999);
    assert!(nich.k0_cm_s > 0.0);

    let trasatti = run_trasatti(&dunn_curves).unwrap();
    assert!(trasatti.q_total_c > trasatti.q_outer_c);
    let ecsa = run_ecsa(&dunn_curves, Some(0.5), 1.0, 40e-6).unwrap();
    assert!(ecsa.c_dl_f > 0.0);
}

// Synthetic GCD dataset (both linear triangular AND nonlinear plateau + known IR drop)
// recovers linear Cm, EN IEC 62391-1 integral Cm, CE, and IR drop within < 0.1% error.
#[test]
fn gcd_recovers_linear_and_iec_capacitance_ce_and_ir_drop_within_0_1_pct() {
    let mass_g = 2.0e-3; // 2 mg
    let i_app = 2.0e-3; // 2 mA -> 1 A/g
    let true_ir = 0.05; // 50 mV IR drop
    let v_peak = 1.0;
    let v_after_ir = v_peak - true_ir; // 0.95 V
    let dt_chg = 100.0;
    let dt_dis = 96.0; // true CE = 96.0%

    // Case A: Ideal Linear Triangular GCD with known IR drop
    let mut ds_lin = ElectrochemDataset::new("gcd_lin", "gcd_lin.mpr");
    ds_lin.metadata.technique = Technique::GCD;
    let mut t = 0.0;
    for k in 0..=200 {
        let f = k as f64 / 200.0;
        ds_lin.time_s.push(t);
        ds_lin.e_we_v.push(v_peak * f);
        ds_lin.current_a.push(i_app);
        t += dt_chg / 200.0;
    }
    for k in 1..=200 {
        let f = k as f64 / 200.0;
        let t_dis = dt_chg + f * dt_dis;
        ds_lin.time_s.push(t_dis);
        ds_lin.e_we_v.push(v_after_ir * (1.0 - f));
        ds_lin.current_a.push(-i_app);
    }

    let res_lin = analyze_gcd(
        &ds_lin,
        &GcdParams {
            active_mass_g: mass_g,
            electrode_area_cm2: 1.0,
            applied_current_a: Some(i_app),
            ir_drop_mode: IrDropMode::Auto,
            dqdv_smooth_window: 11,
            dqdv_poly_order: 3,
            ..Default::default()
        },
    )
    .unwrap();
    let c1 = &res_lin.cycles[0];
    let expected_c_lin = (i_app * dt_dis) / (mass_g * v_after_ir);
    assert!(rel_err(c1.ir_drop_v, true_ir) < 1e-3, "IR drop: {}", c1.ir_drop_v);
    assert!(
        rel_err(
            c1.ir_fit_slope * ds_lin.time_s[c1.peak_idx] + c1.ir_fit_intercept,
            c1.v_extrap_v
        ) < 1e-6
    );
    assert!(rel_err(c1.c_mass_linear_f_g, expected_c_lin) < 1e-3);
    assert!(rel_err(c1.c_mass_iec_f_g, expected_c_lin) < 1e-3);
    assert!(rel_err(c1.coulombic_efficiency_pct, 96.0) < 1e-3);

    // Case B: Nonlinear Battery/Pseudocapacitor Plateau Discharge with known IR drop:
    // Segment 1 (f in [0, 0.2]): linear onset from 0.95 V to 0.65 V (exact linear IR extrapolation zone)
    // Segment 2 (f in [0.2, 0.8]): voltage plateau from 0.65 V to 0.55 V (strong dQ/dV peak at ~0.60 V)
    // Segment 3 (f in [0.8, 1.0]): tail drop from 0.55 V to 0.00 V
    // Exact analytical integral ∫_0^1 V(f) df = 0.2*(0.95+0.65)/2 + 0.6*(0.65+0.55)/2 + 0.2*(0.55+0.0)/2
    //                                        = 0.16 + 0.36 + 0.055 = 0.575 V
    let mut ds_nl = ElectrochemDataset::new("gcd_nl", "gcd_nl.mpr");
    ds_nl.metadata.technique = Technique::GCD;
    for k in 0..=200 {
        let f = k as f64 / 200.0;
        ds_nl.time_s.push(f * dt_chg);
        ds_nl.e_we_v.push(v_peak * f);
        ds_nl.current_a.push(i_app);
    }
    let plateau_v = |f: f64| -> f64 {
        if f <= 0.2 {
            v_after_ir - (v_after_ir - 0.65) * (f / 0.2)
        } else if f <= 0.8 {
            0.65 - 0.10 * ((f - 0.2) / 0.6)
        } else {
            0.55 * (1.0 - (f - 0.8) / 0.2)
        }
    };
    for k in 1..=200 {
        let f = k as f64 / 200.0;
        ds_nl.time_s.push(dt_chg + f * dt_dis);
        ds_nl.e_we_v.push(plateau_v(f));
        ds_nl.current_a.push(-i_app);
    }
    let res_nl = analyze_gcd(
        &ds_nl,
        &GcdParams {
            active_mass_g: mass_g,
            electrode_area_cm2: 1.0,
            applied_current_a: Some(i_app),
            ir_drop_mode: IrDropMode::Auto,
            dqdv_smooth_window: 11,
            dqdv_poly_order: 3,
            ..Default::default()
        },
    )
    .unwrap();
    let c_nl = &res_nl.cycles[0];
    let exact_int_v_dt = 0.575 * dt_dis;
    let expected_c_iec = (2.0 * i_app * exact_int_v_dt) / (mass_g * v_after_ir * v_after_ir);
    assert!(
        rel_err(c_nl.c_mass_linear_f_g, expected_c_lin) < 1e-3,
        "Linear C_m got {}, expected {}",
        c_nl.c_mass_linear_f_g,
        expected_c_lin
    );
    assert!(
        rel_err(c_nl.c_mass_iec_f_g, expected_c_iec) < 1e-3,
        "IEC C_m got {}, expected {}",
        c_nl.c_mass_iec_f_g,
        expected_c_iec
    );
    assert!(rel_err(c_nl.ir_drop_v, true_ir) < 1e-3);
    assert!(rel_err(c_nl.coulombic_efficiency_pct, 96.0) < 1e-3);
    assert!(!res_nl.dqdv_curves.is_empty());
    assert!(!res_nl.plateau_curves.is_empty());

    // Case C: Multi-cycle activation period -> verify RetentionBaseMode (Cycle1 vs MaxFirst5 vs CustomCycle)
    // and single-cycle IR profile extraction
    let mut ds_act = ElectrochemDataset::new("gcd_act", "gcd_act.mpr");
    ds_act.metadata.technique = Technique::GCD;
    let durations = [80.0, 95.0, 100.0, 90.0, 85.0, 75.0]; // peaks at cycle 3 (100 s)
    let mut t_cur = 0.0;
    for (ci, &dur) in durations.iter().enumerate() {
        let step = dur / 40.0;
        let k_start = if ci == 0 { 0 } else { 1 };
        for k in k_start..=40 {
            if k > 0 {
                t_cur += step;
            }
            let f = k as f64 / 40.0;
            ds_act.time_s.push(t_cur);
            ds_act.e_we_v.push(v_peak * f);
            ds_act.current_a.push(i_app);
        }
        for k in 1..=40 {
            t_cur += step;
            let f = k as f64 / 40.0;
            ds_act.time_s.push(t_cur);
            ds_act.e_we_v.push(v_after_ir * (1.0 - f));
            ds_act.current_a.push(-i_app);
        }
    }
    let res_max5 = analyze_gcd(
        &ds_act,
        &GcdParams {
            active_mass_g: mass_g,
            applied_current_a: Some(i_app),
            retention_base_mode: electrochem_studio_lib::analysis::gcd_battery::RetentionBaseMode::MaxFirst5,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res_max5.retention_base_cycle, 3);
    assert!((res_max5.cycles[2].retention_pct - 100.0).abs() < 1e-6);
    assert!((res_max5.cycles[5].retention_pct - 75.0).abs() < 0.5);

    let res_c1 = analyze_gcd(
        &ds_act,
        &GcdParams {
            active_mass_g: mass_g,
            applied_current_a: Some(i_app),
            retention_base_mode: electrochem_studio_lib::analysis::gcd_battery::RetentionBaseMode::Cycle1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res_c1.retention_base_cycle, 1);
    assert!((res_c1.cycles[0].retention_pct - 100.0).abs() < 1e-6);
    assert!(res_c1.cycles[2].retention_pct > 120.0);

    let res_custom = analyze_gcd(
        &ds_act,
        &GcdParams {
            active_mass_g: mass_g,
            applied_current_a: Some(i_app),
            retention_base_mode: electrochem_studio_lib::analysis::gcd_battery::RetentionBaseMode::CustomCycle,
            retention_custom_cycle: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res_custom.retention_base_cycle, 4);
    assert!((res_custom.cycles[3].retention_pct - 100.0).abs() < 1e-6);

    let ir_prof = electrochem_studio_lib::analysis::gcd_battery::extract_gcd_cycle_ir_profile(
        &ds_act,
        &res_max5.cycles[2],
    )
    .unwrap();
    assert_eq!(ir_prof.cycle, 3);
    assert!(!ir_prof.time_s.is_empty());
    assert!((ir_prof.ir_fit_slope * ir_prof.t_peak_s + ir_prof.ir_fit_intercept - ir_prof.v_extrap_v).abs() < 1e-6);
}

// Synthetic EIS Randles + CPE + Warburg passes Lin-KK (< 1% residual)
// and recovers Rs, Rct, Q, n, sigma within < 1% error; plus DRT & Mott-Schottky.
#[test]
fn eis_linkk_cnls_drt_and_mott_schottky_accuracy() {
    let circuit = parse_circuit("R0-p(Q1,R1-W1)").unwrap();
    // [R0=10.0, Q1=5e-5, n1=0.86, R1=50.0, W1_sigma=15.0]
    let truth = [10.0, 5.0e-5, 0.86, 50.0, 15.0];
    let n_f = 60usize;
    let mut freq = Vec::with_capacity(n_f);
    let mut zr = Vec::with_capacity(n_f);
    let mut zi = Vec::with_capacity(n_f);
    for k in 0..n_f {
        let f = 10f64.powf(5.0 - 7.0 * (k as f64 / (n_f - 1) as f64)); // 100 kHz -> 0.01 Hz
        let z = circuit.eval_impedance(2.0 * PI * f, &truth);
        freq.push(f);
        zr.push(z.re);
        zi.push(z.im);
    }

    // Lin-KK check: < 1% residual
    let kk = run_lin_kk(&freq, &zr, &zi, None, 1e-8).unwrap();
    assert!(kk.is_valid, "Lin-KK failed: rms_re={}, rms_im={}", kk.rms_re_pct, kk.rms_im_pct);
    assert!(kk.rms_re_pct < 1.0);
    assert!(kk.rms_im_pct < 1.0);

    // Equivalent Circuit CNLS fit (NO initial guess supplied!) -> recover all params < 1%
    let fit = fit_equivalent_circuit("R0-p(Q1,R1-W1)", &freq, &zr, &zi, None).unwrap();
    assert!(fit.converged);
    for (p, &expected) in fit.parameters.iter().zip(truth.iter()) {
        assert!(
            rel_err(p.value, expected) < 0.01,
            "Param {} mismatch: got {}, expected {} (rel err = {:.4})",
            p.name,
            p.value,
            expected,
            rel_err(p.value, expected)
        );
    }

    // DRT separation of two distinct RC semicircles (tau1 = 1e-3 s, tau2 = 0.2 s)
    let dual = parse_circuit("R0-p(C1,R1)-p(C2,R2)").unwrap();
    let dual_p = [5.0, 2.0e-5, 50.0, 2.5e-3, 80.0]; // tau1 = 1 ms, tau2 = 200 ms
    let mut zr2 = Vec::with_capacity(n_f);
    let mut zi2 = Vec::with_capacity(n_f);
    for &f in &freq {
        let z = dual.eval_impedance(2.0 * PI * f, &dual_p);
        zr2.push(z.re);
        zi2.push(z.im);
    }
    let drt = run_drt(&freq, &zr2, &zi2, 80, 1e-2).unwrap();
    assert!(
        drt.peaks.len() >= 2,
        "Expected DRT to resolve >=2 peaks, got {}",
        drt.peaks.len()
    );

    // Mott-Schottky exact E_fb and N_D recovery
    let eps_r = 12.0;
    let true_nd_cm3 = 2.0e17;
    let true_nd_m3 = true_nd_cm3 * 1e6;
    let true_efb = -0.35;
    let temp_k = 298.15;
    let f_ms = 1000.0;
    let kt_e = (BOLTZMANN_J_K * temp_k) / ELEMENTARY_CHARGE_C;
    let slope_si = 2.0 / (eps_r * VACUUM_PERMITTIVITY_F_M * ELEMENTARY_CHARGE_C * true_nd_m3);
    let slope_cm4 = slope_si * 1e8;

    let mut ms_v = Vec::new();
    let mut ms_zim = Vec::new();
    for k in 0..30 {
        let e = -0.1 + k as f64 * 0.04;
        let inv_c2 = slope_cm4 * (e - true_efb - kt_e);
        let c_f = 1.0 / inv_c2.sqrt(); // area = 1 cm^2
        let zim = -1.0 / (2.0 * PI * f_ms * c_f);
        ms_v.push(e);
        ms_zim.push(zim);
    }
    let ms = run_mott_schottky(
        &ms_v,
        &ms_zim,
        &MottSchottkyParams {
            frequency_hz: f_ms,
            electrode_area_cm2: 1.0,
            relative_permittivity: eps_r,
            temperature_k: temp_k,
            fit_v_min: None,
            fit_v_max: None,
        },
    )
    .unwrap();
    assert_eq!(ms.semiconductor_type, "n-type");
    assert!(rel_err(ms.flat_band_potential_v, true_efb) < 1e-3);
    assert!(rel_err(ms.carrier_density_cm3, true_nd_cm3) < 1e-3);
}

/// 4. Synthetic GITT & LSV/Tafel datasets recover D_chem and Tafel slope within < 0.5% error.
#[test]
fn gitt_and_lsv_tafel_recover_parameters_within_0_5_pct() {
    // A. LSV/Tafel with known Tafel slope = 59.16 mV/dec, j0 = 1e-3 mA/cm^2, Rs = 6.0 Ohm
    let true_slope_mv = 59.16;
    let true_b_v = true_slope_mv * 1e-3;
    let true_j0 = 1e-3;
    let true_rs = 6.0;
    let e_eq = 1.23;

    let mut ds_lsv = ElectrochemDataset::new("lsv_test", "lsv_test.mpt");
    ds_lsv.metadata.technique = Technique::LSV;
    for k in 0..120 {
        let eta = 0.08 + 0.30 * (k as f64 / 119.0);
        let j_ma = true_j0 * 10f64.powf(eta / true_b_v);
        let i_a = j_ma * 1e-3;
        ds_lsv.time_s.push(k as f64 * 0.1);
        ds_lsv.e_we_v.push(e_eq + eta + i_a * true_rs);
        ds_lsv.current_a.push(i_a);
    }

    let lsv_res = analyze_lsv_tafel(
        &ds_lsv,
        &LsvTafelParams {
            electrode_area_cm2: 1.0,
            uncompensated_r_ohm: true_rs,
            ir_compensation_fraction: 1.0,
            equilibrium_potential_v: e_eq,
            tafel_j_min_ma_cm2: Some(1.0),
            tafel_j_max_ma_cm2: Some(50.0),
        },
    )
    .unwrap();
    assert!(
        rel_err(lsv_res.tafel_slope_mv_dec, true_slope_mv) < 0.005,
        "Tafel slope got {}, expected {}",
        lsv_res.tafel_slope_mv_dec,
        true_slope_mv
    );
    assert!(rel_err(lsv_res.exchange_current_density_ma_cm2, true_j0) < 0.005);
    let expected_eta10_mv = true_slope_mv * (10.0f64 / true_j0).log10();
    assert!(rel_err(lsv_res.eta_10_mv.unwrap(), expected_eta10_mv) < 0.005);

    // B. GITT exact Weppner-Huggins D_chem recovery
    let m_b = 5.0e-3; // g
    let v_m = 25.0; // cm^3/mol
    let mol_m = 97.87; // g/mol (LiCoO2)
    let area = 1.13; // cm^2
    let tau = 600.0; // s
    let de_s: f64 = 0.030; // V
    let de_t: f64 = 0.050; // V
    let de_ir: f64 = 0.012; // V
    let geom = (m_b * v_m) / (mol_m * area);
    let true_d_chem = (4.0 / (PI * tau)) * geom * geom * (de_s / de_t).powi(2);

    let mut ds_gitt = ElectrochemDataset::new("gitt_test", "gitt_test.mpr");
    ds_gitt.metadata.technique = Technique::GITT;
    let mut t = 0.0;
    let mut e_ocv = 3.70;
    for _ in 0..4 {
        for _ in 0..4 {
            ds_gitt.time_s.push(t);
            ds_gitt.e_we_v.push(e_ocv);
            ds_gitt.current_a.push(0.0);
            t += 10.0;
        }
        // Pulse of exact duration tau = 600 s
        for k in 0..=20 {
            let frac = (k as f64 / 20.0).sqrt();
            ds_gitt.time_s.push(t);
            ds_gitt.e_we_v.push(e_ocv + de_ir + de_t * frac);
            ds_gitt.current_a.push(0.5e-3);
            if k < 20 {
                t += tau / 20.0;
            }
        }
        // Relaxation to e_ocv + de_s
        let e_next = e_ocv + de_s;
        for k in 1..=15 {
            t += 60.0;
            let f = if k == 15 { 0.0 } else { (-(k as f64) / 3.0).exp() };
            ds_gitt.time_s.push(t);
            ds_gitt.e_we_v.push(e_next + (de_t - de_s) * f);
            ds_gitt.current_a.push(0.0);
        }
        e_ocv = e_next;
    }

    let gitt_res = analyze_gitt(
        &ds_gitt,
        &GittParams {
            active_mass_g: m_b,
            molar_volume_cm3_mol: v_m,
            molar_mass_g_mol: mol_m,
            electrode_area_cm2: area,
            pulse_threshold_frac: 0.1,
        },
    )
    .unwrap();
    assert_eq!(gitt_res.pulses.len(), 4);
    assert!(
        rel_err(gitt_res.mean_d_chem_cm2_s, true_d_chem) < 0.005,
        "GITT D_chem got {:.4e}, expected {:.4e}",
        gitt_res.mean_d_chem_cm2_s,
        true_d_chem
    );
}
