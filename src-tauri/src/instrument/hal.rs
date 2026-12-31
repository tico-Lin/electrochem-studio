use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;

pub const RECIPE_SCHEMA_VERSION: &str = "1.5.0";

/// Strict hardware-agnostic state machine for every instrument channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InstrumentState {
    #[default]
    Disconnected,
    Idle,
    Armed,
    Running,
    Paused,
    Completed,
    Fault,
}

/// Supported HAL direct-control driver backends (zero proprietary DLLs bundled in repo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverKind {
    VirtualPotentiostat,
    BioLogicOleCom,
    BioLogicEcLib,
    MetrohmAutolab,
    ExternalPlugin,
}

/// Per-channel hardware capability descriptor & live state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelCapabilities {
    pub channel_id: u32,
    pub label: String,
    pub e_min_v: f64,
    pub e_max_v: f64,
    pub i_max_a: f64,
    pub has_eis: bool,
    #[serde(default)]
    pub state: InstrumentState,
    #[serde(default)]
    pub active_dataset_id: Option<String>,
    #[serde(default)]
    pub current_step_index: Option<usize>,
    #[serde(default)]
    pub points_streamed: usize,
    #[serde(default)]
    pub progress_pct: f64,
    #[serde(default)]
    pub device_index: Option<u32>,
    #[serde(default)]
    pub hardware_channel_index: Option<u32>,
    #[serde(default)]
    pub device_model: Option<String>,
    #[serde(default)]
    pub device_serial: Option<String>,
    #[serde(default)]
    pub channel_serial: Option<String>,
    #[serde(default)]
    pub is_online: Option<bool>,
    #[serde(default)]
    pub active_technique: Option<String>,
    #[serde(default)]
    pub active_file_path: Option<String>,
    #[serde(default)]
    pub current_e_we_v: Option<f64>,
    #[serde(default)]
    pub current_i_a: Option<f64>,
    #[serde(default)]
    pub current_q_mah: Option<f64>,
    #[serde(default)]
    pub elapsed_s: f64,
    #[serde(default)]
    pub current_cycle: Option<u32>,
    #[serde(default)]
    pub safety_flag: Option<i32>,
    #[serde(default)]
    pub telemetry_source: Option<String>,
    #[serde(default)]
    pub completed_at_iso8601: Option<String>,
}

/// Real-time 1 Hz digital telemetry snapshot emitted on `instrument://telemetry`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelTelemetrySnapshot {
    pub channel_id: u32,
    pub device_index: Option<u32>,
    pub hardware_channel_index: Option<u32>,
    pub state: InstrumentState,
    pub active_technique: Option<String>,
    pub active_file_path: Option<String>,
    pub active_dataset_id: Option<String>,
    pub e_we_v: Option<f64>,
    pub current_a: Option<f64>,
    pub charge_mah: Option<f64>,
    pub elapsed_s: f64,
    pub point_count: usize,
    pub cycle_number: Option<u32>,
    pub safety_flag: Option<i32>,
    pub telemetry_source: Option<String>,
    pub timestamp_iso8601: String,
}

/// Completion notification emitted on `instrument://completed` when a channel transitions
/// from `Running`/`Armed`/`Paused` to `Stopped`/`Idle` (or is manually stopped).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExperimentCompletedEvent {
    pub channel_id: u32,
    pub channel_label: String,
    pub technique: Option<String>,
    pub completed_at_iso8601: String,
    pub total_elapsed_s: f64,
    pub total_points: usize,
    pub final_file_path: Option<String>,
    pub dataset_id: Option<String>,
    pub stopped_manually: bool,
}

/// Pure hardware state transition evaluator (`Running/Armed/Paused -> Stop` => `Completed`).
/// Returns `(next_state, just_completed)`.
pub fn evaluate_channel_transition(
    prev_state: InstrumentState,
    hw_status_code: Option<i32>,
    hw_connection_code: Option<i32>,
) -> (InstrumentState, bool) {
    if hw_connection_code == Some(1) {
        return (InstrumentState::Disconnected, false);
    }
    match hw_status_code {
        Some(1) | Some(3) => (InstrumentState::Running, false),
        Some(2) | Some(6) => (InstrumentState::Paused, false),
        Some(0) | Some(4) | Some(5) => match prev_state {
            InstrumentState::Running | InstrumentState::Armed | InstrumentState::Paused => {
                (InstrumentState::Completed, true)
            }
            InstrumentState::Completed => (InstrumentState::Completed, false),
            _ => (InstrumentState::Idle, false),
        },
        None => (prev_state, false),
        _ => (prev_state, false),
    }
}

/// Map EC-Lab numeric technique code (`MeasureStatus[5]`) to canonical short label.
pub fn map_eclab_technique_code(code: i32) -> Option<&'static str> {
    match code {
        4 | 12 | 19 | 33 | 37 => Some("GCD"),
        6 => Some("CV"),
        11 => Some("OCV"),
        24 => Some("CA"),
        25 => Some("CP"),
        29 => Some("PEIS"),
        30 => Some("GEIS"),
        108 => Some("LSV"),
        127 => Some("MB"),
        _ => None,
    }
}

/// Device-level capability descriptor returned upon driver connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCapabilities {
    pub driver_id: String,
    pub model: String,
    pub vendor: String,
    pub serial_number: Option<String>,
    pub channels: Vec<ChannelCapabilities>,
    pub supports_sequence: bool,
    pub supports_pause: bool,
}

/// Optional per-step advanced hardware & safety settings (collapsed by default in UI).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StepAdvancedConfig {
    /// Current range selector (`"Auto"`, `"1 A"`, `"100 mA"`, `"10 mA"`, `"1 mA"`, `"100 uA"`, `"10 uA"`).
    #[serde(default)]
    pub i_range: Option<String>,
    /// Potentiostat bandwidth (`1`..=`7`; default `5` matches SP-50e / VMP3 / SP-300).
    #[serde(default)]
    pub bandwidth: Option<u8>,
    /// Express initial/DC potential relative to open-circuit potential (`E vs Eoc`).
    #[serde(default)]
    pub vs_eoc: Option<bool>,
    /// Optional per-step lower potential safety clamp (V).
    #[serde(default)]
    pub e_safety_min_v: Option<f64>,
    /// Optional per-step upper potential safety clamp (V).
    #[serde(default)]
    pub e_safety_max_v: Option<f64>,
    /// Optional per-step maximum current safety limit (A).
    #[serde(default)]
    pub i_safety_max_a: Option<f64>,
}

/// Segment descriptor for programmable `Modulo Bat` cycling (`CC` / `CV` / `REST`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuloBatSegment {
    /// `"CC"`, `"CV"`, or `"REST"`.
    pub mode: String,
    /// Current in Amperes (for `CC`), potential in Volts (for `CV`), ignored for `REST`.
    pub value: f64,
    /// Optional cutoff potential in Volts (for `CC`).
    #[serde(default)]
    pub cutoff_v: Option<f64>,
    /// Maximum step duration in seconds.
    pub duration_s: f64,
}

/// Hardware-agnostic experimental step supporting 16 native electrochemistry techniques
/// plus `CustomMps` passthrough for 100% EC-Lab coverage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "technique", rename_all = "UPPERCASE")]
pub enum ExperimentStep {
    Ocv {
        duration_s: f64,
        sample_interval_s: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Cv {
        e_start_v: f64,
        e_vertex1_v: f64,
        e_vertex2_v: f64,
        e_end_v: f64,
        scan_rate_v_s: f64,
        cycles: u32,
        #[serde(default)]
        vs_eoc: Option<bool>,
        #[serde(default)]
        reverse_scan: Option<bool>,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Lsv {
        e_start_v: f64,
        e_end_v: f64,
        scan_rate_v_s: f64,
        #[serde(default)]
        vs_eoc: Option<bool>,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Gcd {
        current_a: f64,
        e_min_v: f64,
        e_max_v: f64,
        cycles: u32,
        #[serde(default)]
        rest_s: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Peis {
        dc_potential_v: f64,
        amplitude_mv: f64,
        f_start_hz: f64,
        f_end_hz: f64,
        points_per_decade: u32,
        #[serde(default)]
        vs_eoc: Option<bool>,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Geis {
        dc_current_a: f64,
        amplitude_a: f64,
        f_start_hz: f64,
        f_end_hz: f64,
        points_per_decade: u32,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Ca {
        e_step_v: f64,
        duration_s: f64,
        sample_interval_s: f64,
        #[serde(default)]
        e_step2_v: Option<f64>,
        #[serde(default)]
        duration2_s: Option<f64>,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Cp {
        current_a: f64,
        duration_s: f64,
        sample_interval_s: f64,
        #[serde(default)]
        e_min_v: Option<f64>,
        #[serde(default)]
        e_max_v: Option<f64>,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    #[serde(rename = "MODULO_BAT")]
    ModuloBat {
        segments: Vec<ModuloBatSegment>,
        cycles: u32,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Gitt {
        current_a: f64,
        pulse_duration_s: f64,
        relax_duration_s: f64,
        e_min_v: f64,
        e_max_v: f64,
        cycles: u32,
        #[serde(default = "default_gitt_interval")]
        sample_interval_s: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Pitt {
        e_start_v: f64,
        e_end_v: f64,
        step_v: f64,
        step_duration_s: f64,
        i_cutoff_a: f64,
        relax_duration_s: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Zir {
        dc_potential_v: f64,
        amplitude_mv: f64,
        freq_hz: f64,
        #[serde(default = "default_comp_pct")]
        comp_level_pct: f64,
        #[serde(default = "default_zir_avg")]
        average_n: u32,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    #[serde(rename = "MOTT_SCHOTTKY")]
    MottSchottky {
        e_start_v: f64,
        e_end_v: f64,
        step_count: u32,
        f_start_hz: f64,
        f_end_hz: f64,
        amplitude_mv: f64,
        points_per_decade: u32,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Dpv {
        e_start_v: f64,
        e_end_v: f64,
        pulse_height_mv: f64,
        pulse_width_ms: f64,
        step_height_mv: f64,
        step_time_ms: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Swv {
        e_start_v: f64,
        e_end_v: f64,
        pulse_height_mv: f64,
        pulse_width_ms: f64,
        step_height_mv: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Tafel {
        e_start_vs_ocv_v: f64,
        e_end_vs_ocv_v: f64,
        scan_rate_v_s: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    Wait {
        duration_s: f64,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
    #[serde(rename = "CUSTOM_MPS")]
    CustomMps {
        template_path: String,
        #[serde(default)]
        summary_techniques: Vec<String>,
        #[serde(default)]
        advanced: StepAdvancedConfig,
    },
}

fn default_gitt_interval() -> f64 {
    1.0
}

fn default_comp_pct() -> f64 {
    85.0
}

fn default_zir_avg() -> u32 {
    4
}

impl ExperimentStep {
    pub fn technique_name(&self) -> &'static str {
        match self {
            Self::Ocv { .. } => "OCV",
            Self::Cv { .. } => "CV",
            Self::Lsv { .. } => "LSV",
            Self::Gcd { .. } => "GCD",
            Self::Peis { .. } => "PEIS",
            Self::Geis { .. } => "GEIS",
            Self::Ca { .. } => "CA",
            Self::Cp { .. } => "CP",
            Self::ModuloBat { .. } => "MODULO_BAT",
            Self::Gitt { .. } => "GITT",
            Self::Pitt { .. } => "PITT",
            Self::Zir { .. } => "ZIR",
            Self::MottSchottky { .. } => "MOTT_SCHOTTKY",
            Self::Dpv { .. } => "DPV",
            Self::Swv { .. } => "SWV",
            Self::Tafel { .. } => "TAFEL",
            Self::Wait { .. } => "WAIT",
            Self::CustomMps { .. } => "CUSTOM_MPS",
        }
    }

    pub fn advanced(&self) -> &StepAdvancedConfig {
        match self {
            Self::Ocv { advanced, .. }
            | Self::Cv { advanced, .. }
            | Self::Lsv { advanced, .. }
            | Self::Gcd { advanced, .. }
            | Self::Peis { advanced, .. }
            | Self::Geis { advanced, .. }
            | Self::Ca { advanced, .. }
            | Self::Cp { advanced, .. }
            | Self::ModuloBat { advanced, .. }
            | Self::Gitt { advanced, .. }
            | Self::Pitt { advanced, .. }
            | Self::Zir { advanced, .. }
            | Self::MottSchottky { advanced, .. }
            | Self::Dpv { advanced, .. }
            | Self::Swv { advanced, .. }
            | Self::Tafel { advanced, .. }
            | Self::Wait { advanced, .. }
            | Self::CustomMps { advanced, .. } => advanced,
        }
    }

    pub fn requires_eis(&self) -> bool {
        matches!(
            self,
            Self::Peis { .. } | Self::Geis { .. } | Self::Zir { .. } | Self::MottSchottky { .. }
        )
    }

    /// Potential envelope `[min_v, max_v]` requested by this step (in Volts).
    pub fn potential_bounds_v(&self) -> Option<(f64, f64)> {
        match self {
            Self::Ocv { .. } | Self::Geis { .. } | Self::Wait { .. } | Self::CustomMps { .. } => {
                None
            }
            Self::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                ..
            } => {
                let lo = e_start_v.min(*e_vertex1_v).min(*e_vertex2_v).min(*e_end_v);
                let hi = e_start_v.max(*e_vertex1_v).max(*e_vertex2_v).max(*e_end_v);
                Some((lo, hi))
            }
            Self::Lsv {
                e_start_v, e_end_v, ..
            }
            | Self::Pitt {
                e_start_v, e_end_v, ..
            }
            | Self::MottSchottky {
                e_start_v, e_end_v, ..
            } => Some((e_start_v.min(*e_end_v), e_start_v.max(*e_end_v))),
            Self::Dpv {
                e_start_v,
                e_end_v,
                pulse_height_mv,
                ..
            }
            | Self::Swv {
                e_start_v,
                e_end_v,
                pulse_height_mv,
                ..
            } => {
                let ph = pulse_height_mv.abs() * 1e-3;
                Some((e_start_v.min(*e_end_v) - ph, e_start_v.max(*e_end_v) + ph))
            }
            Self::Tafel {
                e_start_vs_ocv_v,
                e_end_vs_ocv_v,
                ..
            } => Some((
                e_start_vs_ocv_v.min(*e_end_vs_ocv_v),
                e_start_vs_ocv_v.max(*e_end_vs_ocv_v),
            )),
            Self::Gcd {
                e_min_v, e_max_v, ..
            }
            | Self::Gitt {
                e_min_v, e_max_v, ..
            } => Some((e_min_v.min(*e_max_v), e_min_v.max(*e_max_v))),
            Self::Peis {
                dc_potential_v,
                amplitude_mv,
                ..
            }
            | Self::Zir {
                dc_potential_v,
                amplitude_mv,
                ..
            } => {
                let amp_v = amplitude_mv.abs() * 1e-3;
                Some((dc_potential_v - amp_v, dc_potential_v + amp_v))
            }
            Self::Ca {
                e_step_v, e_step2_v, ..
            } => {
                let e2 = e_step2_v.unwrap_or(*e_step_v);
                Some((e_step_v.min(e2), e_step_v.max(e2)))
            }
            Self::Cp { e_min_v, e_max_v, .. } => match (e_min_v, e_max_v) {
                (Some(lo), Some(hi)) => Some((lo.min(*hi), lo.max(*hi))),
                _ => None,
            },
            Self::ModuloBat { segments, .. } => {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for seg in segments {
                    if seg.mode.eq_ignore_ascii_case("CV") {
                        lo = lo.min(seg.value);
                        hi = hi.max(seg.value);
                    }
                    if let Some(cv) = seg.cutoff_v {
                        lo = lo.min(cv);
                        hi = hi.max(cv);
                    }
                }
                if lo.is_finite() && hi.is_finite() {
                    Some((lo, hi))
                } else {
                    None
                }
            }
        }
    }

    /// Peak commanded current amplitude in Amperes (if current-controlled).
    pub fn peak_current_a(&self) -> Option<f64> {
        match self {
            Self::Gcd { current_a, .. }
            | Self::Cp { current_a, .. }
            | Self::Gitt { current_a, .. } => Some(current_a.abs()),
            Self::Pitt { i_cutoff_a, .. } => Some(i_cutoff_a.abs()),
            Self::Geis {
                dc_current_a,
                amplitude_a,
                ..
            } => Some(dc_current_a.abs() + amplitude_a.abs()),
            Self::ModuloBat { segments, .. } => segments
                .iter()
                .filter(|s| s.mode.eq_ignore_ascii_case("CC"))
                .map(|s| s.value.abs())
                .fold(None, |acc, v| Some(acc.map_or(v, |a: f64| a.max(v)))),
            _ => None,
        }
    }

    /// Estimated execution duration in seconds (for sequence time preview & ETA in UI).
    pub fn estimated_duration_s(&self) -> f64 {
        match self {
            Self::Ocv { duration_s, .. } | Self::Wait { duration_s, .. } => duration_s.max(0.0),
            Self::Ca {
                duration_s,
                duration2_s,
                ..
            } => duration_s.max(0.0) + duration2_s.unwrap_or(0.0).max(0.0),
            Self::Cp { duration_s, .. } => duration_s.max(0.0),
            Self::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                scan_rate_v_s,
                cycles,
                ..
            } => {
                let sr = scan_rate_v_s.abs().max(1e-6);
                let first_leg = (e_vertex1_v - e_start_v).abs()
                    + (e_vertex2_v - e_vertex1_v).abs()
                    + (e_end_v - e_vertex2_v).abs();
                let loop_leg = 2.0 * (e_vertex1_v - e_vertex2_v).abs();
                let extra_cycles = cycles.saturating_sub(1) as f64;
                (first_leg + extra_cycles * loop_leg) / sr
            }
            Self::Lsv {
                e_start_v,
                e_end_v,
                scan_rate_v_s,
                ..
            } => (e_end_v - e_start_v).abs() / scan_rate_v_s.abs().max(1e-6),
            Self::Tafel {
                e_start_vs_ocv_v,
                e_end_vs_ocv_v,
                scan_rate_v_s,
                ..
            } => (e_end_vs_ocv_v - e_start_vs_ocv_v).abs() / scan_rate_v_s.abs().max(1e-6),
            Self::Gcd {
                e_min_v,
                e_max_v,
                cycles,
                rest_s,
                ..
            } => {
                let span = (e_max_v - e_min_v).abs().max(0.1);
                ((*cycles).max(1) as f64) * (60.0 * span.clamp(0.5, 4.0) + rest_s.max(0.0))
            }
            Self::ModuloBat {
                segments, cycles, ..
            } => {
                let one_cyc: f64 = segments.iter().map(|s| s.duration_s.max(0.0)).sum();
                one_cyc * (*cycles).max(1) as f64
            }
            Self::Gitt {
                pulse_duration_s,
                relax_duration_s,
                cycles,
                ..
            } => {
                (pulse_duration_s.max(0.0) + relax_duration_s.max(0.0)) * (*cycles).max(1) as f64
            }
            Self::Pitt {
                e_start_v,
                e_end_v,
                step_v,
                step_duration_s,
                relax_duration_s,
                ..
            } => {
                let n_steps = ((e_end_v - e_start_v).abs() / step_v.abs().max(1e-3)).ceil().max(1.0);
                n_steps * (step_duration_s.max(0.0) + relax_duration_s.max(0.0))
            }
            Self::Zir { average_n, freq_hz, .. } => {
                let period = 1.0 / freq_hz.abs().max(1.0);
                ((*average_n).max(1) as f64) * (period * 5.0).max(0.25) + 0.5
            }
            Self::Peis {
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            }
            | Self::Geis {
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            } => estimate_eis_sweep_s(*f_start_hz, *f_end_hz, *points_per_decade),
            Self::MottSchottky {
                step_count,
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            } => {
                let per_e = estimate_eis_sweep_s(*f_start_hz, *f_end_hz, *points_per_decade);
                per_e * (*step_count).max(1) as f64
            }
            Self::Dpv {
                e_start_v,
                e_end_v,
                step_height_mv,
                step_time_ms,
                ..
            } => {
                let n_steps = ((e_end_v - e_start_v).abs() * 1e3 / step_height_mv.abs().max(0.1))
                    .ceil()
                    .max(1.0);
                n_steps * (step_time_ms.max(1.0) * 1e-3)
            }
            Self::Swv {
                e_start_v,
                e_end_v,
                step_height_mv,
                pulse_width_ms,
                ..
            } => {
                let n_steps = ((e_end_v - e_start_v).abs() * 1e3 / step_height_mv.abs().max(0.1))
                    .ceil()
                    .max(1.0);
                n_steps * (2.0 * pulse_width_ms.max(0.5) * 1e-3)
            }
            Self::CustomMps { .. } => 0.0,
        }
    }
}

fn estimate_eis_sweep_s(f_start_hz: f64, f_end_hz: f64, points_per_decade: u32) -> f64 {
    let f_hi = f_start_hz.max(f_end_hz).max(1e-4);
    let f_lo = f_start_hz.min(f_end_hz).max(1e-4);
    let decades = (f_hi / f_lo).log10().abs().max(0.5);
    let n_pts = ((decades * points_per_decade.max(1) as f64).ceil() as usize).max(2);
    let mut total = 0.0f64;
    for k in 0..n_pts {
        let frac = k as f64 / (n_pts - 1).max(1) as f64;
        let f = f_hi * (f_lo / f_hi).powf(frac);
        total += (3.0 / f).min(45.0) + 0.15;
    }
    total
}

/// Shareable experiment sequence persisted as `.ecrecipe.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExperimentSequence {
    #[serde(default = "default_recipe_schema")]
    pub schema_version: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    pub steps: Vec<ExperimentStep>,
    #[serde(default)]
    pub created_at_iso8601: String,
}

fn default_recipe_schema() -> String {
    RECIPE_SCHEMA_VERSION.to_string()
}

impl ExperimentSequence {
    pub fn estimated_total_duration_s(&self) -> f64 {
        self.steps.iter().map(ExperimentStep::estimated_duration_s).sum()
    }
}

/// Structured safety violation returned by `SafetyInterlock` using canonical `instErr.*` codes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetyViolation {
    pub step_index: Option<usize>,
    pub code: String,
    pub detail: String,
}

impl SafetyViolation {
    pub fn to_error_string(&self) -> String {
        if self.detail.is_empty() {
            self.code.clone()
        } else {
            format!("{}|{}", self.code, self.detail)
        }
    }
}

/// Preflight safety report rendered live in the Direct Control UI before arming/starting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetyCheckReport {
    pub ok: bool,
    pub estimated_duration_s: f64,
    pub violations: Vec<SafetyViolation>,
}

/// Mandatory hardware safety interlock executed prior to every sequence dispatch.
pub struct SafetyInterlock;

impl SafetyInterlock {
    pub fn preflight_check(
        channel: &ChannelCapabilities,
        sequence: &ExperimentSequence,
        estop_latched: bool,
    ) -> SafetyCheckReport {
        Self::preflight_check_with_options(channel, sequence, estop_latched, false)
    }

    /// Run safety preflight checks; when `allow_eis_override` is true (restricted to
    /// BioLogic OLE-COM mode by the hub), `has_eis == false` is downgraded so EC-Lab
    /// performs the final hardware validation instead of locking out real EIS units.
    pub fn preflight_check_with_options(
        channel: &ChannelCapabilities,
        sequence: &ExperimentSequence,
        estop_latched: bool,
        allow_eis_override: bool,
    ) -> SafetyCheckReport {
        let mut violations = Vec::new();
        let est = sequence.estimated_total_duration_s();

        if estop_latched {
            violations.push(SafetyViolation {
                step_index: None,
                code: "instErr.ESTOP_ACTIVE".to_string(),
                detail: "Reset E-STOP before starting a new experiment".to_string(),
            });
        }

        match channel.state {
            InstrumentState::Disconnected => violations.push(SafetyViolation {
                step_index: None,
                code: "instErr.CONNECT_FIRST".to_string(),
                detail: format!("Ch{}", channel.channel_id),
            }),
            InstrumentState::Running | InstrumentState::Armed | InstrumentState::Paused => {
                violations.push(SafetyViolation {
                    step_index: None,
                    code: "instErr.CHANNEL_BUSY".to_string(),
                    detail: format!("Ch{}", channel.channel_id),
                });
            }
            InstrumentState::Fault => violations.push(SafetyViolation {
                step_index: None,
                code: "instErr.CHANNEL_FAULT".to_string(),
                detail: format!("Ch{}", channel.channel_id),
            }),
            InstrumentState::Idle | InstrumentState::Completed => {}
        }

        if sequence.steps.is_empty() {
            violations.push(SafetyViolation {
                step_index: None,
                code: "instErr.EMPTY_SEQUENCE".to_string(),
                detail: String::new(),
            });
        }

        for (idx, step) in sequence.steps.iter().enumerate() {
            if !Self::step_params_valid(step) {
                violations.push(SafetyViolation {
                    step_index: Some(idx),
                    code: "instErr.INVALID_STEP_PARAM".to_string(),
                    detail: format!("Step {} ({})", idx + 1, step.technique_name()),
                });
            }

            if step.requires_eis() && !channel.has_eis && !allow_eis_override {
                violations.push(SafetyViolation {
                    step_index: Some(idx),
                    code: "instErr.SAFETY_EIS_UNSUPPORTED".to_string(),
                    detail: format!(
                        "Ch{} ({}) does not support {}",
                        channel.channel_id,
                        channel.label,
                        step.technique_name()
                    ),
                });
            }

            let adv = step.advanced();
            let eff_e_min = adv
                .e_safety_min_v
                .filter(|v| v.is_finite())
                .map_or(channel.e_min_v, |v| v.max(channel.e_min_v));
            let eff_e_max = adv
                .e_safety_max_v
                .filter(|v| v.is_finite())
                .map_or(channel.e_max_v, |v| v.min(channel.e_max_v));
            let eff_i_max = adv
                .i_safety_max_a
                .filter(|v| v.is_finite() && *v > 0.0)
                .map_or(channel.i_max_a, |v| v.min(channel.i_max_a));

            if let Some((lo, hi)) = step.potential_bounds_v() {
                if !lo.is_finite()
                    || !hi.is_finite()
                    || lo < eff_e_min - 1e-9
                    || hi > eff_e_max + 1e-9
                {
                    violations.push(SafetyViolation {
                        step_index: Some(idx),
                        code: "instErr.SAFETY_VOLTAGE_LIMIT".to_string(),
                        detail: format!(
                            "Step {} [{:.2}, {:.2}] V exceeds Ch{} [{:.2}, {:.2}] V",
                            idx + 1,
                            lo,
                            hi,
                            channel.channel_id,
                            eff_e_min,
                            eff_e_max
                        ),
                    });
                }
            }

            if let Some(peak_i) = step.peak_current_a() {
                if !peak_i.is_finite() || peak_i > eff_i_max + 1e-12 {
                    violations.push(SafetyViolation {
                        step_index: Some(idx),
                        code: "instErr.SAFETY_CURRENT_LIMIT".to_string(),
                        detail: format!(
                            "Step {} {:.4} A exceeds Ch{} max {:.4} A",
                            idx + 1,
                            peak_i,
                            channel.channel_id,
                            eff_i_max
                        ),
                    });
                }
            }
        }

        SafetyCheckReport {
            ok: violations.is_empty(),
            estimated_duration_s: est,
            violations,
        }
    }

    pub fn enforce(
        channel: &ChannelCapabilities,
        sequence: &ExperimentSequence,
        estop_latched: bool,
    ) -> std::result::Result<(), String> {
        Self::enforce_with_options(channel, sequence, estop_latched, false)
    }

    pub fn enforce_with_options(
        channel: &ChannelCapabilities,
        sequence: &ExperimentSequence,
        estop_latched: bool,
        allow_eis_override: bool,
    ) -> std::result::Result<(), String> {
        let report =
            Self::preflight_check_with_options(channel, sequence, estop_latched, allow_eis_override);
        if report.ok {
            Ok(())
        } else {
            Err(report
                .violations
                .first()
                .map(SafetyViolation::to_error_string)
                .unwrap_or_else(|| "instErr.INVALID_STEP_PARAM".to_string()))
        }
    }

    fn step_params_valid(step: &ExperimentStep) -> bool {
        match step {
            ExperimentStep::Ocv {
                duration_s,
                sample_interval_s,
                ..
            } => {
                duration_s.is_finite()
                    && *duration_s > 0.0
                    && sample_interval_s.is_finite()
                    && *sample_interval_s > 0.0
            }
            ExperimentStep::Wait { duration_s, .. } => duration_s.is_finite() && *duration_s > 0.0,
            ExperimentStep::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                scan_rate_v_s,
                cycles,
                ..
            } => {
                e_start_v.is_finite()
                    && e_vertex1_v.is_finite()
                    && e_vertex2_v.is_finite()
                    && e_end_v.is_finite()
                    && scan_rate_v_s.is_finite()
                    && *scan_rate_v_s > 0.0
                    && *cycles >= 1
            }
            ExperimentStep::Lsv {
                e_start_v,
                e_end_v,
                scan_rate_v_s,
                ..
            } => {
                e_start_v.is_finite()
                    && e_end_v.is_finite()
                    && (e_end_v - e_start_v).abs() > 1e-9
                    && scan_rate_v_s.is_finite()
                    && *scan_rate_v_s > 0.0
            }
            ExperimentStep::Gcd {
                current_a,
                e_min_v,
                e_max_v,
                cycles,
                rest_s,
                ..
            } => {
                current_a.is_finite()
                    && current_a.abs() > 0.0
                    && e_min_v.is_finite()
                    && e_max_v.is_finite()
                    && e_max_v > e_min_v
                    && *cycles >= 1
                    && rest_s.is_finite()
                    && *rest_s >= 0.0
            }
            ExperimentStep::Peis {
                dc_potential_v,
                amplitude_mv,
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            } => {
                dc_potential_v.is_finite()
                    && amplitude_mv.is_finite()
                    && *amplitude_mv > 0.0
                    && f_start_hz.is_finite()
                    && *f_start_hz > 0.0
                    && f_end_hz.is_finite()
                    && *f_end_hz > 0.0
                    && *points_per_decade >= 1
            }
            ExperimentStep::Geis {
                dc_current_a,
                amplitude_a,
                f_start_hz,
                f_end_hz,
                points_per_decade,
                ..
            } => {
                dc_current_a.is_finite()
                    && amplitude_a.is_finite()
                    && *amplitude_a > 0.0
                    && f_start_hz.is_finite()
                    && *f_start_hz > 0.0
                    && f_end_hz.is_finite()
                    && *f_end_hz > 0.0
                    && *points_per_decade >= 1
            }
            ExperimentStep::Ca {
                e_step_v,
                duration_s,
                sample_interval_s,
                e_step2_v,
                duration2_s,
                ..
            } => {
                e_step_v.is_finite()
                    && duration_s.is_finite()
                    && *duration_s > 0.0
                    && sample_interval_s.is_finite()
                    && *sample_interval_s > 0.0
                    && e_step2_v.is_none_or(f64::is_finite)
                    && duration2_s.is_none_or(|d| d.is_finite() && d >= 0.0)
            }
            ExperimentStep::Cp {
                current_a,
                duration_s,
                sample_interval_s,
                ..
            } => {
                current_a.is_finite()
                    && duration_s.is_finite()
                    && *duration_s > 0.0
                    && sample_interval_s.is_finite()
                    && *sample_interval_s > 0.0
            }
            ExperimentStep::ModuloBat {
                segments, cycles, ..
            } => !segments.is_empty() && *cycles >= 1 && segments.iter().all(|s| s.duration_s.is_finite() && s.duration_s > 0.0 && s.value.is_finite()),
            ExperimentStep::Gitt {
                current_a,
                pulse_duration_s,
                relax_duration_s,
                e_min_v,
                e_max_v,
                cycles,
                sample_interval_s,
                ..
            } => {
                current_a.is_finite()
                    && current_a.abs() > 0.0
                    && pulse_duration_s.is_finite()
                    && *pulse_duration_s > 0.0
                    && relax_duration_s.is_finite()
                    && *relax_duration_s >= 0.0
                    && e_min_v.is_finite()
                    && e_max_v.is_finite()
                    && e_max_v > e_min_v
                    && *cycles >= 1
                    && sample_interval_s.is_finite()
                    && *sample_interval_s > 0.0
            }
            ExperimentStep::Pitt {
                e_start_v,
                e_end_v,
                step_v,
                step_duration_s,
                i_cutoff_a,
                relax_duration_s,
                ..
            } => {
                e_start_v.is_finite()
                    && e_end_v.is_finite()
                    && step_v.is_finite()
                    && step_v.abs() > 0.0
                    && step_duration_s.is_finite()
                    && *step_duration_s > 0.0
                    && i_cutoff_a.is_finite()
                    && i_cutoff_a.abs() > 0.0
                    && relax_duration_s.is_finite()
                    && *relax_duration_s >= 0.0
            }
            ExperimentStep::Zir {
                dc_potential_v,
                amplitude_mv,
                freq_hz,
                comp_level_pct,
                average_n,
                ..
            } => {
                dc_potential_v.is_finite()
                    && amplitude_mv.is_finite()
                    && *amplitude_mv > 0.0
                    && freq_hz.is_finite()
                    && *freq_hz > 0.0
                    && comp_level_pct.is_finite()
                    && (0.0..=100.0).contains(comp_level_pct)
                    && *average_n >= 1
            }
            ExperimentStep::MottSchottky {
                e_start_v,
                e_end_v,
                step_count,
                f_start_hz,
                f_end_hz,
                amplitude_mv,
                points_per_decade,
                ..
            } => {
                e_start_v.is_finite()
                    && e_end_v.is_finite()
                    && *step_count >= 2
                    && f_start_hz.is_finite()
                    && *f_start_hz > 0.0
                    && f_end_hz.is_finite()
                    && *f_end_hz > 0.0
                    && amplitude_mv.is_finite()
                    && *amplitude_mv > 0.0
                    && *points_per_decade >= 1
            }
            ExperimentStep::Dpv {
                e_start_v,
                e_end_v,
                pulse_height_mv,
                pulse_width_ms,
                step_height_mv,
                step_time_ms,
                ..
            } => {
                e_start_v.is_finite()
                    && e_end_v.is_finite()
                    && pulse_height_mv.is_finite()
                    && pulse_height_mv.abs() > 0.0
                    && pulse_width_ms.is_finite()
                    && *pulse_width_ms > 0.0
                    && step_height_mv.is_finite()
                    && step_height_mv.abs() > 0.0
                    && step_time_ms.is_finite()
                    && *step_time_ms > 0.0
            }
            ExperimentStep::Swv {
                e_start_v,
                e_end_v,
                pulse_height_mv,
                pulse_width_ms,
                step_height_mv,
                ..
            } => {
                e_start_v.is_finite()
                    && e_end_v.is_finite()
                    && pulse_height_mv.is_finite()
                    && pulse_height_mv.abs() > 0.0
                    && pulse_width_ms.is_finite()
                    && *pulse_width_ms > 0.0
                    && step_height_mv.is_finite()
                    && step_height_mv.abs() > 0.0
            }
            ExperimentStep::Tafel {
                e_start_vs_ocv_v,
                e_end_vs_ocv_v,
                scan_rate_v_s,
                ..
            } => {
                e_start_vs_ocv_v.is_finite()
                    && e_end_vs_ocv_v.is_finite()
                    && (e_end_vs_ocv_v - e_start_vs_ocv_v).abs() > 1e-9
                    && scan_rate_v_s.is_finite()
                    && *scan_rate_v_s > 0.0
            }
            ExperimentStep::CustomMps { template_path, .. } => {
                let p = Path::new(template_path.trim());
                !template_path.trim().is_empty()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("mps"))
                    && p.is_file()
            }
        }
    }
}

/// Audit log record emitted whenever Global E-STOP is triggered.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EStopEvent {
    pub timestamp_iso8601: String,
    pub driver_id: String,
    pub stopped_channels: Vec<u32>,
    pub reason: String,
}

/// 13 Categorized Electrochemistry Experiment Recipe Presets (`basic`, `storage`, `impedance`, `catalysis`).
pub fn builtin_recipe_presets() -> Vec<ExperimentSequence> {
    let now = Utc::now().to_rfc3339();
    let adv = StepAdvancedConfig::default;
    vec![
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Open-Circuit Potential Rest (OCV)".to_string(),
            description: "Monitor resting potential & drift stability prior to perturbation".to_string(),
            preset_id: Some("ocv_rest".to_string()),
            category: Some("basic".to_string()),
            steps: vec![ExperimentStep::Ocv {
                duration_s: 30.0,
                sample_interval_s: 0.5,
                advanced: adv(),
            }],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Supercapacitor Multi-Rate CV".to_string(),
            description: "OCV rest followed by 10, 25, and 50 mV/s CV scans across 0.0–1.0 V".to_string(),
            preset_id: Some("supercap_cv".to_string()),
            category: Some("storage".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.01,
                    cycles: 2,
                    vs_eoc: Some(false),
                    reverse_scan: Some(true),
                    advanced: adv(),
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.025,
                    cycles: 2,
                    vs_eoc: Some(false),
                    reverse_scan: Some(true),
                    advanced: adv(),
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.05,
                    cycles: 2,
                    vs_eoc: Some(false),
                    reverse_scan: Some(true),
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "ZIR → Multi-Rate CV".to_string(),
            description: "Automatic ohmic-drop determination followed by iR-aware CV scans".to_string(),
            preset_id: Some("zir_cv_chain".to_string()),
            category: Some("basic".to_string()),
            steps: vec![
                ExperimentStep::Zir {
                    dc_potential_v: 0.0,
                    amplitude_mv: 10.0,
                    freq_hz: 100_000.0,
                    comp_level_pct: 85.0,
                    average_n: 4,
                    advanced: adv(),
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.02,
                    cycles: 2,
                    vs_eoc: Some(false),
                    reverse_scan: Some(true),
                    advanced: adv(),
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.05,
                    cycles: 2,
                    vs_eoc: Some(false),
                    reverse_scan: Some(true),
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Battery Galvanostatic Cycling (GCD)".to_string(),
            description: "Constant-current charge/discharge cycling across 0.0–1.0 V".to_string(),
            preset_id: Some("battery_gcd".to_string()),
            category: Some("storage".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::Gcd {
                    current_a: 0.002,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 5,
                    rest_s: 1.0,
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "OCV → Multi-Rate GCD (1x → 2x → 5x → 1x)".to_string(),
            description: "Rate capability ladder returning to initial current to measure recovery %".to_string(),
            preset_id: Some("battery_rate".to_string()),
            category: Some("storage".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::Gcd {
                    current_a: 0.001,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                    advanced: adv(),
                },
                ExperimentStep::Gcd {
                    current_a: 0.002,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                    advanced: adv(),
                },
                ExperimentStep::Gcd {
                    current_a: 0.005,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                    advanced: adv(),
                },
                ExperimentStep::Gcd {
                    current_a: 0.001,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "PEIS → Modulo Bat Cycling → PEIS".to_string(),
            description: "Before/after impedance diagnostic chain bracketing programmable long cycling".to_string(),
            preset_id: Some("peis_mb_peis".to_string()),
            category: Some("storage".to_string()),
            steps: vec![
                ExperimentStep::Peis {
                    dc_potential_v: 0.0,
                    amplitude_mv: 10.0,
                    f_start_hz: 100_000.0,
                    f_end_hz: 0.1,
                    points_per_decade: 8,
                    vs_eoc: Some(true),
                    advanced: adv(),
                },
                ExperimentStep::ModuloBat {
                    segments: vec![
                        ModuloBatSegment {
                            mode: "CC".to_string(),
                            value: 0.002,
                            cutoff_v: Some(0.8),
                            duration_s: 300.0,
                        },
                        ModuloBatSegment {
                            mode: "REST".to_string(),
                            value: 0.0,
                            cutoff_v: None,
                            duration_s: 10.0,
                        },
                        ModuloBatSegment {
                            mode: "CC".to_string(),
                            value: -0.002,
                            cutoff_v: Some(0.0),
                            duration_s: 300.0,
                        },
                    ],
                    cycles: 100,
                    advanced: adv(),
                },
                ExperimentStep::Peis {
                    dc_potential_v: 0.0,
                    amplitude_mv: 10.0,
                    f_start_hz: 100_000.0,
                    f_end_hz: 0.1,
                    points_per_decade: 8,
                    vs_eoc: Some(true),
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "OCV → GITT Diffusion Protocol".to_string(),
            description: "Intermittent galvanostatic pulses with open-circuit relaxation for D_chem".to_string(),
            preset_id: Some("ocv_gitt".to_string()),
            category: Some("storage".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 10.0,
                    sample_interval_s: 1.0,
                    advanced: adv(),
                },
                ExperimentStep::Gitt {
                    current_a: 0.0005,
                    pulse_duration_s: 60.0,
                    relax_duration_s: 300.0,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 10,
                    sample_interval_s: 1.0,
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Standard PEIS (100 kHz → 0.1 Hz)".to_string(),
            description: "OCV stabilization followed by potentiostatic EIS with 10 mV AC perturbation".to_string(),
            preset_id: Some("standard_peis".to_string()),
            category: Some("impedance".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::Peis {
                    dc_potential_v: 0.0,
                    amplitude_mv: 10.0,
                    f_start_hz: 100_000.0,
                    f_end_hz: 0.1,
                    points_per_decade: 8,
                    vs_eoc: Some(true),
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "OCV → Mott-Schottky Scan".to_string(),
            description: "Multi-potential impedance sweep for flat-band potential & carrier density".to_string(),
            preset_id: Some("ocv_mott_schottky".to_string()),
            category: Some("impedance".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::MottSchottky {
                    e_start_v: -0.5,
                    e_end_v: 0.8,
                    step_count: 14,
                    f_start_hz: 10_000.0,
                    f_end_hz: 100.0,
                    amplitude_mv: 10.0,
                    points_per_decade: 4,
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "OCV → LSV → PEIS (Catalysis Suite)".to_string(),
            description: "Complete HER/OER polarization sweep paired with EIS charge-transfer resistance".to_string(),
            preset_id: Some("ocv_lsv_peis".to_string()),
            category: Some("catalysis".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::Lsv {
                    e_start_v: 1.0,
                    e_end_v: 1.8,
                    scan_rate_v_s: 0.005,
                    vs_eoc: Some(false),
                    advanced: adv(),
                },
                ExperimentStep::Peis {
                    dc_potential_v: 1.5,
                    amplitude_mv: 10.0,
                    f_start_hz: 100_000.0,
                    f_end_hz: 0.1,
                    points_per_decade: 8,
                    vs_eoc: Some(false),
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Electrocatalysis LSV (HER/OER)".to_string(),
            description: "Slow linear sweep polarization (5 mV/s) for Tafel & overpotential evaluation".to_string(),
            preset_id: Some("catalysis_lsv".to_string()),
            category: Some("catalysis".to_string()),
            steps: vec![ExperimentStep::Lsv {
                e_start_v: 1.0,
                e_end_v: 1.8,
                scan_rate_v_s: 0.005,
                vs_eoc: Some(false),
                advanced: adv(),
            }],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "OCV → Tafel Corrosion Scan".to_string(),
            description: "Stabilize open-circuit potential then sweep -250 mV to +250 mV vs Eoc".to_string(),
            preset_id: Some("ocv_tafel".to_string()),
            category: Some("catalysis".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 30.0,
                    sample_interval_s: 0.5,
                    advanced: adv(),
                },
                ExperimentStep::Tafel {
                    e_start_vs_ocv_v: -0.25,
                    e_end_vs_ocv_v: 0.25,
                    scan_rate_v_s: 0.001,
                    advanced: adv(),
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Differential Pulse Voltammetry (DPV)".to_string(),
            description: "High-sensitivity trace analytical pulse voltammetry".to_string(),
            preset_id: Some("analytical_dpv".to_string()),
            category: Some("catalysis".to_string()),
            steps: vec![ExperimentStep::Dpv {
                e_start_v: -0.2,
                e_end_v: 0.6,
                pulse_height_mv: 50.0,
                pulse_width_ms: 50.0,
                step_height_mv: 5.0,
                step_time_ms: 200.0,
                advanced: adv(),
            }],
            created_at_iso8601: now,
        },
    ]
}

/// Atomically export an `ExperimentSequence` to a shareable `.ecrecipe.json` file.
pub fn save_recipe_file(path: &Path, sequence: &ExperimentSequence) -> Result<String> {
    let mut normalized = sequence.clone();
    if normalized.schema_version.trim().is_empty() {
        normalized.schema_version = RECIPE_SCHEMA_VERSION.to_string();
    }
    if normalized.created_at_iso8601.trim().is_empty() {
        normalized.created_at_iso8601 = Utc::now().to_rfc3339();
    }
    let payload = serde_json::to_string_pretty(&normalized).map_err(|e| ElectrochemError::Export {
        format: "ecrecipe".to_string(),
        message: format!("Failed to serialize .ecrecipe.json: {e}"),
    })?;
    atomic_write(path, |tmp| {
        fs::write(tmp, payload.as_bytes())?;
        Ok(())
    })?;
    Ok(path.to_string_lossy().to_string())
}

/// Load a shareable `.ecrecipe.json` experiment sequence file.
pub fn load_recipe_file(path: &Path) -> Result<ExperimentSequence> {
    let raw = fs::read_to_string(path)?;
    let seq: ExperimentSequence = serde_json::from_str(&raw).map_err(|e| ElectrochemError::Parse {
        format: "ecrecipe".to_string(),
        message: format!("Invalid .ecrecipe.json: {e}"),
    })?;
    Ok(seq)
}
