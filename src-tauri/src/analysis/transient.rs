use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

use crate::analysis::{linear_regression, trapezoid, Diagnostic, FARADAY_C_MOL};
use crate::error::{ElectrochemError, Result};
use crate::ir::ElectrochemDataset;

// =========================================================================
// 1. GITT / PITT Diffusion Coefficient Engine
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GittParams {
    /// Active material mass m_B in grams
    pub active_mass_g: f64,
    /// Molar volume V_M in cm^3 / mol
    pub molar_volume_cm3_mol: f64,
    /// Molar mass M_B in g / mol
    pub molar_mass_g_mol: f64,
    /// Electrochemically active / geometric contact area S in cm^2
    pub electrode_area_cm2: f64,
    /// Current threshold (fraction of peak |I|) separating pulse from relaxation (default 0.1)
    pub pulse_threshold_frac: f64,
}

impl Default for GittParams {
    fn default() -> Self {
        Self {
            active_mass_g: 5e-3,
            molar_volume_cm3_mol: 30.0,
            molar_mass_g_mol: 100.0,
            electrode_area_cm2: 1.0,
            pulse_threshold_frac: 0.1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GittPulseMetric {
    pub pulse_index: usize,
    pub soc_pct: f64,
    pub tau_s: f64,
    pub delta_e_s_v: f64,
    pub delta_e_t_v: f64,
    pub ir_drop_v: f64,
    pub d_chem_cm2_s: f64,
    pub d_chem_m2_s: f64,
    pub e_ocv_end_v: f64,
    pub pulse_start_idx: usize,
    pub pulse_end_idx: usize,
    pub relax_end_idx: usize,
    pub pulse_start_time_s: f64,
    pub pulse_end_time_s: f64,
    pub relax_end_time_s: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GittResult {
    pub pulses: Vec<GittPulseMetric>,
    pub mean_d_chem_cm2_s: f64,
    pub min_d_chem_cm2_s: f64,
    pub max_d_chem_cm2_s: f64,
    pub diagnostics: Vec<Diagnostic>,
}

/// Weppner–Huggins GITT analysis with automatic pulse/relaxation segmentation:
/// `D_chem = (4 / (pi * tau)) * ((m_B * V_M) / (M_B * S))^2 * (Delta E_s / Delta E_t)^2`
pub fn analyze_gitt(dataset: &ElectrochemDataset, params: &GittParams) -> Result<GittResult> {
    let t = &dataset.time_s;
    let v = &dataset.e_we_v;
    let i = &dataset.current_a;
    let n = t.len().min(v.len()).min(i.len());
    if n < 10 {
        return Err(ElectrochemError::Analysis {
            module: "gitt".to_string(),
            message: "GITT requires time, potential, and current columns with >=10 rows.".to_string(),
        });
    }

    let max_i = i[..n].iter().fold(0.0f64, |acc, &x| acc.max(x.abs()));
    if max_i < 1e-12 {
        return Err(ElectrochemError::Analysis {
            module: "gitt".to_string(),
            message: "No current pulses detected in dataset.".to_string(),
        });
    }
    let thresh = max_i * params.pulse_threshold_frac.clamp(0.02, 0.5);

    // Segment contiguous pulse (|I| > thresh) and relaxation (|I| <= thresh) blocks
    let mut blocks: Vec<(bool, usize, usize)> = Vec::new();
    let mut in_pulse = i[0].abs() > thresh;
    let mut b_start = 0usize;
    for (k, &cur_i) in i.iter().enumerate().take(n).skip(1) {
        let p = cur_i.abs() > thresh;
        if p != in_pulse {
            blocks.push((in_pulse, b_start, k - 1));
            in_pulse = p;
            b_start = k;
        }
    }
    blocks.push((in_pulse, b_start, n - 1));

    // Characteristic diffusion length factor L = (m_B * V_M) / (M_B * S) [cm]
    let geom_factor = (params.active_mass_g * params.molar_volume_cm3_mol)
        / (params.molar_mass_g_mol.max(1e-12) * params.electrode_area_cm2.max(1e-12));

    let mut pulses = Vec::new();
    let mut prev_ocv = v[0];
    let mut total_q_c = 0.0;
    let mut pulse_cum_q = Vec::new();

    for (bi, &(is_p, ps, pe)) in blocks.iter().enumerate() {
        if !is_p {
            prev_ocv = v[pe];
            continue;
        }
        // Find following relaxation block
        let relax_end = blocks
            .get(bi + 1)
            .filter(|b| !b.0)
            .map(|b| b.2)
            .unwrap_or(pe);

        let tau = t[pe] - t[ps];
        if tau <= 1e-6 || pe <= ps + 1 {
            continue;
        }

        // IR drop is instantaneous jump at pulse onset (from pre-pulse OCV to first pulse sample)
        let e_pulse_start = v[ps];
        let e_pulse_end = v[pe];
        let e_relax_end = v[relax_end];

        let ir_drop_v = (e_pulse_start - prev_ocv).abs();
        let delta_e_t = (e_pulse_end - e_pulse_start).abs();
        let delta_e_s = (e_relax_end - prev_ocv).abs();

        if delta_e_t > 1e-9 && delta_e_s > 1e-12 {
            let ratio = delta_e_s / delta_e_t;
            let d_cm2_s = (4.0 / (PI * tau)) * geom_factor * geom_factor * ratio * ratio;

            let q_step = trapezoid(
                &t[ps..=pe],
                &i[ps..=pe].iter().map(|x| x.abs()).collect::<Vec<_>>(),
            );
            total_q_c += q_step;
            pulse_cum_q.push(total_q_c);

            pulses.push(GittPulseMetric {
                pulse_index: pulses.len() + 1,
                soc_pct: 0.0, // normalized below
                tau_s: tau,
                delta_e_s_v: delta_e_s,
                delta_e_t_v: delta_e_t,
                ir_drop_v,
                d_chem_cm2_s: d_cm2_s,
                d_chem_m2_s: d_cm2_s * 1e-4,
                e_ocv_end_v: e_relax_end,
                pulse_start_idx: ps,
                pulse_end_idx: pe,
                relax_end_idx: relax_end,
                pulse_start_time_s: t[ps],
                pulse_end_time_s: t[pe],
                relax_end_time_s: t[relax_end],
            });
        }
        prev_ocv = e_relax_end;
    }

    if pulses.is_empty() {
        return Err(ElectrochemError::Analysis {
            module: "gitt".to_string(),
            message: "No valid pulse-relaxation pairs found in GITT dataset.".to_string(),
        });
    }

    let n_pulses = pulses.len();
    for (k, pm) in pulses.iter_mut().enumerate() {
        pm.soc_pct = if total_q_c > 1e-12 {
            (pulse_cum_q[k] / total_q_c) * 100.0
        } else {
            ((k + 1) as f64 / n_pulses as f64) * 100.0
        };
    }

    let mean_d = pulses.iter().map(|p| p.d_chem_cm2_s).sum::<f64>() / pulses.len() as f64;
    let min_d = pulses
        .iter()
        .map(|p| p.d_chem_cm2_s)
        .fold(f64::INFINITY, f64::min);
    let max_d = pulses
        .iter()
        .map(|p| p.d_chem_cm2_s)
        .fold(0.0f64, f64::max);

    let diagnostics = vec![Diagnostic::info_with(
        "diag.GITT_SUMMARY",
        format!(
            "Segmented {} GITT pulse/relaxation cycles: mean D_chem = {mean_d:.3e} cm²/s (range {min_d:.2e}–{max_d:.2e} cm²/s).",
            pulses.len()
        ),
        [
            ("pulses", serde_json::json!(pulses.len())),
            ("mean_d", serde_json::json!(mean_d)),
            ("min_d", serde_json::json!(min_d)),
            ("max_d", serde_json::json!(max_d)),
        ],
    )];

    Ok(GittResult {
        pulses,
        mean_d_chem_cm2_s: mean_d,
        min_d_chem_cm2_s: min_d,
        max_d_chem_cm2_s: max_d,
        diagnostics,
    })
}

/// PITT (Potentiostatic Intermittent Titration Technique) long-time exponential decay solver:
/// `ln|I(t)| = ln(2 n F A C D / L) - (pi^2 D / (4 L^2)) * t` (for planar film thickness `L_cm`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PittResult {
    pub d_chem_cm2_s: f64,
    pub slope_ln_i_vs_t: f64,
    pub r_squared: f64,
    pub total_charge_c: f64,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn analyze_pitt(dataset: &ElectrochemDataset, diffusion_length_cm: f64) -> Result<PittResult> {
    let n = dataset.time_s.len().min(dataset.current_a.len());
    if n < 6 {
        return Err(ElectrochemError::Analysis {
            module: "pitt".to_string(),
            message: "PITT requires at least 6 time-current rows.".to_string(),
        });
    }
    let t0 = dataset.time_s[0];
    let mut tx = Vec::new();
    let mut ln_i = Vec::new();
    for k in (n / 4)..n {
        let ai = dataset.current_a[k].abs();
        if ai > 1e-12 {
            tx.push(dataset.time_s[k] - t0);
            ln_i.push(ai.ln());
        }
    }
    let fit = linear_regression(&tx, &ln_i).ok_or_else(|| ElectrochemError::Analysis {
        module: "pitt".to_string(),
        message: "Failed PITT exponential decay regression.".to_string(),
    })?;
    let l = diffusion_length_cm.max(1e-7);
    let d_chem_cm2_s = (-fit.slope).max(0.0) * (4.0 * l * l) / (PI * PI);
    let total_charge_c = trapezoid(&dataset.time_s[..n], &dataset.current_a[..n]).abs();

    Ok(PittResult {
        d_chem_cm2_s,
        slope_ln_i_vs_t: fit.slope,
        r_squared: fit.r_squared,
        total_charge_c,
        diagnostics: vec![Diagnostic::info_with(
            "diag.PITT_DECAY",
            format!("PITT long-time decay D_chem = {d_chem_cm2_s:.3e} cm²/s (R² = {:.4}).", fit.r_squared),
            [
                ("d_chem", serde_json::json!(d_chem_cm2_s)),
                ("r2", serde_json::json!(fit.r_squared)),
            ],
        )],
    })
}

// =========================================================================
// 2. CA / CP / OCV Analysis (Cottrell, Charge Integration, OCV Stability)
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CottrellParams {
    pub n_electrons: f64,
    pub electrode_area_cm2: f64,
    pub concentration_mol_cm3: f64,
}

impl Default for CottrellParams {
    fn default() -> Self {
        Self {
            n_electrons: 1.0,
            electrode_area_cm2: 1.0,
            concentration_mol_cm3: 1e-6,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransientCaOcvResult {
    pub total_charge_c: f64,
    pub total_charge_mah: f64,
    pub duration_s: f64,
    pub cottrell_slope_a_s_half: Option<f64>,
    pub cottrell_r_squared: Option<f64>,
    pub cottrell_d_cm2_s: Option<f64>,
    pub inv_sqrt_t: Vec<f64>,
    pub cottrell_i_a: Vec<f64>,
    pub cottrell_fitted_i_a: Vec<f64>,
    pub ocv_mean_v: f64,
    pub ocv_std_v: f64,
    pub ocv_drift_mv_per_h: f64,
    pub ocv_is_stable: bool,
    pub diagnostics: Vec<Diagnostic>,
}

/// Analyze CA (Cottrell plot + charge integration), CP, and OCV drift stability.
pub fn analyze_ca_cp_ocv(
    dataset: &ElectrochemDataset,
    params: &CottrellParams,
) -> Result<TransientCaOcvResult> {
    let n = dataset.time_s.len();
    if n < 3 {
        return Err(ElectrochemError::Analysis {
            module: "transient".to_string(),
            message: "Transient analysis requires at least 3 time samples.".to_string(),
        });
    }
    let t = &dataset.time_s;
    let dt_first = (t[1] - t[0]).abs();
    let t_origin = if t[0] > 0.0 && t[0] <= 2.0 * dt_first {
        0.0
    } else {
        t[0]
    };
    let duration_s = (t[n - 1] - t[0]).max(1e-9);

    let (total_charge_c, cottrell_slope, cottrell_r2, cottrell_d, inv_sqrt_t, cot_i, cot_fit) =
        if dataset.current_a.len() >= n {
            let i_arr = &dataset.current_a[..n];
            let q_c = trapezoid(t, i_arr);
            let mut x_inv_sqrt = Vec::new();
            let mut y_i = Vec::new();
            for k in 0..n {
                let dt = t[k] - t_origin;
                if dt > 1e-6 && i_arr[k].is_finite() {
                    x_inv_sqrt.push(1.0 / dt.sqrt());
                    y_i.push(i_arr[k]);
                }
            }
            if let Some(fit) = linear_regression(&x_inv_sqrt, &y_i) {
                let denom = params.n_electrons
                    * FARADAY_C_MOL
                    * params.electrode_area_cm2
                    * params.concentration_mol_cm3;
                let d_cm2_s = if denom.abs() > 1e-30 {
                    PI * (fit.slope / denom).powi(2)
                } else {
                    0.0
                };
                (
                    q_c,
                    Some(fit.slope),
                    Some(fit.r_squared),
                    Some(d_cm2_s),
                    x_inv_sqrt,
                    y_i,
                    fit.fitted_y,
                )
            } else {
                (q_c, None, None, None, x_inv_sqrt, y_i, Vec::new())
            }
        } else {
            (0.0, None, None, None, Vec::new(), Vec::new(), Vec::new())
        };

    // OCV stability metrics
    let (ocv_mean, ocv_std, ocv_drift_mv_h) = if dataset.e_we_v.len() >= n {
        let v = &dataset.e_we_v[..n];
        let mean = v.iter().sum::<f64>() / n as f64;
        let var = v.iter().map(|&x| (x - mean).powi(2)).sum::<f64>() / n as f64;
        let drift_v_s = linear_regression(t, v).map_or(0.0, |f| f.slope);
        (mean, var.sqrt(), drift_v_s * 1e3 * 3600.0)
    } else {
        (0.0, 0.0, 0.0)
    };

    // Standard electrochemistry stability criterion: |dE/dt| < 1 mV/min (60 mV/h)
    let ocv_is_stable = ocv_drift_mv_h.abs() < 60.0;
    let mut diagnostics = Vec::new();
    if !ocv_is_stable {
        diagnostics.push(Diagnostic::warn_with(
            "diag.OCV_DRIFT_HIGH",
            format!("OCV drift rate = {ocv_drift_mv_h:.2} mV/h exceeds ±60 mV/h stability criterion."),
            [("drift_mv_h", serde_json::json!(ocv_drift_mv_h))],
        ));
    }

    Ok(TransientCaOcvResult {
        total_charge_c,
        total_charge_mah: total_charge_c / 3.6,
        duration_s,
        cottrell_slope_a_s_half: cottrell_slope,
        cottrell_r_squared: cottrell_r2,
        cottrell_d_cm2_s: cottrell_d,
        inv_sqrt_t,
        cottrell_i_a: cot_i,
        cottrell_fitted_i_a: cot_fit,
        ocv_mean_v: ocv_mean,
        ocv_std_v: ocv_std,
        ocv_drift_mv_per_h: ocv_drift_mv_h,
        ocv_is_stable,
        diagnostics,
    })
}
