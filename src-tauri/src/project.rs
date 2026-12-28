use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::analysis::cv_kinetics::CvPeak;
use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;
use crate::ingest::load_dataset;
use crate::ir::{DatasetSummary, PhysicalMetadata};
use crate::WorkspaceState;

pub const PROJECT_SCHEMA_VERSION: &str = "1.6.0";

/// One dataset record persisted inside a lightweight `.ecproj` workspace file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDatasetEntry {
    pub dataset_id: String,
    pub name: String,
    pub source_path: Option<String>,
    pub source_sha256: Option<String>,
    pub metadata: PhysicalMetadata,
    #[serde(default)]
    pub active_cycle: Option<serde_json::Value>,
    #[serde(default = "default_true")]
    pub selected: bool,
}

fn default_true() -> bool {
    true
}

/// Complete lightweight JSON workspace snapshot (`.ecproj`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectFile {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default)]
    pub saved_at_iso8601: String,
    #[serde(default)]
    pub active_dataset_id: Option<String>,
    #[serde(default)]
    pub active_module: Option<String>,
    #[serde(default)]
    pub active_sub_tab: Option<String>,
    #[serde(default)]
    pub datasets: Vec<ProjectDatasetEntry>,
    #[serde(default)]
    pub active_cycle_by_dataset: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub cv_peaks: Vec<CvPeak>,
    #[serde(default)]
    pub cv_custom_groups: Vec<String>,
    #[serde(default)]
    pub eis_circuit_expr: Option<String>,
    #[serde(default)]
    pub eis_initial_guess: Option<Vec<f64>>,
    #[serde(default)]
    pub display_units: Option<serde_json::Value>,
}

fn default_schema_version() -> String {
    PROJECT_SCHEMA_VERSION.to_string()
}

/// Information about a referenced data file that was moved/deleted since the `.ecproj` was saved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingProjectFile {
    pub dataset_id: String,
    pub name: String,
    pub original_path: String,
    pub source_sha256: Option<String>,
    pub metadata: PhysicalMetadata,
    #[serde(default)]
    pub active_cycle: Option<serde_json::Value>,
    #[serde(default = "default_true")]
    pub selected: bool,
    pub reason: String,
}

/// Result returned when restoring an `.ecproj` file into the live workspace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectLoadResult {
    pub project: ProjectFile,
    pub loaded_datasets: Vec<DatasetSummary>,
    pub missing_files: Vec<MissingProjectFile>,
    pub hash_mismatches: Vec<String>,
}

/// Atomically persist an `.ecproj` file as pretty-printed JSON.
pub fn save_project_file(path: &Path, project: &ProjectFile) -> Result<String> {
    let mut normalized = project.clone();
    if normalized.schema_version.trim().is_empty() {
        normalized.schema_version = PROJECT_SCHEMA_VERSION.to_string();
    }
    normalized.saved_at_iso8601 = Utc::now().to_rfc3339();
    let payload = serde_json::to_string_pretty(&normalized).map_err(|e| ElectrochemError::Export {
        format: "ecproj".to_string(),
        message: format!("Failed to serialize .ecproj: {e}"),
    })?;
    atomic_write(path, |tmp| {
        fs::write(tmp, payload.as_bytes())?;
        Ok(())
    })?;
    Ok(path.to_string_lossy().to_string())
}

/// Apply saved `PhysicalMetadata` overrides from `.ecproj` onto a freshly ingested dataset,
/// preserving the freshly hashed `source_sha256` and raw instrument file provenance.
fn apply_saved_metadata(target: &mut PhysicalMetadata, saved: &PhysicalMetadata) {
    if saved.active_mass_g.is_some() {
        target.active_mass_g = saved.active_mass_g;
    }
    if saved.electrode_area_cm2.is_some() {
        target.electrode_area_cm2 = saved.electrode_area_cm2;
    }
    if saved.reference_electrode.is_some() {
        target.reference_electrode = saved.reference_electrode.clone();
    }
    if saved.ref_potential_vs_she_v.is_some() {
        target.ref_potential_vs_she_v = saved.ref_potential_vs_she_v;
    }
    if saved.electrolyte.is_some() {
        target.electrolyte = saved.electrolyte.clone();
    }
    if saved.scan_rate_v_s.is_some() {
        target.scan_rate_v_s = saved.scan_rate_v_s;
    }
    if saved.applied_current_a.is_some() {
        target.applied_current_a = saved.applied_current_a;
    }
    if saved.uncompensated_r_ohm.is_some() {
        target.uncompensated_r_ohm = saved.uncompensated_r_ohm;
    }
    if saved.potential_min_v.is_some() {
        target.potential_min_v = saved.potential_min_v;
    }
    if saved.potential_max_v.is_some() {
        target.potential_max_v = saved.potential_max_v;
    }
    if saved.eis_freq_min_hz.is_some() {
        target.eis_freq_min_hz = saved.eis_freq_min_hz;
    }
    if saved.eis_freq_max_hz.is_some() {
        target.eis_freq_max_hz = saved.eis_freq_max_hz;
    }
    if saved.eis_amplitude_v.is_some() {
        target.eis_amplitude_v = saved.eis_amplitude_v;
    }
    if saved.ir_comp_pct.is_some() {
        target.ir_comp_pct = saved.ir_comp_pct;
    }
    if saved.ir_comp_r_ohm.is_some() {
        target.ir_comp_r_ohm = saved.ir_comp_r_ohm;
    }
    if saved.ir_comp_method.is_some() {
        target.ir_comp_method = saved.ir_comp_method.clone();
    }
    if saved.i_range.is_some() {
        target.i_range = saved.i_range.clone();
    }
    if saved.bandwidth.is_some() {
        target.bandwidth = saved.bandwidth.clone();
    }
    if saved.drift_correction.is_some() {
        target.drift_correction = saved.drift_correction;
    }
    if saved.target_cycles.is_some() {
        target.target_cycles = saved.target_cycles;
    }
    if !saved.modulo_bat_steps.is_empty() {
        target.modulo_bat_steps = saved.modulo_bat_steps.clone();
    }
    if saved.comments.is_some() {
        target.comments = saved.comments.clone();
    }
    for (k, v) in &saved.param_sources {
        target.param_sources.insert(k.clone(), *v);
    }
}

/// Load an `.ecproj` workspace file.
/// Gracefully isolates any missing, moved, or unreadable source files in `missing_files`
/// without aborting restoration of the remaining datasets.
pub fn load_project_file(path: &Path, state: &WorkspaceState) -> Result<ProjectLoadResult> {
    let raw = fs::read_to_string(path)?;
    let project: ProjectFile = serde_json::from_str(&raw).map_err(|e| ElectrochemError::Parse {
        format: "ecproj".to_string(),
        message: format!("Invalid .ecproj JSON: {e}"),
    })?;

    // Reset live workspace before restoring project entries
    state.clear_all();

    let mut loaded_datasets = Vec::new();
    let mut missing_files = Vec::new();
    let mut hash_mismatches = Vec::new();

    for entry in &project.datasets {
        let Some(ref src_path_str) = entry.source_path else {
            missing_files.push(MissingProjectFile {
                dataset_id: entry.dataset_id.clone(),
                name: entry.name.clone(),
                original_path: String::new(),
                source_sha256: entry.source_sha256.clone(),
                metadata: entry.metadata.clone(),
                active_cycle: entry.active_cycle.clone(),
                selected: entry.selected,
                reason: "Dataset has no disk source_path (in-memory or synthetic dataset)".to_string(),
            });
            continue;
        };

        let src_path = Path::new(src_path_str);
        if !src_path.exists() {
            missing_files.push(MissingProjectFile {
                dataset_id: entry.dataset_id.clone(),
                name: entry.name.clone(),
                original_path: src_path_str.clone(),
                source_sha256: entry.source_sha256.clone(),
                metadata: entry.metadata.clone(),
                active_cycle: entry.active_cycle.clone(),
                selected: entry.selected,
                reason: "File not found at original path".to_string(),
            });
            continue;
        }

        match load_dataset(src_path, None) {
            Ok(mut ds) => {
                if let Some(ref expected_hash) = entry.source_sha256 {
                    if !expected_hash.is_empty()
                        && !ds.metadata.source_sha256.is_empty()
                        && &ds.metadata.source_sha256 != expected_hash
                    {
                        hash_mismatches.push(entry.name.clone());
                    }
                }
                ds.id = entry.dataset_id.clone();
                if !entry.name.trim().is_empty() {
                    ds.name = entry.name.clone();
                }
                apply_saved_metadata(&mut ds.metadata, &entry.metadata);
                let summary = state.upsert_by_id(ds);
                loaded_datasets.push(summary);
            }
            Err(err) => {
                missing_files.push(MissingProjectFile {
                    dataset_id: entry.dataset_id.clone(),
                    name: entry.name.clone(),
                    original_path: src_path_str.clone(),
                    source_sha256: entry.source_sha256.clone(),
                    metadata: entry.metadata.clone(),
                    active_cycle: entry.active_cycle.clone(),
                    selected: entry.selected,
                    reason: format!("Failed to read file: {err}"),
                });
            }
        }
    }

    Ok(ProjectLoadResult {
        project,
        loaded_datasets,
        missing_files,
        hash_mismatches,
    })
}

/// Relocate a missing dataset from a `.ecproj` load by pointing it at a new path on disk,
/// preserving its `dataset_id` and saved metadata overrides so CV peaks and cycle bindings stay intact.
pub fn relocate_project_dataset(
    missing: &MissingProjectFile,
    new_path: &Path,
    state: &WorkspaceState,
) -> Result<DatasetSummary> {
    let mut ds = load_dataset(new_path, None)?;
    ds.id = missing.dataset_id.clone();
    apply_saved_metadata(&mut ds.metadata, &missing.metadata);
    Ok(state.upsert_by_id(ds))
}
