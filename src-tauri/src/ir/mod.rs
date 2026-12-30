pub mod downsample;
pub mod units;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use crate::analysis::Diagnostic;
use crate::error::Result;
pub use downsample::{downsample_lttb_minmax, downsample_minmax_envelope_parallel, DownsampledSeries};
pub use units::DisplayUnitPrefs;

/// Provenance source for each physical experimental parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParamSource {
    NativeHeader,
    CompanionMps,
    SignalInferred,
    LinkedTechnique,
    UserOverride,
}

/// Parsed step row from BioLogic EC-Lab `Modulo Bat` multi-step `Ns` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuloBatStep {
    pub step_index: u32,
    pub ctrl_type: String,
    pub ctrl1_val: Option<f64>,
    pub ctrl1_unit: Option<String>,
    pub current_a: Option<f64>,
    pub lim1_type: Option<String>,
    pub lim1_val: Option<f64>,
    pub lim1_unit: Option<String>,
    pub cutoff_v: Option<f64>,
    pub ctrl_repeat: Option<u32>,
}

/// Canonical electrochemistry technique identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Technique {
    CV,
    LSV,
    GCD,
    PEIS,
    GEIS,
    ZIR,
    GITT,
    PITT,
    CA,
    CP,
    OCV,
    MottSchottky,
    #[default]
    Generic,
}

impl Technique {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CV => "CV",
            Self::LSV => "LSV",
            Self::GCD => "GCD",
            Self::PEIS => "PEIS",
            Self::GEIS => "GEIS",
            Self::ZIR => "ZIR",
            Self::GITT => "GITT",
            Self::PITT => "PITT",
            Self::CA => "CA",
            Self::CP => "CP",
            Self::OCV => "OCV",
            Self::MottSchottky => "Mott-Schottky",
            Self::Generic => "Generic",
        }
    }

    pub fn detect_from_text(text: &str) -> Self {
        let t = text.to_lowercase();
        if t.contains("peis") || t.contains("potentio electrochemical impedance") {
            Self::PEIS
        } else if t.contains("geis") || t.contains("galvano electrochemical impedance") {
            Self::GEIS
        } else if t.contains("zir")
            || t.contains("ir determination")
            || t.contains("ohmic drop")
            || t.contains("manual ir")
            || t.split_whitespace().any(|w| w == "mir")
        {
            Self::ZIR
        } else if t.contains("mott") && t.contains("schottky") {
            Self::MottSchottky
        } else if t.contains("gitt") || t.contains("galvanostatic intermittent") {
            Self::GITT
        } else if t.contains("pitt") || t.contains("potentiostatic intermittent") {
            Self::PITT
        } else if t.contains("linear sweep")
            || t.contains("linear polarization")
            || t.contains("lsv")
            || t.contains("tafel")
            || t.split_whitespace().any(|w| w == "lp")
        {
            Self::LSV
        } else if t.contains("cyclic voltammetry")
            || t.contains("differential pulse")
            || t.contains("square wave")
            || t.split_whitespace().any(|w| w == "cv" || w == "dpv" || w == "swv")
        {
            Self::CV
        } else if t.contains("gcpl")
            || t.contains("galvanostatic")
            || t.contains("charge/discharge")
            || t.contains("modulo bat")
            || t.contains("gcd")
        {
            Self::GCD
        } else if t.contains("chronoamperometry") || t.split_whitespace().any(|w| w == "ca") {
            Self::CA
        } else if t.contains("chronopotentiometry") || t.split_whitespace().any(|w| w == "cp") {
            Self::CP
        } else if t.contains("open circuit")
            || t.split_whitespace().any(|w| w == "ocv" || w == "wait")
        {
            Self::OCV
        } else {
            Self::Generic
        }
    }
}

/// Phase label for CSR segment topology rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SegmentPhase {
    Charge,
    Discharge,
    Anodic,
    Cathodic,
    Rest,
    Pulse,
    Relaxation,
    ImpedanceSweep,
    #[default]
    Unknown,
}

impl SegmentPhase {
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Charge => 1,
            Self::Discharge => 2,
            Self::Anodic => 3,
            Self::Cathodic => 4,
            Self::Rest => 5,
            Self::Pulse => 6,
            Self::Relaxation => 7,
            Self::ImpedanceSweep => 8,
            Self::Unknown => 0,
        }
    }

    pub fn from_u8(code: u8) -> Self {
        match code {
            1 => Self::Charge,
            2 => Self::Discharge,
            3 => Self::Anodic,
            4 => Self::Cathodic,
            5 => Self::Rest,
            6 => Self::Pulse,
            7 => Self::Relaxation,
            8 => Self::ImpedanceSweep,
            _ => Self::Unknown,
        }
    }
}

/// Compact CSR topology entry describing a contiguous slice `[start_idx, end_idx)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentIndex {
    pub start_idx: usize,
    pub end_idx: usize,
    pub cycle_id: u32,
    pub phase: SegmentPhase,
    pub step_id: u32,
}

/// FAIR physical metadata and provenance record (canonical single-language keys).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicalMetadata {
    pub active_mass_g: Option<f64>,
    pub electrode_area_cm2: Option<f64>,
    pub reference_electrode: Option<String>,
    pub ref_potential_vs_she_v: Option<f64>,
    pub electrolyte: Option<String>,
    pub scan_rate_v_s: Option<f64>,
    pub applied_current_a: Option<f64>,
    pub uncompensated_r_ohm: Option<f64>,
    pub temperature_k: Option<f64>,
    #[serde(default)]
    pub potential_min_v: Option<f64>,
    #[serde(default)]
    pub potential_max_v: Option<f64>,
    #[serde(default)]
    pub eis_freq_min_hz: Option<f64>,
    #[serde(default)]
    pub eis_freq_max_hz: Option<f64>,
    #[serde(default)]
    pub eis_amplitude_v: Option<f64>,
    #[serde(default)]
    pub ir_comp_pct: Option<f64>,
    #[serde(default)]
    pub ir_comp_r_ohm: Option<f64>,
    #[serde(default)]
    pub ir_comp_method: Option<String>,
    #[serde(default)]
    pub i_range: Option<String>,
    #[serde(default)]
    pub bandwidth: Option<String>,
    #[serde(default)]
    pub drift_correction: Option<bool>,
    #[serde(default)]
    pub target_cycles: Option<u32>,
    #[serde(default)]
    pub modulo_bat_steps: Vec<ModuloBatStep>,
    #[serde(default)]
    pub param_sources: BTreeMap<String, ParamSource>,
    pub technique: Technique,
    pub instrument: String,
    pub source_format: String,
    pub source_sha256: String,
    pub timestamp_iso8601: String,
    pub comments: Option<String>,
    pub raw_header: Option<String>,
    pub extra: BTreeMap<String, String>,
}

impl Default for PhysicalMetadata {
    fn default() -> Self {
        Self {
            active_mass_g: None,
            electrode_area_cm2: None,
            reference_electrode: None,
            ref_potential_vs_she_v: None,
            electrolyte: None,
            scan_rate_v_s: None,
            applied_current_a: None,
            uncompensated_r_ohm: None,
            temperature_k: Some(298.15),
            potential_min_v: None,
            potential_max_v: None,
            eis_freq_min_hz: None,
            eis_freq_max_hz: None,
            eis_amplitude_v: None,
            ir_comp_pct: None,
            ir_comp_r_ohm: None,
            ir_comp_method: None,
            i_range: None,
            bandwidth: None,
            drift_correction: None,
            target_cycles: None,
            modulo_bat_steps: Vec::new(),
            param_sources: BTreeMap::new(),
            technique: Technique::Generic,
            instrument: "Unknown".to_string(),
            source_format: "unknown".to_string(),
            source_sha256: String::new(),
            timestamp_iso8601: Utc::now().to_rfc3339(),
            comments: None,
            raw_header: None,
            extra: BTreeMap::new(),
        }
    }
}

/// Canonical SI-unit Intermediate Representation (IR) for all electrochemistry datasets.
/// Every reader normalizes into this struct; every analyzer and exporter consumes it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElectrochemDataset {
    pub id: String,
    pub name: String,
    pub source_path: Option<String>,
    pub paired_mps_path: Option<String>,
    pub linked_files: Vec<String>,

    // Canonical SI Base Unit Columns
    pub time_s: Vec<f64>,
    pub e_we_v: Vec<f64>,
    pub e_ce_v: Option<Vec<f64>>,
    pub current_a: Vec<f64>,
    pub charge_c: Option<Vec<f64>>,
    pub freq_hz: Option<Vec<f64>>,
    /// Real impedance Re(Z) in Ohm
    pub z_re_ohm: Option<Vec<f64>>,
    /// Imaginary impedance Im(Z) in Ohm (capacitive arcs are negative: Im(Z) < 0)
    pub z_im_ohm: Option<Vec<f64>>,
    pub r_we_ohm: Option<Vec<f64>>,
    pub temp_k: Option<Vec<f64>>,

    /// Optional instrument-specific numeric auxiliary columns (preserved losslessly)
    pub extra_columns: BTreeMap<String, Vec<f64>>,

    /// CSR segment / cycle topology table over contiguous 1D arrays
    pub segments: Vec<SegmentIndex>,

    /// Physical & FAIR provenance metadata
    pub metadata: PhysicalMetadata,

    /// Non-destructive UI/export display unit preferences
    pub display_units: DisplayUnitPrefs,

    /// Diagnostic warnings collected during ingest
    pub warnings: Vec<String>,

    /// Structured multilingual diagnostics emitted during ingest / parameter inference
    #[serde(default)]
    pub ingest_diagnostics: Vec<Diagnostic>,
}

/// Compact summary returned to the UI so multi-million-row arrays never flood IPC JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetSummary {
    pub id: String,
    pub name: String,
    pub source_path: Option<String>,
    pub paired_mps_path: Option<String>,
    pub linked_files: Vec<String>,
    pub row_count: usize,
    pub available_columns: Vec<String>,
    pub default_x_col: String,
    pub default_y_col: String,
    pub segments: Vec<SegmentIndex>,
    pub cycles: Vec<u32>,
    pub metadata: PhysicalMetadata,
    pub display_units: DisplayUnitPrefs,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub ingest_diagnostics: Vec<Diagnostic>,
}

impl ElectrochemDataset {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            source_path: None,
            paired_mps_path: None,
            linked_files: Vec::new(),
            time_s: Vec::new(),
            e_we_v: Vec::new(),
            e_ce_v: None,
            current_a: Vec::new(),
            charge_c: None,
            freq_hz: None,
            z_re_ohm: None,
            z_im_ohm: None,
            r_we_ohm: None,
            temp_k: None,
            extra_columns: BTreeMap::new(),
            segments: Vec::new(),
            metadata: PhysicalMetadata::default(),
            display_units: DisplayUnitPrefs::default(),
            warnings: Vec::new(),
            ingest_diagnostics: Vec::new(),
        }
    }

    pub fn row_count(&self) -> usize {
        let base = self
            .time_s
            .len()
            .max(self.e_we_v.len())
            .max(self.current_a.len());
        if base > 0 {
            base
        } else {
            self.freq_hz
                .as_ref()
                .map_or(0, Vec::len)
                .max(self.z_re_ohm.as_ref().map_or(0, Vec::len))
        }
    }

    pub fn available_columns(&self) -> Vec<String> {
        let mut cols = Vec::new();
        if !self.time_s.is_empty() {
            cols.push("time_s".to_string());
        }
        if !self.e_we_v.is_empty() {
            cols.push("e_we_v".to_string());
        }
        if self.e_ce_v.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("e_ce_v".to_string());
        }
        if !self.current_a.is_empty() {
            cols.push("current_a".to_string());
        }
        if self.charge_c.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("charge_c".to_string());
        }
        if self.freq_hz.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("freq_hz".to_string());
        }
        if self.z_re_ohm.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("z_re_ohm".to_string());
        }
        if self.z_im_ohm.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("z_im_ohm".to_string());
            cols.push("neg_z_im_ohm".to_string());
        }
        if self.r_we_ohm.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("r_we_ohm".to_string());
        }
        if self.temp_k.as_ref().is_some_and(|v| !v.is_empty()) {
            cols.push("temp_k".to_string());
        }
        for k in self.extra_columns.keys() {
            cols.push(k.clone());
        }
        cols
    }

    /// Retrieve a column as a newly converted `Vec<f64>` (handling derived columns like `neg_z_im_ohm`
    /// or `current_ma` cleanly while keeping core arrays immutable SI).
    pub fn column_values(&self, name: &str) -> Option<Vec<f64>> {
        match name {
            "time_s" => Some(self.time_s.clone()),
            "e_we_v" => Some(self.e_we_v.clone()),
            "e_ce_v" => self.e_ce_v.clone(),
            "current_a" => Some(self.current_a.clone()),
            "current_ma" => Some(self.current_a.iter().map(|v| v * 1e3).collect()),
            "charge_c" => self.charge_c.clone(),
            "freq_hz" => self.freq_hz.clone(),
            "z_re_ohm" => self.z_re_ohm.clone(),
            "z_im_ohm" => self.z_im_ohm.clone(),
            "neg_z_im_ohm" => self
                .z_im_ohm
                .as_ref()
                .map(|z| z.iter().map(|v| -*v).collect()),
            "r_we_ohm" => self.r_we_ohm.clone(),
            "temp_k" => self.temp_k.clone(),
            other => self.extra_columns.get(other).cloned(),
        }
    }

    /// Recommend default X and Y canonical column names based on detected technique & data columns.
    pub fn recommended_axes(&self) -> (String, String) {
        if self.z_re_ohm.is_some() && self.z_im_ohm.is_some() {
            return ("z_re_ohm".to_string(), "neg_z_im_ohm".to_string());
        }
        match self.metadata.technique {
            Technique::CV | Technique::LSV => {
                if !self.e_we_v.is_empty() && !self.current_a.is_empty() {
                    return ("e_we_v".to_string(), "current_a".to_string());
                }
            }
            Technique::PEIS | Technique::GEIS => {
                if self.z_re_ohm.is_some() && self.z_im_ohm.is_some() {
                    return ("z_re_ohm".to_string(), "neg_z_im_ohm".to_string());
                }
            }
            Technique::GCD | Technique::GITT | Technique::PITT | Technique::CP | Technique::OCV => {
                if !self.time_s.is_empty() && !self.e_we_v.is_empty() {
                    return ("time_s".to_string(), "e_we_v".to_string());
                }
            }
            Technique::CA if !self.time_s.is_empty() && !self.current_a.is_empty() => {
                return ("time_s".to_string(), "current_a".to_string());
            }
            _ => {}
        }
        if !self.time_s.is_empty() && !self.e_we_v.is_empty() {
            ("time_s".to_string(), "e_we_v".to_string())
        } else if !self.e_we_v.is_empty() && !self.current_a.is_empty() {
            ("e_we_v".to_string(), "current_a".to_string())
        } else {
            let cols = self.available_columns();
            (
                cols.first().cloned().unwrap_or_default(),
                cols.get(1)
                    .cloned()
                    .or_else(|| cols.first().cloned())
                    .unwrap_or_default(),
            )
        }
    }

    /// Populate CSR segment topology automatically if not supplied by the instrument file.
    pub fn ensure_segments(&mut self) {
        if !self.segments.is_empty() {
            return;
        }
        let n = self.row_count();
        if n == 0 {
            return;
        }

        // Check if an explicit cycle number column was captured in extra_columns
        if let Some(cyc_col) = self
            .extra_columns
            .get("cycle_number")
            .or_else(|| self.extra_columns.get("cycle number"))
        {
            if cyc_col.len() == n {
                let mut start = 0usize;
                let mut cur_cyc = cyc_col[0].round().max(0.0) as u32;
                for (i, &val) in cyc_col.iter().enumerate().skip(1) {
                    let c = val.round().max(0.0) as u32;
                    if c != cur_cyc {
                        self.segments.push(SegmentIndex {
                            start_idx: start,
                            end_idx: i,
                            cycle_id: cur_cyc,
                            phase: SegmentPhase::Unknown,
                            step_id: 0,
                        });
                        start = i;
                        cur_cyc = c;
                    }
                }
                self.segments.push(SegmentIndex {
                    start_idx: start,
                    end_idx: n,
                    cycle_id: cur_cyc,
                    phase: SegmentPhase::Unknown,
                    step_id: 0,
                });
                return;
            }
        }

        // EIS sweep single segment
        if self.z_re_ohm.is_some() && self.z_im_ohm.is_some() {
            self.segments.push(SegmentIndex {
                start_idx: 0,
                end_idx: n,
                cycle_id: 1,
                phase: SegmentPhase::ImpedanceSweep,
                step_id: 0,
            });
            return;
        }

        // Infer half-cycle / charge-discharge segments from potential or current reversals
        if self.metadata.technique == Technique::CV && self.e_we_v.len() == n && n >= 20 {
            self.segments = detect_cv_segments(&self.e_we_v);
            if !self.segments.is_empty() {
                return;
            }
        }

        if self.current_a.len() == n && n >= 10 {
            let max_abs_i = self
                .current_a
                .iter()
                .fold(0.0f64, |acc, &v| acc.max(v.abs()));
            if max_abs_i > 1e-12 {
                let thresh = max_abs_i * 0.05;
                let classify = |i_val: f64| -> SegmentPhase {
                    if i_val > thresh {
                        SegmentPhase::Charge
                    } else if i_val < -thresh {
                        SegmentPhase::Discharge
                    } else {
                        SegmentPhase::Rest
                    }
                };
                let mut start = 0usize;
                let mut cur_phase = classify(self.current_a[0]);
                let mut cycle_id = 1u32;
                let mut step_id = 0u32;
                let mut saw_discharge = false;
                for i in 1..n {
                    let p = classify(self.current_a[i]);
                    if p != cur_phase && i - start >= 2 {
                        self.segments.push(SegmentIndex {
                            start_idx: start,
                            end_idx: i,
                            cycle_id,
                            phase: cur_phase,
                            step_id,
                        });
                        if cur_phase == SegmentPhase::Discharge {
                            saw_discharge = true;
                        }
                        if saw_discharge && p == SegmentPhase::Charge {
                            cycle_id += 1;
                            saw_discharge = false;
                        }
                        step_id += 1;
                        start = i;
                        cur_phase = p;
                    }
                }
                self.segments.push(SegmentIndex {
                    start_idx: start,
                    end_idx: n,
                    cycle_id,
                    phase: cur_phase,
                    step_id,
                });
                if self.segments.len() <= n / 2 {
                    return;
                }
                self.segments.clear();
            }
        }

        self.segments.push(SegmentIndex {
            start_idx: 0,
            end_idx: n,
            cycle_id: 1,
            phase: SegmentPhase::Unknown,
            step_id: 0,
        });
    }

    pub fn unique_cycles(&self) -> Vec<u32> {
        let mut cycs: Vec<u32> = self.segments.iter().map(|s| s.cycle_id).collect();
        cycs.sort_unstable();
        cycs.dedup();
        cycs
    }

    pub fn summary(&self) -> DatasetSummary {
        let (default_x_col, default_y_col) = self.recommended_axes();
        DatasetSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            source_path: self.source_path.clone(),
            paired_mps_path: self.paired_mps_path.clone(),
            linked_files: self.linked_files.clone(),
            row_count: self.row_count(),
            available_columns: self.available_columns(),
            default_x_col,
            default_y_col,
            segments: self.segments.clone(),
            cycles: self.unique_cycles(),
            metadata: self.metadata.clone(),
            display_units: self.display_units.clone(),
            warnings: self.warnings.clone(),
            ingest_diagnostics: self.ingest_diagnostics.clone(),
        }
    }

    /// Return a non-destructive downsampled preview of `(x_col, y_col)` optionally filtered by `cycle_id`.
    pub fn preview_series(
        &self,
        x_col: &str,
        y_col: &str,
        cycle_id: Option<u32>,
        target_points: usize,
    ) -> Option<DownsampledSeries> {
        let x_all = self.column_values(x_col)?;
        let y_all = self.column_values(y_col)?;
        let n = x_all.len().min(y_all.len());
        if let Some(cid) = cycle_id {
            let mut fx = Vec::new();
            let mut fy = Vec::new();
            for seg in self.segments.iter().filter(|s| s.cycle_id == cid) {
                let s = seg.start_idx.min(n);
                let e = seg.end_idx.min(n);
                if s < e {
                    fx.extend_from_slice(&x_all[s..e]);
                    fy.extend_from_slice(&y_all[s..e]);
                }
            }
            Some(downsample_lttb_minmax(&fx, &fy, target_points))
        } else {
            Some(downsample_lttb_minmax(&x_all[..n], &y_all[..n], target_points))
        }
    }
}

/// Detect anodic/cathodic half-cycles in CV potential sweeps using direction reversals.
fn detect_cv_segments(v: &[f64]) -> Vec<SegmentIndex> {
    let n = v.len();
    if n < 10 {
        return Vec::new();
    }
    let v_min = v.iter().copied().fold(f64::INFINITY, f64::min);
    let v_max = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = v_max - v_min;
    if span <= 1e-9 {
        return Vec::new();
    }

    // Smooth lightly with moving average window to suppress ADC jitter
    let half_w = (n / 200).clamp(1, 10);
    let mut turns = vec![0usize];
    let mut dir: i8 = 0; // +1 increasing (anodic), -1 decreasing (cathodic)
    let mut extreme_val = v[0];
    let mut extreme_idx = 0usize;
    let rev_thresh = span * 0.12;

    for i in 1..n {
        let lo = i.saturating_sub(half_w);
        let hi = (i + half_w + 1).min(n);
        let avg = v[lo..hi].iter().sum::<f64>() / (hi - lo) as f64;

        if dir == 0 {
            if avg - extreme_val > rev_thresh {
                dir = 1;
                extreme_val = avg;
                extreme_idx = i;
            } else if extreme_val - avg > rev_thresh {
                dir = -1;
                extreme_val = avg;
                extreme_idx = i;
            }
        } else if dir > 0 {
            if avg > extreme_val {
                extreme_val = avg;
                extreme_idx = i;
            } else if extreme_val - avg > rev_thresh {
                turns.push(extreme_idx);
                dir = -1;
                extreme_val = avg;
                extreme_idx = i;
            }
        } else if avg < extreme_val {
            extreme_val = avg;
            extreme_idx = i;
        } else if avg - extreme_val > rev_thresh {
            turns.push(extreme_idx);
            dir = 1;
            extreme_val = avg;
            extreme_idx = i;
        }
    }
    turns.push(n);

    let mut segments = Vec::new();
    let mut half_count = 0u32;
    for w in turns.windows(2) {
        let (s, e) = (w[0], w[1]);
        if e <= s + 1 {
            continue;
        }
        let phase = if v[e - 1] >= v[s] {
            SegmentPhase::Anodic
        } else {
            SegmentPhase::Cathodic
        };
        let cycle_id = (half_count / 2) + 1;
        segments.push(SegmentIndex {
            start_idx: s,
            end_idx: e,
            cycle_id,
            phase,
            step_id: half_count,
        });
        half_count += 1;
    }
    segments
}

/// Streaming SHA-256 hash of a file on disk for FAIR provenance (zero full-file RAM copy).
pub fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Compute SHA-256 of an in-memory byte buffer.
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}
