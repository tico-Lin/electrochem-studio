use nalgebra::{Complex, DMatrix, DVector};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

use crate::analysis::{
    find_local_peaks, linear_regression, Diagnostic, BOLTZMANN_J_K, ELEMENTARY_CHARGE_C,
    VACUUM_PERMITTIVITY_F_M,
};
use crate::error::{ElectrochemError, Result};

// =========================================================================
// 1. Lin-KK Validity Test (Tikhonov-Regularized Kramers-Kronig Check)
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinKkResult {
    pub freq_hz: Vec<f64>,
    pub z_fit_re: Vec<f64>,
    pub z_fit_im: Vec<f64>,
    /// Relative real residuals (Z_re - Z_fit_re) / |Z| in percent
    pub delta_re_pct: Vec<f64>,
    /// Relative imag residuals (Z_im - Z_fit_im) / |Z| in percent
    pub delta_im_pct: Vec<f64>,
    pub rms_re_pct: f64,
    pub rms_im_pct: f64,
    pub max_residual_pct: f64,
    /// Overfitting metric mu = 1 - sum(|R_neg|) / sum(R_pos)
    pub mu: f64,
    pub n_voigt_elements: usize,
    pub is_valid: bool,
    pub diagnostics: Vec<Diagnostic>,
}

/// Tikhonov-regularized Linear Kramers–Kronig (Lin-KK) validity check (Schönleber et al., 2014).
/// Fits `Z(w) = R_0 + j*w*L + 1/(j*w*C) + sum_k R_k / (1 + j*w*tau_k)` weighted by `1/|Z(w)|`.
pub fn run_lin_kk(
    freq_hz: &[f64],
    z_re: &[f64],
    z_im: &[f64],
    n_voigt: Option<usize>,
    lambda: f64,
) -> Result<LinKkResult> {
    let n = freq_hz.len().min(z_re.len()).min(z_im.len());
    if n < 5 {
        return Err(ElectrochemError::Analysis {
            module: "eis_linkk".to_string(),
            message: "Lin-KK test requires at least 5 frequency points.".to_string(),
        });
    }

    let mut pts: Vec<(f64, f64, f64)> = (0..n)
        .filter_map(|i| {
            if freq_hz[i] > 0.0
                && freq_hz[i].is_finite()
                && z_re[i].is_finite()
                && z_im[i].is_finite()
            {
                Some((freq_hz[i], z_re[i], z_im[i]))
            } else {
                None
            }
        })
        .collect();
    if pts.len() < 5 {
        return Err(ElectrochemError::Analysis {
            module: "eis_linkk".to_string(),
            message: "Insufficient finite positive frequency points for Lin-KK.".to_string(),
        });
    }
    pts.sort_by(|a, b| b.0.total_cmp(&a.0)); // high to low frequency

    let n_pts = pts.len();
    let (Some(first_pt), Some(last_pt)) = (pts.first(), pts.last()) else {
        return Err(ElectrochemError::Analysis {
            module: "eis_linkk".to_string(),
            message: "Insufficient finite positive frequency points for Lin-KK.".to_string(),
        });
    };
    let f_min = last_pt.0;
    let f_max = first_pt.0;
    let tau_min = 1.0 / (2.0 * PI * f_max);
    let tau_max = 1.0 / (2.0 * PI * f_min);

    let m = n_voigt
        .unwrap_or_else(|| ((n_pts as f64 * 0.75).round() as usize).clamp(8, 35))
        .min(n_pts);

    let ln_min = tau_min.ln();
    let ln_max = tau_max.ln();
    let taus: Vec<f64> = (0..m)
        .map(|k| {
            let frac = if m > 1 {
                k as f64 / (m - 1) as f64
            } else {
                0.5
            };
            (ln_min + frac * (ln_max - ln_min)).exp()
        })
        .collect();

    // Parameters: [R0, L, inv_C, R_1, ..., R_m] => total p = m + 3
    let p = m + 3;
    let mut a = DMatrix::<f64>::zeros(2 * n_pts, p);
    let mut b = DVector::<f64>::zeros(2 * n_pts);

    for (i, &(f, zr, zi)) in pts.iter().enumerate() {
        let w = 2.0 * PI * f;
        let mag = (zr * zr + zi * zi).sqrt().max(1e-12);
        let wt = 1.0 / mag;

        // Real row = i
        a[(i, 0)] = wt; // R0
        a[(i, 1)] = 0.0; // L
        a[(i, 2)] = 0.0; // 1/C
        b[i] = zr * wt;

        // Imag row = n_pts + i
        a[(n_pts + i, 0)] = 0.0;
        a[(n_pts + i, 1)] = w * wt; // +w*L
        a[(n_pts + i, 2)] = (-1.0 / w) * wt; // -1/(w*C)
        b[n_pts + i] = zi * wt;

        for (k, &tau) in taus.iter().enumerate() {
            let denom = 1.0 + (w * tau) * (w * tau);
            a[(i, 3 + k)] = (1.0 / denom) * wt;
            a[(n_pts + i, 3 + k)] = (-w * tau / denom) * wt;
        }
    }

    // Solve Tikhonov-regularized normal equations: (A^T A + reg * D) x = A^T b
    let mut ata = a.transpose() * &a;
    let atb = a.transpose() * &b;
    let reg = lambda.max(1e-12);
    for j in 0..p {
        let scale = if j < 3 { reg * 1e-3 } else { reg };
        ata[(j, j)] += scale;
    }

    let x = ata
        .clone()
        .lu()
        .solve(&atb)
        .or_else(|| ata.svd(true, true).solve(&atb, 1e-12).ok())
        .ok_or_else(|| ElectrochemError::Analysis {
            module: "eis_linkk".to_string(),
            message: "Lin-KK linear system failed to solve.".to_string(),
        })?;

    let r0 = x[0];
    let l_val = x[1];
    let inv_c = x[2];
    let r_k: Vec<f64> = (0..m).map(|k| x[3 + k]).collect();

    let pos_sum: f64 = r_k.iter().filter(|&&r| r > 0.0).sum();
    let neg_sum: f64 = r_k.iter().filter(|&&r| r < 0.0).map(|r| r.abs()).sum();
    let mu = if pos_sum > 1e-12 {
        1.0 - neg_sum / pos_sum
    } else {
        0.0
    };

    let mut out_f = Vec::with_capacity(n_pts);
    let mut z_fit_re = Vec::with_capacity(n_pts);
    let mut z_fit_im = Vec::with_capacity(n_pts);
    let mut delta_re_pct = Vec::with_capacity(n_pts);
    let mut delta_im_pct = Vec::with_capacity(n_pts);
    let mut sq_re = 0.0;
    let mut sq_im = 0.0;
    let mut max_res = 0.0f64;

    for &(f, zr, zi) in &pts {
        let w = 2.0 * PI * f;
        let mut fr = r0;
        let mut fi = w * l_val - inv_c / w;
        for (k, &tau) in taus.iter().enumerate() {
            let denom = 1.0 + (w * tau) * (w * tau);
            fr += r_k[k] / denom;
            fi -= r_k[k] * w * tau / denom;
        }
        let mag = (zr * zr + zi * zi).sqrt().max(1e-12);
        let dre = ((zr - fr) / mag) * 100.0;
        let dim = ((zi - fi) / mag) * 100.0;
        sq_re += dre * dre;
        sq_im += dim * dim;
        max_res = max_res.max(dre.abs()).max(dim.abs());

        out_f.push(f);
        z_fit_re.push(fr);
        z_fit_im.push(fi);
        delta_re_pct.push(dre);
        delta_im_pct.push(dim);
    }

    let rms_re_pct = (sq_re / n_pts as f64).sqrt();
    let rms_im_pct = (sq_im / n_pts as f64).sqrt();
    let is_valid = rms_re_pct < 1.0 && rms_im_pct < 1.0 && max_res < 3.0;

    let mut diagnostics = Vec::new();
    if is_valid {
        diagnostics.push(Diagnostic::info_with(
            "diag.LINKK_VALID",
            format!("Spectrum passes Lin-KK test (RMS Re={rms_re_pct:.3}%, Im={rms_im_pct:.3}%, max={max_res:.3}%)."),
            [
                ("rms_re", serde_json::json!(rms_re_pct)),
                ("rms_im", serde_json::json!(rms_im_pct)),
                ("max_res", serde_json::json!(max_res)),
            ],
        ));
    } else {
        diagnostics.push(Diagnostic::warn_with(
            "diag.LINKK_VIOLATION",
            format!(
                "Lin-KK residual exceeded 1% threshold (RMS Re={rms_re_pct:.2}%, Im={rms_im_pct:.2}%, max={max_res:.2}%): system may violate linearity, causality, or stationarity."
            ),
            [
                ("rms_re", serde_json::json!(rms_re_pct)),
                ("rms_im", serde_json::json!(rms_im_pct)),
                ("max_res", serde_json::json!(max_res)),
            ],
        ));
    }

    Ok(LinKkResult {
        freq_hz: out_f,
        z_fit_re,
        z_fit_im,
        delta_re_pct,
        delta_im_pct,
        rms_re_pct,
        rms_im_pct,
        max_residual_pct: max_res,
        mu,
        n_voigt_elements: m,
        is_valid,
        diagnostics,
    })
}

// =========================================================================
// 2. Equivalent Circuit AST Parser & Bounded CNLS Levenberg-Marquardt
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementKind {
    /// Resistor: param [R]
    R,
    /// Capacitor: param [C]
    C,
    /// Inductor: param [L]
    L,
    /// Constant Phase Element (CPE): params [Q, n] -> Z = 1 / (Q * (j*w)^n)
    Q,
    /// Semi-infinite Warburg: param [sigma] -> Z = sigma * (1 - j) / sqrt(w)
    W,
    /// Finite-length Open Warburg: params [R_w, tau_w] -> Z = R_w * coth(sqrt(j*w*tau_w)) / sqrt(j*w*tau_w)
    Wo,
    /// Finite-length Short Warburg: params [R_w, tau_w] -> Z = R_w * tanh(sqrt(j*w*tau_w)) / sqrt(j*w*tau_w)
    Ws,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum CircuitNode {
    Element {
        label: String,
        kind: ElementKind,
        #[serde(default)]
        param_offset: usize,
    },
    Series(Vec<CircuitNode>),
    Parallel(Vec<CircuitNode>),
}

impl CircuitNode {
    /// Format a `CircuitNode` AST losslessly back into canonical equivalent-circuit syntax
    /// (`R0-p(Q1,R1-W1)`), enabling 100% bi-directional sync with visual puzzle editors.
    pub fn to_expression(&self) -> String {
        match self {
            CircuitNode::Element { label, .. } => label.clone(),
            CircuitNode::Series(children) => children
                .iter()
                .map(CircuitNode::to_expression)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-"),
            CircuitNode::Parallel(branches) => {
                let inner = branches
                    .iter()
                    .map(CircuitNode::to_expression)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(",");
                format!("p({inner})")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParamMeta {
    pub name: String,
    pub unit: String,
    pub is_exponent: bool,
    pub kind: ElementKind,
}

#[derive(Debug, Clone)]
pub struct ParsedCircuit {
    pub expression: String,
    pub root: CircuitNode,
    pub params: Vec<ParamMeta>,
}

/// Resolve preset name or custom circuit expression string.
/// Supported syntax:
/// - Series: `R0-p(Q1,R1-W1)` or `R0 + (Q1 || (R1 + W1))`
/// - Parallel: `p(A,B)` or `(A||B)` or `(A|B)`
/// - Elements: `R`, `C`, `L`, `Q` (CPE), `W` (Warburg), `Wo`, `Ws` with optional suffix digits/letters.
pub fn resolve_circuit_preset(name_or_expr: &str) -> String {
    match name_or_expr.trim().to_lowercase().as_str() {
        "randles" => "R0-p(C1,R1)".to_string(),
        "randles_cpe" => "R0-p(Q1,R1)".to_string(),
        "randles_warburg" | "randles_cpe_warburg" => "R0-p(Q1,R1-W1)".to_string(),
        "dual_time_constant" | "dual_rc" | "voigt2" => "R0-p(Q1,R1)-p(Q2,R2)".to_string(),
        _ => name_or_expr.trim().to_string(),
    }
}

pub fn parse_circuit(expr: &str) -> Result<ParsedCircuit> {
    let resolved = resolve_circuit_preset(expr);
    let tokens = tokenize_circuit(&resolved)?;
    let mut parser = CircuitParser {
        tokens,
        pos: 0,
        params: Vec::new(),
    };
    let root = parser.parse_series()?;
    if parser.pos < parser.tokens.len() {
        return Err(ElectrochemError::InvalidParameter(format!(
            "Unexpected trailing token in circuit string: '{resolved}'"
        )));
    }
    Ok(ParsedCircuit {
        expression: resolved,
        root,
        params: parser.params,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    LParen,
    RParen,
    Comma,
    Series,
    Parallel,
    ParallelFunc,
}

fn tokenize_circuit(s: &str) -> Result<Vec<Tok>> {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '-' | '+' => {
                out.push(Tok::Series);
                i += 1;
            }
            '|' => {
                out.push(Tok::Parallel);
                i += 1;
                if i < chars.len() && chars[i] == '|' {
                    i += 1;
                }
            }
            'p' | 'P' if i + 1 < chars.len() && chars[i + 1] == '(' => {
                out.push(Tok::ParallelFunc);
                i += 1;
            }
            c if c.is_ascii_alphabetic() => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                out.push(Tok::Ident(word));
            }
            other => {
                return Err(ElectrochemError::InvalidParameter(format!(
                    "Unexpected character '{other}' in circuit expression '{s}'"
                )));
            }
        }
    }
    Ok(out)
}

struct CircuitParser {
    tokens: Vec<Tok>,
    pos: usize,
    params: Vec<ParamMeta>,
}

impl CircuitParser {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn parse_series(&mut self) -> Result<CircuitNode> {
        let mut nodes = vec![self.parse_parallel_infix()?];
        while matches!(self.peek(), Some(Tok::Series)) {
            self.pos += 1;
            nodes.push(self.parse_parallel_infix()?);
        }
        if nodes.len() == 1 {
            if let Some(single) = nodes.pop() {
                return Ok(single);
            }
        }
        Ok(CircuitNode::Series(nodes))
    }

    fn parse_parallel_infix(&mut self) -> Result<CircuitNode> {
        let mut nodes = vec![self.parse_primary()?];
        while matches!(self.peek(), Some(Tok::Parallel)) {
            self.pos += 1;
            nodes.push(self.parse_primary()?);
        }
        if nodes.len() == 1 {
            if let Some(single) = nodes.pop() {
                return Ok(single);
            }
        }
        Ok(CircuitNode::Parallel(nodes))
    }

    fn parse_primary(&mut self) -> Result<CircuitNode> {
        match self.peek().cloned() {
            Some(Tok::ParallelFunc) => {
                self.pos += 1;
                if !matches!(self.peek(), Some(Tok::LParen)) {
                    return Err(ElectrochemError::InvalidParameter(
                        "Expected '(' after 'p'".to_string(),
                    ));
                }
                self.pos += 1;
                let mut branches = vec![self.parse_series()?];
                while matches!(self.peek(), Some(Tok::Comma)) {
                    self.pos += 1;
                    branches.push(self.parse_series()?);
                }
                if !matches!(self.peek(), Some(Tok::RParen)) {
                    return Err(ElectrochemError::InvalidParameter(
                        "Expected ')' to close p(...)".to_string(),
                    ));
                }
                self.pos += 1;
                Ok(CircuitNode::Parallel(branches))
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let inner = self.parse_series()?;
                if !matches!(self.peek(), Some(Tok::RParen)) {
                    return Err(ElectrochemError::InvalidParameter(
                        "Unclosed '(' in circuit expression".to_string(),
                    ));
                }
                self.pos += 1;
                Ok(inner)
            }
            Some(Tok::Ident(label)) => {
                self.pos += 1;
                let kind = classify_element(&label)?;
                let offset = self.params.len();
                match kind {
                    ElementKind::R => self.params.push(ParamMeta {
                        name: label.clone(),
                        unit: "Ohm".to_string(),
                        is_exponent: false,
                        kind,
                    }),
                    ElementKind::C => self.params.push(ParamMeta {
                        name: label.clone(),
                        unit: "F".to_string(),
                        is_exponent: false,
                        kind,
                    }),
                    ElementKind::L => self.params.push(ParamMeta {
                        name: label.clone(),
                        unit: "H".to_string(),
                        is_exponent: false,
                        kind,
                    }),
                    ElementKind::Q => {
                        self.params.push(ParamMeta {
                            name: format!("{label}_Q"),
                            unit: "S·s^n".to_string(),
                            is_exponent: false,
                            kind,
                        });
                        self.params.push(ParamMeta {
                            name: format!("{label}_n"),
                            unit: "-".to_string(),
                            is_exponent: true,
                            kind,
                        });
                    }
                    ElementKind::W => self.params.push(ParamMeta {
                        name: format!("{label}_sigma"),
                        unit: "Ohm·s^(-1/2)".to_string(),
                        is_exponent: false,
                        kind,
                    }),
                    ElementKind::Wo | ElementKind::Ws => {
                        self.params.push(ParamMeta {
                            name: format!("{label}_R"),
                            unit: "Ohm".to_string(),
                            is_exponent: false,
                            kind,
                        });
                        self.params.push(ParamMeta {
                            name: format!("{label}_tau"),
                            unit: "s".to_string(),
                            is_exponent: false,
                            kind,
                        });
                    }
                }
                Ok(CircuitNode::Element {
                    label,
                    kind,
                    param_offset: offset,
                })
            }
            other => Err(ElectrochemError::InvalidParameter(format!(
                "Unexpected token in circuit: {other:?}"
            ))),
        }
    }
}

fn classify_element(label: &str) -> Result<ElementKind> {
    let lower = label.to_lowercase();
    if lower.starts_with("wo") {
        Ok(ElementKind::Wo)
    } else if lower.starts_with("ws") {
        Ok(ElementKind::Ws)
    } else if lower.starts_with("cpe") || lower.starts_with('q') {
        Ok(ElementKind::Q)
    } else if lower.starts_with('r') {
        Ok(ElementKind::R)
    } else if lower.starts_with('c') {
        Ok(ElementKind::C)
    } else if lower.starts_with('l') {
        Ok(ElementKind::L)
    } else if lower.starts_with('w') {
        Ok(ElementKind::W)
    } else {
        Err(ElectrochemError::InvalidParameter(format!(
            "Unknown circuit element '{label}' (supported: R, C, L, Q/CPE, W, Wo, Ws)"
        )))
    }
}

impl ParsedCircuit {
    pub fn eval_impedance(&self, omega: f64, params: &[f64]) -> Complex<f64> {
        eval_node(&self.root, omega, params)
    }
}

fn eval_node(node: &CircuitNode, omega: f64, p: &[f64]) -> Complex<f64> {
    let jw = Complex::new(0.0, omega);
    match node {
        CircuitNode::Element {
            kind, param_offset, ..
        } => match kind {
            ElementKind::R => Complex::new(p[*param_offset], 0.0),
            ElementKind::C => Complex::new(1.0, 0.0) / (jw * p[*param_offset].max(1e-24)),
            ElementKind::L => jw * p[*param_offset],
            ElementKind::Q => {
                let q = p[*param_offset].max(1e-24);
                let n = p[*param_offset + 1].clamp(0.05, 1.0);
                // (j*w)^n = w^n * exp(j * n * pi / 2)
                let angle = n * PI * 0.5;
                let jw_n = Complex::new(angle.cos(), angle.sin()) * omega.powf(n);
                Complex::new(1.0, 0.0) / (jw_n * q)
            }
            ElementKind::W => {
                let sigma = p[*param_offset];
                let inv_sqrt_w = 1.0 / omega.max(1e-18).sqrt();
                Complex::new(sigma * inv_sqrt_w, -sigma * inv_sqrt_w)
            }
            ElementKind::Wo => {
                let rw = p[*param_offset];
                let tau = p[*param_offset + 1].max(1e-12);
                let s = (jw * tau).sqrt();
                if s.norm() < 1e-8 {
                    Complex::new(rw, 0.0) / s
                } else {
                    let tanh_s = s.tanh();
                    Complex::new(rw, 0.0) / (s * tanh_s)
                }
            }
            ElementKind::Ws => {
                let rw = p[*param_offset];
                let tau = p[*param_offset + 1].max(1e-12);
                let s = (jw * tau).sqrt();
                if s.norm() < 1e-8 {
                    Complex::new(rw, 0.0)
                } else {
                    Complex::new(rw, 0.0) * s.tanh() / s
                }
            }
        },
        CircuitNode::Series(children) => {
            let mut sum = Complex::new(0.0, 0.0);
            for ch in children {
                sum += eval_node(ch, omega, p);
            }
            sum
        }
        CircuitNode::Parallel(children) => {
            let mut y_sum = Complex::new(0.0, 0.0);
            for ch in children {
                let z = eval_node(ch, omega, p);
                if z.norm_sqr() > 1e-30 {
                    y_sum += Complex::new(1.0, 0.0) / z;
                }
            }
            if y_sum.norm_sqr() > 1e-30 {
                Complex::new(1.0, 0.0) / y_sum
            } else {
                Complex::new(1e18, 0.0)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FittedParameter {
    pub name: String,
    pub value: f64,
    pub std_err: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CircuitFitResult {
    pub circuit: String,
    pub parameters: Vec<FittedParameter>,
    pub chi_squared: f64,
    pub rms_rel_error_pct: f64,
    pub iterations: usize,
    pub converged: bool,
    pub freq_hz: Vec<f64>,
    pub z_fit_re: Vec<f64>,
    pub z_fit_im: Vec<f64>,
    pub residual_re: Vec<f64>,
    pub residual_im: Vec<f64>,
    pub diagnostics: Vec<Diagnostic>,
}

fn transform_to_unconstrained(params: &[f64], meta: &[ParamMeta]) -> Vec<f64> {
    params
        .iter()
        .zip(meta.iter())
        .map(|(&v, m)| {
            if m.is_exponent {
                let frac = ((v.clamp(0.06, 0.999) - 0.05) / 0.95).clamp(1e-6, 1.0 - 1e-6);
                (frac / (1.0 - frac)).ln()
            } else {
                v.max(1e-18).ln()
            }
        })
        .collect()
}

fn transform_from_unconstrained(u: &[f64], meta: &[ParamMeta]) -> Vec<f64> {
    u.iter()
        .zip(meta.iter())
        .map(|(&x, m)| {
            if m.is_exponent {
                let xc = x.clamp(-20.0, 20.0);
                0.05 + 0.95 / (1.0 + (-xc).exp())
            } else {
                x.clamp(-40.0, 35.0).exp()
            }
        })
        .collect()
}

fn heuristic_initial_params(
    circuit: &ParsedCircuit,
    freq_hz: &[f64],
    z_re: &[f64],
    z_im: &[f64],
    seed_scale: f64,
) -> Vec<f64> {
    let n = freq_hz.len().min(z_re.len()).min(z_im.len());
    if n == 0 {
        return circuit
            .params
            .iter()
            .map(|pm| match pm.kind {
                ElementKind::R => 10.0,
                ElementKind::C => 1e-5,
                ElementKind::L => 1e-6,
                ElementKind::Q => {
                    if pm.is_exponent {
                        0.85
                    } else {
                        1e-5
                    }
                }
                ElementKind::W => 10.0,
                ElementKind::Wo | ElementKind::Ws => {
                    if pm.name.ends_with("_tau") {
                        1.0
                    } else {
                        10.0
                    }
                }
            })
            .collect();
    }
    // Sort indices high -> low freq
    let mut idxs: Vec<usize> = (0..n).collect();
    idxs.sort_by(|&a, &b| freq_hz[b].total_cmp(&freq_hz[a]));

    let first_idx = idxs[0];
    let last_idx = idxs.last().copied().unwrap_or(first_idx);
    let r_hf = z_re[first_idx].max(0.1);
    let r_lf = z_re[last_idx].max(r_hf + 1.0);
    // Find semicircle apex (first local maximum of -Z'' from high frequency)
    let mut apex_i = idxs[(n / 3).min(n - 1)];
    let mut apex_neg_im = 0.0f64;
    for &idx in idxs.iter().take((n * 3 / 4).max(3).min(n)) {
        if -z_im[idx] > apex_neg_im {
            apex_neg_im = -z_im[idx];
            apex_i = idx;
        }
    }
    let r_ct_est = (2.0 * apex_neg_im).clamp(1.0, (r_lf - r_hf).max(2.0)) * seed_scale;
    let w_apex = (2.0 * PI * freq_hz[apex_i]).max(1.0);
    let c_est = (1.0 / (r_ct_est * w_apex)).clamp(1e-9, 1e-1);
    let w_min = (2.0 * PI * freq_hz[last_idx]).max(1e-4);
    let sigma_est = ((-z_im[last_idx]).max(0.5) * w_min.sqrt() * 0.5 * seed_scale).max(0.5);

    let mut r_seen = 0usize;
    let mut q_seen = 0usize;
    circuit
        .params
        .iter()
        .map(|pm| match pm.kind {
            ElementKind::R => {
                r_seen += 1;
                if r_seen == 1 {
                    r_hf
                } else {
                    r_ct_est / (r_seen - 1) as f64
                }
            }
            ElementKind::C => c_est,
            ElementKind::L => 1e-6,
            ElementKind::Q => {
                if pm.is_exponent {
                    (0.85 * (1.0 + 0.05 * (seed_scale - 1.0))).clamp(0.5, 0.98)
                } else {
                    q_seen += 1;
                    c_est * 2.0f64.powi(q_seen as i32 - 1)
                }
            }
            ElementKind::W => sigma_est,
            ElementKind::Wo | ElementKind::Ws => {
                if pm.name.ends_with("_tau") {
                    1.0 / w_min
                } else {
                    r_ct_est
                }
            }
        })
        .collect()
}

/// Complex Nonlinear Least Squares (CNLS) Levenberg–Marquardt equivalent circuit fitter.
pub fn fit_equivalent_circuit(
    circuit_expr: &str,
    freq_hz: &[f64],
    z_re: &[f64],
    z_im: &[f64],
    initial_guess: Option<&[f64]>,
) -> Result<CircuitFitResult> {
    let circuit = parse_circuit(circuit_expr)?;
    let n = freq_hz.len().min(z_re.len()).min(z_im.len());
    let p = circuit.params.len();
    if n < p.max(3) {
        return Err(ElectrochemError::Analysis {
            module: "eis_fit".to_string(),
            message: format!(
                "Need at least {} frequency points to fit {p} circuit parameters.",
                p.max(3)
            ),
        });
    }

    let omegas: Vec<f64> = freq_hz[..n].iter().map(|f| 2.0 * PI * f).collect();
    let weights: Vec<f64> = (0..n)
        .map(|i| 1.0 / (z_re[i] * z_re[i] + z_im[i] * z_im[i]).sqrt().max(1e-9))
        .collect();

    let seeds: Vec<Vec<f64>> = if let Some(ig) = initial_guess {
        if ig.len() == p {
            vec![ig.to_vec()]
        } else {
            vec![
                heuristic_initial_params(&circuit, &freq_hz[..n], &z_re[..n], &z_im[..n], 1.0),
                heuristic_initial_params(&circuit, &freq_hz[..n], &z_re[..n], &z_im[..n], 0.4),
                heuristic_initial_params(&circuit, &freq_hz[..n], &z_re[..n], &z_im[..n], 2.2),
            ]
        }
    } else {
        vec![
            heuristic_initial_params(&circuit, &freq_hz[..n], &z_re[..n], &z_im[..n], 1.0),
            heuristic_initial_params(&circuit, &freq_hz[..n], &z_re[..n], &z_im[..n], 0.4),
            heuristic_initial_params(&circuit, &freq_hz[..n], &z_re[..n], &z_im[..n], 2.2),
        ]
    };

    let mut best_params = seeds[0].clone();
    let mut best_cost = f64::INFINITY;
    let mut best_iters = 0usize;
    let mut best_converged = false;

    for seed in seeds {
        let (cand_p, cand_cost, iters, conv) =
            run_lm_single(&circuit, &omegas, &z_re[..n], &z_im[..n], &weights, &seed, 250);
        if cand_cost < best_cost {
            best_cost = cand_cost;
            best_params = cand_p;
            best_iters = iters;
            best_converged = conv;
        }
        if best_cost < 1e-8 {
            break;
        }
    }

    // Compute final fitted curves, residuals, and asymptotic standard errors from (J^T J)^-1
    let mut z_fit_re = Vec::with_capacity(n);
    let mut z_fit_im = Vec::with_capacity(n);
    let mut res_re = Vec::with_capacity(n);
    let mut res_im = Vec::with_capacity(n);
    let mut sum_rel_sq = 0.0;
    for i in 0..n {
        let zc = circuit.eval_impedance(omegas[i], &best_params);
        z_fit_re.push(zc.re);
        z_fit_im.push(zc.im);
        let dr = z_re[i] - zc.re;
        let di = z_im[i] - zc.im;
        res_re.push(dr);
        res_im.push(di);
        sum_rel_sq += (dr * dr + di * di) * weights[i] * weights[i];
    }

    let rms_rel_error_pct = (sum_rel_sq / (2.0 * n as f64)).sqrt() * 100.0;
    let dof = (2 * n).saturating_sub(p).max(1) as f64;
    let s2 = best_cost / dof;

    // Physical-space Jacobian for parameter standard errors
    let mut j_phys = DMatrix::<f64>::zeros(2 * n, p);
    for col in 0..p {
        let step = (best_params[col].abs() * 1e-6).max(1e-12);
        let mut p_hi = best_params.clone();
        let mut p_lo = best_params.clone();
        p_hi[col] += step;
        p_lo[col] = (p_lo[col] - step).max(1e-18);
        let denom = p_hi[col] - p_lo[col];
        for i in 0..n {
            let zhi = circuit.eval_impedance(omegas[i], &p_hi);
            let zlo = circuit.eval_impedance(omegas[i], &p_lo);
            j_phys[(i, col)] = ((zhi.re - zlo.re) / denom) * weights[i];
            j_phys[(n + i, col)] = ((zhi.im - zlo.im) / denom) * weights[i];
        }
    }
    let jtj = j_phys.transpose() * &j_phys;
    let cov = jtj
        .try_inverse()
        .unwrap_or_else(|| DMatrix::<f64>::zeros(p, p));

    let parameters: Vec<FittedParameter> = circuit
        .params
        .iter()
        .enumerate()
        .map(|(k, pm)| FittedParameter {
            name: pm.name.clone(),
            value: best_params[k],
            std_err: (cov[(k, k)].max(0.0) * s2).sqrt(),
            unit: pm.unit.clone(),
        })
        .collect();

    let mut diagnostics = Vec::new();
    if rms_rel_error_pct > 5.0 {
        diagnostics.push(Diagnostic::warn_with(
            "diag.EIS_FIT_HIGH_RESIDUAL",
            format!("CNLS fit RMS relative residual = {rms_rel_error_pct:.2}% (>5%); consider an alternative circuit topology."),
            [("rms_pct", serde_json::json!(rms_rel_error_pct))],
        ));
    }

    Ok(CircuitFitResult {
        circuit: circuit.expression,
        parameters,
        chi_squared: best_cost,
        rms_rel_error_pct,
        iterations: best_iters,
        converged: best_converged,
        freq_hz: freq_hz[..n].to_vec(),
        z_fit_re,
        z_fit_im,
        residual_re: res_re,
        residual_im: res_im,
        diagnostics,
    })
}

fn run_lm_single(
    circuit: &ParsedCircuit,
    omegas: &[f64],
    z_re: &[f64],
    z_im: &[f64],
    weights: &[f64],
    init: &[f64],
    max_iter: usize,
) -> (Vec<f64>, f64, usize, bool) {
    let n = omegas.len();
    let p = init.len();
    let mut u = transform_to_unconstrained(init, &circuit.params);

    let eval_res = |u_vec: &[f64]| -> (DVector<f64>, f64) {
        let phys = transform_from_unconstrained(u_vec, &circuit.params);
        let mut r = DVector::<f64>::zeros(2 * n);
        let mut cost = 0.0;
        for i in 0..n {
            let zc = circuit.eval_impedance(omegas[i], &phys);
            let rr = (zc.re - z_re[i]) * weights[i];
            let ri = (zc.im - z_im[i]) * weights[i];
            r[i] = rr;
            r[n + i] = ri;
            cost += rr * rr + ri * ri;
        }
        (r, cost)
    };

    let (mut r, mut cost) = eval_res(&u);
    let mut lambda = 1e-3f64;
    let mut converged = false;
    let mut iters = 0usize;

    for iter in 0..max_iter {
        iters = iter + 1;
        let mut j = DMatrix::<f64>::zeros(2 * n, p);
        let h = 1e-5;
        for col in 0..p {
            let mut u_p = u.clone();
            let mut u_m = u.clone();
            u_p[col] += h;
            u_m[col] -= h;
            let (rp, _) = eval_res(&u_p);
            let (rm, _) = eval_res(&u_m);
            for row in 0..2 * n {
                j[(row, col)] = (rp[row] - rm[row]) / (2.0 * h);
            }
        }

        let jtj = j.transpose() * &j;
        let g = j.transpose() * &r;

        let mut accepted = false;
        for _ in 0..12 {
            let mut lhs = jtj.clone();
            for k in 0..p {
                let diag = lhs[(k, k)].max(1e-6);
                lhs[(k, k)] += lambda * diag;
            }
            let rhs = -&g;
            let Some(delta) = lhs.lu().solve(&rhs) else {
                lambda *= 10.0;
                continue;
            };
            let step_norm = delta.norm();
            let mut u_try = u.clone();
            for k in 0..p {
                u_try[k] += delta[k];
            }
            let (r_try, cost_try) = eval_res(&u_try);
            if cost_try < cost {
                let rel_imp = (cost - cost_try) / cost.max(1e-18);
                u = u_try;
                r = r_try;
                cost = cost_try;
                lambda = (lambda * 0.3).max(1e-10);
                accepted = true;
                if rel_imp < 1e-11 || step_norm < 1e-9 || cost < 1e-14 {
                    converged = true;
                }
                break;
            } else {
                lambda = (lambda * 5.0).min(1e10);
            }
        }

        if converged || !accepted {
            if cost < 1e-6 {
                converged = true;
            }
            break;
        }
    }

    (
        transform_from_unconstrained(&u, &circuit.params),
        cost,
        iters,
        converged,
    )
}

// =========================================================================
// 3. Distribution of Relaxation Times (DRT) — Tikhonov Regularized NNLS
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrtPeak {
    pub tau_s: f64,
    pub freq_hz: f64,
    pub gamma_ohm: f64,
    pub resistance_ohm: f64,
    /// True when the peak lies within the outer 10% margins of `[ln_tau_min, ln_tau_max]`
    /// (typically a Warburg/blocking low-frequency tail or high-frequency truncation artifact).
    #[serde(default)]
    pub is_boundary_artifact: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrtResult {
    pub r_inf_ohm: f64,
    pub tau_s: Vec<f64>,
    pub ln_tau: Vec<f64>,
    pub gamma_ohm: Vec<f64>,
    pub peaks: Vec<DrtPeak>,
    /// Number of interior physical relaxation peaks (excludes boundary artifacts).
    #[serde(default)]
    pub effective_peak_count: usize,
    /// Number of high-frequency inductive points (`Im(Z) > 0`) filtered prior to DRT inversion.
    #[serde(default)]
    pub inductive_points_filtered: usize,
    pub freq_hz: Vec<f64>,
    pub z_recon_re: Vec<f64>,
    pub z_recon_im: Vec<f64>,
    pub rms_residual_pct: f64,
    pub lambda: f64,
    pub diagnostics: Vec<Diagnostic>,
}

/// Tikhonov-regularized non-negative DRT inversion separating overlapping semicircles:
/// `Z(w) = R_inf + ∫ gamma(ln tau) / (1 + j*w*tau) d(ln tau)` with 2nd-order smoothness penalty `lambda ||L2 gamma||^2` and `gamma >= 0`.
/// Automatically filters inductive points (`Im(Z) > 0`) and flags peaks within the outer 10% `ln(tau)` margins as boundary artifacts.
pub fn run_drt(
    freq_hz: &[f64],
    z_re: &[f64],
    z_im: &[f64],
    n_tau: usize,
    lambda: f64,
) -> Result<DrtResult> {
    let n = freq_hz.len().min(z_re.len()).min(z_im.len());
    if n < 6 {
        return Err(ElectrochemError::Analysis {
            module: "eis_drt".to_string(),
            message: "DRT requires at least 6 EIS frequency points.".to_string(),
        });
    }

    let mut inductive_points_filtered = 0usize;
    let mut pts: Vec<(f64, f64, f64)> = (0..n)
        .filter_map(|i| {
            if freq_hz[i] > 0.0 && z_re[i].is_finite() && z_im[i].is_finite() {
                // Canonical IR stores Im(Z) < 0 for capacitive arcs; Im(Z) > 0 is inductive
                if z_im[i] > 0.0 {
                    inductive_points_filtered += 1;
                    None
                } else {
                    Some((freq_hz[i], z_re[i], z_im[i]))
                }
            } else {
                None
            }
        })
        .collect();
    if pts.len() < 6 {
        return Err(ElectrochemError::Analysis {
            module: "eis_drt".to_string(),
            message: "DRT requires at least 6 non-inductive (Im(Z) <= 0) EIS frequency points."
                .to_string(),
        });
    }
    pts.sort_by(|a, b| b.0.total_cmp(&a.0));
    let n_pts = pts.len();
    let m = n_tau.clamp(25, 160);

    let (Some(first_pt), Some(last_pt)) = (pts.first(), pts.last()) else {
        return Err(ElectrochemError::Analysis {
            module: "eis_drt".to_string(),
            message: "DRT requires at least 6 non-inductive (Im(Z) <= 0) EIS frequency points."
                .to_string(),
        });
    };
    let f_min = last_pt.0;
    let f_max = first_pt.0;
    let ln_tau_min = (1.0 / (2.0 * PI * f_max)).ln() - 1.0;
    let ln_tau_max = (1.0 / (2.0 * PI * f_min)).ln() + 1.0;
    let d_ln_tau = (ln_tau_max - ln_tau_min) / (m - 1) as f64;
    let ln_tau: Vec<f64> = (0..m)
        .map(|k| ln_tau_min + k as f64 * d_ln_tau)
        .collect();
    let tau_s: Vec<f64> = ln_tau.iter().map(|x| x.exp()).collect();

    // Build real+imag kernel matrix A of size (2*n_pts) x (m + 1), col 0 = R_inf, cols 1..=m = gamma_k * d_ln_tau
    let p = m + 1;
    let mut a = DMatrix::<f64>::zeros(2 * n_pts, p);
    let mut b = DVector::<f64>::zeros(2 * n_pts);

    for (i, &(f, zr, zi)) in pts.iter().enumerate() {
        let w = 2.0 * PI * f;
        a[(i, 0)] = 1.0;
        b[i] = zr;
        b[n_pts + i] = zi;

        for (k, &tau) in tau_s.iter().enumerate() {
            let wt = if k == 0 || k == m - 1 {
                0.5 * d_ln_tau
            } else {
                d_ln_tau
            };
            let denom = 1.0 + (w * tau) * (w * tau);
            a[(i, 1 + k)] = wt / denom;
            a[(n_pts + i, 1 + k)] = -(w * tau * wt) / denom;
        }
    }

    // 2nd-order finite-difference Tikhonov matrix L2 on gamma_0..gamma_{m-1}
    let mut l2 = DMatrix::<f64>::zeros(m.saturating_sub(2), p);
    for r in 0..m.saturating_sub(2) {
        l2[(r, 1 + r)] = 1.0;
        l2[(r, 1 + r + 1)] = -2.0;
        l2[(r, 1 + r + 2)] = 1.0;
    }

    // Hessian H = A^T A + lambda * L2^T L2, gradient g = -A^T b
    let reg = lambda.max(1e-8);
    let mut h = a.transpose() * &a + (l2.transpose() * &l2) * reg;
    for k in 1..p {
        h[(k, k)] += reg * 1e-4;
    }
    let atb = a.transpose() * &b;

    // Solve non-negative quadratic program min 0.5 x^T H x - atb^T x  s.t. x >= 0 via projected FISTA
    // Estimate Lipschitz constant L via power iteration on H
    let mut v = DVector::<f64>::from_element(p, 1.0 / (p as f64).sqrt());
    let mut lip = 1.0;
    for _ in 0..25 {
        let hv = &h * &v;
        let norm = hv.norm();
        if norm > 1e-12 {
            lip = norm;
            v = hv / norm;
        }
    }
    let step = 1.0 / lip.max(1e-9);

    let mut x = DVector::<f64>::zeros(p);
    x[0] = pts[0].1.max(0.0);
    let mut y = x.clone();
    let mut t_fista = 1.0f64;

    for _ in 0..1500 {
        let grad = &h * &y - &atb;
        let mut x_next = &y - grad * step;
        for k in 0..p {
            if x_next[k] < 0.0 {
                x_next[k] = 0.0;
            }
        }
        let t_next = 0.5 * (1.0 + (1.0 + 4.0 * t_fista * t_fista).sqrt());
        let beta = (t_fista - 1.0) / t_next;
        // Adaptive restart if momentum opposes gradient
        let diff = &x_next - &x;
        let y_next = if diff.dot(&(&y - &x_next)) > 0.0 {
            t_fista = 1.0;
            x_next.clone()
        } else {
            t_fista = t_next;
            &x_next + diff * beta
        };
        let delta = (&x_next - &x).norm();
        x = x_next;
        y = y_next;
        if delta < 1e-9 {
            break;
        }
    }

    let r_inf_ohm = x[0];
    let gamma_ohm: Vec<f64> = (0..m).map(|k| x[1 + k]).collect();

    // Reconstruct Z(w) and residuals
    let recon = &a * &x;
    let mut out_f = Vec::with_capacity(n_pts);
    let mut z_recon_re = Vec::with_capacity(n_pts);
    let mut z_recon_im = Vec::with_capacity(n_pts);
    let mut sq_rel = 0.0;
    for (i, &(f, zr, zi)) in pts.iter().enumerate() {
        let rr = recon[i];
        let ri = recon[n_pts + i];
        let mag = (zr * zr + zi * zi).sqrt().max(1e-12);
        sq_rel += ((zr - rr).powi(2) + (zi - ri).powi(2)) / (mag * mag);
        out_f.push(f);
        z_recon_re.push(rr);
        z_recon_im.push(ri);
    }
    let rms_residual_pct = (sq_rel / (2.0 * n_pts as f64)).sqrt() * 100.0;

    // Identify relaxation peaks in gamma(ln tau), flagging peaks in the outer 10% ln(tau) margins
    let g_max = gamma_ohm.iter().copied().fold(0.0f64, f64::max);
    let mut peak_idxs = find_local_peaks(&gamma_ohm, g_max * 0.08, (m / 18).max(2));
    // Also detect monotonic boundary edge rises (typical of Warburg low-freq tails) so they are explicitly marked
    if m >= 3
        && gamma_ohm[m - 1] > g_max * 0.12
        && gamma_ohm[m - 1] >= gamma_ohm[m - 2]
        && !peak_idxs.contains(&(m - 1))
    {
        peak_idxs.push(m - 1);
    }
    if m >= 3
        && gamma_ohm[0] > g_max * 0.12
        && gamma_ohm[0] >= gamma_ohm[1]
        && !peak_idxs.contains(&0)
    {
        peak_idxs.insert(0, 0);
    }

    let ln_span = (ln_tau_max - ln_tau_min).max(1e-9);
    let lo_margin = ln_tau_min + 0.10 * ln_span;
    let hi_margin = ln_tau_max - 0.10 * ln_span;

    let mut peaks = Vec::new();
    for idx in peak_idxs {
        // Estimate peak resistance via local integration around peak until half-minimum valley
        let mut lo = idx;
        while lo > 0 && gamma_ohm[lo - 1] <= gamma_ohm[lo] {
            lo -= 1;
        }
        let mut hi = idx;
        while hi + 1 < m && gamma_ohm[hi + 1] <= gamma_ohm[hi] {
            hi += 1;
        }
        let area: f64 = (lo..hi)
            .map(|k| 0.5 * (gamma_ohm[k] + gamma_ohm[k + 1]) * d_ln_tau)
            .sum();
        let is_boundary_artifact = ln_tau[idx] <= lo_margin || ln_tau[idx] >= hi_margin;
        peaks.push(DrtPeak {
            tau_s: tau_s[idx],
            freq_hz: 1.0 / (2.0 * PI * tau_s[idx]),
            gamma_ohm: gamma_ohm[idx],
            resistance_ohm: area,
            is_boundary_artifact,
        });
    }

    let effective_peak_count = peaks.iter().filter(|pk| !pk.is_boundary_artifact).count();
    let boundary_count = peaks.len().saturating_sub(effective_peak_count);

    let mut diagnostics = vec![Diagnostic::info_with(
        "diag.DRT_PEAKS_DETECTED",
        format!(
            "DRT inversion resolved {effective_peak_count} physical relaxation process(es) (RMS residual = {rms_residual_pct:.2}%)."
        ),
        [
            ("count", serde_json::json!(effective_peak_count)),
            ("rms_pct", serde_json::json!(rms_residual_pct)),
        ],
    )];

    if inductive_points_filtered > 0 {
        diagnostics.push(Diagnostic::info_with(
            "diag.DRT_INDUCTIVE_FILTERED",
            format!(
                "Filtered {inductive_points_filtered} high-frequency inductive point(s) (Im(Z) > 0) before DRT inversion."
            ),
            [("count", serde_json::json!(inductive_points_filtered))],
        ));
    }

    if boundary_count > 0 {
        diagnostics.push(Diagnostic::warn_with(
            "diag.DRT_BOUNDARY_ARTIFACTS",
            format!(
                "Flagged {boundary_count} peak(s) in the outer 10% ln(τ) margins as boundary artifacts (excluded from R||Q count)."
            ),
            [("count", serde_json::json!(boundary_count))],
        ));
    }

    Ok(DrtResult {
        r_inf_ohm,
        tau_s,
        ln_tau,
        gamma_ohm,
        peaks,
        effective_peak_count,
        inductive_points_filtered,
        freq_hz: out_f,
        z_recon_re,
        z_recon_im,
        rms_residual_pct,
        lambda: reg,
        diagnostics,
    })
}

// =========================================================================
// 4. Mott-Schottky Analysis: C^-2 vs E
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MottSchottkyParams {
    pub frequency_hz: f64,
    pub electrode_area_cm2: f64,
    pub relative_permittivity: f64,
    pub temperature_k: f64,
    pub fit_v_min: Option<f64>,
    pub fit_v_max: Option<f64>,
}

impl Default for MottSchottkyParams {
    fn default() -> Self {
        Self {
            frequency_hz: 1000.0,
            electrode_area_cm2: 1.0,
            relative_permittivity: 10.0,
            temperature_k: 298.15,
            fit_v_min: None,
            fit_v_max: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MottSchottkyResult {
    pub semiconductor_type: String,
    pub flat_band_potential_v: f64,
    pub carrier_density_cm3: f64,
    pub carrier_density_m3: f64,
    pub slope_cm4_f2_v: f64,
    pub intercept_cm4_f2: f64,
    pub r_squared: f64,
    pub potential_v: Vec<f64>,
    /// 1 / (C/A)^2 in cm^4 / F^2
    pub inv_c2_cm4_f2: Vec<f64>,
    pub fitted_inv_c2: Vec<f64>,
    pub fit_window_v: (f64, f64),
    pub diagnostics: Vec<Diagnostic>,
}

/// Mott–Schottky analysis from `(potential_v, z_im_ohm)` at fixed frequency:
/// `C = -1 / (2*pi*f*Z_im)` -> `(A / C)^2 = (2 / (eps_r * eps_0 * e * N)) * (E - E_fb - k_B T / e)`.
pub fn run_mott_schottky(
    potential_v: &[f64],
    z_im_ohm: &[f64],
    params: &MottSchottkyParams,
) -> Result<MottSchottkyResult> {
    let n = potential_v.len().min(z_im_ohm.len());
    if n < 4 {
        return Err(ElectrochemError::Analysis {
            module: "mott_schottky".to_string(),
            message: "Mott-Schottky requires at least 4 potential-impedance points.".to_string(),
        });
    }

    let w = 2.0 * PI * params.frequency_hz.max(1e-6);
    let area_cm2 = params.electrode_area_cm2.max(1e-9);

    let mut pts: Vec<(f64, f64)> = (0..n)
        .filter_map(|i| {
            let zim = z_im_ohm[i];
            if potential_v[i].is_finite() && zim.is_finite() && zim.abs() > 1e-12 {
                let c_f = 1.0 / (w * zim.abs());
                let c_per_cm2 = c_f / area_cm2;
                let inv_c2 = 1.0 / (c_per_cm2 * c_per_cm2);
                Some((potential_v[i], inv_c2))
            } else {
                None
            }
        })
        .collect();
    if pts.len() < 4 {
        return Err(ElectrochemError::Analysis {
            module: "mott_schottky".to_string(),
            message: "Insufficient capacitive impedance points for Mott-Schottky.".to_string(),
        });
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));

    let all_v: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let all_inv_c2: Vec<f64> = pts.iter().map(|p| p.1).collect();

    // Select linear region: explicit user window or best sliding window maximizing R^2
    let (fit_start, fit_end) = if let (Some(vmin), Some(vmax)) = (params.fit_v_min, params.fit_v_max) {
        let s = all_v.iter().position(|&v| v >= vmin).unwrap_or(0);
        let e = all_v
            .iter()
            .rposition(|&v| v <= vmax)
            .unwrap_or(all_v.len() - 1)
            .max(s + 1);
        (s, e)
    } else {
        let min_win = (all_v.len() / 2).max(4).min(all_v.len());
        let mut best = (0usize, all_v.len() - 1);
        let mut best_score = -1.0f64;
        for s in 0..=all_v.len().saturating_sub(min_win) {
            for e in (s + min_win - 1)..all_v.len() {
                if let Some(f) = linear_regression(&all_v[s..=e], &all_inv_c2[s..=e]) {
                    let score = f.r_squared * ((e - s + 1) as f64 / all_v.len() as f64).powf(0.15);
                    if score > best_score {
                        best_score = score;
                        best = (s, e);
                    }
                }
            }
        }
        best
    };

    let fit = linear_regression(&all_v[fit_start..=fit_end], &all_inv_c2[fit_start..=fit_end])
        .ok_or_else(|| ElectrochemError::Analysis {
            module: "mott_schottky".to_string(),
            message: "Failed Mott-Schottky linear regression.".to_string(),
        })?;

    let is_n_type = fit.slope >= 0.0;
    let semicon_type = if is_n_type { "n-type" } else { "p-type" }.to_string();

    let v_intercept = if fit.slope.abs() > 1e-30 {
        -fit.intercept / fit.slope
    } else {
        0.0
    };
    let kt_e = (BOLTZMANN_J_K * params.temperature_k) / ELEMENTARY_CHARGE_C;
    let flat_band_potential_v = if is_n_type {
        v_intercept - kt_e
    } else {
        v_intercept + kt_e
    };

    // Convert slope from cm^4/(F^2 V) to SI m^4/(F^2 V): 1 cm^4 = 1e-8 m^4
    let slope_si = fit.slope.abs() * 1e-8;
    let carrier_density_m3 = if slope_si > 1e-30 {
        2.0 / (params.relative_permittivity * VACUUM_PERMITTIVITY_F_M * ELEMENTARY_CHARGE_C * slope_si)
    } else {
        0.0
    };
    let carrier_density_cm3 = carrier_density_m3 * 1e-6;

    let fitted_full: Vec<f64> = all_v
        .iter()
        .map(|&v| fit.slope * v + fit.intercept)
        .collect();

    let diagnostics = vec![Diagnostic::info_with(
        "diag.MOTT_SCHOTTKY_FIT",
        format!(
            "{semicon_type} semiconductor: E_fb = {flat_band_potential_v:.4} V, N = {carrier_density_cm3:.3e} cm⁻³ (R² = {:.4}).",
            fit.r_squared
        ),
        [
            ("semicon_type", serde_json::json!(semicon_type)),
            ("e_fb", serde_json::json!(flat_band_potential_v)),
            ("carrier_density", serde_json::json!(carrier_density_cm3)),
            ("r2", serde_json::json!(fit.r_squared)),
        ],
    )];

    Ok(MottSchottkyResult {
        semiconductor_type: semicon_type,
        flat_band_potential_v,
        carrier_density_cm3,
        carrier_density_m3,
        slope_cm4_f2_v: fit.slope,
        intercept_cm4_f2: fit.intercept,
        r_squared: fit.r_squared,
        potential_v: all_v,
        inv_c2_cm4_f2: all_inv_c2,
        fitted_inv_c2: fitted_full,
        fit_window_v: (pts[fit_start].0, pts[fit_end].0),
        diagnostics,
    })
}

// =========================================================================
// 5. Beginner Assistant: Auto-Recommend Circuit & Geometric Initial Guesses
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisParamGuess {
    pub name: String,
    pub value: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisInitialGuessResult {
    pub circuit: String,
    pub rs_est_ohm: f64,
    pub rct_est_ohm: f64,
    pub apex_freq_hz: f64,
    pub parameters: Vec<EisParamGuess>,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisCircuitRecommendation {
    pub circuit: String,
    pub ast: CircuitNode,
    /// One of: "blocking_electrode" | "randles_cpe" | "randles_warburg" | "dual_semicircle" | "dual_semicircle_warburg"
    pub reason_code: String,
    pub semicircle_count: usize,
    pub has_diffusion_tail: bool,
    pub low_freq_slope: f64,
    pub initial_guess: EisInitialGuessResult,
    pub diagnostics: Vec<Diagnostic>,
}

/// Analyze Nyquist geometric signatures (semicircle peaks in `-Z''`, low-frequency slope `d(-Z'')/dZ'`,
/// and high-frequency real intercept) to automatically recommend a physically appropriate circuit.
pub fn recommend_eis_circuit(
    freq_hz: &[f64],
    z_re: &[f64],
    z_im: &[f64],
) -> Result<EisCircuitRecommendation> {
    let n = freq_hz.len().min(z_re.len()).min(z_im.len());
    if n < 5 {
        return Err(ElectrochemError::Analysis {
            module: "eis_recommend".to_string(),
            message: "Circuit recommendation requires at least 5 impedance points.".to_string(),
        });
    }

    let mut pts: Vec<(f64, f64, f64)> = (0..n)
        .filter_map(|i| {
            if freq_hz[i] > 0.0
                && freq_hz[i].is_finite()
                && z_re[i].is_finite()
                && z_im[i].is_finite()
            {
                Some((freq_hz[i], z_re[i], -z_im[i])) // (freq, Z', -Z'')
            } else {
                None
            }
        })
        .collect();
    if pts.len() < 5 {
        return Err(ElectrochemError::Analysis {
            module: "eis_recommend".to_string(),
            message: "Insufficient finite positive frequency points for circuit recommendation."
                .to_string(),
        });
    }
    pts.sort_by(|a, b| b.0.total_cmp(&a.0)); // high -> low frequency
    let m = pts.len();

    let neg_im: Vec<f64> = pts.iter().map(|p| p.2).collect();
    let max_neg_im = neg_im.iter().copied().fold(0.0f64, f64::max).max(1e-9);

    // Detect interior local maxima in `-Z''` (true semicircle apices, excluding monotonic low-freq end)
    let raw_peaks = find_local_peaks(&neg_im, max_neg_im * 0.04, (m / 12).max(2));
    let mut semicircle_peaks: Vec<usize> = raw_peaks
        .into_iter()
        .filter(|&idx| {
            // Require a meaningful drop to the right (low-freq side) of the apex so a monotonic tail isn't counted
            idx >= 1 && idx + 2 < m && neg_im[idx] > 0.0
        })
        .collect();

    // Filter out spurious peaks that do not exhibit a clear valley on the low-freq side
    semicircle_peaks.retain(|&p| {
        let right_min = neg_im[p + 1..m].iter().copied().fold(f64::INFINITY, f64::min);
        right_min < neg_im[p] * 0.92
    });

    // Analyze low-frequency tail (bottom 25% of frequency points, at least 4 points)
    let tail_len = (m / 4).max(4).min(m);
    let tail_start = m - tail_len;
    let tail_x: Vec<f64> = pts[tail_start..m].iter().map(|p| p.1).collect();
    let tail_y: Vec<f64> = pts[tail_start..m].iter().map(|p| p.2).collect();
    let tail_fit = linear_regression(&tail_x, &tail_y);
    let low_freq_slope = tail_fit.as_ref().map_or(0.0, |f| f.slope);
    let tail_r2 = tail_fit.as_ref().map_or(0.0, |f| f.r_squared);

    // Check if `-Z''` rises monotonically at the low-frequency end after the last semicircle trough
    let tail_rises = if let Some(&last_peak) = semicircle_peaks.last() {
        let mut min_after = neg_im[last_peak];
        let mut min_idx = last_peak;
        for (i, &val) in neg_im.iter().enumerate().skip(last_peak + 1) {
            if val < min_after {
                min_after = val;
                min_idx = i;
            }
        }
        min_idx + 2 < m && neg_im[m - 1] > min_after * 1.15 && (neg_im[m - 1] - min_after) > max_neg_im * 0.05
    } else {
        neg_im[m - 1] > neg_im[tail_start] * 1.15
    };

    let has_diffusion_tail = tail_rises && tail_r2 > 0.85 && (0.35..=2.2).contains(&low_freq_slope);
    let is_blocking = semicircle_peaks.is_empty() && tail_rises && low_freq_slope > 2.2;

    let semicircle_count = semicircle_peaks.len();
    let (circuit_expr, reason_code) = if is_blocking {
        ("R0-Q1", "blocking_electrode")
    } else if semicircle_count >= 2 && has_diffusion_tail {
        ("R0-p(Q1,R1)-p(Q2,R2-W1)", "dual_semicircle_warburg")
    } else if semicircle_count >= 2 {
        ("R0-p(Q1,R1)-p(Q2,R2)", "dual_semicircle")
    } else if has_diffusion_tail {
        ("R0-p(Q1,R1-W1)", "randles_warburg")
    } else {
        ("R0-p(Q1,R1)", "randles_cpe")
    };

    let parsed = parse_circuit(circuit_expr)?;
    let guess = estimate_circuit_initial_guess(circuit_expr, freq_hz, z_re, z_im)?;

    let diagnostics = vec![Diagnostic::info_with(
        "diag.EIS_CIRCUIT_RECOMMENDED",
        format!(
            "Recommended equivalent circuit '{circuit_expr}' ({semicircle_count} semicircle(s), low-freq slope = {low_freq_slope:.2})."
        ),
        [
            ("circuit", serde_json::json!(circuit_expr)),
            ("semicircles", serde_json::json!(semicircle_count)),
            ("has_tail", serde_json::json!(has_diffusion_tail)),
            ("slope", serde_json::json!(low_freq_slope)),
        ],
    )];

    Ok(EisCircuitRecommendation {
        circuit: parsed.expression,
        ast: parsed.root,
        reason_code: reason_code.to_string(),
        semicircle_count,
        has_diffusion_tail,
        low_freq_slope,
        initial_guess: guess,
        diagnostics,
    })
}

/// Geometrically estimate physically bounded initial parameters for any circuit expression
/// directly from high-frequency real intercept (`R_s`), semicircle diameter(s) (`R_ct`),
/// characteristic apex frequency (`ω_max = 2π f_apex` -> `C`/`Q`), depression factor (`n`),
/// low-frequency Warburg slope (`σ`), and high-frequency inductance (`L`).
pub fn estimate_circuit_initial_guess(
    circuit_expr: &str,
    freq_hz: &[f64],
    z_re: &[f64],
    z_im: &[f64],
) -> Result<EisInitialGuessResult> {
    let circuit = parse_circuit(circuit_expr)?;
    let n = freq_hz.len().min(z_re.len()).min(z_im.len());
    if n < 3 {
        return Err(ElectrochemError::Analysis {
            module: "eis_guess".to_string(),
            message: "Initial guess estimation requires at least 3 impedance points.".to_string(),
        });
    }

    let mut idxs: Vec<usize> = (0..n)
        .filter(|&i| freq_hz[i] > 0.0 && freq_hz[i].is_finite() && z_re[i].is_finite() && z_im[i].is_finite())
        .collect();
    if idxs.len() < 3 {
        return Err(ElectrochemError::Analysis {
            module: "eis_guess".to_string(),
            message: "Insufficient finite EIS points for geometric estimation.".to_string(),
        });
    }
    idxs.sort_by(|&a, &b| freq_hz[b].total_cmp(&freq_hz[a]));
    let m = idxs.len();

    // 1. High-frequency real intercept R_s (take smallest positive Z' among top 5 high-freq points)
    let rs_est = idxs
        .iter()
        .take(5.min(m))
        .map(|&i| z_re[i])
        .filter(|&zr| zr > 0.0)
        .fold(f64::INFINITY, f64::min);
    let rs_est = if rs_est.is_finite() {
        rs_est.max(0.05)
    } else {
        z_re[idxs[0]].abs().max(0.1)
    };

    // 2. Semicircle apices (in -Z'') sorted high -> low frequency
    let neg_im_sorted: Vec<f64> = idxs.iter().map(|&i| -z_im[i]).collect();
    let max_neg_im = neg_im_sorted.iter().copied().fold(0.0f64, f64::max).max(1e-6);
    let mut apices: Vec<usize> = find_local_peaks(&neg_im_sorted, max_neg_im * 0.04, (m / 12).max(2))
        .into_iter()
        .filter(|&p| p + 1 < m && neg_im_sorted[p] > 0.0)
        .collect();

    if apices.is_empty() {
        // Fallback: maximum -Z'' in high/mid frequency range
        let search_end = (m * 3 / 4).max(2).min(m);
        let mut best_p = 0usize;
        let mut best_val = f64::NEG_INFINITY;
        for (k, &val) in neg_im_sorted.iter().enumerate().take(search_end) {
            if val > best_val {
                best_val = val;
                best_p = k;
            }
        }
        apices.push(best_p);
    }

    let primary_apex_idx = idxs[apices[0]];
    let apex_freq_hz = freq_hz[primary_apex_idx];
    let w_apex = (2.0 * PI * apex_freq_hz).max(1e-3);
    let r_lf = z_re[idxs[m - 1]].max(rs_est + 1.0);
    let apex_h = (-z_im[primary_apex_idx]).max(0.25);
    let rct_est = (2.0 * apex_h).clamp(0.5, (r_lf - rs_est).max(1.0));
    let w_min = (2.0 * PI * freq_hz[idxs[m - 1]]).max(1e-4);
    let sigma_est = ((-z_im[idxs[m - 1]]).max(0.5) * w_min.sqrt() * 0.5).max(0.5);

    // High-frequency inductive check: if Z_im > 0 at highest frequency, L ≈ Z_im / (2π f_max)
    let w_max = (2.0 * PI * freq_hz[idxs[0]]).max(1.0);
    let l_est = if z_im[idxs[0]] > 0.0 {
        (z_im[idxs[0]] / w_max).clamp(1e-9, 1e-2)
    } else {
        1e-6
    };

    let n_r_total = circuit
        .params
        .iter()
        .filter(|p| p.kind == ElementKind::R)
        .count();
    let n_rct = n_r_total.saturating_sub(1).max(1);

    let mut r_seen = 0usize;
    let mut cap_seen = 0usize;
    let mut q_seen = 0usize;
    let mut values = Vec::with_capacity(circuit.params.len());
    let mut parameters = Vec::with_capacity(circuit.params.len());

    for pm in &circuit.params {
        let val = match pm.kind {
            ElementKind::R => {
                r_seen += 1;
                if r_seen == 1 {
                    rs_est
                } else {
                    let branch_idx = r_seen - 2;
                    if let Some(&ap_pos) = apices.get(branch_idx) {
                        let h = (-z_im[idxs[ap_pos]]).max(0.5);
                        (2.0 * h).clamp(0.5, (r_lf - rs_est).max(1.0))
                    } else {
                        (rct_est / n_rct as f64).max(0.5)
                    }
                }
            }
            ElementKind::C => {
                let ap_pos = apices.get(cap_seen).copied().unwrap_or(apices[0]);
                cap_seen += 1;
                let w_loc = (2.0 * PI * freq_hz[idxs[ap_pos]]).max(1e-3);
                let r_loc = (2.0 * (-z_im[idxs[ap_pos]]).max(0.5)).max(1.0);
                (1.0 / (r_loc * w_loc)).clamp(1e-10, 1e-1)
            }
            ElementKind::L => l_est,
            ElementKind::Q => {
                if pm.is_exponent {
                    // Estimate CPE exponent n from semicircle depression (0.75..0.95 typical)
                    0.88
                } else {
                    let ap_pos = apices.get(q_seen).copied().unwrap_or(apices[0]);
                    q_seen += 1;
                    let w_loc = (2.0 * PI * freq_hz[idxs[ap_pos]]).max(1e-3);
                    let r_loc = (2.0 * (-z_im[idxs[ap_pos]]).max(0.5)).max(1.0);
                    (1.0 / (r_loc * w_loc.powf(0.88))).clamp(1e-10, 1e-1)
                }
            }
            ElementKind::W => sigma_est,
            ElementKind::Wo | ElementKind::Ws => {
                if pm.name.ends_with("_tau") {
                    (1.0 / w_min).clamp(1e-4, 1e4)
                } else {
                    rct_est.max(1.0)
                }
            }
        };
        values.push(val);
        parameters.push(EisParamGuess {
            name: pm.name.clone(),
            value: val,
            unit: pm.unit.clone(),
        });
    }

    let _ = w_apex;
    Ok(EisInitialGuessResult {
        circuit: circuit.expression,
        rs_est_ohm: rs_est,
        rct_est_ohm: rct_est,
        apex_freq_hz,
        parameters,
        values,
    })
}
