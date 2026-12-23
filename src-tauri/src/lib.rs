pub mod analysis;
pub mod cli;
pub mod error;
pub mod export;
pub mod ingest;
pub mod instrument;
pub mod ir;
pub mod project;

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::Mutex;

use crate::analysis::eis::parse_circuit;
use crate::ir::{DatasetSummary, ElectrochemDataset, ParamSource, Technique};

#[cfg(feature = "gui")]
use std::path::PathBuf;
#[cfg(feature = "gui")]
use std::sync::Arc;
#[cfg(feature = "gui")]
use tauri::Emitter;
#[cfg(feature = "gui")]
use crate::analysis::cv_kinetics::{
    auto_pick_peaks, pick_peak_by_point, pick_peaks_by_box, pick_peaks_by_line, run_dunns_method,
    run_ecsa, run_kinetics_analysis, run_trasatti, CvCurveInput, CvPeak, DunnResult, EcsaResult,
    GroupKineticsResult, KineticsParams, TrasattiResult,
};
#[cfg(feature = "gui")]
use crate::analysis::eis::{
    estimate_circuit_initial_guess, fit_equivalent_circuit, recommend_eis_circuit, run_drt,
    run_lin_kk, run_mott_schottky, CircuitFitResult, CircuitNode, DrtResult,
    EisCircuitRecommendation, EisInitialGuessResult, LinKkResult, MottSchottkyParams,
    MottSchottkyResult,
};
#[cfg(feature = "gui")]
use crate::analysis::gcd_battery::{
    analyze_gcd, extract_gcd_cycle_ir_profile, GcdAnalysisResult, GcdCycleIrProfile,
    GcdCycleMetrics, GcdParams,
};
#[cfg(feature = "gui")]
use crate::analysis::lsv_tafel::{analyze_lsv_tafel, LsvTafelParams, LsvTafelResult};
#[cfg(feature = "gui")]
use crate::analysis::transient::{
    analyze_ca_cp_ocv, analyze_gitt, analyze_pitt, CottrellParams, GittParams, GittResult,
    PittResult, TransientCaOcvResult,
};
#[cfg(feature = "gui")]
use crate::export::wysiwyg::{save_wysiwyg_export, WysiwygFormat};
#[cfg(feature = "gui")]
use crate::export::{export_batch_datasets, export_dataset, BatchExportReport, ExportOptions};
#[cfg(feature = "gui")]
use crate::ingest::generic_text::{inspect_text_file, CustomImportProfile, TextPreview};
#[cfg(feature = "gui")]
use crate::ingest::load_dataset;
#[cfg(feature = "gui")]
use crate::instrument::{
    builtin_recipe_presets, load_recipe_file, save_recipe_file, AutolabBridgeManager,
    ConnectionMode, ExperimentSequence, HalConnectRequest, HalEnvironmentProbe, HalHubStatus,
    InstrumentBridgeStatus, InstrumentHubManager, InstrumentSessionStatus, LiveMeasurementConfig,
    SafetyCheckReport, WatchFolderManager, WatchFolderStatus,
};
#[cfg(feature = "gui")]
use crate::ir::{DownsampledSeries, PhysicalMetadata};
#[cfg(feature = "gui")]
use crate::project::{
    load_project_file, relocate_project_dataset, save_project_file, MissingProjectFile,
    ProjectFile, ProjectLoadResult,
};

/// In-memory workspace state shared across Tauri IPC commands, Watch Folder, and live streaming.
#[derive(Default)]
pub struct WorkspaceState {
    pub datasets: Mutex<BTreeMap<String, ElectrochemDataset>>,
}

impl WorkspaceState {
    pub fn insert(&self, mut ds: ElectrochemDataset) -> DatasetSummary {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        let base_id = ds.id.clone();
        let mut unique_id = base_id.clone();
        let mut suffix = 2usize;
        while map.contains_key(&unique_id) {
            unique_id = format!("{base_id}_{suffix}");
            suffix += 1;
        }
        ds.id = unique_id.clone();
        let summary = ds.summary();
        map.insert(unique_id, ds);
        summary
    }

    /// Insert or replace an existing dataset in-place by its exact `id` (used for live streaming).
    pub fn upsert_by_id(&self, ds: ElectrochemDataset) -> DatasetSummary {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        let id = ds.id.clone();
        let summary = ds.summary();
        map.insert(id, ds);
        summary
    }

    /// Insert or update an existing dataset matching the same `source_path` (used by Watch Folder
    /// when EC-Lab / NOVA / INTELLO overwrites an exported file on disk).
    pub fn upsert_by_source_path(&self, mut ds: ElectrochemDataset) -> DatasetSummary {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        if let Some(ref sp) = ds.source_path {
            if let Some(existing_id) = map
                .values()
                .find(|d| d.source_path.as_deref() == Some(sp.as_str()))
                .map(|d| d.id.clone())
            {
                ds.id = existing_id.clone();
                let summary = ds.summary();
                map.insert(existing_id, ds);
                return summary;
            }
        }
        let base_id = ds.id.clone();
        let mut unique_id = base_id.clone();
        let mut suffix = 2usize;
        while map.contains_key(&unique_id) {
            unique_id = format!("{base_id}_{suffix}");
            suffix += 1;
        }
        ds.id = unique_id.clone();
        let summary = ds.summary();
        map.insert(unique_id, ds);
        summary
    }

    /// Append a batch of live CV/time-series points directly into an existing dataset in-place
    /// without cloning the full `ElectrochemDataset` (eliminates O(N^2) live streaming overhead).
    pub fn append_live_cv_batch(
        &self,
        id: &str,
        time_s: &[f64],
        e_we_v: &[f64],
        current_a: &[f64],
    ) -> Option<DatasetSummary> {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        let ds = map.get_mut(id)?;
        ds.time_s.extend_from_slice(time_s);
        ds.e_we_v.extend_from_slice(e_we_v);
        ds.current_a.extend_from_slice(current_a);
        ds.segments.clear();
        ds.ensure_segments();
        Some(ds.summary())
    }

    /// Append a batch of live EIS impedance points directly into an existing dataset in-place.
    pub fn append_live_eis_batch(
        &self,
        id: &str,
        time_s: &[f64],
        freq_hz: &[f64],
        z_re_ohm: &[f64],
        z_im_ohm: &[f64],
    ) -> Option<DatasetSummary> {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        let ds = map.get_mut(id)?;
        ds.time_s.extend_from_slice(time_s);
        ds.freq_hz
            .get_or_insert_with(Vec::new)
            .extend_from_slice(freq_hz);
        ds.z_re_ohm
            .get_or_insert_with(Vec::new)
            .extend_from_slice(z_re_ohm);
        ds.z_im_ohm
            .get_or_insert_with(Vec::new)
            .extend_from_slice(z_im_ohm);
        ds.segments.clear();
        ds.ensure_segments();
        Some(ds.summary())
    }

    /// Finalize a live-streamed dataset in-place (rebuilds segments & infers any missing params).
    pub fn finalize_live_dataset(&self, id: &str) -> Option<DatasetSummary> {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        let ds = map.get_mut(id)?;
        if ds.row_count() == 0 {
            return None;
        }
        ds.segments.clear();
        ds.ensure_segments();
        crate::ingest::biologic::infer_missing_params_from_signals(ds);
        Some(ds.summary())
    }

    /// Clear all loaded datasets from the live workspace (used before restoring a `.ecproj`).
    pub fn clear_all(&self) {
        let mut map = crate::error::lock_unpoisoned(&self.datasets);
        map.clear();
    }
}

/// Generate a rich built-in scientific demo workspace (multi-cycle/multi-rate CV, GCD, EIS, LSV, GITT)
/// so desktop and iOS users can explore all 5 analysis modules immediately offline.
pub fn build_demo_datasets() -> Vec<ElectrochemDataset> {
    let mut out = Vec::new();

    // 1. Multi-scan-rate CV suite (5, 10, 25, 50 mV/s), 3 cycles each (cycle 3 stabilized!)
    for &sr_mv in &[5.0f64, 10.0, 25.0, 50.0] {
        let sr = sr_mv * 1e-3;
        let mut ds = ElectrochemDataset::new(
            format!("demo_cv_{}mVs", sr_mv as u32),
            format!("Demo_CV_{}mVs.mpr", sr_mv as u32),
        );
        ds.metadata.technique = Technique::CV;
        ds.metadata.instrument = "ElectroChem Studio Reference Simulator".to_string();
        ds.metadata.source_format = "synthetic_cv".to_string();
        ds.metadata.scan_rate_v_s = Some(sr);
        ds.metadata.active_mass_g = Some(2.0e-3);
        ds.metadata.electrode_area_cm2 = Some(1.0);
        ds.metadata.potential_min_v = Some(0.0);
        ds.metadata.potential_max_v = Some(1.0);
        ds.metadata.reference_electrode = Some("Ag/AgCl".to_string());
        ds.metadata.electrolyte = Some("1 M H2SO4".to_string());
        ds.metadata
            .param_sources
            .insert("scan_rate_v_s".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("active_mass_g".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("electrode_area_cm2".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("potential_window".to_string(), ParamSource::NativeHeader);

        let n_half = 180usize;
        let v_min = 0.0;
        let v_max = 1.0;
        let mut t = 0.0;
        let dt = ((v_max - v_min) / n_half as f64) / sr;
        let shift = 0.025 * (sr / 0.005).ln();

        // Generate 3 cycles: cycle 1 (activation transient), cycle 2 (settling), cycle 3 (stabilized)
        for cyc in 0..3 {
            let cyc_scale = match cyc {
                0 => 1.08,
                1 => 1.02,
                _ => 1.00,
            };
            let start_k = if cyc == 0 { 0 } else { 1 };
            // Forward (anodic) sweep
            for k in start_k..=n_half {
                let v = v_min + (v_max - v_min) * (k as f64 / n_half as f64);
                let k1_v = (0.012 + 0.004 * v) * cyc_scale;
                let peak_a = 0.008 * cyc_scale * (-((v - (0.48 + shift)) / 0.085).powi(2)).exp();
                let i_a = k1_v * sr + peak_a * sr.sqrt();
                ds.time_s.push(t);
                ds.e_we_v.push(v);
                ds.current_a.push(i_a);
                t += dt;
            }
            // Reverse (cathodic) sweep
            for k in 1..=n_half {
                let v = v_max - (v_max - v_min) * (k as f64 / n_half as f64);
                let k1_v = -(0.012 + 0.004 * v) * cyc_scale;
                let peak_c = -0.008 * cyc_scale * (-((v - (0.36 - shift)) / 0.085).powi(2)).exp();
                let i_a = k1_v * sr + peak_c * sr.sqrt();
                ds.time_s.push(t);
                ds.e_we_v.push(v);
                ds.current_a.push(i_a);
                t += dt;
            }
        }
        ds.ensure_segments();
        out.push(ds);
    }

    // 2. GCD 20-cycle pseudocapacitor/battery with realistic 3-cycle activation, fade, IR drop & Rwe
    {
        let mut ds = ElectrochemDataset::new("demo_gcd_1Ag", "Demo_GCD_1Ag.mpr");
        ds.metadata.technique = Technique::GCD;
        ds.metadata.instrument = "ElectroChem Studio Reference Simulator".to_string();
        ds.metadata.source_format = "synthetic_gcd".to_string();
        ds.metadata.active_mass_g = Some(2.0e-3);
        ds.metadata.electrode_area_cm2 = Some(1.0);
        ds.metadata.applied_current_a = Some(2.0e-3); // 1 A/g
        ds.metadata.potential_min_v = Some(0.0);
        ds.metadata.potential_max_v = Some(1.0);
        ds.metadata
            .param_sources
            .insert("active_mass_g".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("electrode_area_cm2".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("applied_current_a".to_string(), ParamSource::CompanionMps);
        ds.metadata
            .param_sources
            .insert("potential_window".to_string(), ParamSource::NativeHeader);

        let mut t = 0.0;
        let dt = 0.5;
        let i_app = 2.0e-3;
        let mut r_we = Vec::new();
        for cyc in 0..20 {
            let activation = match cyc {
                0 => 0.92,
                1 => 0.97,
                2 => 1.00,
                _ => 1.0 - 0.008 * (cyc - 2) as f64,
            };
            let t_chg = 100.0 * activation;
            let t_dis = (97.5 + 0.1 * (cyc.min(5) as f64)) * activation;
            let ir_drop = 0.042 + 0.0018 * cyc as f64;
            let r_val = 10.5 + 0.35 * cyc as f64;
            let n_c = (t_chg / dt) as usize;
            let n_d = (t_dis / dt) as usize;
            for k in 0..=n_c {
                let f = k as f64 / n_c as f64;
                let v = 0.0 + 1.0 * (0.80 * f + 0.20 * f * f);
                ds.time_s.push(t);
                ds.e_we_v.push(v);
                ds.current_a.push(i_app);
                r_we.push(r_val);
                t += dt;
            }
            for k in 1..=n_d {
                let f = k as f64 / n_d as f64;
                let v = (1.0 - ir_drop) * (1.0 - 0.80 * f - 0.20 * f * f);
                ds.time_s.push(t);
                ds.e_we_v.push(v.max(0.0));
                ds.current_a.push(-i_app);
                r_we.push(r_val);
                t += dt;
            }
        }
        ds.r_we_ohm = Some(r_we);
        ds.ensure_segments();
        out.push(ds);
    }

    // 3. PEIS Randles + CPE + Warburg (`R0-p(Q1,R1-W1)`)
    {
        let mut ds = ElectrochemDataset::new("demo_peis_randles", "Demo_PEIS_Randles.mpr");
        ds.metadata.technique = Technique::PEIS;
        ds.metadata.instrument = "ElectroChem Studio Reference Simulator".to_string();
        ds.metadata.source_format = "synthetic_peis".to_string();
        ds.metadata.electrode_area_cm2 = Some(1.0);
        ds.metadata.eis_freq_min_hz = Some(0.01);
        ds.metadata.eis_freq_max_hz = Some(100_000.0);
        ds.metadata.eis_amplitude_v = Some(0.01);
        ds.metadata
            .param_sources
            .insert("electrode_area_cm2".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("eis_freq_range".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("eis_amplitude_v".to_string(), ParamSource::NativeHeader);

        if let Ok(circuit) = parse_circuit("R0-p(Q1,R1-W1)") {
            let true_params = [8.5, 4.5e-5, 0.88, 42.0, 12.0]; // Rs=8.5, Q=45u, n=0.88, Rct=42, sigma=12
            let n_f = 55usize;
            let mut freq = Vec::with_capacity(n_f);
            let mut zr = Vec::with_capacity(n_f);
            let mut zi = Vec::with_capacity(n_f);
            for k in 0..n_f {
                let log_f = 5.0 - 7.0 * (k as f64 / (n_f - 1) as f64); // 100 kHz -> 0.01 Hz
                let f = 10f64.powf(log_f);
                let z = circuit.eval_impedance(2.0 * PI * f, &true_params);
                ds.time_s.push(k as f64 * 0.5);
                freq.push(f);
                zr.push(z.re);
                zi.push(z.im);
            }
            ds.freq_hz = Some(freq);
            ds.z_re_ohm = Some(zr);
            ds.z_im_ohm = Some(zi);
            ds.ensure_segments();
            out.push(ds);
        }
    }

    // 4. LSV OER Electrocatalysis curve (Tafel slope = 60 mV/dec, Rs = 5 Ohm)
    {
        let mut ds = ElectrochemDataset::new("demo_lsv_oer", "Demo_LSV_OER.mpt");
        ds.metadata.technique = Technique::LSV;
        ds.metadata.instrument = "ElectroChem Studio Reference Simulator".to_string();
        ds.metadata.source_format = "synthetic_lsv".to_string();
        ds.metadata.electrode_area_cm2 = Some(1.0);
        ds.metadata.uncompensated_r_ohm = Some(5.0);
        ds.metadata
            .param_sources
            .insert("electrode_area_cm2".to_string(), ParamSource::NativeHeader);

        let j0_ma = 1e-3;
        let b_v = 0.060; // 60 mV/dec
        let e_eq = 1.23;
        let rs = 5.0;
        for k in 0..160 {
            let eta = 0.05 + 0.35 * (k as f64 / 159.0);
            let j_ma = j0_ma * 10f64.powf(eta / b_v);
            let i_a = j_ma * 1e-3;
            let e_meas = e_eq + eta + i_a * rs;
            ds.time_s.push(k as f64 * 0.2);
            ds.e_we_v.push(e_meas);
            ds.current_a.push(i_a);
        }
        ds.ensure_segments();
        crate::ingest::biologic::infer_missing_params_from_signals(&mut ds);
        out.push(ds);
    }

    // 5. GITT 8-pulse titration curve
    {
        let mut ds = ElectrochemDataset::new("demo_gitt_li", "Demo_GITT_LiCoO2.mpr");
        ds.metadata.technique = Technique::GITT;
        ds.metadata.instrument = "ElectroChem Studio Reference Simulator".to_string();
        ds.metadata.source_format = "synthetic_gitt".to_string();
        ds.metadata.active_mass_g = Some(5.0e-3);
        ds.metadata.electrode_area_cm2 = Some(1.0);
        ds.metadata
            .param_sources
            .insert("active_mass_g".to_string(), ParamSource::NativeHeader);
        ds.metadata
            .param_sources
            .insert("electrode_area_cm2".to_string(), ParamSource::NativeHeader);

        let mut t = 0.0;
        let mut e_ocv = 3.60;
        let tau = 600.0;
        for _pulse in 0..8 {
            // Initial OCV sample
            for _ in 0..5 {
                ds.time_s.push(t);
                ds.e_we_v.push(e_ocv);
                ds.current_a.push(0.0);
                t += 10.0;
            }
            // Galvanostatic pulse (20 steps of 30s = 600s)
            let de_ir = 0.015;
            let de_t = 0.065;
            let de_s = 0.042;
            for k in 0..=20 {
                let frac = (k as f64 / 20.0).sqrt();
                ds.time_s.push(t);
                ds.e_we_v.push(e_ocv + de_ir + de_t * frac);
                ds.current_a.push(0.5e-3);
                if k < 20 {
                    t += tau / 20.0;
                }
            }
            // Relaxation to new OCV
            let e_new = e_ocv + de_s;
            let e_start_relax = e_ocv + de_t;
            for k in 1..=20 {
                let f = (-(k as f64) / 4.5).exp();
                t += 60.0;
                ds.time_s.push(t);
                ds.e_we_v.push(e_new + (e_start_relax - e_new) * f);
                ds.current_a.push(0.0);
            }
            e_ocv = e_new;
        }
        ds.ensure_segments();
        crate::ingest::biologic::infer_missing_params_from_signals(&mut ds);
        out.push(ds);
    }

    out
}

// =========================================================================
// Tauri v2 IPC Commands (Desktop Windows/Linux/macOS + Mobile iOS)
// =========================================================================

#[cfg(feature = "gui")]
mod tauri_commands {
    use super::*;
    use tauri::{AppHandle, State};

    #[tauri::command]
    pub fn load_file_cmd(
        path: String,
        profile: Option<CustomImportProfile>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DatasetSummary, String> {
        let ds = load_dataset(&PathBuf::from(&path), profile.as_ref()).map_err(String::from)?;
        Ok(state.insert(ds))
    }

    #[tauri::command]
    pub fn inspect_text_preview_cmd(path: String) -> Result<TextPreview, String> {
        inspect_text_file(&PathBuf::from(&path)).map_err(String::from)
    }

    #[tauri::command]
    pub fn load_demo_workspace_cmd(
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<DatasetSummary>, String> {
        let demos = build_demo_datasets();
        let summaries = demos.into_iter().map(|d| state.insert(d)).collect();
        Ok(summaries)
    }

    #[tauri::command]
    pub fn list_datasets_cmd(state: State<'_, Arc<WorkspaceState>>) -> Vec<DatasetSummary> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        map.values().map(ElectrochemDataset::summary).collect()
    }

    #[tauri::command]
    pub fn remove_dataset_cmd(id: String, state: State<'_, Arc<WorkspaceState>>) -> bool {
        let mut map = crate::error::lock_unpoisoned(&state.datasets);
        map.remove(&id).is_some()
    }

    #[tauri::command]
    pub fn update_metadata_cmd(
        id: String,
        metadata: PhysicalMetadata,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DatasetSummary, String> {
        let mut map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get_mut(&id)
            .ok_or_else(|| format!("Dataset '{id}' not found"))?;
        ds.metadata = metadata;
        Ok(ds.summary())
    }

    #[tauri::command]
    pub fn get_plot_series_cmd(
        id: String,
        x_col: String,
        y_col: String,
        cycle_id: Option<u32>,
        target_points: Option<usize>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DownsampledSeries, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&id)
            .ok_or_else(|| format!("Dataset '{id}' not found"))?;
        ds.preview_series(&x_col, &y_col, cycle_id, target_points.unwrap_or(4000))
            .ok_or_else(|| format!("Columns ({x_col}, {y_col}) unavailable for '{id}'"))
    }

    fn collect_cv_curves(
        ids: &[String],
        cycle_id: Option<u32>,
        cycle_by_dataset: Option<&BTreeMap<String, u32>>,
        state: &WorkspaceState,
    ) -> Result<Vec<CvCurveInput>, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let mut curves = Vec::new();
        for id in ids {
            let ds = map
                .get(id)
                .ok_or_else(|| format!("Dataset '{id}' not found"))?;
            let resolved_cid = cycle_by_dataset
                .and_then(|m| m.get(id).copied())
                .or(cycle_id);
            let (v, i) = if let Some(cid) = resolved_cid {
                let mut fv = Vec::new();
                let mut fi = Vec::new();
                for seg in ds.segments.iter().filter(|s| s.cycle_id == cid) {
                    let s = seg.start_idx.min(ds.e_we_v.len()).min(ds.current_a.len());
                    let e = seg.end_idx.min(ds.e_we_v.len()).min(ds.current_a.len());
                    fv.extend_from_slice(&ds.e_we_v[s..e]);
                    fi.extend_from_slice(&ds.current_a[s..e]);
                }
                if fv.is_empty() {
                    (ds.e_we_v.clone(), ds.current_a.clone())
                } else {
                    (fv, fi)
                }
            } else {
                (ds.e_we_v.clone(), ds.current_a.clone())
            };
            curves.push(CvCurveInput {
                id: ds.id.clone(),
                scan_rate_v_s: ds.metadata.scan_rate_v_s.unwrap_or(0.01),
                potential_v: v,
                current_a: i,
            });
        }
        Ok(curves)
    }

    #[tauri::command]
    pub fn cv_auto_peaks_cmd(
        dataset_ids: Vec<String>,
        cycle_id: Option<u32>,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        prominence_frac: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<CvPeak>, String> {
        let curves = collect_cv_curves(&dataset_ids, cycle_id, cycle_by_dataset.as_ref(), &state)?;
        Ok(auto_pick_peaks(&curves, prominence_frac))
    }

    #[tauri::command]
    pub fn cv_pick_point_cmd(
        dataset_id: String,
        target_v: f64,
        target_i: f64,
        group: String,
        cycle_id: Option<u32>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Option<CvPeak>, String> {
        let curves = collect_cv_curves(&[dataset_id], cycle_id, None, &state)?;
        Ok(curves
            .first()
            .and_then(|c| pick_peak_by_point(c, target_v, target_i, &group)))
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub fn cv_pick_line_cmd(
        dataset_ids: Vec<String>,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        group: String,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<CvPeak>, String> {
        let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &state)?;
        Ok(pick_peaks_by_line(&curves, x1, y1, x2, y2, &group))
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub fn cv_pick_box_cmd(
        dataset_ids: Vec<String>,
        xmin: f64,
        xmax: f64,
        ymin: f64,
        ymax: f64,
        group: String,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<CvPeak>, String> {
        let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &state)?;
        Ok(pick_peaks_by_box(&curves, xmin, xmax, ymin, ymax, &group))
    }

    #[tauri::command]
    pub fn cv_run_dunn_cmd(
        dataset_ids: Vec<String>,
        grid_points: usize,
        smooth_window: usize,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DunnResult, String> {
        let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &state)?;
        run_dunns_method(&curves, grid_points, smooth_window).map_err(String::from)
    }

    #[tauri::command]
    pub fn cv_run_kinetics_cmd(
        peaks: Vec<CvPeak>,
        params: KineticsParams,
    ) -> Result<Vec<GroupKineticsResult>, String> {
        run_kinetics_analysis(&peaks, &params).map_err(String::from)
    }

    #[tauri::command]
    pub fn cv_run_trasatti_cmd(
        dataset_ids: Vec<String>,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<TrasattiResult, String> {
        let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &state)?;
        run_trasatti(&curves).map_err(String::from)
    }

    #[tauri::command]
    pub fn cv_run_ecsa_cmd(
        dataset_ids: Vec<String>,
        eval_potential_v: Option<f64>,
        geometric_area_cm2: f64,
        specific_capacitance_f_cm2: f64,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EcsaResult, String> {
        let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &state)?;
        run_ecsa(
            &curves,
            eval_potential_v,
            geometric_area_cm2,
            specific_capacitance_f_cm2,
        )
        .map_err(String::from)
    }

    #[tauri::command]
    pub fn gcd_analyze_cmd(
        dataset_id: String,
        params: GcdParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<GcdAnalysisResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        analyze_gcd(ds, &params).map_err(String::from)
    }

    #[tauri::command]
    pub fn get_gcd_cycle_ir_profile_cmd(
        dataset_id: String,
        cycle_metrics: GcdCycleMetrics,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<GcdCycleIrProfile, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        extract_gcd_cycle_ir_profile(ds, &cycle_metrics).map_err(String::from)
    }

    #[derive(serde::Serialize)]
    pub struct EisBodeSpectrum {
        pub freq_hz: Vec<f64>,
        pub z_re_ohm: Vec<f64>,
        pub z_im_ohm: Vec<f64>,
        pub z_mag_ohm: Vec<f64>,
        pub phase_deg: Vec<f64>,
    }

    #[tauri::command]
    pub fn get_eis_bode_cmd(
        dataset_id: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EisBodeSpectrum, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let f = ds.freq_hz.as_deref().ok_or("Missing freq_hz")?;
        let zr = ds.z_re_ohm.as_deref().ok_or("Missing z_re_ohm")?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        let n = f.len().min(zr.len()).min(zi.len());
        let mut freq_hz = Vec::with_capacity(n);
        let mut z_re_ohm = Vec::with_capacity(n);
        let mut z_im_ohm = Vec::with_capacity(n);
        let mut z_mag_ohm = Vec::with_capacity(n);
        let mut phase_deg = Vec::with_capacity(n);
        for k in 0..n {
            if f[k].is_finite() && f[k] > 0.0 && zr[k].is_finite() && zi[k].is_finite() {
                freq_hz.push(f[k]);
                z_re_ohm.push(zr[k]);
                z_im_ohm.push(zi[k]);
                z_mag_ohm.push(zr[k].hypot(zi[k]));
                phase_deg.push(zi[k].atan2(zr[k]).to_degrees());
            }
        }
        Ok(EisBodeSpectrum {
            freq_hz,
            z_re_ohm,
            z_im_ohm,
            z_mag_ohm,
            phase_deg,
        })
    }

    #[tauri::command]
    pub fn eis_lin_kk_cmd(
        dataset_id: String,
        n_voigt: Option<usize>,
        lambda: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<LinKkResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let f = ds.freq_hz.as_deref().ok_or("Missing freq_hz")?;
        let zr = ds.z_re_ohm.as_deref().ok_or("Missing z_re_ohm")?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        run_lin_kk(f, zr, zi, n_voigt, lambda).map_err(String::from)
    }

    #[tauri::command]
    pub fn eis_fit_circuit_cmd(
        dataset_id: String,
        circuit_expr: String,
        initial_guess: Option<Vec<f64>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<CircuitFitResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let f = ds.freq_hz.as_deref().ok_or("Missing freq_hz")?;
        let zr = ds.z_re_ohm.as_deref().ok_or("Missing z_re_ohm")?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        fit_equivalent_circuit(&circuit_expr, f, zr, zi, initial_guess.as_deref())
            .map_err(String::from)
    }

    #[derive(serde::Serialize)]
    pub struct CircuitAstPayload {
        pub circuit: String,
        pub ast: CircuitNode,
        pub param_names: Vec<String>,
        pub param_units: Vec<String>,
    }

    #[tauri::command]
    pub fn eis_parse_circuit_cmd(circuit_expr: String) -> Result<CircuitAstPayload, String> {
        let parsed = parse_circuit(&circuit_expr).map_err(String::from)?;
        Ok(CircuitAstPayload {
            circuit: parsed.expression,
            ast: parsed.root,
            param_names: parsed.params.iter().map(|p| p.name.clone()).collect(),
            param_units: parsed.params.iter().map(|p| p.unit.clone()).collect(),
        })
    }

    #[tauri::command]
    pub fn eis_format_circuit_cmd(ast: CircuitNode) -> Result<String, String> {
        let expr = ast.to_expression();
        let parsed = parse_circuit(&expr).map_err(String::from)?;
        Ok(parsed.expression)
    }

    #[tauri::command]
    pub fn eis_recommend_circuit_cmd(
        dataset_id: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EisCircuitRecommendation, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let f = ds.freq_hz.as_deref().ok_or("Missing freq_hz")?;
        let zr = ds.z_re_ohm.as_deref().ok_or("Missing z_re_ohm")?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        recommend_eis_circuit(f, zr, zi).map_err(String::from)
    }

    #[tauri::command]
    pub fn eis_estimate_guess_cmd(
        dataset_id: String,
        circuit_expr: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EisInitialGuessResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let f = ds.freq_hz.as_deref().ok_or("Missing freq_hz")?;
        let zr = ds.z_re_ohm.as_deref().ok_or("Missing z_re_ohm")?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        estimate_circuit_initial_guess(&circuit_expr, f, zr, zi).map_err(String::from)
    }

    #[tauri::command]
    pub fn eis_drt_cmd(
        dataset_id: String,
        n_tau: usize,
        lambda: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DrtResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let f = ds.freq_hz.as_deref().ok_or("Missing freq_hz")?;
        let zr = ds.z_re_ohm.as_deref().ok_or("Missing z_re_ohm")?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        run_drt(f, zr, zi, n_tau, lambda).map_err(String::from)
    }

    #[tauri::command]
    pub fn eis_mott_schottky_cmd(
        dataset_id: String,
        params: MottSchottkyParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<MottSchottkyResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        let zi = ds.z_im_ohm.as_deref().ok_or("Missing z_im_ohm")?;
        run_mott_schottky(&ds.e_we_v, zi, &params).map_err(String::from)
    }

    #[tauri::command]
    pub fn lsv_tafel_cmd(
        dataset_id: String,
        params: LsvTafelParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<LsvTafelResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        analyze_lsv_tafel(ds, &params).map_err(String::from)
    }

    #[tauri::command]
    pub fn transient_gitt_cmd(
        dataset_id: String,
        params: GittParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<GittResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        analyze_gitt(ds, &params).map_err(String::from)
    }

    #[tauri::command]
    pub fn transient_pitt_cmd(
        dataset_id: String,
        diffusion_length_cm: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<PittResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        analyze_pitt(ds, diffusion_length_cm).map_err(String::from)
    }

    #[tauri::command]
    pub fn transient_ca_ocv_cmd(
        dataset_id: String,
        params: CottrellParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<TransientCaOcvResult, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        analyze_ca_cp_ocv(ds, &params).map_err(String::from)
    }

    #[tauri::command]
    pub fn export_dataset_cmd(
        dataset_id: String,
        target_path: String,
        options: ExportOptions,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<String, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let ds = map
            .get(&dataset_id)
            .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
        export_dataset(ds, &PathBuf::from(&target_path), &options).map_err(String::from)?;
        Ok(target_path)
    }

    #[tauri::command]
    pub fn export_batch_cmd(
        dataset_ids: Vec<String>,
        output_dir: String,
        options: ExportOptions,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<BatchExportReport, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let selected: Vec<&ElectrochemDataset> = dataset_ids
            .iter()
            .filter_map(|id| map.get(id))
            .collect();
        if selected.is_empty() {
            return Err("No matching datasets found for batch export".to_string());
        }
        export_batch_datasets(&selected, &PathBuf::from(&output_dir), &options)
            .map_err(String::from)
    }

    #[tauri::command]
    pub fn save_wysiwyg_export_cmd(
        target_path: String,
        format: WysiwygFormat,
        svg_markup: Option<String>,
        png_base64: Option<String>,
        title: Option<String>,
    ) -> Result<String, String> {
        save_wysiwyg_export(
            &PathBuf::from(&target_path),
            format,
            svg_markup.as_deref(),
            png_base64.as_deref(),
            title.as_deref(),
        )
        .map_err(String::from)
    }

    // --- Workspace Project File (.ecproj) Commands ---

    #[tauri::command]
    pub fn save_project_cmd(
        target_path: String,
        project: ProjectFile,
    ) -> Result<String, String> {
        save_project_file(&PathBuf::from(&target_path), &project).map_err(String::from)
    }

    #[tauri::command]
    pub fn load_project_cmd(
        path: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<ProjectLoadResult, String> {
        load_project_file(&PathBuf::from(&path), &state).map_err(String::from)
    }

    #[tauri::command]
    pub fn relocate_project_file_cmd(
        missing: MissingProjectFile,
        new_path: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DatasetSummary, String> {
        relocate_project_dataset(&missing, &PathBuf::from(&new_path), &state)
            .map_err(String::from)
    }

    // --- Watch Folder & Metrohm Autolab SDK / Mock Simulator Commands ---

    #[tauri::command]
    pub fn watch_folder_status_cmd(watcher: State<'_, WatchFolderManager>) -> WatchFolderStatus {
        watcher.status()
    }

    #[tauri::command]
    pub fn watch_folder_start_cmd(
        folder_path: String,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        watcher: State<'_, WatchFolderManager>,
    ) -> Result<WatchFolderStatus, String> {
        let ws = Arc::clone(&state);
        watcher.start(PathBuf::from(folder_path), ws, 800, move |ev, summary| {
            let _ = app.emit(
                "watch-folder-updated",
                serde_json::json!({ "event": ev, "dataset": summary }),
            );
        })
    }

    #[tauri::command]
    pub fn watch_folder_stop_cmd(watcher: State<'_, WatchFolderManager>) -> WatchFolderStatus {
        watcher.stop()
    }

    #[tauri::command]
    pub fn instrument_probe_sdk_cmd(custom_path: Option<String>) -> InstrumentBridgeStatus {
        AutolabBridgeManager::probe_sdk(custom_path.as_deref())
    }

    #[tauri::command]
    pub fn instrument_status_cmd(
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> InstrumentSessionStatus {
        bridge.status()
    }

    #[tauri::command]
    pub fn instrument_connect_cmd(
        mode: ConnectionMode,
        custom_sdk_path: Option<String>,
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> Result<InstrumentSessionStatus, String> {
        bridge.connect(mode, custom_sdk_path.as_deref())
    }

    #[tauri::command]
    pub fn instrument_disconnect_cmd(
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> InstrumentSessionStatus {
        bridge.disconnect()
    }

    #[tauri::command]
    pub fn instrument_start_measurement_cmd(
        config: LiveMeasurementConfig,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> Result<InstrumentSessionStatus, String> {
        let ws = Arc::clone(&state);
        bridge.start_measurement(config, ws, move |update| {
            let _ = app.emit("instrument-stream-update", &update);
        })
    }

    #[tauri::command]
    pub fn instrument_stop_measurement_cmd(
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> InstrumentSessionStatus {
        bridge.stop_measurement()
    }

    // --- Universal Open Instrument Hub (HAL) Commands ---

    #[tauri::command]
    pub fn hal_probe_drivers_cmd(
        eclab_path: Option<String>,
        eclib_dll_path: Option<String>,
        autolab_sdk_path: Option<String>,
        plugin_dir: Option<String>,
    ) -> HalEnvironmentProbe {
        InstrumentHubManager::probe_environment(
            eclab_path.as_deref(),
            eclib_dll_path.as_deref(),
            autolab_sdk_path.as_deref(),
            plugin_dir.as_deref(),
        )
    }

    #[tauri::command]
    pub fn hal_status_cmd(hub: State<'_, InstrumentHubManager>) -> HalHubStatus {
        hub.status()
    }

    #[tauri::command]
    pub fn hal_connect_cmd(
        request: HalConnectRequest,
        hub: State<'_, InstrumentHubManager>,
    ) -> Result<HalHubStatus, String> {
        hub.connect(&request)
    }

    #[tauri::command]
    pub fn hal_disconnect_cmd(hub: State<'_, InstrumentHubManager>) -> HalHubStatus {
        hub.disconnect()
    }

    #[tauri::command]
    pub fn hal_preflight_check_cmd(
        channel_id: u32,
        sequence: ExperimentSequence,
        hub: State<'_, InstrumentHubManager>,
    ) -> Result<SafetyCheckReport, String> {
        hub.preflight_check(channel_id, &sequence)
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub fn hal_start_sequence_cmd(
        channel_id: u32,
        sequence: ExperimentSequence,
        olecom_export_dir: Option<String>,
        autolab_nox_path: Option<String>,
        autolab_hw_setup_path: Option<String>,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        watcher: State<'_, WatchFolderManager>,
        hub: State<'_, InstrumentHubManager>,
    ) -> Result<HalHubStatus, String> {
        let export_pb = olecom_export_dir
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);

        // When BioLogic OLECOM writes into an export directory, automatically attach Scheme A Live View
        if let Some(ref dir) = export_pb {
            if dir.is_dir() && !watcher.status().active {
                let app_w = app.clone();
                let ws_w = Arc::clone(&state);
                let _ = watcher.start(dir.clone(), ws_w, 800, move |ev, summary| {
                    let _ = app_w.emit(
                        "watch-folder-updated",
                        serde_json::json!({ "event": ev, "dataset": summary }),
                    );
                });
            }
        }

        let ws = Arc::clone(&state);
        let app_stream = app.clone();
        hub.start_sequence(
            channel_id,
            sequence,
            ws,
            export_pb,
            autolab_nox_path,
            autolab_hw_setup_path,
            18,
            move |update| {
                let _ = app_stream.emit("hal-stream-update", &update);
            },
        )
    }

    #[tauri::command]
    pub fn hal_stop_channel_cmd(
        channel_id: u32,
        hub: State<'_, InstrumentHubManager>,
    ) -> HalHubStatus {
        hub.stop_channel(channel_id)
    }

    #[tauri::command]
    pub fn hal_estop_cmd(
        reason: Option<String>,
        app: AppHandle,
        hub: State<'_, InstrumentHubManager>,
    ) -> HalHubStatus {
        let st = hub.trigger_estop(reason.as_deref().unwrap_or("user_estop"));
        let _ = app.emit(
            "hal-stream-update",
            serde_json::json!({ "status": st, "dataset": null }),
        );
        st
    }

    #[tauri::command]
    pub fn hal_reset_estop_cmd(hub: State<'_, InstrumentHubManager>) -> HalHubStatus {
        hub.reset_estop()
    }

    #[tauri::command]
    pub fn hal_builtin_recipes_cmd() -> Vec<ExperimentSequence> {
        builtin_recipe_presets()
    }

    #[tauri::command]
    pub fn hal_save_recipe_cmd(
        target_path: String,
        sequence: ExperimentSequence,
    ) -> Result<String, String> {
        save_recipe_file(&PathBuf::from(&target_path), &sequence).map_err(String::from)
    }

    #[tauri::command]
    pub fn hal_load_recipe_cmd(path: String) -> Result<ExperimentSequence, String> {
        load_recipe_file(&PathBuf::from(&path)).map_err(String::from)
    }
}

/// Unified single entry point for Windows desktop and iOS mobile (`aarch64-apple-ios`).
#[cfg(feature = "gui")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let autolab = Arc::new(AutolabBridgeManager::default());
    let hub = InstrumentHubManager::new(Arc::clone(&autolab));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .manage(Arc::new(WorkspaceState::default()))
        .manage(WatchFolderManager::default())
        .manage(autolab)
        .manage(hub)
        .invoke_handler(tauri::generate_handler![
            tauri_commands::load_file_cmd,
            tauri_commands::inspect_text_preview_cmd,
            tauri_commands::load_demo_workspace_cmd,
            tauri_commands::list_datasets_cmd,
            tauri_commands::remove_dataset_cmd,
            tauri_commands::update_metadata_cmd,
            tauri_commands::get_plot_series_cmd,
            tauri_commands::cv_auto_peaks_cmd,
            tauri_commands::cv_pick_point_cmd,
            tauri_commands::cv_pick_line_cmd,
            tauri_commands::cv_pick_box_cmd,
            tauri_commands::cv_run_dunn_cmd,
            tauri_commands::cv_run_kinetics_cmd,
            tauri_commands::cv_run_trasatti_cmd,
            tauri_commands::cv_run_ecsa_cmd,
            tauri_commands::gcd_analyze_cmd,
            tauri_commands::get_gcd_cycle_ir_profile_cmd,
            tauri_commands::get_eis_bode_cmd,
            tauri_commands::eis_lin_kk_cmd,
            tauri_commands::eis_fit_circuit_cmd,
            tauri_commands::eis_parse_circuit_cmd,
            tauri_commands::eis_format_circuit_cmd,
            tauri_commands::eis_recommend_circuit_cmd,
            tauri_commands::eis_estimate_guess_cmd,
            tauri_commands::eis_drt_cmd,
            tauri_commands::eis_mott_schottky_cmd,
            tauri_commands::lsv_tafel_cmd,
            tauri_commands::transient_gitt_cmd,
            tauri_commands::transient_pitt_cmd,
            tauri_commands::transient_ca_ocv_cmd,
            tauri_commands::export_dataset_cmd,
            tauri_commands::export_batch_cmd,
            tauri_commands::save_wysiwyg_export_cmd,
            tauri_commands::save_project_cmd,
            tauri_commands::load_project_cmd,
            tauri_commands::relocate_project_file_cmd,
            tauri_commands::watch_folder_status_cmd,
            tauri_commands::watch_folder_start_cmd,
            tauri_commands::watch_folder_stop_cmd,
            tauri_commands::instrument_probe_sdk_cmd,
            tauri_commands::instrument_status_cmd,
            tauri_commands::instrument_connect_cmd,
            tauri_commands::instrument_disconnect_cmd,
            tauri_commands::instrument_start_measurement_cmd,
            tauri_commands::instrument_stop_measurement_cmd,
            tauri_commands::hal_probe_drivers_cmd,
            tauri_commands::hal_status_cmd,
            tauri_commands::hal_connect_cmd,
            tauri_commands::hal_disconnect_cmd,
            tauri_commands::hal_preflight_check_cmd,
            tauri_commands::hal_start_sequence_cmd,
            tauri_commands::hal_stop_channel_cmd,
            tauri_commands::hal_estop_cmd,
            tauri_commands::hal_reset_estop_cmd,
            tauri_commands::hal_builtin_recipes_cmd,
            tauri_commands::hal_save_recipe_cmd,
            tauri_commands::hal_load_recipe_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("Failed to launch ElectroChem Studio Tauri runtime");
}

#[cfg(not(feature = "gui"))]
pub fn run() {
    eprintln!("Built without 'gui' feature; invoke with CLI subcommands (`convert`, `analyze`, `batch`).");
}
