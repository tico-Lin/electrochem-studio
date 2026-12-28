pub mod chain;
pub mod cv_kinetics;
pub mod eis;
pub mod gcd_battery;
pub mod lsv_tafel;
pub mod transient;

use nalgebra::{DMatrix, DVector};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FARADAY_C_MOL: f64 = 96_485.332_12;
pub const GAS_CONST_J_MOL_K: f64 = 8.314_462_618;
pub const ELEMENTARY_CHARGE_C: f64 = 1.602_176_634e-19;
pub const VACUUM_PERMITTIVITY_F_M: f64 = 8.854_187_812_8e-12;
pub const BOLTZMANN_J_K: f64 = 1.380_649e-23;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: DiagnosticSeverity,
    /// English fallback message; UI renders localized templates from `code` + `params`.
    pub message: String,
    #[serde(default)]
    pub params: BTreeMap<String, serde_json::Value>,
}

impl Diagnostic {
    pub fn info(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Info,
            message: message.into(),
            params: BTreeMap::new(),
        }
    }

    pub fn warn(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Warning,
            message: message.into(),
            params: BTreeMap::new(),
        }
    }

    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Error,
            message: message.into(),
            params: BTreeMap::new(),
        }
    }

    pub fn info_with(
        code: impl Into<String>,
        message: impl Into<String>,
        params: impl IntoIterator<Item = (&'static str, serde_json::Value)>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Info,
            message: message.into(),
            params: params
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        }
    }

    pub fn warn_with(
        code: impl Into<String>,
        message: impl Into<String>,
        params: impl IntoIterator<Item = (&'static str, serde_json::Value)>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Warning,
            message: message.into(),
            params: params
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        }
    }

    pub fn error_with(
        code: impl Into<String>,
        message: impl Into<String>,
        params: impl IntoIterator<Item = (&'static str, serde_json::Value)>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: DiagnosticSeverity::Error,
            message: message.into(),
            params: params
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinearFit {
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
    pub std_err_slope: f64,
    pub fitted_y: Vec<f64>,
    pub residuals: Vec<f64>,
}

/// Ordinary least-squares linear regression `y = slope * x + intercept`.
pub fn linear_regression(x: &[f64], y: &[f64]) -> Option<LinearFit> {
    let n_raw = x.len().min(y.len());
    let mut fx = Vec::with_capacity(n_raw);
    let mut fy = Vec::with_capacity(n_raw);
    for i in 0..n_raw {
        if x[i].is_finite() && y[i].is_finite() {
            fx.push(x[i]);
            fy.push(y[i]);
        }
    }
    let n = fx.len();
    if n < 2 {
        return None;
    }
    let nf = n as f64;
    let x_mean = fx.iter().sum::<f64>() / nf;
    let y_mean = fy.iter().sum::<f64>() / nf;

    let mut s_xx = 0.0;
    let mut s_xy = 0.0;
    let mut s_yy = 0.0;
    for i in 0..n {
        let dx = fx[i] - x_mean;
        let dy = fy[i] - y_mean;
        s_xx += dx * dx;
        s_xy += dx * dy;
        s_yy += dy * dy;
    }
    if s_xx.abs() < 1e-30 {
        return None;
    }

    let slope = s_xy / s_xx;
    let intercept = y_mean - slope * x_mean;

    let mut fitted_y = Vec::with_capacity(n_raw);
    let mut residuals = Vec::with_capacity(n_raw);
    let mut ss_res = 0.0;
    for i in 0..n_raw {
        let yhat = slope * x[i] + intercept;
        let res = y[i] - yhat;
        fitted_y.push(yhat);
        residuals.push(res);
        if x[i].is_finite() && y[i].is_finite() {
            ss_res += res * res;
        }
    }

    let r_squared = if s_yy > 1e-30 {
        (1.0 - ss_res / s_yy).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let std_err_slope = if n > 2 {
        ((ss_res / (n - 2) as f64) / s_xx).max(0.0).sqrt()
    } else {
        0.0
    };

    Some(LinearFit {
        slope,
        intercept,
        r_squared,
        std_err_slope,
        fitted_y,
        residuals,
    })
}

/// Trapezoidal numerical integration `∫ y dx`.
pub fn trapezoid(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len().min(y.len());
    if n < 2 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n - 1 {
        let dx = x[i + 1] - x[i];
        let avg = 0.5 * (y[i] + y[i + 1]);
        if dx.is_finite() && avg.is_finite() {
            sum += dx * avg;
        }
    }
    sum
}

/// Savitzky–Golay polynomial smoothing filter (exact Vandermonde QR/SVD coefficients).
pub fn savgol_smooth(y: &[f64], window: usize, poly_order: usize) -> Vec<f64> {
    let n = y.len();
    let mut w = window;
    if w % 2 == 0 {
        w += 1;
    }
    if n < 3 || w < 3 || w > n || poly_order >= w {
        return y.to_vec();
    }
    let half = (w / 2) as isize;
    let p = poly_order + 1;

    // Build Vandermonde matrix A[i, j] = (i - half)^j
    let mut a = DMatrix::<f64>::zeros(w, p);
    for i in 0..w {
        let t = (i as isize - half) as f64;
        let mut pow = 1.0;
        for j in 0..p {
            a[(i, j)] = pow;
            pow *= t;
        }
    }
    // Center point coefficients = row 0 of (A^T A)^-1 A^T
    let ata = a.transpose() * &a;
    let Some(ata_inv) = ata.try_inverse() else {
        return y.to_vec();
    };
    let pinv = ata_inv * a.transpose();
    let coeffs: Vec<f64> = (0..w).map(|k| pinv[(0, k)]).collect();

    let mut out = vec![0.0; n];
    for i in 0..n {
        if i >= half as usize && i + (half as usize) < n {
            let mut acc = 0.0;
            for (k, &c) in coeffs.iter().enumerate() {
                acc += c * y[i + k - half as usize];
            }
            out[i] = acc;
        } else {
            // Polynomial fit at boundary window to avoid edge attenuation
            let start = if i < half as usize { 0 } else { n - w };
            let y_win = DVector::from_iterator(w, y[start..start + w].iter().copied());
            let beta = &pinv * y_win;
            let rel_t = (i as isize - (start as isize + half)) as f64;
            let mut val = 0.0;
            let mut pow = 1.0;
            for j in 0..p {
                val += beta[j] * pow;
                pow *= rel_t;
            }
            out[i] = val;
        }
    }
    out
}

/// Linear interpolation over sorted (or deduplicated-sorted) `(xs, ys)` evaluated at `x_query`.
pub fn interp_linear(xs: &[f64], ys: &[f64], x_query: &[f64]) -> Vec<f64> {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return vec![f64::NAN; x_query.len()];
    }
    let mut pairs: Vec<(f64, f64)> = (0..n)
        .filter_map(|i| {
            if xs[i].is_finite() && ys[i].is_finite() {
                Some((xs[i], ys[i]))
            } else {
                None
            }
        })
        .collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Average duplicate X values to preserve monotonicity
    let mut ux: Vec<f64> = Vec::with_capacity(pairs.len());
    let mut uy: Vec<f64> = Vec::with_capacity(pairs.len());
    let mut i = 0;
    while i < pairs.len() {
        let x0 = pairs[i].0;
        let mut sum_y = pairs[i].1;
        let mut cnt = 1usize;
        while i + 1 < pairs.len() && (pairs[i + 1].0 - x0).abs() < 1e-12 {
            i += 1;
            sum_y += pairs[i].1;
            cnt += 1;
        }
        ux.push(x0);
        uy.push(sum_y / cnt as f64);
        i += 1;
    }

    if ux.len() < 2 {
        let val = uy.first().copied().unwrap_or(f64::NAN);
        return vec![val; x_query.len()];
    }

    x_query
        .iter()
        .map(|&xq| {
            if xq <= ux[0] {
                let slope = (uy[1] - uy[0]) / (ux[1] - ux[0]);
                return uy[0] + slope * (xq - ux[0]);
            }
            let last = ux.len() - 1;
            if xq >= ux[last] {
                let slope = (uy[last] - uy[last - 1]) / (ux[last] - ux[last - 1]);
                return uy[last] + slope * (xq - ux[last]);
            }
            let pos = ux.partition_point(|&v| v < xq);
            let hi = pos.min(last);
            let lo = hi.saturating_sub(1);
            let t = (xq - ux[lo]) / (ux[hi] - ux[lo]);
            uy[lo] + t * (uy[hi] - uy[lo])
        })
        .collect()
}

/// Topographic local peak finder matching SciPy `find_peaks(prominence, distance)`.
pub fn find_local_peaks(y: &[f64], min_prominence: f64, min_distance: usize) -> Vec<usize> {
    let n = y.len();
    if n < 3 {
        return Vec::new();
    }
    let mut candidates: Vec<(usize, f64)> = Vec::new();
    for i in 1..n - 1 {
        if !y[i].is_finite() {
            continue;
        }
        if y[i] > y[i - 1] && y[i] >= y[i + 1] {
            // Compute prominence: climb left/right until hitting a higher peak or edge
            let mut left_min = y[i];
            let mut j = i;
            while j > 0 {
                j -= 1;
                if y[j] < left_min {
                    left_min = y[j];
                }
                if y[j] > y[i] {
                    break;
                }
            }
            let mut right_min = y[i];
            let mut k = i;
            while k + 1 < n {
                k += 1;
                if y[k] < right_min {
                    right_min = y[k];
                }
                if y[k] > y[i] {
                    break;
                }
            }
            let prom = y[i] - left_min.max(right_min);
            if prom >= min_prominence {
                candidates.push((i, y[i]));
            }
        }
    }

    // Enforce minimum peak distance prioritizing taller peaks
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut selected: Vec<usize> = Vec::new();
    for (idx, _) in candidates {
        if selected
            .iter()
            .all(|&s| idx.abs_diff(s) >= min_distance.max(1))
        {
            selected.push(idx);
        }
    }
    selected.sort_unstable();
    selected
}
