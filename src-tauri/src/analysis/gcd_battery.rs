use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::analysis::{
    find_local_peaks, linear_regression, savgol_smooth, trapezoid, Diagnostic,
};
use crate::error::{ElectrochemError, Result};
use crate::ir::ElectrochemDataset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IrDropMode {
    #[default]
    Auto,
    ForcedLinear,
    Traditional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetentionBaseMode {
    Cycle1,
    #[default]
    MaxFirst5,
    CustomCycle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcdParams {
    pub active_mass_g: f64,
    pub electrode_area_cm2: f64,
    pub applied_current_a: Option<f64>,
    pub ir_drop_mode: IrDropMode,
    pub dqdv_smooth_window: usize,
    pub dqdv_poly_order: usize,
    #[serde(default)]
    pub retention_base_mode: RetentionBaseMode,
    #[serde(default)]
    pub retention_custom_cycle: Option<u32>,
}

impl Default for GcdParams {
    fn default() -> Self {
        Self {
            active_mass_g: 1e-3, // 1 mg
            electrode_area_cm2: 1.0,
            applied_current_a: None,
            ir_drop_mode: IrDropMode::Auto,
            dqdv_smooth_window: 11,
            dqdv_poly_order: 3,
            retention_base_mode: RetentionBaseMode::MaxFirst5,
            retention_custom_cycle: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcdCycleMetrics {
    pub cycle: u32,
    pub start_idx: usize,
    pub peak_idx: usize,
    pub valley_idx: usize,
    pub dt_charge_s: f64,
    pub dt_discharge_s: f64,
    pub applied_current_a: f64,
    pub v_peak_v: f64,
    pub v_valley_v: f64,
    pub v_extrap_v: f64,
    pub ir_drop_v: f64,
    pub ir_fit_r2: f64,
    pub ir_fit_slope: f64,
    pub ir_fit_intercept: f64,
    pub ir_fit_start_idx: usize,
    pub ir_fit_end_idx: usize,
    pub ir_mode_used: String,
    pub esr_ohm: f64,
    pub mean_r_we_ohm: Option<f64>,
    /// Ideal linear gravimetric capacitance: I * dt / (m * dV) [F/g]
    pub c_mass_linear_f_g: f64,
    /// EN IEC 62391-1 nonlinear integral gravimetric capacitance: 2 * I * ∫(V-Vmin)dt / (m * dV^2) [F/g]
    pub c_mass_iec_f_g: f64,
    pub c_area_linear_f_cm2: f64,
    pub c_area_iec_f_cm2: f64,
    pub q_discharge_mah_g: f64,
    pub q_discharge_mah_cm2: f64,
    pub q_charge_mah_g: f64,
    #[serde(default)]
    pub q_charge_mah_cm2: f64,
    pub coulombic_efficiency_pct: f64,
    pub energy_efficiency_pct: f64,
    /// Ragone specific energy E = I * ∫V(t)dt / (3.6 * m) [Wh/kg]
    pub energy_wh_kg: f64,
    /// Ragone specific power P = 3600 * E / dt [W/kg]
    pub power_w_kg: f64,
    /// Area-normalized discharge energy E_a = I * ∫V(t)dt / (3.6 * A) * 1000 [µWh/cm²]
    #[serde(default)]
    pub energy_uwh_cm2: f64,
    /// Area-normalized discharge power P_a = I * ∫V(t)dt / (dt * A) * 1000 [mW/cm²]
    #[serde(default)]
    pub power_mw_cm2: f64,
    pub retention_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DqDvPlateau {
    pub potential_v: f64,
    pub dq_dv_mah_g_v: f64,
    #[serde(default)]
    pub dq_dv_mah_cm2_v: f64,
    pub phase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DqDvCurve {
    pub cycle: u32,
    pub charge_v: Vec<f64>,
    pub charge_dq_dv: Vec<f64>,
    pub discharge_v: Vec<f64>,
    pub discharge_dq_dv: Vec<f64>,
    #[serde(default)]
    pub charge_dq_dv_mah_cm2_v: Vec<f64>,
    #[serde(default)]
    pub discharge_dq_dv_mah_cm2_v: Vec<f64>,
    pub plateaus: Vec<DqDvPlateau>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcdPlateauCurve {
    pub cycle: u32,
    pub charge_q_mah_g: Vec<f64>,
    pub charge_v: Vec<f64>,
    pub discharge_q_mah_g: Vec<f64>,
    pub discharge_v: Vec<f64>,
    #[serde(default)]
    pub charge_q_mah_cm2: Vec<f64>,
    #[serde(default)]
    pub discharge_q_mah_cm2: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcdCycleIrProfile {
    pub cycle: u32,
    pub t_peak_s: f64,
    pub v_peak_v: f64,
    pub v_extrap_v: f64,
    pub t_fit_start_s: f64,
    pub t_fit_end_s: f64,
    pub ir_fit_slope: f64,
    pub ir_fit_intercept: f64,
    pub ir_fit_r2: f64,
    pub ir_drop_v: f64,
    pub esr_ohm: f64,
    pub ir_mode_used: String,
    pub time_s: Vec<f64>,
    pub voltage_v: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateCapabilityStep {
    /// 1-based sequential rate stage index
    pub step_index: usize,
    pub start_cycle: u32,
    pub end_cycle: u32,
    pub cycle_count: usize,
    pub mean_current_a: f64,
    pub rate_a_g: f64,
    pub rate_ma_cm2: f64,
    pub mean_c_linear_f_g: f64,
    pub mean_c_iec_f_g: f64,
    #[serde(default)]
    pub mean_c_linear_f_cm2: f64,
    #[serde(default)]
    pub mean_c_iec_f_cm2: f64,
    pub mean_q_discharge_mah_g: f64,
    #[serde(default)]
    pub mean_q_discharge_mah_cm2: f64,
    pub mean_ce_pct: f64,
    /// When a later stage returns within ±10% of step 1's current density,
    /// recovery % = (mean_q_discharge / step1.mean_q_discharge) * 100.
    pub recovery_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcdAnalysisResult {
    pub segmentation_method: String,
    pub retention_base_mode: RetentionBaseMode,
    pub retention_base_cycle: u32,
    pub retention_base_q_mah_g: f64,
    #[serde(default)]
    pub retention_base_q_mah_cm2: f64,
    #[serde(default)]
    pub active_mass_g: f64,
    #[serde(default)]
    pub electrode_area_cm2: f64,
    pub cycles: Vec<GcdCycleMetrics>,
    pub dqdv_curves: Vec<DqDvCurve>,
    pub plateau_curves: Vec<GcdPlateauCurve>,
    /// Populated ONLY when >= 2 distinct current-density levels (>10% apart) are detected.
    #[serde(default)]
    pub rate_steps: Vec<RateCapabilityStep>,
    pub diagnostics: Vec<Diagnostic>,
}

/// First-principles GCD & battery cycling analysis engine.
pub fn analyze_gcd(dataset: &ElectrochemDataset, params: &GcdParams) -> Result<GcdAnalysisResult> {
    let t = &dataset.time_s;
    let v = &dataset.e_we_v;
    let n = t.len().min(v.len());
    if n < 6 {
        return Err(ElectrochemError::Analysis {
            module: "gcd_battery".to_string(),
            message: "Dataset has fewer than 6 time-voltage points.".to_string(),
        });
    }

    let i_slice = if dataset.current_a.len() >= n {
        Some(&dataset.current_a[..n])
    } else {
        None
    };
    let r_slice = dataset
        .r_we_ohm
        .as_deref()
        .filter(|r| r.len() >= n);

    let v_max = v[..n].iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let v_min = v[..n].iter().copied().fold(f64::INFINITY, f64::min);
    let dv_total = v_max - v_min;
    if dv_total <= 1e-9 {
        return Err(ElectrochemError::Analysis {
            module: "gcd_battery".to_string(),
            message: "No measurable potential variation in GCD dataset.".to_string(),
        });
    }

    let mut diagnostics = Vec::new();
    let sys_i_a = params
        .applied_current_a
        .or(dataset.metadata.applied_current_a)
        .unwrap_or_else(|| {
            i_slice
                .map(|arr| {
                    let sum: f64 = arr.iter().map(|x| x.abs()).sum();
                    (sum / arr.len() as f64).max(1e-6)
                })
                .unwrap_or(1e-3)
        });

    let (triples, seg_method) = segment_gcd_cycles(t, v, i_slice, sys_i_a, dv_total);
    if triples.is_empty() {
        return Err(ElectrochemError::Analysis {
            module: "gcd_battery".to_string(),
            message: "Unable to identify complete charge/discharge cycles.".to_string(),
        });
    }

    if seg_method == "voltage_prominence_fallback" {
        diagnostics.push(Diagnostic::warn(
            "diag.GCD_VOLTAGE_FALLBACK",
            "Current step transitions were absent or weak; segmented cycles via voltage prominence fallback."
                .to_string(),
        ));
    }

    let mass_g = params.active_mass_g.max(1e-12);
    let area_cm2 = params.electrode_area_cm2.max(1e-12);

    // Parallel per-cycle physics computation using rayon
    let mut cycles: Vec<GcdCycleMetrics> = triples
        .par_iter()
        .enumerate()
        .filter_map(|(idx, &(s_idx, p_idx, v_idx))| {
            compute_single_cycle(
                (idx + 1) as u32,
                s_idx,
                p_idx,
                v_idx,
                t,
                v,
                i_slice,
                r_slice,
                params.ir_drop_mode,
                sys_i_a,
                mass_g,
                area_cm2,
            )
        })
        .collect();

    cycles.sort_by_key(|c| c.cycle);

    // Compute capacity retention relative to selected reference mode
    let (retention_base_cycle, retention_base_q_mah_g, retention_base_q_mah_cm2) =
        match params.retention_base_mode {
            RetentionBaseMode::Cycle1 => cycles
                .first()
                .map(|c| (c.cycle, c.q_discharge_mah_g, c.q_discharge_mah_cm2))
                .unwrap_or((1, 0.0, 0.0)),
            RetentionBaseMode::MaxFirst5 => cycles
                .iter()
                .take(5)
                .max_by(|a, b| a.q_discharge_mah_g.total_cmp(&b.q_discharge_mah_g))
                .map(|c| (c.cycle, c.q_discharge_mah_g, c.q_discharge_mah_cm2))
                .unwrap_or((1, 0.0, 0.0)),
            RetentionBaseMode::CustomCycle => {
                let target = params.retention_custom_cycle.unwrap_or(1);
                cycles
                    .iter()
                    .find(|c| c.cycle == target)
                    .or_else(|| cycles.iter().min_by_key(|c| c.cycle.abs_diff(target)))
                    .map(|c| (c.cycle, c.q_discharge_mah_g, c.q_discharge_mah_cm2))
                    .unwrap_or((1, 0.0, 0.0))
            }
        };
    for c in &mut cycles {
        c.retention_pct = if retention_base_q_mah_g > 1e-12 {
            (c.q_discharge_mah_g / retention_base_q_mah_g) * 100.0
        } else {
            100.0
        };
    }

    // Compute dQ/dV with Savitzky-Golay smoothing and V-vs-Capacity plateau evolution curves
    // for representative cycles (up to 10 evenly spaced cycles)
    let rep_indices = select_representative_cycles(cycles.len(), 10);
    let dqdv_curves: Vec<DqDvCurve> = rep_indices
        .par_iter()
        .map(|&ci| {
            let cyc = &cycles[ci];
            compute_dq_dv(
                cyc,
                t,
                v,
                i_slice,
                mass_g,
                area_cm2,
                params.dqdv_smooth_window,
                params.dqdv_poly_order,
            )
        })
        .collect();

    let plateau_curves: Vec<GcdPlateauCurve> = rep_indices
        .par_iter()
        .map(|&ci| compute_plateau_curve(&cycles[ci], t, v, i_slice, mass_g, area_cm2))
        .collect();

    // Physical validity diagnostic checks
    if let Some(bad_ce) = cycles.iter().find(|c| c.coulombic_efficiency_pct > 105.0) {
        diagnostics.push(Diagnostic::warn_with(
            "diag.GCD_CE_OVER_105",
            format!(
                "Cycle {} Coulombic Efficiency = {:.1}% (>105%); check initial polarization or parasitic side reactions.",
                bad_ce.cycle, bad_ce.coulombic_efficiency_pct
            ),
            [
                ("cycle", serde_json::json!(bad_ce.cycle)),
                ("ce_pct", serde_json::json!(bad_ce.coulombic_efficiency_pct)),
            ],
        ));
    }
    if cycles.len() >= 3 {
        if let Some(last) = cycles.last() {
            if last.retention_pct < 80.0 {
                diagnostics.push(Diagnostic::warn_with(
                    "diag.GCD_LOW_RETENTION",
                    format!(
                        "Cycle {} capacity retention dropped to {:.1}% relative to base cycle #{}.",
                        last.cycle, last.retention_pct, retention_base_cycle
                    ),
                    [
                        ("last_cycle", serde_json::json!(last.cycle)),
                        ("retention_pct", serde_json::json!(last.retention_pct)),
                        ("base_cycle", serde_json::json!(retention_base_cycle)),
                    ],
                ));
            }
        }
    }

    let rate_steps = compute_rate_capability_steps(&cycles, mass_g, area_cm2);

    Ok(GcdAnalysisResult {
        segmentation_method: seg_method.to_string(),
        retention_base_mode: params.retention_base_mode,
        retention_base_cycle,
        retention_base_q_mah_g,
        retention_base_q_mah_cm2,
        active_mass_g: mass_g,
        electrode_area_cm2: area_cm2,
        cycles,
        rate_steps,
        dqdv_curves,
        plateau_curves,
        diagnostics,
    })
}

/// Automatically cluster consecutive GCD cycles by applied current density (±10% tolerance)
/// whenever a file contains at least 2 distinct rate stages (e.g., 1 -> 2 -> 5 -> 10 -> 1 A/g).
/// Returns an empty vector for single-rate cycling so the UI stays clutter-free.
fn compute_rate_capability_steps(
    cycles: &[GcdCycleMetrics],
    mass_g: f64,
    area_cm2: f64,
) -> Vec<RateCapabilityStep> {
    if cycles.len() < 2 {
        return Vec::new();
    }
    let valid_rates: Vec<f64> = cycles
        .iter()
        .map(|c| c.applied_current_a.abs())
        .filter(|&i| i.is_finite() && i > 0.0)
        .collect();
    if valid_rates.len() < 2 {
        return Vec::new();
    }

    // Group consecutive cycles whose |I| stays within ±10% of the current group's anchor.
    struct RawGroup<'a> {
        anchor_i: f64,
        members: Vec<&'a GcdCycleMetrics>,
    }
    let mut groups: Vec<RawGroup<'_>> = Vec::new();
    for c in cycles {
        let i_abs = c.applied_current_a.abs();
        if !i_abs.is_finite() || i_abs <= 0.0 {
            continue;
        }
        let fits_last = groups.last().is_some_and(|g| {
            let denom = g.anchor_i.max(i_abs).max(1e-18);
            (i_abs - g.anchor_i).abs() / denom <= 0.10
        });
        if fits_last {
            if let Some(last) = groups.last_mut() {
                last.members.push(c);
            }
        } else {
            groups.push(RawGroup {
                anchor_i: i_abs,
                members: vec![c],
            });
        }
    }

    // Check if there are at least 2 genuinely distinct current levels across all groups (>10% apart).
    let mut distinct_levels: Vec<f64> = Vec::new();
    for g in &groups {
        let mean_i = g.members.iter().map(|c| c.applied_current_a.abs()).sum::<f64>()
            / g.members.len().max(1) as f64;
        let already = distinct_levels.iter().any(|&lvl| {
            let denom = lvl.max(mean_i).max(1e-18);
            (mean_i - lvl).abs() / denom <= 0.10
        });
        if !already {
            distinct_levels.push(mean_i);
        }
    }
    if distinct_levels.len() < 2 {
        return Vec::new();
    }

    let first_group = &groups[0];
    let first_mean_i = first_group
        .members
        .iter()
        .map(|c| c.applied_current_a.abs())
        .sum::<f64>()
        / first_group.members.len().max(1) as f64;
    let first_mean_q = first_group
        .members
        .iter()
        .map(|c| c.q_discharge_mah_g)
        .sum::<f64>()
        / first_group.members.len().max(1) as f64;
    let first_mean_c = first_group
        .members
        .iter()
        .map(|c| c.c_mass_iec_f_g)
        .sum::<f64>()
        / first_group.members.len().max(1) as f64;

    groups
        .iter()
        .enumerate()
        .filter_map(|(idx, g)| {
            let first_c = g.members.first()?;
            let last_c = g.members.last()?;
            let count = g.members.len();
            let mean_i =
                g.members.iter().map(|c| c.applied_current_a.abs()).sum::<f64>() / count as f64;
            let mean_c_iec =
                g.members.iter().map(|c| c.c_mass_iec_f_g).sum::<f64>() / count as f64;
            let mean_c_lin =
                g.members.iter().map(|c| c.c_mass_linear_f_g).sum::<f64>() / count as f64;
            let mean_c_iec_area =
                g.members.iter().map(|c| c.c_area_iec_f_cm2).sum::<f64>() / count as f64;
            let mean_c_lin_area =
                g.members.iter().map(|c| c.c_area_linear_f_cm2).sum::<f64>() / count as f64;
            let mean_q =
                g.members.iter().map(|c| c.q_discharge_mah_g).sum::<f64>() / count as f64;
            let mean_q_area =
                g.members.iter().map(|c| c.q_discharge_mah_cm2).sum::<f64>() / count as f64;
            let mean_ce =
                g.members.iter().map(|c| c.coulombic_efficiency_pct).sum::<f64>() / count as f64;

            // Compute recovery % when a later stage returns to the initial current density (±10%).
            let denom = first_mean_i.max(mean_i).max(1e-18);
            let is_return_to_initial = idx > 0 && (mean_i - first_mean_i).abs() / denom <= 0.10;
            let recovery_pct = if is_return_to_initial {
                if first_mean_q > 1e-12 {
                    Some((mean_q / first_mean_q) * 100.0)
                } else if first_mean_c > 1e-12 {
                    Some((mean_c_iec / first_mean_c) * 100.0)
                } else {
                    None
                }
            } else {
                None
            };

            Some(RateCapabilityStep {
                step_index: idx + 1,
                start_cycle: first_c.cycle,
                end_cycle: last_c.cycle,
                cycle_count: count,
                mean_current_a: mean_i,
                rate_a_g: mean_i / mass_g.max(1e-12),
                rate_ma_cm2: (mean_i * 1000.0) / area_cm2.max(1e-12),
                mean_c_linear_f_g: mean_c_lin,
                mean_c_iec_f_g: mean_c_iec,
                mean_c_linear_f_cm2: mean_c_lin_area,
                mean_c_iec_f_cm2: mean_c_iec_area,
                mean_q_discharge_mah_g: mean_q,
                mean_q_discharge_mah_cm2: mean_q_area,
                mean_ce_pct: mean_ce,
                recovery_pct,
            })
        })
        .collect()
}

fn segment_gcd_cycles(
    t: &[f64],
    v: &[f64],
    i_slice: Option<&[f64]>,
    sys_i_a: f64,
    dv_total: f64,
) -> (Vec<(usize, usize, usize)>, &'static str) {
    let n = t.len().min(v.len());
    if n < 3 {
        return (Vec::new(), "insufficient_points");
    }
    let mut peaks = Vec::new();
    let mut valleys = Vec::new();

    if let Some(i_arr) = i_slice.filter(|arr| {
        let len = arr.len().min(n);
        if len < 3 {
            return false;
        }
        let imax = arr[..len].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let imin = arr[..len].iter().copied().fold(f64::INFINITY, f64::min);
        (imax - imin) > sys_i_a.abs() * 0.1 && imax > 0.0 && imin < 0.0
    }) {
        let len = n.min(i_arr.len());
        let max_abs_i = i_arr[..len].iter().fold(0.0f64, |a, &x| a.max(x.abs()));
        // Allow multi-rate tests spanning up to ~100x dynamic range (e.g., 0.1 A/g -> 10 A/g)
        let noise_floor = max_abs_i * 0.005;
        let mut last_sign = if i_arr[0].abs() > noise_floor {
            i_arr[0].signum()
        } else {
            0.0
        };
        let mut last_nonzero_idx = 0usize;

        for k in 1..len {
            let cur_sign = if i_arr[k].abs() > noise_floor {
                i_arr[k].signum()
            } else {
                0.0
            };
            if cur_sign != 0.0 && last_sign != 0.0 && cur_sign != last_sign {
                let jump = (i_arr[k] - i_arr[last_nonzero_idx]).abs();
                let local_thresh = i_arr[k].abs().min(i_arr[last_nonzero_idx].abs()) * 1.2;
                if jump > local_thresh.max(noise_floor * 2.0) {
                    // Transition from positive (charge) -> negative (discharge) occurs at peak_idx = k - 1
                    let win_s = last_nonzero_idx.saturating_sub(3);
                    let win_e = (k + 3).min(len);
                    if last_sign > 0.0 && cur_sign < 0.0 {
                        // Peak is the last point of charge before current reverses
                        let mut p = last_nonzero_idx;
                        for j in win_s..k {
                            if i_arr[j] > 0.0 && v[j] >= v[p] {
                                p = j;
                            }
                        }
                        if peaks.last().is_none_or(|&prev| p > prev + 3) {
                            peaks.push(p);
                        }
                    } else if last_sign < 0.0 && cur_sign > 0.0 {
                        let mut val = last_nonzero_idx;
                        for j in win_s..win_e {
                            if v[j] <= v[val] {
                                val = j;
                            }
                        }
                        if valleys.last().is_none_or(|&prev| val > prev + 3) {
                            valleys.push(val);
                        }
                    }
                }
                last_sign = cur_sign;
                last_nonzero_idx = k;
            } else if cur_sign != 0.0 {
                last_sign = cur_sign;
                last_nonzero_idx = k;
            }
        }

        if let Some(&last_p) = peaks.last() {
            if valleys.is_empty() || peaks[0] < valleys[0] {
                let first_v = (0..peaks[0])
                    .min_by(|&a, &b| v[a].total_cmp(&v[b]))
                    .unwrap_or(0);
                valleys.insert(0, first_v);
            }
            if valleys.len() <= peaks.len() {
                let last_v = (last_p..len)
                    .min_by(|&a, &b| v[a].total_cmp(&v[b]))
                    .unwrap_or(len - 1);
                valleys.push(last_v);
            }
            let triples = build_valid_triples(t, v, i_slice, &peaks, &valleys, dv_total);
            if !triples.is_empty() {
                return (triples, "current_step_first_principles");
            }
        }
    }

    // Fallback: voltage prominence peak anchoring
    let prom = dv_total * 0.10;
    let dist = (n / 1000).max(5);
    let mut fb_peaks = find_local_peaks(v, prom, dist);
    if fb_peaks.is_empty() {
        if let Some((idx, _)) = v
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
        {
            fb_peaks.push(idx);
        }
    }
    let Some(&last_fb_peak) = fb_peaks.last() else {
        return (Vec::new(), "voltage_prominence_fallback");
    };
    let mut fb_valleys = Vec::with_capacity(fb_peaks.len() + 1);
    let v0 = (0..fb_peaks[0].max(1))
        .min_by(|&a, &b| v[a].total_cmp(&v[b]))
        .unwrap_or(0);
    fb_valleys.push(v0);
    for w in fb_peaks.windows(2) {
        let vm = (w[0]..=w[1])
            .min_by(|&a, &b| v[a].total_cmp(&v[b]))
            .unwrap_or(w[0]);
        fb_valleys.push(vm);
    }
    let vlast = (last_fb_peak..n)
        .min_by(|&a, &b| v[a].total_cmp(&v[b]))
        .unwrap_or(n - 1);
    fb_valleys.push(vlast);

    let triples = build_valid_triples(t, v, i_slice, &fb_peaks, &fb_valleys, dv_total);
    (triples, "voltage_prominence_fallback")
}

fn build_valid_triples(
    t: &[f64],
    v: &[f64],
    i_slice: Option<&[f64]>,
    peaks: &[usize],
    valleys: &[usize],
    dv_total: f64,
) -> Vec<(usize, usize, usize)> {
    let mut triples = Vec::new();
    let count = peaks.len().min(valleys.len().saturating_sub(1));
    for k in 0..count {
        let s = valleys[k];
        let p = peaks[k];
        let e = valleys[k + 1];
        if p <= s || e <= p + 1 {
            continue;
        }
        let dt_d = t[e] - t[p];
        if dt_d <= 0.0 {
            continue;
        }
        if (v[p] - v[e]) < dv_total * 0.2 {
            continue;
        }
        if let Some(i_arr) = i_slice {
            let mean_abs_i =
                i_arr[p + 1..=e].iter().map(|x| x.abs()).sum::<f64>() / (e - p) as f64;
            if mean_abs_i < 1e-9 {
                continue;
            }
        }
        triples.push((s, p, e));
    }
    triples
}

#[allow(clippy::too_many_arguments)]
fn compute_single_cycle(
    cycle: u32,
    s_idx: usize,
    p_idx: usize,
    v_idx: usize,
    t: &[f64],
    v: &[f64],
    i_slice: Option<&[f64]>,
    r_slice: Option<&[f64]>,
    ir_mode: IrDropMode,
    sys_i_a: f64,
    mass_g: f64,
    area_cm2: f64,
) -> Option<GcdCycleMetrics> {
    let dt_charge = (t[p_idx] - t[s_idx]).max(1e-9);
    let dt_discharge = t[v_idx] - t[p_idx];
    if dt_discharge <= 0.0 || v_idx <= p_idx + 1 {
        return None;
    }

    let d_len = v_idx - p_idx;
    let i_start = p_idx + ((0.02 * d_len as f64) as usize).max(1);
    let i_end = (p_idx + ((0.15 * d_len as f64) as usize).max(4)).min(v_idx);

    let (v_extrap_lin, r2_lin, ir_fit_slope, ir_fit_intercept) = if i_end > i_start + 1 {
        if let Some(fit) = linear_regression(&t[i_start..=i_end], &v[i_start..=i_end]) {
            (
                fit.slope * t[p_idx] + fit.intercept,
                fit.r_squared,
                fit.slope,
                fit.intercept,
            )
        } else {
            (v[p_idx + 1], 0.0, 0.0, v[p_idx + 1])
        }
    } else {
        (v[p_idx + 1], 0.0, 0.0, v[p_idx + 1])
    };

    let v_peak = v[p_idx];
    let v_next = v[p_idx + 1];
    let v_valley = v[v_idx];

    let is_lin_valid = r2_lin >= 0.85 && v_extrap_lin >= v_valley && v_extrap_lin <= v_peak;
    let (v_extrap, ir_mode_used) = match ir_mode {
        IrDropMode::ForcedLinear => (v_extrap_lin, "ForcedLinear"),
        IrDropMode::Traditional => (v_next, "Traditional"),
        IrDropMode::Auto => {
            if is_lin_valid {
                (v_extrap_lin, "Auto(Linear)")
            } else {
                (v_next, "Auto(First-Point)")
            }
        }
    };

    let ir_drop_v = (v_peak - v_extrap).max(0.0);
    let dv_eff = (v_extrap - v_valley).max(1e-9);

    let (i_dis_a, i_chg_a, delta_i_step) = if let Some(i_arr) = i_slice {
        let id = i_arr[p_idx + 1..=v_idx]
            .iter()
            .map(|x| x.abs())
            .sum::<f64>()
            / (v_idx - p_idx) as f64;
        let ic = i_arr[s_idx..=p_idx]
            .iter()
            .map(|x| x.abs())
            .sum::<f64>()
            / (p_idx - s_idx + 1) as f64;
        let di = (i_arr[p_idx] - i_arr[p_idx + 1]).abs().max(2.0 * id);
        (id, ic, di)
    } else {
        (sys_i_a.abs(), sys_i_a.abs(), 2.0 * sys_i_a.abs())
    };

    let esr_ohm = if delta_i_step > 1e-12 {
        ir_drop_v / delta_i_step
    } else {
        0.0
    };

    // Ideal linear capacitance: I * dt / (m * dV)
    let c_mass_linear_f_g = (i_dis_a * dt_discharge) / (mass_g * dv_eff);
    let c_area_linear_f_cm2 = (i_dis_a * dt_discharge) / (area_cm2 * dv_eff);

    // Nonlinear integral capacitance (EN IEC 62391-1):
    // C_m = 2 * I * ∫_{t_p}^{t_v} (V(t) - V_min) dt / (m * dV_eff^2)
    // Integrates from discharge start after instantaneous IR drop (v_extrap at t[p_idx]) through v_idx.
    let mut t_dis = Vec::with_capacity(v_idx - p_idx + 1);
    let mut v_dis_rel = Vec::with_capacity(v_idx - p_idx + 1);
    let mut v_dis_abs = Vec::with_capacity(v_idx - p_idx + 1);
    t_dis.push(t[p_idx]);
    v_dis_rel.push((v_extrap - v_valley).max(0.0));
    v_dis_abs.push(v_extrap);
    for k in (p_idx + 1)..=v_idx {
        t_dis.push(t[k]);
        v_dis_rel.push((v[k] - v_valley).max(0.0));
        v_dis_abs.push(v[k]);
    }
    let int_v_rel_dt = trapezoid(&t_dis, &v_dis_rel);
    let int_v_abs_dt = trapezoid(&t_dis, &v_dis_abs);

    let c_mass_iec_f_g = (2.0 * i_dis_a * int_v_rel_dt) / (mass_g * dv_eff * dv_eff);
    let c_area_iec_f_cm2 = (2.0 * i_dis_a * int_v_rel_dt) / (area_cm2 * dv_eff * dv_eff);

    // Capacity [mAh/g] = (I[A] * dt[s]) / (3.6 * m[g]); [mAh/cm²] = (I[A] * dt[s]) / (3.6 * A[cm²])
    let q_discharge_mah_g = (i_dis_a * dt_discharge) / (3.6 * mass_g);
    let q_discharge_mah_cm2 = (i_dis_a * dt_discharge) / (3.6 * area_cm2);
    let q_charge_mah_g = (i_chg_a * dt_charge) / (3.6 * mass_g);
    let q_charge_mah_cm2 = (i_chg_a * dt_charge) / (3.6 * area_cm2);

    let ce_pct = if q_charge_mah_g > 1e-12 {
        (q_discharge_mah_g / q_charge_mah_g) * 100.0
    } else {
        (dt_discharge / dt_charge) * 100.0
    };

    // Charge & discharge energies for Energy Efficiency (EE) & Ragone Plot
    let int_v_chg_dt = trapezoid(&t[s_idx..=p_idx], &v[s_idx..=p_idx]);
    let e_chg_j = i_chg_a * int_v_chg_dt;
    let e_dis_j = i_dis_a * int_v_abs_dt;
    let ee_pct = if e_chg_j > 1e-12 {
        (e_dis_j / e_chg_j) * 100.0
    } else {
        0.0
    };

    // Ragone (Mass): E [Wh/kg] = I * ∫V(t)dt / (3.6 * m[g]), P [W/kg] = 3600 * E / dt
    let energy_wh_kg = e_dis_j / (3.6 * mass_g);
    let power_w_kg = (3600.0 * energy_wh_kg) / dt_discharge;
    // Ragone (Area): E [µWh/cm²] = (e_dis_j / 3.6) * 1000 / A[cm²], P [mW/cm²] = (e_dis_j / dt) * 1000 / A[cm²]
    let energy_uwh_cm2 = (e_dis_j * 1000.0) / (3.6 * area_cm2);
    let power_mw_cm2 = (e_dis_j * 1000.0) / (dt_discharge * area_cm2);

    let mean_r_we_ohm = r_slice.map(|r| {
        let slice = &r[p_idx..=v_idx];
        let valid: Vec<f64> = slice.iter().copied().filter(|x| x.is_finite()).collect();
        if valid.is_empty() {
            0.0
        } else {
            valid.iter().sum::<f64>() / valid.len() as f64
        }
    });

    Some(GcdCycleMetrics {
        cycle,
        start_idx: s_idx,
        peak_idx: p_idx,
        valley_idx: v_idx,
        dt_charge_s: dt_charge,
        dt_discharge_s: dt_discharge,
        applied_current_a: i_dis_a,
        v_peak_v: v_peak,
        v_valley_v: v_valley,
        v_extrap_v: v_extrap,
        ir_drop_v,
        ir_fit_r2: r2_lin,
        ir_fit_slope,
        ir_fit_intercept,
        ir_fit_start_idx: i_start,
        ir_fit_end_idx: i_end,
        ir_mode_used: ir_mode_used.to_string(),
        esr_ohm,
        mean_r_we_ohm,
        c_mass_linear_f_g,
        c_mass_iec_f_g,
        c_area_linear_f_cm2,
        c_area_iec_f_cm2,
        q_discharge_mah_g,
        q_discharge_mah_cm2,
        q_charge_mah_g,
        q_charge_mah_cm2,
        coulombic_efficiency_pct: ce_pct,
        energy_efficiency_pct: ee_pct,
        energy_wh_kg,
        power_w_kg,
        energy_uwh_cm2,
        power_mw_cm2,
        retention_pct: 100.0,
    })
}

fn select_representative_cycles(total: usize, max_curves: usize) -> Vec<usize> {
    if total <= max_curves {
        return (0..total).collect();
    }
    let mut out = Vec::with_capacity(max_curves);
    for k in 0..max_curves {
        let idx = (k * (total - 1)) / (max_curves - 1);
        out.push(idx);
    }
    out.dedup();
    out
}

/// Maximum number of rendered points per branch in `plateau_curves` and `dqdv_curves`
/// to keep JSON IPC payloads tiny and WebView2 plotting at >=60 FPS even on massive GCD files.
pub const MAX_GCD_CURVE_POINTS: usize = 600;

fn cap_curve_branch(x: Vec<f64>, y: Vec<f64>, max_points: usize) -> (Vec<f64>, Vec<f64>) {
    let n = x.len().min(y.len());
    if n <= max_points {
        return (x, y);
    }
    let ds = crate::ir::downsample::downsample_lttb_minmax(&x[..n], &y[..n], max_points);
    (ds.x, ds.y)
}

fn compute_plateau_curve(
    cyc: &GcdCycleMetrics,
    t: &[f64],
    v: &[f64],
    i_slice: Option<&[f64]>,
    mass_g: f64,
    area_cm2: f64,
) -> GcdPlateauCurve {
    let mass_to_area = mass_g / area_cm2.max(1e-12);
    let build_branch = |start: usize, end: usize| -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        if end <= start {
            return (Vec::new(), Vec::new(), Vec::new());
        }
        let len = end - start + 1;
        let mut q_full = Vec::with_capacity(len);
        let mut v_full = Vec::with_capacity(len);
        let mut cum_q = 0.0;
        q_full.push(0.0);
        v_full.push(v[start]);
        for k in 1..len {
            let dt = (t[start + k] - t[start + k - 1]).max(0.0);
            let i_a = i_slice
                .map(|arr| 0.5 * (arr[start + k].abs() + arr[start + k - 1].abs()))
                .unwrap_or(cyc.applied_current_a);
            cum_q += (i_a * dt) / (3.6 * mass_g);
            q_full.push(cum_q);
            v_full.push(v[start + k]);
        }
        let (q_cap, v_cap) = cap_curve_branch(q_full, v_full, MAX_GCD_CURVE_POINTS);
        let q_area: Vec<f64> = q_cap.iter().map(|&qg| qg * mass_to_area).collect();
        (q_cap, v_cap, q_area)
    };

    let (charge_q_mah_g, charge_v, charge_q_mah_cm2) = build_branch(cyc.start_idx, cyc.peak_idx);
    let (discharge_q_mah_g, discharge_v, discharge_q_mah_cm2) =
        build_branch(cyc.peak_idx, cyc.valley_idx);
    GcdPlateauCurve {
        cycle: cyc.cycle,
        charge_q_mah_g,
        charge_v,
        discharge_q_mah_g,
        discharge_v,
        charge_q_mah_cm2,
        discharge_q_mah_cm2,
    }
}

/// Extract exact single-cycle discharge waveform and linear IR fit anchors for interactive inspection.
pub fn extract_gcd_cycle_ir_profile(
    dataset: &ElectrochemDataset,
    cyc: &GcdCycleMetrics,
) -> Result<GcdCycleIrProfile> {
    let n = dataset.time_s.len().min(dataset.e_we_v.len());
    if n == 0 || cyc.peak_idx >= n || cyc.valley_idx >= n || cyc.valley_idx <= cyc.peak_idx {
        return Err(ElectrochemError::Analysis {
            module: "gcd_battery".to_string(),
            message: format!("Cycle {} indices out of range for IR profile extraction.", cyc.cycle),
        });
    }

    let pre_ctx = cyc.peak_idx.saturating_sub(cyc.start_idx).min(8);
    let win_start = cyc.peak_idx - pre_ctx;
    let win_end = cyc.valley_idx;
    let total_len = win_end - win_start + 1;
    let stride = (total_len / 600).max(1);

    let mut time_s = Vec::with_capacity((total_len / stride) + 12);
    let mut voltage_v = Vec::with_capacity((total_len / stride) + 12);
    for idx in win_start..=win_end {
        let must_keep = idx == win_start
            || idx == cyc.peak_idx
            || idx == cyc.peak_idx + 1
            || idx == cyc.ir_fit_start_idx
            || idx == cyc.ir_fit_end_idx
            || idx == win_end
            || (idx >= cyc.peak_idx && idx <= cyc.ir_fit_end_idx);
        if must_keep || (idx - win_start) % stride == 0 {
            time_s.push(dataset.time_s[idx]);
            voltage_v.push(dataset.e_we_v[idx]);
        }
    }

    let fit_s = cyc.ir_fit_start_idx.min(n - 1);
    let fit_e = cyc.ir_fit_end_idx.min(n - 1);

    Ok(GcdCycleIrProfile {
        cycle: cyc.cycle,
        t_peak_s: dataset.time_s[cyc.peak_idx],
        v_peak_v: cyc.v_peak_v,
        v_extrap_v: cyc.v_extrap_v,
        t_fit_start_s: dataset.time_s[fit_s],
        t_fit_end_s: dataset.time_s[fit_e],
        ir_fit_slope: cyc.ir_fit_slope,
        ir_fit_intercept: cyc.ir_fit_intercept,
        ir_fit_r2: cyc.ir_fit_r2,
        ir_drop_v: cyc.ir_drop_v,
        esr_ohm: cyc.esr_ohm,
        ir_mode_used: cyc.ir_mode_used.clone(),
        time_s,
        voltage_v,
    })
}

#[allow(clippy::too_many_arguments)]
fn compute_dq_dv(
    cyc: &GcdCycleMetrics,
    t: &[f64],
    v: &[f64],
    i_slice: Option<&[f64]>,
    mass_g: f64,
    area_cm2: f64,
    smooth_window: usize,
    poly_order: usize,
) -> DqDvCurve {
    let mass_to_area = mass_g / area_cm2.max(1e-12);
    let branch_dqdv = |start: usize, end: usize, sign: f64| -> (Vec<f64>, Vec<f64>) {
        if end <= start + 3 {
            return (Vec::new(), Vec::new());
        }
        let len = end - start + 1;
        let v_raw = &v[start..=end];
        let v_sm = if smooth_window >= 5 && len > smooth_window {
            savgol_smooth(v_raw, smooth_window | 1, poly_order.min(3))
        } else {
            v_raw.to_vec()
        };

        // Cumulative specific capacity Q(t) in mAh/g
        let mut q = vec![0.0; len];
        for k in 1..len {
            let dt = (t[start + k] - t[start + k - 1]).max(0.0);
            let i_a = i_slice
                .map(|arr| 0.5 * (arr[start + k].abs() + arr[start + k - 1].abs()))
                .unwrap_or(cyc.applied_current_a);
            q[k] = q[k - 1] + (i_a * dt) / (3.6 * mass_g);
        }

        let mut out_v = Vec::with_capacity(len);
        let mut out_dqdv = Vec::with_capacity(len);
        for k in 1..len - 1 {
            let dv = v_sm[k + 1] - v_sm[k - 1];
            let dq = q[k + 1] - q[k - 1];
            if dv.abs() > 1e-5 {
                out_v.push(v_sm[k]);
                out_dqdv.push(sign * (dq / dv).abs());
            }
        }
        if out_dqdv.len() > smooth_window && smooth_window >= 5 {
            out_dqdv = savgol_smooth(&out_dqdv, smooth_window | 1, poly_order.min(3));
        }
        (out_v, out_dqdv)
    };

    let (chg_v_full, chg_dqdv_full) = branch_dqdv(cyc.start_idx, cyc.peak_idx, 1.0);
    let (dis_v_full, dis_dqdv_full) = branch_dqdv(cyc.peak_idx + 1, cyc.valley_idx, -1.0);

    // Detect plateau peaks strictly on 100% full-resolution dQ/dV arrays first
    let mut plateaus = Vec::new();
    if chg_dqdv_full.len() >= 5 {
        let max_c = chg_dqdv_full.iter().copied().fold(0.0f64, f64::max);
        for idx in find_local_peaks(&chg_dqdv_full, max_c * 0.2, (chg_dqdv_full.len() / 10).max(3)) {
            let val_g = chg_dqdv_full[idx];
            plateaus.push(DqDvPlateau {
                potential_v: chg_v_full[idx],
                dq_dv_mah_g_v: val_g,
                dq_dv_mah_cm2_v: val_g * mass_to_area,
                phase: "charge".to_string(),
            });
        }
    }
    if dis_dqdv_full.len() >= 5 {
        let abs_d: Vec<f64> = dis_dqdv_full.iter().map(|x| x.abs()).collect();
        let max_d = abs_d.iter().copied().fold(0.0f64, f64::max);
        for idx in find_local_peaks(&abs_d, max_d * 0.2, (abs_d.len() / 10).max(3)) {
            let val_g = dis_dqdv_full[idx];
            plateaus.push(DqDvPlateau {
                potential_v: dis_v_full[idx],
                dq_dv_mah_g_v: val_g,
                dq_dv_mah_cm2_v: val_g * mass_to_area,
                phase: "discharge".to_string(),
            });
        }
    }

    // Cap IPC output curves to <= 600 points per branch via LTTB
    let (chg_v, chg_dqdv) = cap_curve_branch(chg_v_full, chg_dqdv_full, MAX_GCD_CURVE_POINTS);
    let (dis_v, dis_dqdv) = cap_curve_branch(dis_v_full, dis_dqdv_full, MAX_GCD_CURVE_POINTS);
    let chg_dqdv_area: Vec<f64> = chg_dqdv.iter().map(|&y| y * mass_to_area).collect();
    let dis_dqdv_area: Vec<f64> = dis_dqdv.iter().map(|&y| y * mass_to_area).collect();

    DqDvCurve {
        cycle: cyc.cycle,
        charge_v: chg_v,
        charge_dq_dv: chg_dqdv,
        discharge_v: dis_v,
        discharge_dq_dv: dis_dqdv,
        charge_dq_dv_mah_cm2_v: chg_dqdv_area,
        discharge_dq_dv_mah_cm2_v: dis_dqdv_area,
        plateaus,
    }
}
