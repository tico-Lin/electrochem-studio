use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;

use crate::analysis::eis::{estimate_circuit_initial_guess, fit_equivalent_circuit};
use crate::analysis::gcd_battery::{analyze_gcd, GcdParams};
use crate::analysis::Diagnostic;
use crate::error::Result;
use crate::ingest::biologic::ExperimentChain;
use crate::ir::{ElectrochemDataset, Technique};

/// Compact EIS impedance snapshot extracted from one technique node in an `.mps` chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisSnapshotSummary {
    pub technique_index: usize,
    pub dataset_id: String,
    pub label: String,
    pub rs_ohm: f64,
    pub rct_ohm: f64,
    pub apex_freq_hz: Option<f64>,
    pub fit_method: String,
    pub freq_hz: Vec<f64>,
    pub z_re_ohm: Vec<f64>,
    pub neg_z_im_ohm: Vec<f64>,
    pub phase_deg: Vec<f64>,
    pub z_mag_ohm: Vec<f64>,
}

/// Before-vs-After EIS impedance comparison delta.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisComparisonDelta {
    pub before: EisSnapshotSummary,
    pub after: EisSnapshotSummary,
    pub delta_rs_ohm: f64,
    pub delta_rs_pct: f64,
    pub delta_rct_ohm: f64,
    pub delta_rct_pct: f64,
}

/// Summary of the intermediate cycling step (GCD / Modulo Bat) bridging Before and After EIS.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CyclingBridgeSummary {
    pub technique_index: usize,
    pub dataset_id: String,
    pub label: String,
    pub total_cycles: usize,
    pub retention_pct: f64,
    pub initial_esr_ohm: f64,
    pub final_esr_ohm: f64,
    pub esr_growth_pct: f64,
    pub cycles: Vec<u32>,
    pub retention_series_pct: Vec<f64>,
    pub esr_series_ohm: Vec<f64>,
}

/// Automatic `R_s` propagation proposal from a preceding `ZIR` / `PEIS` / `GEIS` step
/// to a subsequent `CV` / `LSV` / `GCD` step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RsPropagationEntry {
    pub source_technique_index: usize,
    pub source_label: String,
    pub source_technique: Technique,
    pub rs_ohm: f64,
    pub target_technique_index: usize,
    pub target_dataset_id: String,
    pub target_label: String,
    pub target_technique: Technique,
}

/// Complete coherent analysis result across a linked BioLogic `.mps` experiment chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainAnalysisResult {
    pub chain_id: String,
    pub chain_name: String,
    pub eis_comparison: Option<EisComparisonDelta>,
    pub cycling_bridge: Option<CyclingBridgeSummary>,
    pub rs_propagations: Vec<RsPropagationEntry>,
    pub diagnostics: Vec<Diagnostic>,
}

fn median_val(mut vals: Vec<f64>) -> Option<f64> {
    vals.retain(|v| v.is_finite());
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let m = vals.len();
    if m % 2 == 1 {
        Some(vals[m / 2])
    } else {
        Some(0.5 * (vals[m / 2 - 1] + vals[m / 2]))
    }
}

/// Extract `R_s` from a `ZIR` dataset or `ZIR`-compensated metadata.
fn extract_zir_rs(ds: &ElectrochemDataset) -> Option<f64> {
    if let Some(r) = ds.metadata.ir_comp_r_ohm.filter(|v| v.is_finite() && *v > 0.0) {
        return Some(r);
    }
    if let Some(r) = ds.metadata.uncompensated_r_ohm.filter(|v| v.is_finite() && *v > 0.0) {
        return Some(r);
    }
    if let Some(ref zr) = ds.z_re_ohm {
        let pos: Vec<f64> = zr.iter().copied().filter(|v| v.is_finite() && *v > 0.0).collect();
        if let Some(med) = median_val(pos) {
            return Some(med);
        }
    }
    if let Some(ref rw) = ds.r_we_ohm {
        let pos: Vec<f64> = rw.iter().copied().filter(|v| v.is_finite() && *v > 0.0).collect();
        if let Some(med) = median_val(pos) {
            return Some(med);
        }
    }
    None
}

fn extract_eis_snapshot(
    technique_index: usize,
    ds: &ElectrochemDataset,
    run_cnls: bool,
) -> Option<EisSnapshotSummary> {
    let freq = ds.freq_hz.as_ref()?;
    let zr = ds.z_re_ohm.as_ref()?;
    let zi = ds.z_im_ohm.as_ref()?;
    let n = freq.len().min(zr.len()).min(zi.len());
    if n < 3 {
        return None;
    }

    let mut pts: Vec<(f64, f64, f64)> = (0..n)
        .filter_map(|i| {
            let (f, r, im) = (freq[i], zr[i], zi[i]);
            if f.is_finite() && f > 0.0 && r.is_finite() && im.is_finite() {
                Some((f, r, im))
            } else {
                None
            }
        })
        .collect();
    if pts.len() < 3 {
        return None;
    }
    pts.sort_by(|a, b| b.0.total_cmp(&a.0)); // high -> low frequency

    let f_vec: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let zr_vec: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let zi_vec: Vec<f64> = pts.iter().map(|p| p.2).collect();
    let neg_im_vec: Vec<f64> = zi_vec.iter().map(|v| -*v).collect();
    let z_mag_vec: Vec<f64> = zr_vec
        .iter()
        .zip(zi_vec.iter())
        .map(|(r, im)| (r * r + im * im).sqrt())
        .collect();
    let phase_deg: Vec<f64> = zr_vec
        .iter()
        .zip(zi_vec.iter())
        .map(|(r, im)| im.atan2(*r) * (180.0 / PI))
        .collect();

    let mut rs_ohm = f_vec
        .iter()
        .zip(zr_vec.iter())
        .take(5)
        .map(|(_, &r)| r)
        .filter(|&r| r > 0.0)
        .fold(f64::INFINITY, f64::min);
    if !rs_ohm.is_finite() {
        rs_ohm = zr_vec.first().copied().unwrap_or(0.0).max(0.0);
    }
    let mut rct_ohm = 0.0;
    let mut apex_freq_hz = None;
    let mut fit_method = "geometric".to_string();

    if let Ok(guess) = estimate_circuit_initial_guess("R0-p(Q1,R1-W1)", &f_vec, &zr_vec, &zi_vec) {
        rs_ohm = guess.rs_est_ohm;
        rct_ohm = guess.rct_est_ohm;
        apex_freq_hz = Some(guess.apex_freq_hz);

        if run_cnls && pts.len() >= 8 {
            if let Ok(fit) = fit_equivalent_circuit(
                "R0-p(Q1,R1-W1)",
                &f_vec,
                &zr_vec,
                &zi_vec,
                Some(&guess.values),
            ) {
                if fit.rms_rel_error_pct < 25.0 {
                    if let Some(p_rs) = fit.parameters.iter().find(|p| p.name == "R0") {
                        if p_rs.value.is_finite() && p_rs.value > 0.0 {
                            rs_ohm = p_rs.value;
                        }
                    }
                    if let Some(p_rct) = fit.parameters.iter().find(|p| p.name == "R1") {
                        if p_rct.value.is_finite() && p_rct.value > 0.0 {
                            rct_ohm = p_rct.value;
                        }
                    }
                    fit_method = "cnls".to_string();
                }
            }
        }
    }

    Some(EisSnapshotSummary {
        technique_index,
        dataset_id: ds.id.clone(),
        label: ds.name.clone(),
        rs_ohm,
        rct_ohm,
        apex_freq_hz,
        fit_method,
        freq_hz: f_vec,
        z_re_ohm: zr_vec,
        neg_z_im_ohm: neg_im_vec,
        phase_deg,
        z_mag_ohm: z_mag_vec,
    })
}

fn summarize_cycling_bridge(
    technique_index: usize,
    ds: &ElectrochemDataset,
) -> Option<CyclingBridgeSummary> {
    let params = GcdParams {
        active_mass_g: ds.metadata.active_mass_g.unwrap_or(1e-3),
        electrode_area_cm2: ds.metadata.electrode_area_cm2.unwrap_or(1.0),
        applied_current_a: ds.metadata.applied_current_a,
        ..Default::default()
    };
    let gcd = analyze_gcd(ds, &params).ok()?;
    if gcd.cycles.is_empty() {
        return None;
    }
    let first = gcd.cycles.first()?;
    let last = gcd.cycles.last()?;
    let initial_esr = first.esr_ohm.max(0.0);
    let final_esr = last.esr_ohm.max(0.0);
    let esr_growth_pct = if initial_esr > 1e-9 {
        ((final_esr - initial_esr) / initial_esr) * 100.0
    } else {
        0.0
    };

    // Uniformly cap plotted trend to <= 400 cycles for crisp IPC performance
    let total = gcd.cycles.len();
    let stride = (total / 400).max(1);
    let mut cycles = Vec::new();
    let mut retention_series_pct = Vec::new();
    let mut esr_series_ohm = Vec::new();
    for (i, c) in gcd.cycles.iter().enumerate() {
        if i % stride == 0 || i == total - 1 {
            cycles.push(c.cycle);
            retention_series_pct.push(c.retention_pct);
            esr_series_ohm.push(c.esr_ohm);
        }
    }

    Some(CyclingBridgeSummary {
        technique_index,
        dataset_id: ds.id.clone(),
        label: ds.name.clone(),
        total_cycles: total,
        retention_pct: last.retention_pct,
        initial_esr_ohm: initial_esr,
        final_esr_ohm: final_esr,
        esr_growth_pct,
        cycles,
        retention_series_pct,
        esr_series_ohm,
    })
}

/// Coherently analyze a linked BioLogic `.mps` experiment chain:
/// - Automatically compares Before-EIS vs. After-EIS ($\Delta R_s$, $\Delta R_{ct}$),
/// - Bridges intermediate cycling (GCD / Modulo Bat retention & ESR growth),
/// - Detects preceding `ZIR` / `PEIS` / `GEIS` $R_s$ to propagate to subsequent `CV` / `LSV` / `GCD` steps,
/// - Emits structured multilingual diagnostics distinguishing ohmic vs. interfacial degradation.
pub fn analyze_experiment_chain(
    chain: &ExperimentChain,
    datasets: &HashMap<String, ElectrochemDataset>,
    run_cnls: bool,
) -> Result<ChainAnalysisResult> {
    let mut diagnostics = Vec::new();

    // Collect ordered loaded nodes
    let mut ordered_nodes = chain.nodes.clone();
    ordered_nodes.sort_by_key(|n| n.technique_index);

    // 1. Collect EIS nodes & intermediate cycling nodes
    let mut eis_nodes: Vec<(usize, &ElectrochemDataset)> = Vec::new();
    let mut cycling_nodes: Vec<(usize, &ElectrochemDataset)> = Vec::new();

    for node in &ordered_nodes {
        let Some(ref did) = node.dataset_id else {
            continue;
        };
        let Some(ds) = datasets.get(did) else {
            continue;
        };
        match ds.metadata.technique {
            Technique::PEIS | Technique::GEIS => eis_nodes.push((node.technique_index, ds)),
            Technique::GCD | Technique::CP => cycling_nodes.push((node.technique_index, ds)),
            _ => {
                if ds.freq_hz.is_some() && ds.z_re_ohm.is_some() && ds.z_im_ohm.is_some() {
                    eis_nodes.push((node.technique_index, ds));
                }
            }
        }
    }

    // 2. Pick Before-EIS and After-EIS (preferring pair bracketing a cycling step)
    let eis_comparison = if eis_nodes.len() >= 2 {
        let (before_pair, after_pair) = if let Some(&(cyc_idx, _)) = cycling_nodes.first() {
            let before = eis_nodes
                .iter()
                .find(|&&(idx, _)| idx < cyc_idx)
                .copied()
                .unwrap_or(eis_nodes[0]);
            let after = eis_nodes
                .iter()
                .rev()
                .find(|&&(idx, _)| idx > cyc_idx)
                .copied()
                .unwrap_or(eis_nodes[eis_nodes.len() - 1]);
            (before, after)
        } else {
            (eis_nodes[0], eis_nodes[eis_nodes.len() - 1])
        };

        if before_pair.0 != after_pair.0 || before_pair.1.id != after_pair.1.id {
            match (
                extract_eis_snapshot(before_pair.0, before_pair.1, run_cnls),
                extract_eis_snapshot(after_pair.0, after_pair.1, run_cnls),
            ) {
                (Some(before), Some(after)) => {
                    let delta_rs_ohm = after.rs_ohm - before.rs_ohm;
                    let delta_rs_pct = if before.rs_ohm.abs() > 1e-9 {
                        (delta_rs_ohm / before.rs_ohm) * 100.0
                    } else {
                        0.0
                    };
                    let delta_rct_ohm = after.rct_ohm - before.rct_ohm;
                    let delta_rct_pct = if before.rct_ohm.abs() > 1e-9 {
                        (delta_rct_ohm / before.rct_ohm) * 100.0
                    } else {
                        0.0
                    };

                    if delta_rs_pct > 20.0 {
                        diagnostics.push(Diagnostic::warn_with(
                            "diag.CHAIN_OHMIC_GROWTH",
                            format!(
                                "Ohmic resistance Rs increased by +{delta_rs_ohm:.2} Ω (+{delta_rs_pct:.1}%) across the experiment chain."
                            ),
                            [
                                ("delta_rs_ohm", serde_json::json!(delta_rs_ohm)),
                                ("delta_rs_pct", serde_json::json!(delta_rs_pct)),
                            ],
                        ));
                    }
                    if delta_rct_pct > 25.0 {
                        diagnostics.push(Diagnostic::warn_with(
                            "diag.CHAIN_INTERFACIAL_DEGRADATION",
                            format!(
                                "Charge-transfer resistance Rct increased by +{delta_rct_ohm:.2} Ω (+{delta_rct_pct:.1}%) across cycling."
                            ),
                            [
                                ("delta_rct_ohm", serde_json::json!(delta_rct_ohm)),
                                ("delta_rct_pct", serde_json::json!(delta_rct_pct)),
                            ],
                        ));
                    }
                    if delta_rs_pct <= 20.0 && delta_rct_pct <= 25.0 {
                        diagnostics.push(Diagnostic::info_with(
                            "diag.CHAIN_STABLE_INTERFACE",
                            format!(
                                "Impedance remained stable across the chain (ΔRs={delta_rs_pct:+.1}%, ΔRct={delta_rct_pct:+.1}%)."
                            ),
                            [
                                ("delta_rs_pct", serde_json::json!(delta_rs_pct)),
                                ("delta_rct_pct", serde_json::json!(delta_rct_pct)),
                            ],
                        ));
                    }

                    Some(EisComparisonDelta {
                        before,
                        after,
                        delta_rs_ohm,
                        delta_rs_pct,
                        delta_rct_ohm,
                        delta_rct_pct,
                    })
                }
                _ => None,
            }
        } else {
            None
        }
    } else {
        None
    };

    // 3. Intermediate cycling bridge (pick longest cycling dataset if multiple exist)
    let cycling_bridge = cycling_nodes
        .iter()
        .max_by_key(|&&(_, ds)| ds.time_s.len())
        .and_then(|&(idx, ds)| summarize_cycling_bridge(idx, ds));

    // 4. Rs propagation from preceding ZIR or PEIS/GEIS step to subsequent CV/LSV/GCD steps
    let mut rs_propagations = Vec::new();
    let mut latest_rs: Option<(usize, String, Technique, f64)> = None;

    for node in &ordered_nodes {
        let Some(ref did) = node.dataset_id else {
            // Even without data file, a ZIR node might hold ir_comp_r_ohm from .mps
            if matches!(node.technique, Technique::ZIR) {
                if let Some(r_ohm) = node.ir_comp_r_ohm.filter(|v| v.is_finite() && *v > 0.0) {
                    latest_rs = Some((node.technique_index, node.raw_name.clone(), node.technique, r_ohm));
                }
            }
            continue;
        };
        let Some(ds) = datasets.get(did) else {
            continue;
        };

        match ds.metadata.technique {
            Technique::ZIR => {
                if let Some(r_ohm) = extract_zir_rs(ds) {
                    latest_rs = Some((node.technique_index, ds.name.clone(), Technique::ZIR, r_ohm));
                }
            }
            Technique::PEIS | Technique::GEIS => {
                if let Some(snap) = extract_eis_snapshot(node.technique_index, ds, false) {
                    if snap.rs_ohm.is_finite() && snap.rs_ohm > 0.0 {
                        latest_rs = Some((
                            node.technique_index,
                            ds.name.clone(),
                            ds.metadata.technique,
                            snap.rs_ohm,
                        ));
                    }
                }
            }
            Technique::CV | Technique::LSV | Technique::GCD => {
                if let Some((src_idx, ref src_label, src_tech, rs_ohm)) = latest_rs {
                    rs_propagations.push(RsPropagationEntry {
                        source_technique_index: src_idx,
                        source_label: src_label.clone(),
                        source_technique: src_tech,
                        rs_ohm,
                        target_technique_index: node.technique_index,
                        target_dataset_id: ds.id.clone(),
                        target_label: ds.name.clone(),
                        target_technique: ds.metadata.technique,
                    });
                }
            }
            _ => {}
        }
    }

    if let Some(first_prop) = rs_propagations.first() {
        diagnostics.push(Diagnostic::info_with(
            "diag.CHAIN_RS_PROPAGATED",
            format!(
                "Detected Rs = {:.3} Ω from {} for iR compensation on {} downstream step(s).",
                first_prop.rs_ohm,
                first_prop.source_label,
                rs_propagations.len()
            ),
            [
                ("rs_ohm", serde_json::json!(first_prop.rs_ohm)),
                ("source", serde_json::json!(first_prop.source_label)),
                ("count", serde_json::json!(rs_propagations.len())),
            ],
        ));
    }

    Ok(ChainAnalysisResult {
        chain_id: chain.id.clone(),
        chain_name: chain.name.clone(),
        eis_comparison,
        cycling_bridge,
        rs_propagations,
        diagnostics,
    })
}
