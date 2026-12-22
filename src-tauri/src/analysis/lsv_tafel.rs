use serde::{Deserialize, Serialize};

use crate::analysis::{linear_regression, Diagnostic};
use crate::error::{ElectrochemError, Result};
use crate::ir::ElectrochemDataset;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LsvTafelParams {
    pub electrode_area_cm2: f64,
    /// Uncompensated solution resistance Rs in Ohm (can be auto-linked from PEIS Rs)
    pub uncompensated_r_ohm: f64,
    /// Fraction of iR drop to compensate (0.0 to 1.0, default 1.0 = 100%)
    pub ir_compensation_fraction: f64,
    /// Equilibrium / thermodynamic onset potential in V (e.g. 0.0 V vs RHE for HER, 1.23 V for OER)
    pub equilibrium_potential_v: f64,
    /// Optional Tafel fitting current-density bounds [j_min, j_max] in mA/cm^2
    pub tafel_j_min_ma_cm2: Option<f64>,
    pub tafel_j_max_ma_cm2: Option<f64>,
}

impl Default for LsvTafelParams {
    fn default() -> Self {
        Self {
            electrode_area_cm2: 1.0,
            uncompensated_r_ohm: 0.0,
            ir_compensation_fraction: 1.0,
            equilibrium_potential_v: 0.0,
            tafel_j_min_ma_cm2: None,
            tafel_j_max_ma_cm2: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LsvTafelResult {
    pub e_raw_v: Vec<f64>,
    pub e_corrected_v: Vec<f64>,
    pub current_density_ma_cm2: Vec<f64>,
    pub overpotential_v: Vec<f64>,
    pub log10_abs_j: Vec<f64>,
    /// Tafel slope in mV / dec
    pub tafel_slope_mv_dec: f64,
    pub tafel_intercept_v: f64,
    pub tafel_r_squared: f64,
    /// Fitted Tafel line overpotentials at log10(|j|)
    pub tafel_fit_log_j: Vec<f64>,
    pub tafel_fit_eta_v: Vec<f64>,
    pub tafel_residuals_v: Vec<f64>,
    /// Exchange current density j0 in mA/cm^2
    pub exchange_current_density_ma_cm2: f64,
    /// Overpotential at |j| = 10 mA/cm^2 (mV)
    pub eta_10_mv: Option<f64>,
    /// Overpotential at |j| = 100 mA/cm^2 (mV)
    pub eta_100_mv: Option<f64>,
    /// Corrosion potential E_corr (V) if current crosses zero
    pub e_corr_v: Option<f64>,
    /// Linear polarization resistance R_p (Ohm·cm^2) around E_corr
    pub polarization_resistance_ohm_cm2: Option<f64>,
    /// Corrosion current density j_corr (mA/cm^2)
    pub j_corr_ma_cm2: Option<f64>,
    pub diagnostics: Vec<Diagnostic>,
}

/// LSV / Electrocatalysis / Corrosion Tafel analysis with automatic iR compensation.
pub fn analyze_lsv_tafel(
    dataset: &ElectrochemDataset,
    params: &LsvTafelParams,
) -> Result<LsvTafelResult> {
    let n = dataset.e_we_v.len().min(dataset.current_a.len());
    if n < 5 {
        return Err(ElectrochemError::Analysis {
            module: "lsv_tafel".to_string(),
            message: "LSV/Tafel analysis requires at least 5 potential-current points.".to_string(),
        });
    }

    let area = params.electrode_area_cm2.max(1e-9);
    let r_comp = params.uncompensated_r_ohm * params.ir_compensation_fraction.clamp(0.0, 1.0);

    let mut e_raw_v = Vec::with_capacity(n);
    let mut e_corr_v = Vec::with_capacity(n);
    let mut j_ma_cm2 = Vec::with_capacity(n);
    let mut eta_v = Vec::with_capacity(n);
    let mut log_j = Vec::with_capacity(n);

    for k in 0..n {
        let e = dataset.e_we_v[k];
        let i_a = dataset.current_a[k];
        let ec = e - i_a * r_comp;
        let j = (i_a * 1e3) / area;
        let eta = (ec - params.equilibrium_potential_v).abs();
        e_raw_v.push(e);
        e_corr_v.push(ec);
        j_ma_cm2.push(j);
        eta_v.push(eta);
        log_j.push(if j.abs() > 1e-12 {
            j.abs().log10()
        } else {
            f64::NAN
        });
    }

    // Overpotentials at |j| = 10 and 100 mA/cm^2
    let eta_10_mv = interpolate_eta_at_j(&eta_v, &j_ma_cm2, 10.0).map(|v| v * 1e3);
    let eta_100_mv = interpolate_eta_at_j(&eta_v, &j_ma_cm2, 100.0).map(|v| v * 1e3);

    // Select Tafel region points
    let mut tafel_pts: Vec<(f64, f64)> = Vec::new();
    let j_min = params.tafel_j_min_ma_cm2.unwrap_or(1.0);
    let j_max = params.tafel_j_max_ma_cm2.unwrap_or(20.0);

    for k in 0..n {
        let aj = j_ma_cm2[k].abs();
        if aj >= j_min && aj <= j_max && log_j[k].is_finite() && eta_v[k].is_finite() {
            tafel_pts.push((log_j[k], eta_v[k]));
        }
    }

    // Fallback: auto-select middle 40% of finite log(|j|) dynamic range if user bounds missed data
    if tafel_pts.len() < 3 {
        let mut all_valid: Vec<(f64, f64)> = (0..n)
            .filter_map(|k| {
                if log_j[k].is_finite() && eta_v[k].is_finite() && j_ma_cm2[k].abs() > 1e-6 {
                    Some((log_j[k], eta_v[k]))
                } else {
                    None
                }
            })
            .collect();
        all_valid.sort_by(|a, b| a.0.total_cmp(&b.0));
        if all_valid.len() >= 3 {
            let lo = all_valid.len() / 5;
            let hi = (all_valid.len() * 4 / 5).max(lo + 3).min(all_valid.len());
            tafel_pts = all_valid[lo..hi].to_vec();
        }
    }

    if tafel_pts.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "lsv_tafel".to_string(),
            message: "Insufficient points in the Tafel region.".to_string(),
        });
    }

    let tx: Vec<f64> = tafel_pts.iter().map(|p| p.0).collect();
    let ty: Vec<f64> = tafel_pts.iter().map(|p| p.1).collect();
    let fit = linear_regression(&tx, &ty).ok_or_else(|| ElectrochemError::Analysis {
        module: "lsv_tafel".to_string(),
        message: "Failed Tafel linear regression.".to_string(),
    })?;

    let tafel_slope_mv_dec = fit.slope.abs() * 1e3;
    // eta = a + b * log10(|j|) => at eta = 0, log10(j0) = -a / b
    let exchange_current_density_ma_cm2 = if fit.slope.abs() > 1e-9 {
        10f64.powf(-fit.intercept / fit.slope)
    } else {
        0.0
    };

    // Corrosion diagnostics (if curve crosses zero current: E_corr, R_p, j_corr)
    let mut corrosion_e_corr = None;
    let mut r_p = None;
    let mut j_corr = None;
    if let Some(cross_idx) = (0..n - 1).find(|&k| j_ma_cm2[k] * j_ma_cm2[k + 1] <= 0.0 && (j_ma_cm2[k] - j_ma_cm2[k + 1]).abs() > 1e-12) {
        let frac = -j_ma_cm2[cross_idx] / (j_ma_cm2[cross_idx + 1] - j_ma_cm2[cross_idx]);
        let ec_zero = e_corr_v[cross_idx] + frac * (e_corr_v[cross_idx + 1] - e_corr_v[cross_idx]);
        corrosion_e_corr = Some(ec_zero);

        // Polarization resistance Rp = (dE / dj)_{E_corr} within ±15 mV around E_corr
        let mut lp_j = Vec::new();
        let mut lp_e = Vec::new();
        for k in 0..n {
            if (e_corr_v[k] - ec_zero).abs() <= 0.015 {
                lp_j.push(j_ma_cm2[k] * 1e-3); // A/cm^2
                lp_e.push(e_corr_v[k]);
            }
        }
        if let Some(lp_fit) = linear_regression(&lp_j, &lp_e) {
            let rp_val = lp_fit.slope.abs();
            r_p = Some(rp_val);
            if rp_val > 1e-9 {
                // Stern-Geary approximation using symmetric Tafel slope b_a = b_c = b
                let b_v = fit.slope.abs();
                let jc_a_cm2 = b_v / (2.0 * std::f64::consts::LN_10 * rp_val);
                j_corr = Some(jc_a_cm2 * 1e3);
            }
        }
    }

    let mut diagnostics = Vec::new();
    if r_comp > 0.0 {
        let comp_pct = (params.ir_compensation_fraction * 100.0 * 10.0).round() / 10.0;
        diagnostics.push(Diagnostic::info_with(
            "diag.LSV_IR_COMPENSATED",
            format!(
                "Applied {:.0}% iR compensation using Rs = {:.3} Ω (effective {:.3} Ω).",
                comp_pct, params.uncompensated_r_ohm, r_comp
            ),
            [
                ("comp_pct", serde_json::json!(comp_pct)),
                ("rs_ohm", serde_json::json!(params.uncompensated_r_ohm)),
                ("effective_ohm", serde_json::json!(r_comp)),
            ],
        ));
    }
    if fit.r_squared < 0.98 {
        diagnostics.push(Diagnostic::warn_with(
            "diag.TAFEL_LOW_R2",
            format!(
                "Tafel fit R² = {:.4} (< 0.98); adjust Tafel current-density window to avoid mass-transport limitation.",
                fit.r_squared
            ),
            [("r2", serde_json::json!(fit.r_squared))],
        ));
    }

    Ok(LsvTafelResult {
        e_raw_v,
        e_corrected_v: e_corr_v,
        current_density_ma_cm2: j_ma_cm2,
        overpotential_v: eta_v,
        log10_abs_j: log_j,
        tafel_slope_mv_dec,
        tafel_intercept_v: fit.intercept,
        tafel_r_squared: fit.r_squared,
        tafel_fit_log_j: tx,
        tafel_fit_eta_v: fit.fitted_y,
        tafel_residuals_v: fit.residuals,
        exchange_current_density_ma_cm2,
        eta_10_mv,
        eta_100_mv,
        e_corr_v: corrosion_e_corr,
        polarization_resistance_ohm_cm2: r_p,
        j_corr_ma_cm2: j_corr,
        diagnostics,
    })
}

fn interpolate_eta_at_j(eta: &[f64], j_ma_cm2: &[f64], target_abs_j: f64) -> Option<f64> {
    for k in 0..eta.len().saturating_sub(1) {
        let j0 = j_ma_cm2[k].abs();
        let j1 = j_ma_cm2[k + 1].abs();
        if (j0 <= target_abs_j && j1 >= target_abs_j) || (j0 >= target_abs_j && j1 <= target_abs_j)
        {
            let dj = j1 - j0;
            if dj.abs() < 1e-12 {
                return Some(eta[k]);
            }
            let t = (target_abs_j - j0) / dj;
            return Some(eta[k] + t * (eta[k + 1] - eta[k]));
        }
    }
    None
}
