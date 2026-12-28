use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::{
    find_local_peaks, interp_linear, linear_regression, savgol_smooth, trapezoid, Diagnostic,
    LinearFit, FARADAY_C_MOL, GAS_CONST_J_MOL_K,
};
use crate::error::{ElectrochemError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeakPolarity {
    Anodic,
    Cathodic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CvCurveInput {
    pub id: String,
    pub scan_rate_v_s: f64,
    #[serde(default)]
    pub cycle_number: Option<u32>,
    pub potential_v: Vec<f64>,
    pub current_a: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CvPeak {
    pub curve_id: String,
    pub scan_rate_v_s: f64,
    #[serde(default)]
    pub cycle_number: Option<u32>,
    pub group: String,
    pub polarity: PeakPolarity,
    pub potential_v: f64,
    pub raw_current_a: f64,
    pub baseline_current_a: f64,
    pub corrected_current_a: f64,
    pub baseline_slope: f64,
    pub baseline_intercept: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CvPeakSearchOptions {
    pub prominence_frac: Option<f64>,
    pub e_min_v: Option<f64>,
    pub e_max_v: Option<f64>,
    pub min_peak_distance_mv: Option<f64>,
}

/// Split a single-cycle CV curve into `(anodic_v, anodic_i, cathodic_v, cathodic_i)`.
pub fn split_cv_branches(v: &[f64], i: &[f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = v.len().min(i.len());
    if n < 4 {
        return (v[..n].to_vec(), i[..n].to_vec(), Vec::new(), Vec::new());
    }
    let mut idx_min = 0usize;
    let mut idx_max = 0usize;
    for k in 1..n {
        if v[k] < v[idx_min] {
            idx_min = k;
        }
        if v[k] > v[idx_max] {
            idx_max = k;
        }
    }

    let (mut va, mut ia, mut vc, mut ic) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    if idx_max > idx_min {
        va.extend_from_slice(&v[idx_min..=idx_max]);
        ia.extend_from_slice(&i[idx_min..=idx_max]);
        // Cathodic sweep wraps from idx_max..n then 0..idx_min
        vc.extend_from_slice(&v[idx_max..n]);
        ic.extend_from_slice(&i[idx_max..n]);
        vc.extend_from_slice(&v[0..=idx_min]);
        ic.extend_from_slice(&i[0..=idx_min]);
    } else {
        vc.extend_from_slice(&v[idx_max..=idx_min]);
        ic.extend_from_slice(&i[idx_max..=idx_min]);
        va.extend_from_slice(&v[idx_min..n]);
        ia.extend_from_slice(&i[idx_min..n]);
        va.extend_from_slice(&v[0..=idx_max]);
        ia.extend_from_slice(&i[0..=idx_max]);
    }
    (va, ia, vc, ic)
}

/// True tangent / pre-onset linear capacitive baseline subtraction.
/// Fits a linear capacitive foot `I_base(V) = m * V + b` on the pre-onset window immediately
/// before the Faradaic peak (never hardcoded multipliers), then evaluates `I_corr = I_raw - I_base(E_p)`.
pub fn fit_pre_onset_baseline(
    v_branch: &[f64],
    i_branch: &[f64],
    peak_v: f64,
    peak_i: f64,
    polarity: PeakPolarity,
    pre_window_frac: f64,
) -> (f64, f64, f64, f64) {
    let n = v_branch.len().min(i_branch.len());
    if n < 6 {
        return (0.0, 0.0, 0.0, peak_i);
    }
    let v_min = v_branch.iter().copied().fold(f64::INFINITY, f64::min);
    let v_max = v_branch.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = (v_max - v_min).max(1e-6);
    let near = span * (pre_window_frac * 0.6).clamp(0.05, 0.25);
    let far = span * (pre_window_frac * 1.6).clamp(0.12, 0.55);

    let mut bx = Vec::new();
    let mut by = Vec::new();
    for k in 0..n {
        let in_foot = match polarity {
            PeakPolarity::Anodic => v_branch[k] >= peak_v - far && v_branch[k] <= peak_v - near,
            PeakPolarity::Cathodic => v_branch[k] <= peak_v + far && v_branch[k] >= peak_v + near,
        };
        if in_foot {
            bx.push(v_branch[k]);
            by.push(i_branch[k]);
        }
    }

    if bx.len() < 3 {
        // Fallback: take earliest 15% of branch points as pre-onset capacitive foot
        let mut pairs: Vec<(f64, f64)> = v_branch
            .iter()
            .copied()
            .zip(i_branch.iter().copied())
            .collect();
        match polarity {
            PeakPolarity::Anodic => pairs.sort_by(|a, b| a.0.total_cmp(&b.0)),
            PeakPolarity::Cathodic => pairs.sort_by(|a, b| b.0.total_cmp(&a.0)),
        }
        let take = (pairs.len() / 6).max(3).min(pairs.len());
        bx = pairs[..take].iter().map(|p| p.0).collect();
        by = pairs[..take].iter().map(|p| p.1).collect();
    }

    if let Some(fit) = linear_regression(&bx, &by) {
        let base_at_peak = fit.slope * peak_v + fit.intercept;
        let corrected = peak_i - base_at_peak;
        // Guard against pathological extrapolation flipping peak sign
        let sign_valid = match polarity {
            PeakPolarity::Anodic => corrected > 0.0,
            PeakPolarity::Cathodic => corrected < 0.0,
        };
        if sign_valid {
            return (fit.slope, fit.intercept, base_at_peak, corrected);
        }
    }
    (0.0, 0.0, 0.0, peak_i)
}

/// Assign automatic multi-peak group labels (`A`, `B`, `C`, ...) by proximity in potential.
fn assign_peak_group(existing: &[CvPeak], v: f64, tol_v: f64) -> String {
    let mut group_means: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    for p in existing {
        let entry = group_means.entry(p.group.clone()).or_insert((0.0, 0));
        entry.0 += p.potential_v;
        entry.1 += 1;
    }
    let mut best_group = None;
    let mut best_dist = f64::INFINITY;
    for (g, (sum_v, cnt)) in &group_means {
        let dist = ((sum_v / *cnt as f64) - v).abs();
        if dist < best_dist {
            best_dist = dist;
            best_group = Some(g.clone());
        }
    }
    if best_dist <= tol_v {
        if let Some(g) = best_group {
            return g;
        }
    }
    for ch in 'A'..='Z' {
        let s = ch.to_string();
        if !group_means.contains_key(&s) {
            return s;
        }
    }
    "A".to_string()
}

/// Automatic peak picker over a set of CV curves (anodic + cathodic branches with true baseline subtraction).
pub fn auto_pick_peaks(curves: &[CvCurveInput], prominence_frac: f64) -> Vec<CvPeak> {
    auto_pick_peaks_with_options(
        curves,
        &CvPeakSearchOptions {
            prominence_frac: Some(prominence_frac),
            ..Default::default()
        },
    )
}

/// Filter same-curve, same-polarity peaks closer than `min_dist_v`, keeping the stronger `|I|` peak.
fn suppress_close_peaks(mut candidates: Vec<CvPeak>, min_dist_v: f64) -> Vec<CvPeak> {
    if min_dist_v <= 0.0 || candidates.len() <= 1 {
        return candidates;
    }
    candidates.sort_by(|a, b| b.raw_current_a.abs().total_cmp(&a.raw_current_a.abs()));
    let mut kept: Vec<CvPeak> = Vec::with_capacity(candidates.len());
    for p in candidates {
        let too_close = kept.iter().any(|k| (k.potential_v - p.potential_v).abs() < min_dist_v);
        if !too_close {
            kept.push(p);
        }
    }
    kept.sort_by(|a, b| a.potential_v.total_cmp(&b.potential_v));
    kept
}

/// Automatic peak picker with optional potential window `[e_min_v, e_max_v]` and minimum peak distance (mV).
pub fn auto_pick_peaks_with_options(
    curves: &[CvCurveInput],
    opts: &CvPeakSearchOptions,
) -> Vec<CvPeak> {
    let prominence_frac = opts.prominence_frac.unwrap_or(0.08);
    let e_lo = match (opts.e_min_v, opts.e_max_v) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        _ => None,
    };
    let e_hi = match (opts.e_min_v, opts.e_max_v) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (None, Some(b)) => Some(b),
        _ => None,
    };
    let in_window = |v: f64| -> bool {
        if let Some(lo) = e_lo {
            if v < lo {
                return false;
            }
        }
        if let Some(hi) = e_hi {
            if v > hi {
                return false;
            }
        }
        true
    };
    let min_dist_v = opts.min_peak_distance_mv.unwrap_or(0.0).max(0.0) * 1e-3;

    let mut all_peaks = Vec::new();
    for curve in curves {
        let (va, ia, vc, ic) = split_cv_branches(&curve.potential_v, &curve.current_a);
        let i_span = curve
            .current_a
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
            - curve
                .current_a
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
        let prom = (i_span * prominence_frac.clamp(0.02, 0.5)).max(1e-12);

        // Anodic peaks
        if va.len() >= 5 {
            let smooth_ia = savgol_smooth(&ia, (va.len() / 25).clamp(5, 21) | 1, 3);
            let p_idxs = find_local_peaks(&smooth_ia, prom, (va.len() / 12).max(3));
            let mut anodic_candidates = Vec::new();
            for idx in p_idxs {
                let pv = va[idx];
                let pi = ia[idx];
                if pi > 0.0 && in_window(pv) {
                    let (m, b, base_i, corr_i) =
                        fit_pre_onset_baseline(&va, &ia, pv, pi, PeakPolarity::Anodic, 0.25);
                    anodic_candidates.push(CvPeak {
                        curve_id: curve.id.clone(),
                        scan_rate_v_s: curve.scan_rate_v_s,
                        cycle_number: curve.cycle_number,
                        group: String::new(),
                        polarity: PeakPolarity::Anodic,
                        potential_v: pv,
                        raw_current_a: pi,
                        baseline_current_a: base_i,
                        corrected_current_a: corr_i,
                        baseline_slope: m,
                        baseline_intercept: b,
                    });
                }
            }
            for mut p in suppress_close_peaks(anodic_candidates, min_dist_v) {
                p.group = assign_peak_group(&all_peaks, p.potential_v, 0.25);
                all_peaks.push(p);
            }
        }

        // Cathodic peaks (minima in current -> maxima in -current)
        if vc.len() >= 5 {
            let neg_ic: Vec<f64> = ic.iter().map(|x| -*x).collect();
            let smooth_neg = savgol_smooth(&neg_ic, (vc.len() / 25).clamp(5, 21) | 1, 3);
            let p_idxs = find_local_peaks(&smooth_neg, prom, (vc.len() / 12).max(3));
            let mut cathodic_candidates = Vec::new();
            for idx in p_idxs {
                let pv = vc[idx];
                let pi = ic[idx];
                if pi < 0.0 && in_window(pv) {
                    let (m, b, base_i, corr_i) =
                        fit_pre_onset_baseline(&vc, &ic, pv, pi, PeakPolarity::Cathodic, 0.25);
                    cathodic_candidates.push(CvPeak {
                        curve_id: curve.id.clone(),
                        scan_rate_v_s: curve.scan_rate_v_s,
                        cycle_number: curve.cycle_number,
                        group: String::new(),
                        polarity: PeakPolarity::Cathodic,
                        potential_v: pv,
                        raw_current_a: pi,
                        baseline_current_a: base_i,
                        corrected_current_a: corr_i,
                        baseline_slope: m,
                        baseline_intercept: b,
                    });
                }
            }
            for mut p in suppress_close_peaks(cathodic_candidates, min_dist_v) {
                p.group = assign_peak_group(&all_peaks, p.potential_v, 0.25);
                all_peaks.push(p);
            }
        }
    }
    all_peaks
}

/// Interactive point snap peak selector.
pub fn pick_peak_by_point(
    curve: &CvCurveInput,
    target_v: f64,
    target_i: f64,
    group: &str,
) -> Option<CvPeak> {
    let polarity = if target_i >= 0.0 {
        PeakPolarity::Anodic
    } else {
        PeakPolarity::Cathodic
    };
    let (va, ia, vc, ic) = split_cv_branches(&curve.potential_v, &curve.current_a);
    let (vb, ib) = match polarity {
        PeakPolarity::Anodic => (&va, &ia),
        PeakPolarity::Cathodic => (&vc, &ic),
    };
    if vb.is_empty() {
        return None;
    }
    let v_span = (vb.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - vb.iter().copied().fold(f64::INFINITY, f64::min))
        .max(1e-6);
    let window = v_span * 0.05;
    let mut best_idx = None;
    let mut best_val = match polarity {
        PeakPolarity::Anodic => f64::NEG_INFINITY,
        PeakPolarity::Cathodic => f64::INFINITY,
    };
    for (k, (&v, &i)) in vb.iter().zip(ib.iter()).enumerate() {
        if (v - target_v).abs() <= window {
            let better = match polarity {
                PeakPolarity::Anodic => i > best_val,
                PeakPolarity::Cathodic => i < best_val,
            };
            if better {
                best_val = i;
                best_idx = Some(k);
            }
        }
    }
    let idx = best_idx?;
    let pv = vb[idx];
    let pi = ib[idx];
    let (m, b, base_i, corr_i) = fit_pre_onset_baseline(vb, ib, pv, pi, polarity, 0.25);
    Some(CvPeak {
        curve_id: curve.id.clone(),
        scan_rate_v_s: curve.scan_rate_v_s,
        cycle_number: curve.cycle_number,
        group: group.to_string(),
        polarity,
        potential_v: pv,
        raw_current_a: pi,
        baseline_current_a: base_i,
        corrected_current_a: corr_i,
        baseline_slope: m,
        baseline_intercept: b,
    })
}

/// Interactive line-intersection peak selector across multiple CV scan rates.
pub fn pick_peaks_by_line(
    curves: &[CvCurveInput],
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    group: &str,
) -> Vec<CvPeak> {
    let dx = x2 - x1;
    let dy = y2 - y1;
    if dx.abs() < 1e-12 && dy.abs() < 1e-12 {
        return Vec::new();
    }
    let margin_x = dx.abs() * 0.1;
    let margin_y = dy.abs() * 0.1;
    let xmin = x1.min(x2) - margin_x;
    let xmax = x1.max(x2) + margin_x;
    let ymin = y1.min(y2) - margin_y;
    let ymax = y1.max(y2) + margin_y;

    let mut peaks = Vec::new();
    for curve in curves {
        let n = curve.potential_v.len().min(curve.current_a.len());
        if n < 2 {
            continue;
        }
        let cross: Vec<f64> = (0..n)
            .map(|k| dx * (curve.current_a[k] - y1) - dy * (curve.potential_v[k] - x1))
            .collect();
        for k in 0..n - 1 {
            if cross[k].signum() != cross[k + 1].signum() {
                let px = curve.potential_v[k];
                let py = curve.current_a[k];
                if (xmin..=xmax).contains(&px) && (ymin..=ymax).contains(&py) {
                    if let Some(p) = pick_peak_by_point(curve, px, py, group) {
                        if !peaks.iter().any(|e: &CvPeak| {
                            e.curve_id == p.curve_id
                                && e.polarity == p.polarity
                                && (e.potential_v - p.potential_v).abs() < 1e-3
                        }) {
                            peaks.push(p);
                        }
                    }
                }
            }
        }
    }
    peaks
}

/// Interactive Box ROI peak selector across multiple CV scan rates.
pub fn pick_peaks_by_box(
    curves: &[CvCurveInput],
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
    group: &str,
) -> Vec<CvPeak> {
    let (lo_x, hi_x) = (xmin.min(xmax), xmin.max(xmax));
    let (lo_y, hi_y) = (ymin.min(ymax), ymin.max(ymax));
    let mut peaks = Vec::new();

    for curve in curves {
        let (va, ia, vc, ic) = split_cv_branches(&curve.potential_v, &curve.current_a);

        // Anodic maximum in box
        let mut best_a: Option<(f64, f64)> = None;
        for (&v, &i) in va.iter().zip(ia.iter()) {
            if (lo_x..=hi_x).contains(&v)
                && (lo_y..=hi_y).contains(&i)
                && i >= 0.0
                && best_a.is_none_or(|(_, bi)| i > bi)
            {
                best_a = Some((v, i));
            }
        }
        if let Some((pv, pi)) = best_a {
            let (m, b, base_i, corr_i) =
                fit_pre_onset_baseline(&va, &ia, pv, pi, PeakPolarity::Anodic, 0.25);
            peaks.push(CvPeak {
                curve_id: curve.id.clone(),
                scan_rate_v_s: curve.scan_rate_v_s,
                cycle_number: curve.cycle_number,
                group: group.to_string(),
                polarity: PeakPolarity::Anodic,
                potential_v: pv,
                raw_current_a: pi,
                baseline_current_a: base_i,
                corrected_current_a: corr_i,
                baseline_slope: m,
                baseline_intercept: b,
            });
        }

        // Cathodic minimum in box
        let mut best_c: Option<(f64, f64)> = None;
        for (&v, &i) in vc.iter().zip(ic.iter()) {
            if (lo_x..=hi_x).contains(&v)
                && (lo_y..=hi_y).contains(&i)
                && i < 0.0
                && best_c.is_none_or(|(_, bi)| i < bi)
            {
                best_c = Some((v, i));
            }
        }
        if let Some((pv, pi)) = best_c {
            let (m, b, base_i, corr_i) =
                fit_pre_onset_baseline(&vc, &ic, pv, pi, PeakPolarity::Cathodic, 0.25);
            peaks.push(CvPeak {
                curve_id: curve.id.clone(),
                scan_rate_v_s: curve.scan_rate_v_s,
                cycle_number: curve.cycle_number,
                group: group.to_string(),
                polarity: PeakPolarity::Cathodic,
                potential_v: pv,
                raw_current_a: pi,
                baseline_current_a: base_i,
                corrected_current_a: corr_i,
                baseline_slope: m,
                baseline_intercept: b,
            });
        }
    }
    peaks
}

// =========================================================================
// 1. Dunn's Method: i(V)/v^(1/2) = k1(V) * v^(1/2) + k2(V)
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DunnScanContribution {
    pub scan_rate_v_s: f64,
    pub capacitive_pct: f64,
    pub diffusion_pct: f64,
    pub total_area: f64,
    pub capacitive_area: f64,
    pub i_total_anodic: Vec<f64>,
    pub i_cap_anodic: Vec<f64>,
    pub i_total_cathodic: Vec<f64>,
    pub i_cap_cathodic: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DunnResult {
    pub v_grid_anodic: Vec<f64>,
    pub v_grid_cathodic: Vec<f64>,
    pub k1_anodic: Vec<f64>,
    pub k2_anodic: Vec<f64>,
    pub r2_anodic: Vec<f64>,
    pub k1_cathodic: Vec<f64>,
    pub k2_cathodic: Vec<f64>,
    pub r2_cathodic: Vec<f64>,
    pub mean_r2: f64,
    pub contributions: Vec<DunnScanContribution>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn run_dunns_method(
    curves: &[CvCurveInput],
    grid_points: usize,
    smooth_window: usize,
) -> Result<DunnResult> {
    let mut valid: Vec<&CvCurveInput> = curves
        .iter()
        .filter(|c| c.scan_rate_v_s > 0.0 && c.potential_v.len() >= 10)
        .collect();
    if valid.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "cv_dunn".to_string(),
            message: "Dunn's method requires at least 2 CV curves with positive scan rates."
                .to_string(),
        });
    }
    valid.sort_by(|a, b| a.scan_rate_v_s.total_cmp(&b.scan_rate_v_s));

    let global_vmin = valid
        .iter()
        .map(|c| {
            c.potential_v
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min)
        })
        .fold(f64::NEG_INFINITY, f64::max);
    let global_vmax = valid
        .iter()
        .map(|c| {
            c.potential_v
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max)
        })
        .fold(f64::INFINITY, f64::min);

    let span = global_vmax - global_vmin;
    if span <= 1e-6 {
        return Err(ElectrochemError::Analysis {
            module: "cv_dunn".to_string(),
            message: "No overlapping potential window across scan rates.".to_string(),
        });
    }
    let margin = span * 0.01;
    let vmin = global_vmin + margin;
    let vmax = global_vmax - margin;
    let n_grid = grid_points.clamp(20, 2000);
    let step = (vmax - vmin) / (n_grid - 1) as f64;
    let v_grid_a: Vec<f64> = (0..n_grid).map(|k| vmin + k as f64 * step).collect();
    let v_grid_c: Vec<f64> = (0..n_grid).map(|k| vmax - k as f64 * step).collect();

    // Interpolate all curves in parallel
    let interp_rows: Vec<(f64, Vec<f64>, Vec<f64>)> = valid
        .par_iter()
        .map(|c| {
            let i_use = if smooth_window >= 5 && c.current_a.len() > smooth_window {
                savgol_smooth(&c.current_a, smooth_window | 1, 3)
            } else {
                c.current_a.clone()
            };
            let (va, ia, vc, ic) = split_cv_branches(&c.potential_v, &i_use);
            let ga = interp_linear(&va, &ia, &v_grid_a);
            let gc = interp_linear(&vc, &ic, &v_grid_c);
            (c.scan_rate_v_s, ga, gc)
        })
        .collect();

    let v_sqrt: Vec<f64> = interp_rows.iter().map(|r| r.0.sqrt()).collect();

    // Parallel point-wise OLS regression for k1(V), k2(V), R^2(V)
    let fit_branch = |is_anodic: bool| -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let res: Vec<(f64, f64, f64)> = (0..n_grid)
            .into_par_iter()
            .map(|g| {
                let y_norm: Vec<f64> = interp_rows
                    .iter()
                    .map(|(sr, ga, gc)| {
                        let val = if is_anodic { ga[g] } else { gc[g] };
                        val / sr.sqrt()
                    })
                    .collect();
                if let Some(fit) = linear_regression(&v_sqrt, &y_norm) {
                    (fit.slope, fit.intercept, fit.r_squared)
                } else {
                    (0.0, 0.0, 0.0)
                }
            })
            .collect();
        let mut k1 = Vec::with_capacity(n_grid);
        let mut k2 = Vec::with_capacity(n_grid);
        let mut r2 = Vec::with_capacity(n_grid);
        for (a, b, r) in res {
            k1.push(a);
            k2.push(b);
            r2.push(r);
        }
        (k1, k2, r2)
    };

    let (k1_a, k2_a, r2_a) = fit_branch(true);
    let (k1_c, k2_c, r2_c) = fit_branch(false);

    let mut diagnostics = Vec::new();
    let mean_r2 = (r2_a.iter().sum::<f64>() + r2_c.iter().sum::<f64>()) / (2.0 * n_grid as f64);

    if mean_r2 < 0.85 {
        diagnostics.push(Diagnostic::warn_with(
            "diag.DUNN_LOW_R2_POLARIZATION",
            format!(
                "Mean R² = {mean_r2:.3} (< 0.85): significant peak potential shift / polarization detected; Dunn's iso-potential separation may be biased."
            ),
            [("mean_r2", serde_json::json!(mean_r2))],
        ));
    }

    let mut contributions = Vec::with_capacity(interp_rows.len());
    let mut over_100_detected = false;
    for (sr, ga, gc) in &interp_rows {
        let i_cap_a: Vec<f64> = k1_a.iter().map(|&k| k * sr).collect();
        let i_cap_c: Vec<f64> = k1_c.iter().map(|&k| k * sr).collect();

        let abs_tot_a: Vec<f64> = ga.iter().map(|v| v.abs()).collect();
        let abs_tot_c: Vec<f64> = gc.iter().map(|v| v.abs()).collect();
        let abs_cap_a: Vec<f64> = i_cap_a.iter().map(|v| v.abs()).collect();
        let abs_cap_c: Vec<f64> = i_cap_c.iter().map(|v| v.abs()).collect();

        let total_area = trapezoid(&v_grid_a, &abs_tot_a).abs()
            + trapezoid(&v_grid_c, &abs_tot_c).abs();
        let cap_area = trapezoid(&v_grid_a, &abs_cap_a).abs()
            + trapezoid(&v_grid_c, &abs_cap_c).abs();

        let raw_pct = if total_area > 1e-30 {
            (cap_area / total_area) * 100.0
        } else {
            0.0
        };
        if raw_pct > 100.5 {
            over_100_detected = true;
        }
        let clamped_pct = raw_pct.clamp(0.0, 100.0);

        contributions.push(DunnScanContribution {
            scan_rate_v_s: *sr,
            capacitive_pct: clamped_pct,
            diffusion_pct: 100.0 - clamped_pct,
            total_area,
            capacitive_area: cap_area,
            i_total_anodic: ga.clone(),
            i_cap_anodic: i_cap_a,
            i_total_cathodic: gc.clone(),
            i_cap_cathodic: i_cap_c,
        });
    }

    if over_100_detected {
        diagnostics.push(Diagnostic::warn(
            "diag.DUNN_OVER_100_PCT",
            "Raw capacitive integral exceeded 100% of total CV area at one or more scan rates (typical of ohmic/peak-shift polarization); values clamped to [0, 100]%."
                .to_string(),
        ));
    }

    Ok(DunnResult {
        v_grid_anodic: v_grid_a,
        v_grid_cathodic: v_grid_c,
        k1_anodic: k1_a,
        k2_anodic: k2_a,
        r2_anodic: r2_a,
        k1_cathodic: k1_c,
        k2_cathodic: k2_c,
        r2_cathodic: r2_c,
        mean_r2,
        contributions,
        diagnostics,
    })
}

// =========================================================================
// 2. b-value, Randles-Sevcik, Laviron & Nicholson Kinetics
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendedKineticModel {
    Laviron,
    Nicholson,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BValueFit {
    pub b: f64,
    pub a: f64,
    pub r_squared: f64,
    pub std_err: f64,
    pub log_v: Vec<f64>,
    pub log_abs_ip: Vec<f64>,
    pub fitted_log_ip: Vec<f64>,
    pub residuals: Vec<f64>,
    pub regime: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RandlesSevcikFit {
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
    pub diffusion_coeff_cm2_s: f64,
    pub diffusion_coeff_m2_s: f64,
    pub v_sqrt: Vec<f64>,
    pub ip_a: Vec<f64>,
    pub fitted_ip_a: Vec<f64>,
    pub residuals: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LavironResult {
    pub alpha_a: f64,
    pub alpha_c: f64,
    pub alpha_avg: f64,
    pub e0_formal_v: f64,
    pub k0_s_inv: f64,
    pub r2_anodic: f64,
    pub r2_cathodic: f64,
    pub delta_ep_valid: bool,
    pub min_delta_ep_mv: f64,
    pub required_delta_ep_mv: f64,
    pub ln_v: Vec<f64>,
    pub epa_v: Vec<f64>,
    pub epc_v: Vec<f64>,
    pub fitted_epa_v: Vec<f64>,
    pub fitted_epc_v: Vec<f64>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NicholsonResult {
    pub k0_cm_s: f64,
    pub slope_psi_vs_inv_sqrt_v: f64,
    pub r_squared: f64,
    pub inv_sqrt_v: Vec<f64>,
    pub psi_values: Vec<f64>,
    pub delta_ep_mv: Vec<f64>,
    pub fitted_psi: Vec<f64>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KineticsParams {
    pub n_electrons: f64,
    pub temperature_k: f64,
    pub electrode_area_cm2: f64,
    /// Bulk concentration of electroactive species in mol/cm^3 (1 M = 1e-3 mol/cm^3)
    pub concentration_mol_cm3: f64,
    /// Optional known diffusion coefficient in cm^2/s for Nicholson (if None, uses Randles-Sevcik D)
    pub diffusion_coeff_cm2_s: Option<f64>,
    pub use_baseline_corrected: bool,
}

impl Default for KineticsParams {
    fn default() -> Self {
        Self {
            n_electrons: 1.0,
            temperature_k: 298.15,
            electrode_area_cm2: 1.0,
            concentration_mol_cm3: 1e-6, // 1 mM
            diffusion_coeff_cm2_s: None,
            use_baseline_corrected: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupKineticsResult {
    pub group: String,
    pub recommended_model: RecommendedKineticModel,
    pub b_anodic: Option<BValueFit>,
    pub b_cathodic: Option<BValueFit>,
    pub randles_anodic: Option<RandlesSevcikFit>,
    pub randles_cathodic: Option<RandlesSevcikFit>,
    pub laviron: Option<LavironResult>,
    pub nicholson: Option<NicholsonResult>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn run_kinetics_analysis(
    peaks: &[CvPeak],
    params: &KineticsParams,
) -> Result<Vec<GroupKineticsResult>> {
    if peaks.is_empty() {
        return Err(ElectrochemError::Analysis {
            module: "cv_kinetics".to_string(),
            message: "No CV peaks provided for kinetics analysis.".to_string(),
        });
    }
    let groups: BTreeSet<String> = peaks.iter().map(|p| p.group.clone()).collect();
    let mut results = Vec::new();

    for grp in groups {
        let mut a_peaks: Vec<&CvPeak> = peaks
            .iter()
            .filter(|p| p.group == grp && p.polarity == PeakPolarity::Anodic)
            .collect();
        let mut c_peaks: Vec<&CvPeak> = peaks
            .iter()
            .filter(|p| p.group == grp && p.polarity == PeakPolarity::Cathodic)
            .collect();
        a_peaks.sort_by(|x, y| x.scan_rate_v_s.total_cmp(&y.scan_rate_v_s));
        c_peaks.sort_by(|x, y| x.scan_rate_v_s.total_cmp(&y.scan_rate_v_s));

        let mut diagnostics = Vec::new();
        let ip_of = |p: &CvPeak| -> f64 {
            if params.use_baseline_corrected {
                p.corrected_current_a
            } else {
                p.raw_current_a
            }
        };

        let b_anodic = fit_b_value(&a_peaks, ip_of);
        let b_cathodic = fit_b_value(&c_peaks, ip_of);
        let randles_anodic = fit_randles_sevcik(&a_peaks, ip_of, params);
        let randles_cathodic = fit_randles_sevcik(&c_peaks, ip_of, params);

        let avg_b = match (&b_anodic, &b_cathodic) {
            (Some(a), Some(c)) => 0.5 * (a.b + c.b),
            (Some(a), None) => a.b,
            (None, Some(c)) => c.b,
            (None, None) => 0.5,
        };
        let recommended_model = if avg_b >= 0.75 {
            RecommendedKineticModel::Laviron
        } else {
            RecommendedKineticModel::Nicholson
        };

        // Match anodic & cathodic peaks sharing the same scan rate for Laviron & Nicholson
        let mut paired: Vec<(f64, f64, f64)> = Vec::new();
        for ap in &a_peaks {
            if let Some(cp) = c_peaks
                .iter()
                .find(|c| (c.scan_rate_v_s - ap.scan_rate_v_s).abs() <= ap.scan_rate_v_s * 1e-6 + 1e-12)
            {
                paired.push((ap.scan_rate_v_s, ap.potential_v, cp.potential_v));
            }
        }

        let laviron = if paired.len() >= 2 {
            run_laviron(&paired, params.n_electrons, params.temperature_k).ok()
        } else {
            None
        };

        let d_for_nicholson = params
            .diffusion_coeff_cm2_s
            .or_else(|| randles_anodic.as_ref().map(|r| r.diffusion_coeff_cm2_s))
            .or_else(|| randles_cathodic.as_ref().map(|r| r.diffusion_coeff_cm2_s))
            .unwrap_or(1e-5);

        let nicholson = if paired.len() >= 2 {
            run_nicholson(
                &paired,
                params.n_electrons,
                params.temperature_k,
                d_for_nicholson,
            )
            .ok()
        } else {
            None
        };

        let model_str = match recommended_model {
            RecommendedKineticModel::Laviron => "Laviron",
            RecommendedKineticModel::Nicholson => "Nicholson",
        };
        diagnostics.push(Diagnostic::info_with(
            "diag.KINETIC_MODEL_RECOMMENDATION",
            format!("Group {grp}: average b = {avg_b:.3} -> {model_str} model recommended."),
            [
                ("group", serde_json::json!(grp)),
                ("avg_b", serde_json::json!(avg_b)),
                ("model", serde_json::json!(model_str)),
            ],
        ));
        if !(0.35..=1.15).contains(&avg_b) {
            diagnostics.push(Diagnostic::warn_with(
                "diag.CV_B_VALUE_OUT_OF_RANGE",
                format!("Group {grp}: fitted b = {avg_b:.3} lies outside physical [0.35, 1.15] bounds."),
                [
                    ("group", serde_json::json!(grp)),
                    ("b", serde_json::json!(avg_b)),
                ],
            ));
        }
        if let Some(rs) = randles_anodic.as_ref().or(randles_cathodic.as_ref()) {
            if rs.r_squared < 0.95 {
                diagnostics.push(Diagnostic::warn_with(
                    "diag.CV_RANDLES_LOW_R2",
                    format!(
                        "Group {grp}: Randles-Sevcik R² = {:.4} (< 0.95); verify diffusion control or ohmic drop.",
                        rs.r_squared
                    ),
                    [
                        ("group", serde_json::json!(grp)),
                        ("r2", serde_json::json!(rs.r_squared)),
                    ],
                ));
            }
        }

        results.push(GroupKineticsResult {
            group: grp,
            recommended_model,
            b_anodic,
            b_cathodic,
            randles_anodic,
            randles_cathodic,
            laviron,
            nicholson,
            diagnostics,
        });
    }

    Ok(results)
}

fn fit_b_value<F: Fn(&CvPeak) -> f64>(peaks: &[&CvPeak], ip_of: F) -> Option<BValueFit> {
    if peaks.len() < 2 {
        return None;
    }
    let mut log_v = Vec::with_capacity(peaks.len());
    let mut log_i = Vec::with_capacity(peaks.len());
    for p in peaks {
        let ip = ip_of(p).abs();
        if p.scan_rate_v_s > 0.0 && ip > 0.0 {
            log_v.push(p.scan_rate_v_s.log10());
            log_i.push(ip.log10());
        }
    }
    let fit = linear_regression(&log_v, &log_i)?;
    let regime = if fit.slope <= 0.6 {
        "Diffusion-controlled".to_string()
    } else if fit.slope >= 0.85 {
        "Capacitive / surface-controlled".to_string()
    } else {
        "Mixed diffusion-capacitive".to_string()
    };
    Some(BValueFit {
        b: fit.slope,
        a: 10f64.powf(fit.intercept),
        r_squared: fit.r_squared,
        std_err: fit.std_err_slope,
        log_v,
        log_abs_ip: log_i,
        fitted_log_ip: fit.fitted_y,
        residuals: fit.residuals,
        regime,
    })
}

fn fit_randles_sevcik<F: Fn(&CvPeak) -> f64>(
    peaks: &[&CvPeak],
    ip_of: F,
    params: &KineticsParams,
) -> Option<RandlesSevcikFit> {
    if peaks.len() < 2 {
        return None;
    }
    let v_sqrt: Vec<f64> = peaks.iter().map(|p| p.scan_rate_v_s.sqrt()).collect();
    let ip_a: Vec<f64> = peaks.iter().map(|p| ip_of(p)).collect();
    let fit = linear_regression(&v_sqrt, &ip_a)?;

    // Randles-Sevcik: |Ip| = 0.4463 * n * F * A * C * (n * F * v * D / (R * T))^(1/2)
    // With A in cm^2, C in mol/cm^3, v in V/s, Ip in A -> D is directly in cm^2/s.
    let n = params.n_electrons.max(1e-6);
    let denom = 0.4463 * n * FARADAY_C_MOL * params.electrode_area_cm2 * params.concentration_mol_cm3;
    let d_cm2_s = if denom.abs() > 1e-30 {
        let ratio = fit.slope.abs() / denom;
        ratio * ratio * (GAS_CONST_J_MOL_K * params.temperature_k) / (n * FARADAY_C_MOL)
    } else {
        0.0
    };

    Some(RandlesSevcikFit {
        slope: fit.slope,
        intercept: fit.intercept,
        r_squared: fit.r_squared,
        diffusion_coeff_cm2_s: d_cm2_s,
        diffusion_coeff_m2_s: d_cm2_s * 1e-4,
        v_sqrt,
        ip_a,
        fitted_ip_a: fit.fitted_y,
        residuals: fit.residuals,
    })
}

/// Laviron (1979) kinetics solver for surface-confined / irreversible redox peaks:
/// `E_pa = E0' + (RT / ((1 - alpha) n F)) ln((1 - alpha) n F v / (R T k0))`
/// `E_pc = E0' - (RT / (alpha n F)) ln(alpha n F v / (R T k0))`
pub fn run_laviron(
    paired_v_epa_epc: &[(f64, f64, f64)],
    n_electrons: f64,
    temperature_k: f64,
) -> Result<LavironResult> {
    if paired_v_epa_epc.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "laviron".to_string(),
            message: "Laviron analysis requires at least 2 scan rates with paired anodic/cathodic peaks.".to_string(),
        });
    }

    let ln_v: Vec<f64> = paired_v_epa_epc.iter().map(|(v, _, _)| v.ln()).collect();
    let epa: Vec<f64> = paired_v_epa_epc.iter().map(|(_, a, _)| *a).collect();
    let epc: Vec<f64> = paired_v_epa_epc.iter().map(|(_, _, c)| *c).collect();

    let fit_a = linear_regression(&ln_v, &epa).ok_or_else(|| ElectrochemError::Analysis {
        module: "laviron".to_string(),
        message: "Failed to fit anodic E_pa vs ln(v).".to_string(),
    })?;
    let fit_c = linear_regression(&ln_v, &epc).ok_or_else(|| ElectrochemError::Analysis {
        module: "laviron".to_string(),
        message: "Failed to fit cathodic E_pc vs ln(v).".to_string(),
    })?;

    let rt_nf = (GAS_CONST_J_MOL_K * temperature_k) / (n_electrons * FARADAY_C_MOL);
    let alpha_a = if fit_a.slope.abs() > 1e-12 {
        1.0 - (rt_nf / fit_a.slope)
    } else {
        0.5
    };
    let alpha_c = if fit_c.slope.abs() > 1e-12 {
        -rt_nf / fit_c.slope
    } else {
        0.5
    };
    let alpha_avg = (0.5 * (alpha_a + alpha_c)).clamp(0.05, 0.95);

    // Exact E0'-independent closed-form k0 from intercepts:
    // b_a - b_c = s_a * ln((1 - alpha) / rt_nf) - s_c * ln(alpha / rt_nf) - (s_a - s_c) * ln(k0)
    let denom_s = fit_a.slope - fit_c.slope;
    let k0_s_inv = if denom_s > 1e-12 {
        let ln_k0 = (fit_a.slope * ((1.0 - alpha_avg) / rt_nf).ln()
            - fit_c.slope * (alpha_avg / rt_nf).ln()
            - (fit_a.intercept - fit_c.intercept))
            / denom_s;
        ln_k0.exp()
    } else {
        0.0
    };

    // Recover formal potential E0' from b_a and k0
    let e0_formal_v = if k0_s_inv > 0.0 {
        fit_a.intercept - fit_a.slope * ((1.0 - alpha_avg) / (rt_nf * k0_s_inv)).ln()
    } else {
        0.5 * (epa[0] + epc[0])
    };

    let required_delta_ep_mv = 200.0 / n_electrons;
    let min_delta_ep_mv = paired_v_epa_epc
        .iter()
        .map(|(_, a, c)| (a - c).abs() * 1e3)
        .fold(f64::INFINITY, f64::min);
    let delta_ep_valid = min_delta_ep_mv > required_delta_ep_mv;

    let mut diagnostics = Vec::new();
    if !delta_ep_valid {
        diagnostics.push(Diagnostic::warn_with(
            "diag.LAVIRON_DELTA_EP_BELOW_200MV",
            format!(
                "Minimum ΔEp = {min_delta_ep_mv:.1} mV ≤ 200/n ({required_delta_ep_mv:.1} mV); Laviron high-overpotential approximation may lose accuracy."
            ),
            [
                ("min_delta_ep_mv", serde_json::json!(min_delta_ep_mv)),
                ("required_delta_ep_mv", serde_json::json!(required_delta_ep_mv)),
            ],
        ));
    }
    if !(0.05..=0.95).contains(&alpha_a) || !(0.05..=0.95).contains(&alpha_c) {
        diagnostics.push(Diagnostic::warn_with(
            "diag.LAVIRON_ALPHA_OUT_OF_RANGE",
            format!("Fitted transfer coefficients α_a={alpha_a:.3}, α_c={alpha_c:.3} lie outside typical (0.05, 0.95) bounds."),
            [
                ("alpha_a", serde_json::json!(alpha_a)),
                ("alpha_c", serde_json::json!(alpha_c)),
            ],
        ));
    }

    Ok(LavironResult {
        alpha_a,
        alpha_c,
        alpha_avg,
        e0_formal_v,
        k0_s_inv,
        r2_anodic: fit_a.r_squared,
        r2_cathodic: fit_c.r_squared,
        delta_ep_valid,
        min_delta_ep_mv,
        required_delta_ep_mv,
        ln_v,
        epa_v: epa,
        epc_v: epc,
        fitted_epa_v: fit_a.fitted_y,
        fitted_epc_v: fit_c.fitted_y,
        diagnostics,
    })
}

/// Nicholson dimensionless kinetic parameter `ψ(n * ΔEp [mV])` using exact tabulated Nicholson (1965)
/// points (log-linear interpolation) with smooth extension for high ΔEp.
pub fn nicholson_psi_from_delta_ep(n_delta_ep_mv: f64) -> Option<f64> {
    // Classic Nicholson (1965) Anal. Chem. 37, 1351 Table I (298.15 K, alpha = 0.5)
    const TABLE: &[(f64, f64)] = &[
        (61.0, 20.0),
        (63.0, 7.0),
        (64.0, 6.0),
        (65.0, 5.0),
        (66.0, 4.0),
        (68.0, 3.0),
        (72.0, 2.0),
        (84.0, 1.0),
        (92.0, 0.75),
        (105.0, 0.50),
        (121.0, 0.35),
        (141.0, 0.25),
        (212.0, 0.10),
    ];
    if n_delta_ep_mv <= 59.2 {
        return None; // Nernstian reversible limit (psi -> infinity)
    }
    if n_delta_ep_mv < TABLE[0].0 {
        return Some(20.0 * (61.0 - 59.0) / (n_delta_ep_mv - 59.0));
    }
    if n_delta_ep_mv > TABLE[TABLE.len() - 1].0 {
        // Swaddle / Lavagnini asymptotic extension for large ΔEp (α = 0.5)
        let psi = 2.18 * (0.5 / std::f64::consts::PI).sqrt()
            * (-(0.25 * FARADAY_C_MOL / (GAS_CONST_J_MOL_K * 298.15)) * (n_delta_ep_mv * 1e-3)).exp();
        return Some(psi.max(1e-9));
    }
    for w in TABLE.windows(2) {
        let (x0, p0) = w[0];
        let (x1, p1) = w[1];
        if n_delta_ep_mv >= x0 && n_delta_ep_mv <= x1 {
            let t = (n_delta_ep_mv - x0) / (x1 - x0);
            // Log-linear interpolation preserves exponential psi(ΔEp) scaling smoothly
            let ln_p = p0.ln() + t * (p1.ln() - p0.ln());
            return Some(ln_p.exp());
        }
    }
    None
}

/// Nicholson quasi-reversible diffusion-controlled kinetics solver:
/// `ψ = k0 * (π D n F v / R T)^(-1/2)  =>  ψ vs v^(-1/2)` gives `k0 = slope * sqrt(π D n F / R T)`.
pub fn run_nicholson(
    paired_v_epa_epc: &[(f64, f64, f64)],
    n_electrons: f64,
    temperature_k: f64,
    diffusion_coeff_cm2_s: f64,
) -> Result<NicholsonResult> {
    let mut inv_sqrt_v = Vec::new();
    let mut psi_values = Vec::new();
    let mut delta_ep_mv = Vec::new();
    let mut diagnostics = Vec::new();

    for &(v, epa, epc) in paired_v_epa_epc {
        let dep_mv = (epa - epc).abs() * 1e3;
        let scaled = n_electrons * dep_mv * (298.15 / temperature_k);
        if let Some(psi) = nicholson_psi_from_delta_ep(scaled) {
            inv_sqrt_v.push(1.0 / v.sqrt());
            psi_values.push(psi);
            delta_ep_mv.push(dep_mv);
        } else {
            diagnostics.push(Diagnostic::warn_with(
                "diag.NICHOLSON_REVERSIBLE_LIMIT",
                format!("Scan rate {v:.4} V/s has n·ΔEp={scaled:.1} mV ≤ 59.2 mV (reversible limit); omitted from ψ fit."),
                [
                    ("scan_rate_v_s", serde_json::json!(v)),
                    ("scaled_delta_ep_mv", serde_json::json!(scaled)),
                ],
            ));
        }
    }

    if inv_sqrt_v.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "nicholson".to_string(),
            message: "Fewer than 2 quasi-reversible scan rates within Nicholson validity window.".to_string(),
        });
    }

    let fit = linear_regression(&inv_sqrt_v, &psi_values).ok_or_else(|| ElectrochemError::Analysis {
        module: "nicholson".to_string(),
        message: "Failed linear regression of ψ vs v^(-1/2).".to_string(),
    })?;

    let prefactor = (std::f64::consts::PI
        * diffusion_coeff_cm2_s
        * n_electrons
        * FARADAY_C_MOL
        / (GAS_CONST_J_MOL_K * temperature_k))
        .sqrt();
    let k0_cm_s = fit.slope.max(0.0) * prefactor;

    Ok(NicholsonResult {
        k0_cm_s,
        slope_psi_vs_inv_sqrt_v: fit.slope,
        r_squared: fit.r_squared,
        inv_sqrt_v,
        psi_values,
        delta_ep_mv,
        fitted_psi: fit.fitted_y,
        diagnostics,
    })
}

// =========================================================================
// 3. Trasatti & ECSA
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrasattiResult {
    pub q_total_c: f64,
    pub q_outer_c: f64,
    pub q_inner_c: f64,
    pub outer_pct: f64,
    pub inner_pct: f64,
    pub fit_inv_q_vs_sqrt_v: LinearFit,
    pub fit_q_vs_inv_sqrt_v: LinearFit,
    pub scan_rates_v_s: Vec<f64>,
    pub charges_c: Vec<f64>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn run_trasatti(curves: &[CvCurveInput]) -> Result<TrasattiResult> {
    if curves.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "trasatti".to_string(),
            message: "Trasatti analysis requires at least 2 scan rates.".to_string(),
        });
    }
    let mut scan_rates = Vec::with_capacity(curves.len());
    let mut charges = Vec::with_capacity(curves.len());

    for c in curves {
        if c.scan_rate_v_s <= 0.0 || c.potential_v.len() < 4 {
            continue;
        }
        let (va, ia, vc, ic) = split_cv_branches(&c.potential_v, &c.current_a);
        let abs_ia: Vec<f64> = ia.iter().map(|x| x.abs()).collect();
        let abs_ic: Vec<f64> = ic.iter().map(|x| x.abs()).collect();
        // Voltammetric charge q = (1 / 2v) * (∫|Ia|dV + ∫|Ic|dV)
        let q = (trapezoid(&va, &abs_ia).abs() + trapezoid(&vc, &abs_ic).abs())
            / (2.0 * c.scan_rate_v_s);
        if q > 0.0 {
            scan_rates.push(c.scan_rate_v_s);
            charges.push(q);
        }
    }

    if scan_rates.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "trasatti".to_string(),
            message: "Insufficient valid CV curves for Trasatti charge integration.".to_string(),
        });
    }

    let sqrt_v: Vec<f64> = scan_rates.iter().map(|v| v.sqrt()).collect();
    let inv_q: Vec<f64> = charges.iter().map(|q| 1.0 / q).collect();
    let inv_sqrt_v: Vec<f64> = scan_rates.iter().map(|v| 1.0 / v.sqrt()).collect();

    let fit_total = linear_regression(&sqrt_v, &inv_q).ok_or_else(|| ElectrochemError::Analysis {
        module: "trasatti".to_string(),
        message: "Failed q^-1 vs v^(1/2) regression.".to_string(),
    })?;
    let fit_outer =
        linear_regression(&inv_sqrt_v, &charges).ok_or_else(|| ElectrochemError::Analysis {
            module: "trasatti".to_string(),
            message: "Failed q vs v^(-1/2) regression.".to_string(),
        })?;

    let mut diagnostics = Vec::new();
    let q_total_c = if fit_total.intercept > 1e-15 {
        1.0 / fit_total.intercept
    } else {
        diagnostics.push(Diagnostic::warn(
            "diag.TRASATTI_NONPOSITIVE_INTERCEPT",
            "Non-positive q^-1 intercept; q_total clamped to max measured charge.".to_string(),
        ));
        charges.iter().copied().fold(0.0, f64::max)
    };
    let q_outer_c = fit_outer.intercept.max(0.0).min(q_total_c);
    let q_inner_c = (q_total_c - q_outer_c).max(0.0);
    let outer_pct = if q_total_c > 0.0 {
        (q_outer_c / q_total_c) * 100.0
    } else {
        0.0
    };

    Ok(TrasattiResult {
        q_total_c,
        q_outer_c,
        q_inner_c,
        outer_pct,
        inner_pct: 100.0 - outer_pct,
        fit_inv_q_vs_sqrt_v: fit_total,
        fit_q_vs_inv_sqrt_v: fit_outer,
        scan_rates_v_s: scan_rates,
        charges_c: charges,
        diagnostics,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcsaResult {
    pub c_dl_f: f64,
    pub c_dl_f_cm2: f64,
    pub ecsa_cm2: f64,
    pub roughness_factor: f64,
    pub eval_potential_v: f64,
    pub specific_capacitance_f_cm2: f64,
    pub scan_rates_v_s: Vec<f64>,
    pub half_delta_i_a: Vec<f64>,
    pub fit: LinearFit,
}

/// Compute double-layer capacitance `C_dl` and Electrochemically Active Surface Area `ECSA = C_dl / C_s`.
pub fn run_ecsa(
    curves: &[CvCurveInput],
    eval_potential_v: Option<f64>,
    geometric_area_cm2: f64,
    specific_capacitance_f_cm2: f64,
) -> Result<EcsaResult> {
    if curves.len() < 2 {
        return Err(ElectrochemError::Analysis {
            module: "ecsa".to_string(),
            message: "ECSA requires at least 2 non-Faradaic CV scan rates.".to_string(),
        });
    }

    let mid_v = eval_potential_v.unwrap_or_else(|| {
        let vmin = curves[0]
            .potential_v
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let vmax = curves[0]
            .potential_v
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        0.5 * (vmin + vmax)
    });

    let mut scan_rates = Vec::with_capacity(curves.len());
    let mut half_di = Vec::with_capacity(curves.len());

    for c in curves {
        let (va, ia, vc, ic) = split_cv_branches(&c.potential_v, &c.current_a);
        let ja = interp_linear(&va, &ia, &[mid_v])[0];
        let jc = interp_linear(&vc, &ic, &[mid_v])[0];
        if ja.is_finite() && jc.is_finite() && c.scan_rate_v_s > 0.0 {
            scan_rates.push(c.scan_rate_v_s);
            half_di.push(0.5 * (ja - jc).abs());
        }
    }

    let fit = linear_regression(&scan_rates, &half_di).ok_or_else(|| ElectrochemError::Analysis {
        module: "ecsa".to_string(),
        message: "Failed C_dl linear regression.".to_string(),
    })?;

    let c_dl_f = fit.slope.max(0.0);
    let area = geometric_area_cm2.max(1e-9);
    let cs = specific_capacitance_f_cm2.max(1e-12);
    let ecsa_cm2 = c_dl_f / cs;

    Ok(EcsaResult {
        c_dl_f,
        c_dl_f_cm2: c_dl_f / area,
        ecsa_cm2,
        roughness_factor: ecsa_cm2 / area,
        eval_potential_v: mid_v,
        specific_capacitance_f_cm2: cs,
        scan_rates_v_s: scan_rates,
        half_delta_i_a: half_di,
        fit,
    })
}
