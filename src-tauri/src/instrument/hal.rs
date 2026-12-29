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

/// Hardware-agnostic experimental step supporting sequential chaining (`OCV -> PEIS -> CV -> GCD`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "technique", rename_all = "UPPERCASE")]
pub enum ExperimentStep {
    Ocv {
        duration_s: f64,
        sample_interval_s: f64,
    },
    Cv {
        e_start_v: f64,
        e_vertex1_v: f64,
        e_vertex2_v: f64,
        e_end_v: f64,
        scan_rate_v_s: f64,
        cycles: u32,
    },
    Lsv {
        e_start_v: f64,
        e_end_v: f64,
        scan_rate_v_s: f64,
    },
    Gcd {
        current_a: f64,
        e_min_v: f64,
        e_max_v: f64,
        cycles: u32,
        #[serde(default)]
        rest_s: f64,
    },
    Peis {
        dc_potential_v: f64,
        amplitude_mv: f64,
        f_start_hz: f64,
        f_end_hz: f64,
        points_per_decade: u32,
    },
    Geis {
        dc_current_a: f64,
        amplitude_a: f64,
        f_start_hz: f64,
        f_end_hz: f64,
        points_per_decade: u32,
    },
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
        }
    }

    pub fn requires_eis(&self) -> bool {
        matches!(self, Self::Peis { .. } | Self::Geis { .. })
    }

    /// Potential envelope `[min_v, max_v]` requested by this step (in Volts).
    pub fn potential_bounds_v(&self) -> Option<(f64, f64)> {
        match *self {
            Self::Ocv { .. } | Self::Geis { .. } => None,
            Self::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                ..
            } => {
                let lo = e_start_v.min(e_vertex1_v).min(e_vertex2_v).min(e_end_v);
                let hi = e_start_v.max(e_vertex1_v).max(e_vertex2_v).max(e_end_v);
                Some((lo, hi))
            }
            Self::Lsv {
                e_start_v, e_end_v, ..
            } => Some((e_start_v.min(e_end_v), e_start_v.max(e_end_v))),
            Self::Gcd {
                e_min_v, e_max_v, ..
            } => Some((e_min_v.min(e_max_v), e_min_v.max(e_max_v))),
            Self::Peis {
                dc_potential_v,
                amplitude_mv,
                ..
            } => {
                let amp_v = amplitude_mv.abs() * 1e-3;
                Some((dc_potential_v - amp_v, dc_potential_v + amp_v))
            }
        }
    }

    /// Peak commanded current amplitude in Amperes (if current-controlled).
    pub fn peak_current_a(&self) -> Option<f64> {
        match *self {
            Self::Gcd { current_a, .. } => Some(current_a.abs()),
            Self::Geis {
                dc_current_a,
                amplitude_a,
                ..
            } => Some(dc_current_a.abs() + amplitude_a.abs()),
            _ => None,
        }
    }

    /// Estimated execution duration in seconds (for sequence time preview in UI).
    pub fn estimated_duration_s(&self) -> f64 {
        match *self {
            Self::Ocv { duration_s, .. } => duration_s.max(0.0),
            Self::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                scan_rate_v_s,
                cycles,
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
            } => (e_end_v - e_start_v).abs() / scan_rate_v_s.abs().max(1e-6),
            Self::Gcd {
                e_min_v,
                e_max_v,
                cycles,
                rest_s,
                ..
            } => {
                let span = (e_max_v - e_min_v).abs().max(0.1);
                // Representative ~60 s per charge/discharge cycle + rest
                (cycles.max(1) as f64) * (60.0 * span.clamp(0.5, 4.0) + rest_s.max(0.0))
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
            } => {
                let f_hi = f_start_hz.max(f_end_hz).max(1e-4);
                let f_lo = f_start_hz.min(f_end_hz).max(1e-4);
                let decades = (f_hi / f_lo).log10().abs().max(0.5);
                let n_pts = ((decades * points_per_decade.max(1) as f64).ceil() as usize).max(2);
                // Approximate 3 cycles per frequency point + 0.15 s settle
                let mut total = 0.0f64;
                for k in 0..n_pts {
                    let frac = k as f64 / (n_pts - 1).max(1) as f64;
                    let f = f_hi * (f_lo / f_hi).powf(frac);
                    total += (3.0 / f).min(45.0) + 0.15;
                }
                total
            }
        }
    }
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
            // Check numeric validity & physical positivity
            if !Self::step_params_valid(step) {
                violations.push(SafetyViolation {
                    step_index: Some(idx),
                    code: "instErr.INVALID_STEP_PARAM".to_string(),
                    detail: format!("Step {} ({})", idx + 1, step.technique_name()),
                });
            }

            // EIS hardware capability guard
            if step.requires_eis() && !channel.has_eis {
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

            // Potential compliance guard
            if let Some((lo, hi)) = step.potential_bounds_v() {
                if !lo.is_finite()
                    || !hi.is_finite()
                    || lo < channel.e_min_v - 1e-9
                    || hi > channel.e_max_v + 1e-9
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
                            channel.e_min_v,
                            channel.e_max_v
                        ),
                    });
                }
            }

            // Current compliance guard
            if let Some(peak_i) = step.peak_current_a() {
                if !peak_i.is_finite() || peak_i > channel.i_max_a + 1e-12 {
                    violations.push(SafetyViolation {
                        step_index: Some(idx),
                        code: "instErr.SAFETY_CURRENT_LIMIT".to_string(),
                        detail: format!(
                            "Step {} {:.4} A exceeds Ch{} max {:.4} A",
                            idx + 1,
                            peak_i,
                            channel.channel_id,
                            channel.i_max_a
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
        let report = Self::preflight_check(channel, sequence, estop_latched);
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
        match *step {
            ExperimentStep::Ocv {
                duration_s,
                sample_interval_s,
            } => {
                duration_s.is_finite()
                    && duration_s > 0.0
                    && sample_interval_s.is_finite()
                    && sample_interval_s > 0.0
            }
            ExperimentStep::Cv {
                e_start_v,
                e_vertex1_v,
                e_vertex2_v,
                e_end_v,
                scan_rate_v_s,
                cycles,
            } => {
                e_start_v.is_finite()
                    && e_vertex1_v.is_finite()
                    && e_vertex2_v.is_finite()
                    && e_end_v.is_finite()
                    && scan_rate_v_s.is_finite()
                    && scan_rate_v_s > 0.0
                    && cycles >= 1
            }
            ExperimentStep::Lsv {
                e_start_v,
                e_end_v,
                scan_rate_v_s,
            } => {
                e_start_v.is_finite()
                    && e_end_v.is_finite()
                    && (e_end_v - e_start_v).abs() > 1e-9
                    && scan_rate_v_s.is_finite()
                    && scan_rate_v_s > 0.0
            }
            ExperimentStep::Gcd {
                current_a,
                e_min_v,
                e_max_v,
                cycles,
                rest_s,
            } => {
                current_a.is_finite()
                    && current_a.abs() > 0.0
                    && e_min_v.is_finite()
                    && e_max_v.is_finite()
                    && e_max_v > e_min_v
                    && cycles >= 1
                    && rest_s.is_finite()
                    && rest_s >= 0.0
            }
            ExperimentStep::Peis {
                dc_potential_v,
                amplitude_mv,
                f_start_hz,
                f_end_hz,
                points_per_decade,
            } => {
                dc_potential_v.is_finite()
                    && amplitude_mv.is_finite()
                    && amplitude_mv > 0.0
                    && f_start_hz.is_finite()
                    && f_start_hz > 0.0
                    && f_end_hz.is_finite()
                    && f_end_hz > 0.0
                    && points_per_decade >= 1
            }
            ExperimentStep::Geis {
                dc_current_a,
                amplitude_a,
                f_start_hz,
                f_end_hz,
                points_per_decade,
            } => {
                dc_current_a.is_finite()
                    && amplitude_a.is_finite()
                    && amplitude_a > 0.0
                    && f_start_hz.is_finite()
                    && f_start_hz > 0.0
                    && f_end_hz.is_finite()
                    && f_end_hz > 0.0
                    && points_per_decade >= 1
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

/// 6 Classic Electrochemistry Experiment Recipe Presets (one-click apply & customizable).
pub fn builtin_recipe_presets() -> Vec<ExperimentSequence> {
    let now = Utc::now().to_rfc3339();
    vec![
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Supercapacitor Multi-Rate CV".to_string(),
            description: "OCV rest followed by 10, 25, and 50 mV/s CV scans across 0.0–1.0 V".to_string(),
            preset_id: Some("supercap_cv".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.01,
                    cycles: 2,
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.025,
                    cycles: 2,
                },
                ExperimentStep::Cv {
                    e_start_v: 0.0,
                    e_vertex1_v: 1.0,
                    e_vertex2_v: 0.0,
                    e_end_v: 0.0,
                    scan_rate_v_s: 0.05,
                    cycles: 2,
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Battery Galvanostatic Cycling (GCD)".to_string(),
            description: "Constant-current charge/discharge cycling across 0.0–1.0 V".to_string(),
            preset_id: Some("battery_gcd".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                },
                ExperimentStep::Gcd {
                    current_a: 0.002,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 5,
                    rest_s: 1.0,
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Battery Rate Capability (1x → 2x → 5x → 1x)".to_string(),
            description: "Sequential multi-rate GCD test returning to initial current to measure recovery %".to_string(),
            preset_id: Some("battery_rate".to_string()),
            steps: vec![
                ExperimentStep::Gcd {
                    current_a: 0.001,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                },
                ExperimentStep::Gcd {
                    current_a: 0.002,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                },
                ExperimentStep::Gcd {
                    current_a: 0.005,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                },
                ExperimentStep::Gcd {
                    current_a: 0.001,
                    e_min_v: 0.0,
                    e_max_v: 1.0,
                    cycles: 3,
                    rest_s: 1.0,
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Standard PEIS (100 kHz → 0.1 Hz)".to_string(),
            description: "OCV stabilization followed by potentiostatic EIS with 10 mV AC perturbation".to_string(),
            preset_id: Some("standard_peis".to_string()),
            steps: vec![
                ExperimentStep::Ocv {
                    duration_s: 5.0,
                    sample_interval_s: 0.5,
                },
                ExperimentStep::Peis {
                    dc_potential_v: 0.0,
                    amplitude_mv: 10.0,
                    f_start_hz: 100_000.0,
                    f_end_hz: 0.1,
                    points_per_decade: 8,
                },
            ],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Electrocatalysis LSV (HER/OER)".to_string(),
            description: "Slow linear sweep polarization (5 mV/s) for Tafel & overpotential evaluation".to_string(),
            preset_id: Some("catalysis_lsv".to_string()),
            steps: vec![ExperimentStep::Lsv {
                e_start_v: 1.0,
                e_end_v: 1.8,
                scan_rate_v_s: 0.005,
            }],
            created_at_iso8601: now.clone(),
        },
        ExperimentSequence {
            schema_version: RECIPE_SCHEMA_VERSION.to_string(),
            name: "Open-Circuit Potential Rest (OCV)".to_string(),
            description: "Monitor resting potential & drift stability prior to perturbation".to_string(),
            preset_id: Some("ocv_rest".to_string()),
            steps: vec![ExperimentStep::Ocv {
                duration_s: 30.0,
                sample_interval_s: 0.5,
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
