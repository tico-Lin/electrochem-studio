pub mod analysis;
pub mod cli;
pub mod error;
pub mod export;
pub mod ingest;
pub mod instrument;
pub mod ir;
pub mod logger;
pub mod project;
pub mod updater;

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;
use std::sync::Mutex;

use crate::analysis::eis::parse_circuit;
use crate::ingest::biologic::ExperimentChain;
use crate::ir::{DatasetSummary, ElectrochemDataset, ParamSource, Technique};

#[cfg(feature = "gui")]
use std::path::PathBuf;
#[cfg(feature = "gui")]
use std::sync::Arc;
#[cfg(feature = "gui")]
use tauri::{Emitter, Manager};
#[cfg(feature = "gui")]
use crate::analysis::chain::{analyze_experiment_chain, ChainAnalysisResult};
#[cfg(feature = "gui")]
use crate::analysis::cv_kinetics::{
    auto_pick_peaks_with_options, pick_peak_by_point, pick_peaks_by_box, pick_peaks_by_line,
    run_dunns_method, run_ecsa, run_kinetics_analysis, run_trasatti, CvCurveInput, CvPeak,
    CvPeakSearchOptions, DunnResult, EcsaResult, GroupKineticsResult, KineticsParams,
    TrasattiResult,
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
use crate::ingest::biologic::{
    match_mps_sequence_files, parse_mps_sequence, ExperimentChainNode,
};
#[cfg(feature = "gui")]
use crate::ingest::generic_text::{inspect_text_file, CustomImportProfile, TextPreview};
#[cfg(feature = "gui")]
use crate::ingest::load_dataset;
#[cfg(feature = "gui")]
use crate::instrument::{
    builtin_recipe_presets, inspect_mps_template, load_recipe_file, open_path_in_file_manager,
    register_biologic_olecom, save_recipe_file, AutolabBridgeManager, ConnectionMode, DriverKind,
    ExperimentSequence, HalConnectRequest, HalEnvironmentProbe, HalHubStatus,
    InstrumentBridgeStatus, InstrumentHubManager, InstrumentSessionStatus, LiveMeasurementConfig,
    MpsTemplateSummary, OleComRegistrationResult, SafetyCheckReport, WatchFolderManager,
    WatchFolderStatus,
};
#[cfg(feature = "gui")]
use crate::ir::{DownsampledSeries, PhysicalMetadata};
#[cfg(feature = "gui")]
use crate::project::{
    load_project_file, relocate_project_dataset, save_project_file, MissingProjectFile,
    ProjectFile, ProjectLoadResult,
};
#[cfg(feature = "gui")]
use crate::updater::{
    check_for_updates, download_and_launch_silent_windows_update, download_installer_streaming,
    open_release_url, UpdateCheckResult, UpdaterConfigStore, UpdaterSettings,
};

/// In-memory workspace state shared across Tauri IPC commands, Watch Folder, and live streaming.
#[derive(Default)]
pub struct WorkspaceState {
    pub datasets: Mutex<BTreeMap<String, ElectrochemDataset>>,
    pub chains: Mutex<HashMap<String, ExperimentChain>>,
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
        drop(map);
        let mut chains = crate::error::lock_unpoisoned(&self.chains);
        chains.clear();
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
    use crate::logger::{
        global_logger, log_debug, log_error, log_info, log_warn, LogCategory, LogEntry,
    };
    use std::time::Instant;
    use tauri::{AppHandle, State};

    async fn run_blocking<T, F>(f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        tauri::async_runtime::spawn_blocking(f)
            .await
            .map_err(|e| format!("Background task error: {e}"))?
    }

    #[tauri::command]
    pub async fn load_file_cmd(
        path: String,
        profile: Option<CustomImportProfile>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DatasetSummary, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let pb = PathBuf::from(&path);
            let file_bytes = std::fs::metadata(&pb).map(|m| m.len()).unwrap_or(0);
            match load_dataset(&pb, profile.as_ref()) {
                Ok(ds) => {
                    let summary = ws.insert(ds);
                    let ms = t0.elapsed().as_secs_f64() * 1e3;
                    log_info(
                        LogCategory::Ingest,
                        Some(ms),
                        format!(
                            "Loaded '{}' ({:.1} KB, {} pts, {:?})",
                            summary.name,
                            file_bytes as f64 / 1024.0,
                            summary.row_count,
                            summary.metadata.technique
                        ),
                        Some(format!("path={path}")),
                    );
                    Ok(summary)
                }
                Err(err) => {
                    let msg = String::from(err);
                    log_error(
                        LogCategory::Ingest,
                        Some(t0.elapsed().as_secs_f64() * 1e3),
                        format!("Failed to load '{path}'"),
                        Some(msg.clone()),
                    );
                    Err(msg)
                }
            }
        })
        .await
    }

    #[tauri::command]
    pub async fn inspect_text_preview_cmd(path: String) -> Result<TextPreview, String> {
        run_blocking(move || inspect_text_file(&PathBuf::from(&path)).map_err(String::from)).await
    }

    #[tauri::command]
    pub async fn load_demo_workspace_cmd(
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<DatasetSummary>, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let demos = build_demo_datasets();
            let summaries: Vec<DatasetSummary> = demos.into_iter().map(|d| ws.insert(d)).collect();
            log_info(
                LogCategory::Ingest,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("Loaded {} built-in demo datasets", summaries.len()),
                None,
            );
            Ok(summaries)
        })
        .await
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
    pub async fn get_plot_series_cmd(
        id: String,
        x_col: String,
        y_col: String,
        cycle_id: Option<u32>,
        target_points: Option<usize>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DownsampledSeries, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let map = crate::error::lock_unpoisoned(&ws.datasets);
            let ds = map
                .get(&id)
                .ok_or_else(|| format!("Dataset '{id}' not found"))?;
            let series = ds
                .preview_series(&x_col, &y_col, cycle_id, target_points.unwrap_or(4000))
                .ok_or_else(|| format!("Columns ({x_col}, {y_col}) unavailable for '{id}'"))?;
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            if ms >= 25.0 {
                log_debug(
                    LogCategory::Ipc,
                    Some(ms),
                    format!(
                        "Plot preview '{id}' ({x_col} vs {y_col}): {} -> {} pts ({})",
                        series.original_count, series.rendered_count, series.strategy
                    ),
                    None,
                );
            }
            Ok(series)
        })
        .await
    }

    fn collect_cv_curves_internal(
        ids: &[String],
        cycle_id: Option<u32>,
        cycle_by_dataset: Option<&BTreeMap<String, u32>>,
        lock_single_cycle: bool,
        state: &WorkspaceState,
    ) -> Result<Vec<CvCurveInput>, String> {
        let map = crate::error::lock_unpoisoned(&state.datasets);
        let mut curves = Vec::new();
        for id in ids {
            let ds = map
                .get(id)
                .ok_or_else(|| format!("Dataset '{id}' not found"))?;
            let mut resolved_cid = cycle_by_dataset
                .and_then(|m| m.get(id).copied())
                .or(cycle_id);
            // Force single-cycle target (defaulting to the last/most stable cycle) for peak picking
            if lock_single_cycle && resolved_cid.is_none() {
                resolved_cid = ds.unique_cycles().last().copied();
            }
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
                cycle_number: resolved_cid,
                potential_v: v,
                current_a: i,
            });
        }
        Ok(curves)
    }

    fn collect_cv_curves(
        ids: &[String],
        cycle_id: Option<u32>,
        cycle_by_dataset: Option<&BTreeMap<String, u32>>,
        state: &WorkspaceState,
    ) -> Result<Vec<CvCurveInput>, String> {
        collect_cv_curves_internal(ids, cycle_id, cycle_by_dataset, false, state)
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub async fn cv_auto_peaks_cmd(
        dataset_ids: Vec<String>,
        cycle_id: Option<u32>,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        prominence_frac: f64,
        e_min_v: Option<f64>,
        e_max_v: Option<f64>,
        min_peak_distance_mv: Option<f64>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<CvPeak>, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let curves = collect_cv_curves_internal(
                &dataset_ids,
                cycle_id,
                cycle_by_dataset.as_ref(),
                true,
                &ws,
            )?;
            let opts = CvPeakSearchOptions {
                prominence_frac: Some(prominence_frac),
                e_min_v,
                e_max_v,
                min_peak_distance_mv,
            };
            let peaks = auto_pick_peaks_with_options(&curves, &opts);
            log_info(
                LogCategory::Cv,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "CV auto-peaks (single-cycle locked) found {} peaks across {} curves",
                    peaks.len(),
                    curves.len()
                ),
                None,
            );
            Ok(peaks)
        })
        .await
    }

    #[tauri::command]
    pub async fn cv_pick_point_cmd(
        dataset_id: String,
        target_v: f64,
        target_i: f64,
        group: String,
        cycle_id: Option<u32>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Option<CvPeak>, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let curves = collect_cv_curves_internal(&[dataset_id], cycle_id, None, true, &ws)?;
            Ok(curves
                .first()
                .and_then(|c| pick_peak_by_point(c, target_v, target_i, &group)))
        })
        .await
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub async fn cv_pick_line_cmd(
        dataset_ids: Vec<String>,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        group: String,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<CvPeak>, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let curves =
                collect_cv_curves_internal(&dataset_ids, None, cycle_by_dataset.as_ref(), true, &ws)?;
            Ok(pick_peaks_by_line(&curves, x1, y1, x2, y2, &group))
        })
        .await
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub async fn cv_pick_box_cmd(
        dataset_ids: Vec<String>,
        xmin: f64,
        xmax: f64,
        ymin: f64,
        ymax: f64,
        group: String,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<CvPeak>, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let curves =
                collect_cv_curves_internal(&dataset_ids, None, cycle_by_dataset.as_ref(), true, &ws)?;
            Ok(pick_peaks_by_box(&curves, xmin, xmax, ymin, ymax, &group))
        })
        .await
    }

    #[tauri::command]
    pub async fn cv_run_dunn_cmd(
        dataset_ids: Vec<String>,
        grid_points: usize,
        smooth_window: usize,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DunnResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &ws)?;
            let res = run_dunns_method(&curves, grid_points, smooth_window).map_err(String::from)?;
            log_info(
                LogCategory::Cv,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "Dunn's method completed across {} scan rates ({} anodic grid pts)",
                    curves.len(),
                    res.v_grid_anodic.len()
                ),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn cv_run_kinetics_cmd(
        peaks: Vec<CvPeak>,
        params: KineticsParams,
    ) -> Result<Vec<GroupKineticsResult>, String> {
        run_blocking(move || {
            let t0 = Instant::now();
            let res = run_kinetics_analysis(&peaks, &params).map_err(String::from)?;
            log_info(
                LogCategory::Cv,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("CV kinetics fitted {} peak groups", res.len()),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn cv_run_trasatti_cmd(
        dataset_ids: Vec<String>,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<TrasattiResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &ws)?;
            let res = run_trasatti(&curves).map_err(String::from)?;
            log_info(
                LogCategory::Cv,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("Trasatti analysis completed ({} scan rates)", curves.len()),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn cv_run_ecsa_cmd(
        dataset_ids: Vec<String>,
        eval_potential_v: Option<f64>,
        geometric_area_cm2: f64,
        specific_capacitance_f_cm2: f64,
        cycle_by_dataset: Option<BTreeMap<String, u32>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EcsaResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let curves = collect_cv_curves(&dataset_ids, None, cycle_by_dataset.as_ref(), &ws)?;
            let res = run_ecsa(
                &curves,
                eval_potential_v,
                geometric_area_cm2,
                specific_capacitance_f_cm2,
            )
            .map_err(String::from)?;
            log_info(
                LogCategory::Cv,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("ECSA completed: Cdl={:.3e} F, RF={:.2}", res.c_dl_f, res.roughness_factor),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn gcd_analyze_cmd(
        dataset_id: String,
        params: GcdParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<GcdAnalysisResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let ds = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                map.get(&dataset_id)
                    .cloned()
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?
            };
            let rows = ds.row_count();
            match analyze_gcd(&ds, &params) {
                Ok(res) => {
                    let ms = t0.elapsed().as_secs_f64() * 1e3;
                    log_info(
                        LogCategory::Gcd,
                        Some(ms),
                        format!(
                            "GCD analyzed '{}' ({} pts -> {} cycles, {} plateau/dQdV reps)",
                            ds.name,
                            rows,
                            res.cycles.len(),
                            res.plateau_curves.len()
                        ),
                        None,
                    );
                    Ok(res)
                }
                Err(err) => {
                    let msg = String::from(err);
                    log_error(
                        LogCategory::Gcd,
                        Some(t0.elapsed().as_secs_f64() * 1e3),
                        format!("GCD analysis failed for '{}'", ds.name),
                        Some(msg.clone()),
                    );
                    Err(msg)
                }
            }
        })
        .await
    }

    #[tauri::command]
    pub async fn get_gcd_cycle_ir_profile_cmd(
        dataset_id: String,
        cycle_metrics: GcdCycleMetrics,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<GcdCycleIrProfile, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let map = crate::error::lock_unpoisoned(&ws.datasets);
            let ds = map
                .get(&dataset_id)
                .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
            extract_gcd_cycle_ir_profile(ds, &cycle_metrics).map_err(String::from)
        })
        .await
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
    pub async fn get_eis_bode_cmd(
        dataset_id: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EisBodeSpectrum, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let map = crate::error::lock_unpoisoned(&ws.datasets);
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
        })
        .await
    }

    #[tauri::command]
    pub async fn eis_lin_kk_cmd(
        dataset_id: String,
        n_voigt: Option<usize>,
        lambda: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<LinKkResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let (f, zr, zi) = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                let ds = map
                    .get(&dataset_id)
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
                (
                    ds.freq_hz.clone().ok_or("Missing freq_hz")?,
                    ds.z_re_ohm.clone().ok_or("Missing z_re_ohm")?,
                    ds.z_im_ohm.clone().ok_or("Missing z_im_ohm")?,
                )
            };
            let res = run_lin_kk(&f, &zr, &zi, n_voigt, lambda).map_err(String::from)?;
            log_info(
                LogCategory::Eis,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "EIS Lin-KK ({} pts): valid={}, RMS Re={:.2}%, Im={:.2}%",
                    f.len(),
                    res.is_valid,
                    res.rms_re_pct,
                    res.rms_im_pct
                ),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn eis_fit_circuit_cmd(
        dataset_id: String,
        circuit_expr: String,
        initial_guess: Option<Vec<f64>>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<CircuitFitResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let (f, zr, zi) = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                let ds = map
                    .get(&dataset_id)
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
                (
                    ds.freq_hz.clone().ok_or("Missing freq_hz")?,
                    ds.z_re_ohm.clone().ok_or("Missing z_re_ohm")?,
                    ds.z_im_ohm.clone().ok_or("Missing z_im_ohm")?,
                )
            };
            let res = fit_equivalent_circuit(&circuit_expr, &f, &zr, &zi, initial_guess.as_deref())
                .map_err(String::from)?;
            log_info(
                LogCategory::Eis,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "EIS CNLS fit '{}' converged (RMS={:.2}%)",
                    res.circuit, res.rms_rel_error_pct
                ),
                None,
            );
            Ok(res)
        })
        .await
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
    pub async fn eis_recommend_circuit_cmd(
        dataset_id: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EisCircuitRecommendation, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let (f, zr, zi) = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                let ds = map
                    .get(&dataset_id)
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
                (
                    ds.freq_hz.clone().ok_or("Missing freq_hz")?,
                    ds.z_re_ohm.clone().ok_or("Missing z_re_ohm")?,
                    ds.z_im_ohm.clone().ok_or("Missing z_im_ohm")?,
                )
            };
            recommend_eis_circuit(&f, &zr, &zi).map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn eis_estimate_guess_cmd(
        dataset_id: String,
        circuit_expr: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<EisInitialGuessResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let (f, zr, zi) = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                let ds = map
                    .get(&dataset_id)
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
                (
                    ds.freq_hz.clone().ok_or("Missing freq_hz")?,
                    ds.z_re_ohm.clone().ok_or("Missing z_re_ohm")?,
                    ds.z_im_ohm.clone().ok_or("Missing z_im_ohm")?,
                )
            };
            estimate_circuit_initial_guess(&circuit_expr, &f, &zr, &zi).map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn eis_drt_cmd(
        dataset_id: String,
        n_tau: usize,
        lambda: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DrtResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let (f, zr, zi) = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                let ds = map
                    .get(&dataset_id)
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
                (
                    ds.freq_hz.clone().ok_or("Missing freq_hz")?,
                    ds.z_re_ohm.clone().ok_or("Missing z_re_ohm")?,
                    ds.z_im_ohm.clone().ok_or("Missing z_im_ohm")?,
                )
            };
            let res = run_drt(&f, &zr, &zi, n_tau, lambda).map_err(String::from)?;
            log_info(
                LogCategory::Eis,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "EIS DRT completed ({} tau grid, {} peaks)",
                    n_tau,
                    res.peaks.len()
                ),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn eis_mott_schottky_cmd(
        dataset_id: String,
        params: MottSchottkyParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<MottSchottkyResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let (e_we, zi) = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                let ds = map
                    .get(&dataset_id)
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?;
                (
                    ds.e_we_v.clone(),
                    ds.z_im_ohm.clone().ok_or("Missing z_im_ohm")?,
                )
            };
            run_mott_schottky(&e_we, &zi, &params).map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn lsv_tafel_cmd(
        dataset_id: String,
        params: LsvTafelParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<LsvTafelResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let ds = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                map.get(&dataset_id)
                    .cloned()
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?
            };
            let res = analyze_lsv_tafel(&ds, &params).map_err(String::from)?;
            log_info(
                LogCategory::Ipc,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "LSV/Tafel analyzed '{}': slope={:.1} mV/dec",
                    ds.name, res.tafel_slope_mv_dec
                ),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn transient_gitt_cmd(
        dataset_id: String,
        params: GittParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<GittResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let ds = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                map.get(&dataset_id)
                    .cloned()
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?
            };
            let res = analyze_gitt(&ds, &params).map_err(String::from)?;
            log_info(
                LogCategory::Ipc,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("GITT analyzed '{}': {} pulses", ds.name, res.pulses.len()),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn transient_pitt_cmd(
        dataset_id: String,
        diffusion_length_cm: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<PittResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let ds = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                map.get(&dataset_id)
                    .cloned()
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?
            };
            analyze_pitt(&ds, diffusion_length_cm).map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn transient_ca_ocv_cmd(
        dataset_id: String,
        params: CottrellParams,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<TransientCaOcvResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let ds = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                map.get(&dataset_id)
                    .cloned()
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?
            };
            analyze_ca_cp_ocv(&ds, &params).map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn export_dataset_cmd(
        dataset_id: String,
        target_path: String,
        options: ExportOptions,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<String, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let ds = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                map.get(&dataset_id)
                    .cloned()
                    .ok_or_else(|| format!("Dataset '{dataset_id}' not found"))?
            };
            export_dataset(&ds, &PathBuf::from(&target_path), &options).map_err(String::from)?;
            log_info(
                LogCategory::Ipc,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("Exported '{}' ({:?})", ds.name, options.format),
                Some(format!("target={target_path}")),
            );
            Ok(target_path)
        })
        .await
    }

    #[tauri::command]
    pub async fn export_batch_cmd(
        dataset_ids: Vec<String>,
        output_dir: String,
        options: ExportOptions,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<BatchExportReport, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let owned: Vec<ElectrochemDataset> = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                dataset_ids
                    .iter()
                    .filter_map(|id| map.get(id).cloned())
                    .collect()
            };
            if owned.is_empty() {
                return Err("No matching datasets found for batch export".to_string());
            }
            let refs: Vec<&ElectrochemDataset> = owned.iter().collect();
            let report = export_batch_datasets(&refs, &PathBuf::from(&output_dir), &options)
                .map_err(String::from)?;
            log_info(
                LogCategory::Ipc,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "Batch export finished: {}/{} succeeded ({:?})",
                    report.succeeded, report.total, options.format
                ),
                Some(format!("output_dir={output_dir}")),
            );
            Ok(report)
        })
        .await
    }

    #[tauri::command]
    pub async fn save_wysiwyg_export_cmd(
        target_path: String,
        format: WysiwygFormat,
        svg_markup: Option<String>,
        png_base64: Option<String>,
        title: Option<String>,
    ) -> Result<String, String> {
        run_blocking(move || {
            let t0 = Instant::now();
            let res = save_wysiwyg_export(
                &PathBuf::from(&target_path),
                format,
                svg_markup.as_deref(),
                png_base64.as_deref(),
                title.as_deref(),
            )
            .map_err(String::from)?;
            log_info(
                LogCategory::Ipc,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("Saved WYSIWYG figure ({format:?})"),
                Some(format!("target={res}")),
            );
            Ok(res)
        })
        .await
    }

    // --- Workspace Project File (.ecproj) Commands ---

    #[tauri::command]
    pub async fn save_project_cmd(
        target_path: String,
        project: ProjectFile,
    ) -> Result<String, String> {
        run_blocking(move || {
            let t0 = Instant::now();
            let saved = save_project_file(&PathBuf::from(&target_path), &project)
                .map_err(String::from)?;
            log_info(
                LogCategory::Ingest,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!("Saved project ({} datasets)", project.datasets.len()),
                Some(format!("target={saved}")),
            );
            Ok(saved)
        })
        .await
    }

    #[tauri::command]
    pub async fn load_project_cmd(
        path: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<ProjectLoadResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let res = load_project_file(&PathBuf::from(&path), &ws).map_err(String::from)?;
            log_info(
                LogCategory::Ingest,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "Loaded project: {} datasets restored ({} missing)",
                    res.loaded_datasets.len(),
                    res.missing_files.len()
                ),
                Some(format!("path={path}")),
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn relocate_project_file_cmd(
        missing: MissingProjectFile,
        new_path: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<DatasetSummary, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            relocate_project_dataset(&missing, &PathBuf::from(&new_path), &ws)
                .map_err(String::from)
        })
        .await
    }

    // --- Watch Folder & Metrohm Autolab SDK / Mock Simulator Commands ---

    #[tauri::command]
    pub fn watch_folder_status_cmd(
        watcher: State<'_, Arc<WatchFolderManager>>,
    ) -> WatchFolderStatus {
        watcher.status()
    }

    #[tauri::command]
    pub async fn watch_folder_start_cmd(
        folder_path: String,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        watcher: State<'_, Arc<WatchFolderManager>>,
    ) -> Result<WatchFolderStatus, String> {
        let ws = Arc::clone(&state);
        let w = Arc::clone(&watcher);
        run_blocking(move || {
            w.start(PathBuf::from(folder_path), ws, 800, move |ev, summary| {
                let _ = app.emit(
                    "watch-folder-updated",
                    serde_json::json!({ "event": ev, "dataset": summary }),
                );
            })
        })
        .await
    }

    #[tauri::command]
    pub async fn watch_folder_stop_cmd(
        watcher: State<'_, Arc<WatchFolderManager>>,
    ) -> Result<WatchFolderStatus, String> {
        let w = Arc::clone(&watcher);
        run_blocking(move || Ok(w.stop())).await
    }

    #[tauri::command]
    pub async fn instrument_probe_sdk_cmd(
        custom_path: Option<String>,
    ) -> Result<InstrumentBridgeStatus, String> {
        run_blocking(move || Ok(AutolabBridgeManager::probe_sdk(custom_path.as_deref()))).await
    }

    #[tauri::command]
    pub fn instrument_status_cmd(
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> InstrumentSessionStatus {
        bridge.status()
    }

    #[tauri::command]
    pub async fn instrument_connect_cmd(
        mode: ConnectionMode,
        custom_sdk_path: Option<String>,
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> Result<InstrumentSessionStatus, String> {
        let b = Arc::clone(&bridge);
        run_blocking(move || b.connect(mode, custom_sdk_path.as_deref())).await
    }

    #[tauri::command]
    pub async fn instrument_disconnect_cmd(
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> Result<InstrumentSessionStatus, String> {
        let b = Arc::clone(&bridge);
        run_blocking(move || Ok(b.disconnect())).await
    }

    #[tauri::command]
    pub async fn instrument_start_measurement_cmd(
        config: LiveMeasurementConfig,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> Result<InstrumentSessionStatus, String> {
        let ws = Arc::clone(&state);
        let b = Arc::clone(&bridge);
        run_blocking(move || {
            b.start_measurement(config, ws, move |update| {
                let _ = app.emit("instrument-stream-update", &update);
            })
        })
        .await
    }

    #[tauri::command]
    pub async fn instrument_stop_measurement_cmd(
        bridge: State<'_, Arc<AutolabBridgeManager>>,
    ) -> Result<InstrumentSessionStatus, String> {
        let b = Arc::clone(&bridge);
        run_blocking(move || Ok(b.stop_measurement())).await
    }

    // --- Universal Open Instrument Hub (HAL) Commands ---

    #[tauri::command]
    pub async fn hal_probe_drivers_cmd(
        eclab_path: Option<String>,
        eclib_dll_path: Option<String>,
        autolab_sdk_path: Option<String>,
        plugin_dir: Option<String>,
        force_refresh: Option<bool>,
    ) -> Result<HalEnvironmentProbe, String> {
        run_blocking(move || {
            Ok(InstrumentHubManager::probe_environment_cached(
                eclab_path.as_deref(),
                eclib_dll_path.as_deref(),
                autolab_sdk_path.as_deref(),
                plugin_dir.as_deref(),
                force_refresh.unwrap_or(false),
            ))
        })
        .await
    }

    #[tauri::command]
    pub fn hal_status_cmd(hub: State<'_, Arc<InstrumentHubManager>>) -> HalHubStatus {
        hub.status()
    }

    #[tauri::command]
    pub async fn hal_connect_cmd(
        request: HalConnectRequest,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        watcher: State<'_, Arc<WatchFolderManager>>,
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<HalHubStatus, String> {
        let h = Arc::clone(&hub);
        let ws = Arc::clone(&state);
        let w = Arc::clone(&watcher);
        run_blocking(move || {
            let st = h.connect(&request)?;
            if st.driver_kind == Some(DriverKind::BioLogicOleCom) {
                let app_s = app.clone();
                let app_w = app.clone();
                h.start_telemetry_monitor(
                    ws,
                    w,
                    move |update| {
                        let _ = app_s.emit("hal-stream-update", &update);
                    },
                    move |ev, summary| {
                        let _ = app_w.emit(
                            "watch-folder-updated",
                            serde_json::json!({ "event": ev, "dataset": summary }),
                        );
                    },
                );
            }
            Ok(st)
        })
        .await
    }

    #[tauri::command]
    pub async fn hal_disconnect_cmd(
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<HalHubStatus, String> {
        let h = Arc::clone(&hub);
        run_blocking(move || Ok(h.disconnect())).await
    }

    #[tauri::command]
    pub fn hal_preflight_check_cmd(
        channel_id: u32,
        sequence: ExperimentSequence,
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<SafetyCheckReport, String> {
        hub.preflight_check(channel_id, &sequence)
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub async fn hal_start_sequence_cmd(
        channel_id: u32,
        sequence: ExperimentSequence,
        olecom_export_dir: Option<String>,
        custom_file_prefix: Option<String>,
        autolab_nox_path: Option<String>,
        autolab_hw_setup_path: Option<String>,
        allow_eis_override: Option<bool>,
        app: AppHandle,
        state: State<'_, Arc<WorkspaceState>>,
        watcher: State<'_, Arc<WatchFolderManager>>,
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<HalHubStatus, String> {
        let ws = Arc::clone(&state);
        let w = Arc::clone(&watcher);
        let h = Arc::clone(&hub);
        run_blocking(move || {
            let export_pb = olecom_export_dir
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from);

            let app_stream = app.clone();
            let ws_start = Arc::clone(&ws);
            let st = h.start_sequence_with_options(
                channel_id,
                sequence,
                ws_start,
                export_pb.clone(),
                custom_file_prefix,
                autolab_nox_path,
                autolab_hw_setup_path,
                allow_eis_override.unwrap_or(false),
                18,
                move |update| {
                    let _ = app_stream.emit("hal-stream-update", &update);
                },
            )?;

            // Auto-lock Watch Folder onto EC-Lab's real output .mpr (from GetDataFileName) or export dir.
            let lock_target = st
                .capabilities
                .as_ref()
                .and_then(|c| c.channels.iter().find(|ch| ch.channel_id == channel_id))
                .and_then(|ch| ch.active_file_path.clone())
                .map(PathBuf::from)
                .or(export_pb);
            if st.driver_kind == Some(DriverKind::BioLogicOleCom) {
                if let Some(target) = lock_target {
                    let app_w = app.clone();
                    let ws_w = Arc::clone(&ws);
                    let _ = w.lock_to_file(target, ws_w, 800, move |ev, summary| {
                        let _ = app_w.emit(
                            "watch-folder-updated",
                            serde_json::json!({ "event": ev, "dataset": summary }),
                        );
                    });
                }
            }
            Ok(st)
        })
        .await
    }

    #[tauri::command]
    pub async fn open_path_in_explorer_cmd(path: String) -> Result<String, String> {
        run_blocking(move || open_path_in_file_manager(&PathBuf::from(&path))).await
    }

    #[tauri::command]
    pub async fn hal_stop_channel_cmd(
        channel_id: u32,
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<HalHubStatus, String> {
        let h = Arc::clone(&hub);
        run_blocking(move || Ok(h.stop_channel(channel_id))).await
    }

    #[tauri::command]
    pub async fn hal_estop_cmd(
        reason: Option<String>,
        app: AppHandle,
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<HalHubStatus, String> {
        let h = Arc::clone(&hub);
        run_blocking(move || {
            let st = h.trigger_estop(reason.as_deref().unwrap_or("user_estop"));
            let _ = app.emit(
                "hal-stream-update",
                serde_json::json!({ "status": st, "dataset": null }),
            );
            Ok(st)
        })
        .await
    }

    #[tauri::command]
    pub async fn hal_reset_estop_cmd(
        hub: State<'_, Arc<InstrumentHubManager>>,
    ) -> Result<HalHubStatus, String> {
        let h = Arc::clone(&hub);
        run_blocking(move || Ok(h.reset_estop())).await
    }

    #[tauri::command]
    pub fn hal_builtin_recipes_cmd() -> Vec<ExperimentSequence> {
        builtin_recipe_presets()
    }

    #[tauri::command]
    pub async fn hal_save_recipe_cmd(
        target_path: String,
        sequence: ExperimentSequence,
    ) -> Result<String, String> {
        run_blocking(move || save_recipe_file(&PathBuf::from(&target_path), &sequence).map_err(String::from)).await
    }

    #[tauri::command]
    pub async fn hal_load_recipe_cmd(path: String) -> Result<ExperimentSequence, String> {
        run_blocking(move || load_recipe_file(&PathBuf::from(&path)).map_err(String::from)).await
    }

    #[tauri::command]
    pub async fn hal_inspect_mps_template_cmd(path: String) -> Result<MpsTemplateSummary, String> {
        run_blocking(move || inspect_mps_template(&PathBuf::from(&path))).await
    }

    #[tauri::command]
    pub async fn register_biologic_olecom_cmd(
        eclab_exe_path: String,
        unregister: bool,
    ) -> Result<OleComRegistrationResult, String> {
        run_blocking(move || Ok(register_biologic_olecom(&eclab_exe_path, unregister))).await
    }

    // --- Diagnostic & Performance Telemetry Logger Commands ---

    #[tauri::command]
    pub fn get_app_logs_cmd() -> Vec<LogEntry> {
        global_logger().snapshot()
    }

    #[tauri::command]
    pub fn clear_app_logs_cmd() -> bool {
        global_logger().clear();
        true
    }

    #[tauri::command]
    pub async fn export_app_logs_cmd(target_path: String) -> Result<String, String> {
        run_blocking(move || {
            let version = env!("CARGO_PKG_VERSION");
            global_logger().export_to_file(&PathBuf::from(&target_path), version)
        })
        .await
    }

    // --- Experiment Chain (.mps Linked Sequence) Commands ---

    #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
    pub struct ChainLoadResult {
        pub chain: ExperimentChain,
        pub loaded_datasets: Vec<DatasetSummary>,
    }

    #[tauri::command]
    pub async fn load_mps_chain_cmd(
        mps_path: String,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<ChainLoadResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let path = PathBuf::from(&mps_path);
            let (declared_count, specs) = parse_mps_sequence(&path).map_err(String::from)?;
            let matched = match_mps_sequence_files(&path, &specs);
            let chain_stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("mps_chain")
                .to_string();
            let chain_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("sequence.mps")
                .to_string();

            let mut loaded_datasets = Vec::new();
            let mut nodes = Vec::new();

            for (spec, file_opt) in matched {
                let mut dataset_id = None;
                let mut file_path = None;
                let mut file_name = None;
                let mut row_count = 0usize;
                let mut has_data = false;
                let mut ir_comp_method = spec.metadata.ir_comp_method.clone();
                let mut ir_comp_r_ohm = spec.metadata.ir_comp_r_ohm;
                let mut target_cycles = spec.metadata.target_cycles;

                if let Some(fp) = file_opt {
                    match load_dataset(&fp, None) {
                        Ok(mut ds) => {
                            if ds.metadata.technique == Technique::Generic
                                && spec.technique != Technique::Generic
                            {
                                ds.metadata.technique = spec.technique;
                            }
                            if ds.metadata.ir_comp_method.is_none() {
                                ds.metadata.ir_comp_method = spec.metadata.ir_comp_method.clone();
                            }
                            if ds.metadata.ir_comp_r_ohm.is_none() {
                                ds.metadata.ir_comp_r_ohm = spec.metadata.ir_comp_r_ohm;
                            }
                            if ds.metadata.ir_comp_pct.is_none() {
                                ds.metadata.ir_comp_pct = spec.metadata.ir_comp_pct;
                            }
                            if ds.metadata.i_range.is_none() {
                                ds.metadata.i_range = spec.metadata.i_range.clone();
                            }
                            if ds.metadata.bandwidth.is_none() {
                                ds.metadata.bandwidth = spec.metadata.bandwidth.clone();
                            }
                            if ds.metadata.target_cycles.is_none() {
                                ds.metadata.target_cycles = spec.metadata.target_cycles;
                            }
                            if ds.metadata.modulo_bat_steps.is_empty()
                                && !spec.metadata.modulo_bat_steps.is_empty()
                            {
                                ds.metadata.modulo_bat_steps =
                                    spec.metadata.modulo_bat_steps.clone();
                            }
                            if ds.metadata.active_mass_g.is_none() {
                                ds.metadata.active_mass_g = spec.metadata.active_mass_g;
                            }
                            if ds.metadata.electrode_area_cm2.is_none() {
                                ds.metadata.electrode_area_cm2 = spec.metadata.electrode_area_cm2;
                            }
                            ds.paired_mps_path = Some(mps_path.clone());
                            row_count = ds.time_s.len().max(ds.freq_hz.as_ref().map_or(0, Vec::len));
                            has_data = row_count > 0;
                            ir_comp_method = ds.metadata.ir_comp_method.clone();
                            ir_comp_r_ohm = ds.metadata.ir_comp_r_ohm;
                            target_cycles = ds.metadata.target_cycles;
                            let summary = ws.insert(ds);
                            dataset_id = Some(summary.id.clone());
                            file_path = Some(fp.to_string_lossy().to_string());
                            file_name = fp
                                .file_name()
                                .and_then(|n| n.to_str())
                                .map(str::to_string);
                            loaded_datasets.push(summary);
                        }
                        Err(err) => {
                            log_warn(
                                LogCategory::Ingest,
                                None,
                                format!("Failed loading linked file in chain: {}", fp.display()),
                                Some(err.to_string()),
                            );
                        }
                    }
                }

                nodes.push(ExperimentChainNode {
                    technique_index: spec.index,
                    raw_name: spec.raw_name,
                    technique: spec.technique,
                    dataset_id,
                    file_path,
                    file_name,
                    row_count,
                    has_data,
                    ir_comp_method,
                    ir_comp_r_ohm,
                    target_cycles,
                });
            }

            let chain_id = format!("chain_{chain_stem}");
            let chain = ExperimentChain {
                id: chain_id.clone(),
                name: chain_name.clone(),
                mps_path: mps_path.clone(),
                linked_technique_count: declared_count,
                nodes,
            };
            {
                let mut cmap = crate::error::lock_unpoisoned(&ws.chains);
                cmap.insert(chain_id, chain.clone());
            }
            log_info(
                LogCategory::Ingest,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "Loaded .mps chain '{chain_name}' ({} techniques, {} data files)",
                    declared_count,
                    loaded_datasets.len()
                ),
                None,
            );
            Ok(ChainLoadResult {
                chain,
                loaded_datasets,
            })
        })
        .await
    }

    #[tauri::command]
    pub fn list_experiment_chains_cmd(
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Vec<ExperimentChain> {
        let cmap = crate::error::lock_unpoisoned(&state.chains);
        cmap.values().cloned().collect()
    }

    #[tauri::command]
    pub async fn analyze_experiment_chain_cmd(
        chain_id: String,
        run_cnls: Option<bool>,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<ChainAnalysisResult, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let t0 = Instant::now();
            let chain = {
                let cmap = crate::error::lock_unpoisoned(&ws.chains);
                cmap.get(&chain_id)
                    .cloned()
                    .ok_or_else(|| format!("Experiment chain '{chain_id}' not found"))?
            };
            let ds_map: HashMap<String, ElectrochemDataset> = {
                let map = crate::error::lock_unpoisoned(&ws.datasets);
                chain
                    .nodes
                    .iter()
                    .filter_map(|n| n.dataset_id.as_ref())
                    .filter_map(|did| map.get(did).map(|d| (did.clone(), d.clone())))
                    .collect()
            };
            let res = analyze_experiment_chain(&chain, &ds_map, run_cnls.unwrap_or(true))
                .map_err(String::from)?;
            log_info(
                LogCategory::Ipc,
                Some(t0.elapsed().as_secs_f64() * 1e3),
                format!(
                    "Chain analysis completed for '{}' (EIS delta={}, cycling={}, Rs props={})",
                    chain.name,
                    res.eis_comparison.is_some(),
                    res.cycling_bridge.is_some(),
                    res.rs_propagations.len()
                ),
                None,
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn apply_chain_rs_cmd(
        chain_id: String,
        target_dataset_id: Option<String>,
        rs_ohm: f64,
        state: State<'_, Arc<WorkspaceState>>,
    ) -> Result<Vec<DatasetSummary>, String> {
        let ws = Arc::clone(&state);
        run_blocking(move || {
            let target_ids: Vec<String> = if let Some(tid) = target_dataset_id {
                vec![tid]
            } else {
                let cmap = crate::error::lock_unpoisoned(&ws.chains);
                let chain = cmap
                    .get(&chain_id)
                    .ok_or_else(|| format!("Experiment chain '{chain_id}' not found"))?;
                chain
                    .nodes
                    .iter()
                    .filter(|n| matches!(n.technique, Technique::CV | Technique::LSV | Technique::GCD))
                    .filter_map(|n| n.dataset_id.clone())
                    .collect()
            };

            let mut updated = Vec::new();
            let mut map = crate::error::lock_unpoisoned(&ws.datasets);
            for tid in target_ids {
                if let Some(ds) = map.get_mut(&tid) {
                    ds.metadata.uncompensated_r_ohm = Some(rs_ohm);
                    ds.metadata
                        .param_sources
                        .insert("uncompensated_r_ohm".to_string(), ParamSource::LinkedTechnique);
                    updated.push(ds.summary());
                }
            }
            Ok(updated)
        })
        .await
    }

    // --- GitHub Auto-Updater Commands ---

    fn updater_store_for_app(app: &tauri::AppHandle) -> Result<UpdaterConfigStore, String> {
        let dir = app
            .path()
            .app_config_dir()
            .map_err(|e| format!("Failed resolving app config dir: {e}"))?;
        Ok(UpdaterConfigStore::new(&dir))
    }

    #[tauri::command]
    pub async fn updater_get_settings_cmd(
        app: tauri::AppHandle,
    ) -> Result<UpdaterSettings, String> {
        let store = updater_store_for_app(&app)?;
        Ok(store.get_settings(env!("CARGO_PKG_VERSION")))
    }

    #[tauri::command]
    pub async fn updater_save_settings_cmd(
        app: tauri::AppHandle,
        token: Option<String>,
        clear_token: bool,
        auto_check_on_startup: bool,
    ) -> Result<UpdaterSettings, String> {
        let store = updater_store_for_app(&app)?;
        run_blocking(move || {
            store
                .save_settings(
                    token,
                    clear_token,
                    auto_check_on_startup,
                    env!("CARGO_PKG_VERSION"),
                )
                .map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn updater_check_cmd(app: tauri::AppHandle) -> Result<UpdateCheckResult, String> {
        let store = updater_store_for_app(&app)?;
        run_blocking(move || {
            let token = store.get_token();
            let res = check_for_updates(env!("CARGO_PKG_VERSION"), token.as_deref());
            log_info(
                LogCategory::Ipc,
                None,
                format!(
                    "Updater check ({}): current={}, latest={:?}, available={}",
                    res.source, res.current_version, res.latest_version, res.update_available
                ),
                res.error.clone(),
            );
            Ok(res)
        })
        .await
    }

    #[tauri::command]
    pub async fn updater_download_installer_cmd(
        app: tauri::AppHandle,
        url: String,
        api_asset_url: Option<String>,
        expected_sha256: Option<String>,
        target_path: String,
    ) -> Result<String, String> {
        let store = updater_store_for_app(&app)?;
        let app_handle = app.clone();
        run_blocking(move || {
            let token = store.get_token();
            download_installer_streaming(
                &url,
                api_asset_url.as_deref(),
                token.as_deref(),
                expected_sha256.as_deref(),
                &PathBuf::from(&target_path),
                move |evt| {
                    let _ = app_handle.emit("updater-progress", evt);
                },
            )
            .map_err(String::from)
        })
        .await
    }

    #[tauri::command]
    pub async fn updater_install_in_place_cmd(
        app: tauri::AppHandle,
        manifest_url: String,
    ) -> Result<bool, String> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            use tauri_plugin_updater::UpdaterExt;
            let parsed_url = manifest_url
                .parse::<tauri::Url>()
                .map_err(|e| format!("Invalid updater manifest URL: {e}"))?;
            let mut builder = app
                .updater_builder()
                .endpoints(vec![parsed_url])
                .map_err(|e| format!("Failed configuring updater endpoint: {e}"))?;
            if let Ok(store) = updater_store_for_app(&app) {
                if let Some(tok) = store.get_token() {
                    builder = builder
                        .header("Authorization", format!("Bearer {tok}"))
                        .map_err(|e| format!("Failed setting updater auth header: {e}"))?;
                }
            }
            let updater = builder
                .build()
                .map_err(|e| format!("Failed initializing updater: {e}"))?;
            let update = updater
                .check()
                .await
                .map_err(|e| format!("Updater check failed: {e}"))?;
            let Some(update) = update else {
                return Ok(false);
            };
            let app_handle = app.clone();
            let mut downloaded: u64 = 0;
            update
                .download_and_install(
                    move |chunk_len, total| {
                        downloaded += chunk_len as u64;
                        let pct = total.map(|t| ((downloaded as f64 / t as f64) * 100.0).min(100.0));
                        let _ = app_handle.emit(
                            "updater-progress",
                            crate::updater::UpdaterProgressEvent {
                                stage: "downloading".to_string(),
                                downloaded_bytes: downloaded,
                                total_bytes: total,
                                percent: pct,
                            },
                        );
                    },
                    || {},
                )
                .await
                .map_err(|e| format!("In-place update failed: {e}"))?;
            app.restart();
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = (app, manifest_url);
            Err("In-place updater is desktop-only.".to_string())
        }
    }

    #[tauri::command]
    pub async fn updater_download_and_apply_silent_cmd(
        app: tauri::AppHandle,
        url: String,
        api_asset_url: Option<String>,
        expected_sha256: Option<String>,
        sha256sums_url: Option<String>,
        asset_name: Option<String>,
    ) -> Result<bool, String> {
        let store = updater_store_for_app(&app)?;
        let app_handle = app.clone();
        let res = run_blocking(move || {
            let token = store.get_token();
            download_and_launch_silent_windows_update(
                &url,
                api_asset_url.as_deref(),
                token.as_deref(),
                expected_sha256.as_deref(),
                sha256sums_url.as_deref(),
                asset_name.as_deref(),
                move |evt| {
                    let _ = app_handle.emit("updater-progress", evt);
                },
            )
            .map_err(String::from)
        })
        .await;
        match res {
            Ok(_) => {
                #[cfg(target_os = "windows")]
                {
                    app.exit(0);
                }
                Ok(true)
            }
            Err(e) => Err(e),
        }
    }

    #[tauri::command]
    pub async fn updater_open_url_cmd(url: String) -> Result<bool, String> {
        run_blocking(move || open_release_url(&url).map(|_| true).map_err(String::from)).await
    }
}

/// Unified single entry point for Windows desktop and iOS mobile (`aarch64-apple-ios`).
#[cfg(feature = "gui")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let autolab = Arc::new(AutolabBridgeManager::default());
    let hub = Arc::new(InstrumentHubManager::new(Arc::clone(&autolab)));
    let watcher = Arc::new(WatchFolderManager::default());

    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let mut updater_builder = tauri_plugin_updater::Builder::new();
        if let Some(pk) = option_env!("TAURI_UPDATER_PUBKEY").filter(|s| !s.trim().is_empty()) {
            updater_builder = updater_builder.pubkey(pk);
        }
        builder = builder.plugin(updater_builder.build());
    }

    let hub_setup = Arc::clone(&hub);
    builder
        .setup(move |app| {
            let handle = app.handle().clone();
            crate::logger::global_logger().set_sink(move |entry| {
                let _ = handle.emit("app-log-entry", entry);
            });
            let handle_tel = app.handle().clone();
            hub_setup.set_telemetry_emitter(move |batch| {
                let _ = handle_tel.emit("instrument://telemetry", &batch);
            });
            let handle_comp = app.handle().clone();
            hub_setup.set_completed_emitter(move |ev| {
                let _ = handle_comp.emit("instrument://completed", &ev);
            });
            crate::logger::log_info(
                crate::logger::LogCategory::Ipc,
                None,
                format!(
                    "ElectroChem Studio v{} started ({}/{})",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ),
                None,
            );
            Ok(())
        })
        .manage(Arc::new(WorkspaceState::default()))
        .manage(watcher)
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
            tauri_commands::open_path_in_explorer_cmd,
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
            tauri_commands::hal_inspect_mps_template_cmd,
            tauri_commands::register_biologic_olecom_cmd,
            tauri_commands::get_app_logs_cmd,
            tauri_commands::clear_app_logs_cmd,
            tauri_commands::export_app_logs_cmd,
            tauri_commands::load_mps_chain_cmd,
            tauri_commands::list_experiment_chains_cmd,
            tauri_commands::analyze_experiment_chain_cmd,
            tauri_commands::apply_chain_rs_cmd,
            tauri_commands::updater_get_settings_cmd,
            tauri_commands::updater_save_settings_cmd,
            tauri_commands::updater_check_cmd,
            tauri_commands::updater_download_installer_cmd,
            tauri_commands::updater_install_in_place_cmd,
            tauri_commands::updater_download_and_apply_silent_cmd,
            tauri_commands::updater_open_url_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("Failed to launch ElectroChem Studio Tauri runtime");
}

#[cfg(not(feature = "gui"))]
pub fn run() {
    eprintln!("Built without 'gui' feature; invoke with CLI subcommands (`convert`, `analyze`, `batch`).");
}
