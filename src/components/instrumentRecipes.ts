import type {
  ChannelCapabilities,
  ExperimentSequence,
  ExperimentStep,
  SafetyCheckReport,
  SafetyViolation,
} from "../types/electrochem";

export const RECIPE_SCHEMA_VERSION = "1.9.1";

export type RecipeCategory = "all" | "basic" | "storage" | "impedance" | "catalysis";

export const RECIPE_CATEGORIES: RecipeCategory[] = [
  "all",
  "basic",
  "storage",
  "impedance",
  "catalysis",
];

export const STEP_TECHNIQUES: ExperimentStep["technique"][] = [
  "OCV",
  "CV",
  "LSV",
  "GCD",
  "PEIS",
  "GEIS",
  "CA",
  "CP",
  "MODULO_BAT",
  "GITT",
  "PITT",
  "ZIR",
  "MOTT_SCHOTTKY",
  "DPV",
  "SWV",
  "TAFEL",
  "WAIT",
  "CUSTOM_MPS",
];

export interface CommonQuickTechniqueDef {
  technique: ExperimentStep["technique"];
  shortLabel: string;
  labelKey: string;
}

export const COMMON_QUICK_TECHNIQUES: CommonQuickTechniqueDef[] = [
  { technique: "OCV", shortLabel: "OCV", labelKey: "workbench.quick.ocv" },
  { technique: "CV", shortLabel: "CV", labelKey: "workbench.quick.cv" },
  { technique: "GCD", shortLabel: "GCD", labelKey: "workbench.quick.gcd" },
  { technique: "PEIS", shortLabel: "PEIS", labelKey: "workbench.quick.peis" },
  { technique: "LSV", shortLabel: "LSV", labelKey: "workbench.quick.lsv" },
  { technique: "MODULO_BAT", shortLabel: "Modulo Bat", labelKey: "workbench.quick.moduloBat" },
];

export function formatTechniqueShort(tech: ExperimentStep["technique"]): string {
  switch (tech) {
    case "MODULO_BAT":
      return "Modulo Bat";
    case "MOTT_SCHOTTKY":
      return "Mott-Schottky";
    case "CUSTOM_MPS":
      return ".mps";
    case "TAFEL":
      return "Tafel";
    case "WAIT":
      return "Wait";
    default:
      return tech;
  }
}

export function formatStepChainLabel(steps: ExperimentStep[]): string {
  if (steps.length === 0) return "";
  const out: string[] = [];
  for (const s of steps) {
    const label = formatTechniqueShort(s.technique);
    if (out.length === 0 || out[out.length - 1] !== label) {
      out.push(label);
    }
  }
  return out.join(" → ");
}

export function presetTitleKey(presetId: string | null | undefined): string | null {
  switch (presetId) {
    case "ocv_rest":
      return "hub.recipe.ocv_rest";
    case "supercap_cv":
      return "hub.recipe.supercap_cv";
    case "zir_cv_chain":
      return "hub.recipe.zir_cv_chain";
    case "battery_gcd":
      return "hub.recipe.battery_gcd";
    case "battery_rate":
      return "hub.recipe.battery_rate";
    case "peis_mb_peis":
      return "hub.recipe.peis_mb_peis";
    case "ocv_gitt":
      return "hub.recipe.ocv_gitt";
    case "standard_peis":
      return "hub.recipe.standard_peis";
    case "ocv_mott_schottky":
      return "hub.recipe.ocv_mott_schottky";
    case "ocv_lsv_peis":
      return "hub.recipe.ocv_lsv_peis";
    case "catalysis_lsv":
      return "hub.recipe.catalysis_lsv";
    case "ocv_tafel":
      return "hub.recipe.ocv_tafel";
    case "analytical_dpv":
      return "hub.recipe.analytical_dpv";
    default:
      return null;
  }
}

export const I_RANGE_OPTIONS: string[] = [
  "Auto",
  "1 A",
  "100 mA",
  "10 mA",
  "1 mA",
  "100 uA",
  "10 uA",
  "1 uA",
  "100 nA",
  "10 nA",
];

export const BANDWIDTH_OPTIONS: number[] = [1, 2, 3, 4, 5, 6, 7];

export function requiresEisTechnique(tech: ExperimentStep["technique"]): boolean {
  return tech === "PEIS" || tech === "GEIS" || tech === "ZIR" || tech === "MOTT_SCHOTTKY";
}

/**
 * Built-in 13 categorized classic electrochemistry experiment presets
 * (mirroring Rust `builtin_recipe_presets()`), available immediately on initial render
 * and in browser/test environments without waiting on IPC.
 */
export const DEFAULT_RECIPE_PRESETS: ExperimentSequence[] = [
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Open-Circuit Potential Rest (OCV)",
    description: "Monitor resting potential & drift stability prior to perturbation",
    preset_id: "ocv_rest",
    category: "basic",
    steps: [{ technique: "OCV", duration_s: 30, sample_interval_s: 0.5 }],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Supercapacitor Multi-Rate CV",
    description: "OCV rest followed by 10, 25, and 50 mV/s CV scans across 0.0–1.0 V",
    preset_id: "supercap_cv",
    category: "storage",
    steps: [
      { technique: "OCV", duration_s: 5, sample_interval_s: 0.5 },
      {
        technique: "CV",
        e_start_v: 0.0,
        e_vertex1_v: 1.0,
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.01,
        cycles: 2,
      },
      {
        technique: "CV",
        e_start_v: 0.0,
        e_vertex1_v: 1.0,
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.025,
        cycles: 2,
      },
      {
        technique: "CV",
        e_start_v: 0.0,
        e_vertex1_v: 1.0,
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.05,
        cycles: 2,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "ZIR → Multi-Rate CV",
    description: "Automatic ohmic-drop determination followed by iR-aware CV scans",
    preset_id: "zir_cv_chain",
    category: "basic",
    steps: [
      {
        technique: "ZIR",
        dc_potential_v: 0.0,
        amplitude_mv: 10.0,
        freq_hz: 100000.0,
        comp_level_pct: 85.0,
        average_n: 5,
      },
      {
        technique: "CV",
        e_start_v: 0.0,
        e_vertex1_v: 1.0,
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.01,
        cycles: 2,
      },
      {
        technique: "CV",
        e_start_v: 0.0,
        e_vertex1_v: 1.0,
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.05,
        cycles: 2,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Battery Galvanostatic Cycling (GCD)",
    description: "Constant-current charge/discharge cycling across 0.0–1.0 V",
    preset_id: "battery_gcd",
    category: "storage",
    steps: [
      { technique: "OCV", duration_s: 5, sample_interval_s: 0.5 },
      {
        technique: "GCD",
        current_a: 0.002,
        e_min_v: 0.0,
        e_max_v: 1.0,
        cycles: 5,
        rest_s: 1.0,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "OCV → Multi-Rate GCD (1x → 2x → 5x → 1x)",
    description: "Rate capability ladder returning to initial current to measure recovery %",
    preset_id: "battery_rate",
    category: "storage",
    steps: [
      { technique: "OCV", duration_s: 5, sample_interval_s: 0.5 },
      { technique: "GCD", current_a: 0.001, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
      { technique: "GCD", current_a: 0.002, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
      { technique: "GCD", current_a: 0.005, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
      { technique: "GCD", current_a: 0.001, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "PEIS → Modulo Bat Cycling → PEIS",
    description: "Before/after impedance diagnostic chain bracketing programmable long cycling",
    preset_id: "peis_mb_peis",
    category: "storage",
    steps: [
      {
        technique: "PEIS",
        dc_potential_v: 0.0,
        amplitude_mv: 10.0,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        points_per_decade: 8,
        vs_eoc: true,
      },
      {
        technique: "MODULO_BAT",
        segments: [
          { mode: "CC", value: 0.002, cutoff_v: 1.0, duration_s: 60 },
          { mode: "REST", value: 0.0, cutoff_v: null, duration_s: 5 },
          { mode: "CC", value: -0.002, cutoff_v: 0.0, duration_s: 60 },
        ],
        cycles: 50,
      },
      {
        technique: "PEIS",
        dc_potential_v: 0.0,
        amplitude_mv: 10.0,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        points_per_decade: 8,
        vs_eoc: true,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "OCV → GITT Diffusion Protocol",
    description: "Intermittent galvanostatic pulses with open-circuit relaxation for D_chem",
    preset_id: "ocv_gitt",
    category: "storage",
    steps: [
      { technique: "OCV", duration_s: 10, sample_interval_s: 1.0 },
      {
        technique: "GITT",
        current_a: 0.001,
        pulse_duration_s: 60,
        relax_duration_s: 180,
        e_min_v: 0.0,
        e_max_v: 1.0,
        cycles: 10,
        sample_interval_s: 1.0,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Standard PEIS (100 kHz → 0.1 Hz)",
    description: "OCV stabilization followed by potentiostatic EIS with 10 mV AC perturbation",
    preset_id: "standard_peis",
    category: "impedance",
    steps: [
      { technique: "OCV", duration_s: 5, sample_interval_s: 0.5 },
      {
        technique: "PEIS",
        dc_potential_v: 0.0,
        amplitude_mv: 10.0,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        points_per_decade: 8,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "OCV → Mott-Schottky Scan",
    description: "Multi-potential impedance sweep for flat-band potential & carrier density",
    preset_id: "ocv_mott_schottky",
    category: "impedance",
    steps: [
      { technique: "OCV", duration_s: 5, sample_interval_s: 0.5 },
      {
        technique: "MOTT_SCHOTTKY",
        e_start_v: -0.5,
        e_end_v: 0.5,
        step_count: 11,
        f_start_hz: 10000,
        f_end_hz: 100,
        amplitude_mv: 10.0,
        points_per_decade: 4,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "OCV → LSV → PEIS (Catalysis Suite)",
    description: "Complete HER/OER polarization sweep paired with EIS charge-transfer resistance",
    preset_id: "ocv_lsv_peis",
    category: "catalysis",
    steps: [
      { technique: "OCV", duration_s: 10, sample_interval_s: 0.5 },
      { technique: "LSV", e_start_v: 1.0, e_end_v: 1.8, scan_rate_v_s: 0.005 },
      {
        technique: "PEIS",
        dc_potential_v: 1.5,
        amplitude_mv: 10.0,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        points_per_decade: 8,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Electrocatalysis LSV (HER/OER)",
    description: "Slow linear sweep polarization (5 mV/s) for Tafel & overpotential evaluation",
    preset_id: "catalysis_lsv",
    category: "catalysis",
    steps: [{ technique: "LSV", e_start_v: 1.0, e_end_v: 1.8, scan_rate_v_s: 0.005 }],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "OCV → Tafel Corrosion Scan",
    description: "Stabilize open-circuit potential then sweep -250 mV to +250 mV vs Eoc",
    preset_id: "ocv_tafel",
    category: "catalysis",
    steps: [
      { technique: "OCV", duration_s: 15, sample_interval_s: 0.5 },
      {
        technique: "TAFEL",
        e_start_vs_ocv_v: -0.25,
        e_end_vs_ocv_v: 0.25,
        scan_rate_v_s: 0.001,
      },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Differential Pulse Voltammetry (DPV)",
    description: "High-sensitivity trace analytical pulse voltammetry",
    preset_id: "analytical_dpv",
    category: "catalysis",
    steps: [
      {
        technique: "DPV",
        e_start_v: -0.2,
        e_end_v: 0.6,
        pulse_height_mv: 50,
        pulse_width_ms: 50,
        step_height_mv: 5,
        step_time_ms: 200,
      },
    ],
    created_at_iso8601: "",
  },
];

export function createDefaultStep(technique: ExperimentStep["technique"]): ExperimentStep {
  switch (technique) {
    case "OCV":
      return { technique: "OCV", duration_s: 10, sample_interval_s: 0.5 };
    case "CV":
      return {
        technique: "CV",
        e_start_v: 0.0,
        e_vertex1_v: 1.0,
        e_vertex2_v: 0.0,
        e_end_v: 0.0,
        scan_rate_v_s: 0.05,
        cycles: 2,
        vs_eoc: false,
        reverse_scan: false,
      };
    case "LSV":
      return {
        technique: "LSV",
        e_start_v: 0.0,
        e_end_v: 1.2,
        scan_rate_v_s: 0.01,
        vs_eoc: false,
      };
    case "GCD":
      return {
        technique: "GCD",
        current_a: 0.002,
        e_min_v: 0.0,
        e_max_v: 1.0,
        cycles: 3,
        rest_s: 1.0,
      };
    case "PEIS":
      return {
        technique: "PEIS",
        dc_potential_v: 0.0,
        amplitude_mv: 10,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        points_per_decade: 8,
        vs_eoc: false,
      };
    case "GEIS":
      return {
        technique: "GEIS",
        dc_current_a: 0.0,
        amplitude_a: 0.001,
        f_start_hz: 100000,
        f_end_hz: 0.1,
        points_per_decade: 8,
      };
    case "CA":
      return {
        technique: "CA",
        e_step_v: 0.5,
        duration_s: 30,
        sample_interval_s: 0.2,
        e_step2_v: null,
        duration2_s: null,
      };
    case "CP":
      return {
        technique: "CP",
        current_a: 0.001,
        duration_s: 30,
        sample_interval_s: 0.2,
        e_min_v: -1.0,
        e_max_v: 2.0,
      };
    case "MODULO_BAT":
      return {
        technique: "MODULO_BAT",
        segments: [
          { mode: "CC", value: 0.002, cutoff_v: 1.0, duration_s: 60 },
          { mode: "REST", value: 0.0, cutoff_v: null, duration_s: 5 },
          { mode: "CC", value: -0.002, cutoff_v: 0.0, duration_s: 60 },
        ],
        cycles: 10,
      };
    case "GITT":
      return {
        technique: "GITT",
        current_a: 0.001,
        pulse_duration_s: 60,
        relax_duration_s: 180,
        e_min_v: 0.0,
        e_max_v: 1.0,
        cycles: 5,
        sample_interval_s: 1.0,
      };
    case "PITT":
      return {
        technique: "PITT",
        e_start_v: 0.0,
        e_end_v: 1.0,
        step_v: 0.1,
        step_duration_s: 120,
        i_cutoff_a: 0.0001,
        relax_duration_s: 60,
      };
    case "ZIR":
      return {
        technique: "ZIR",
        dc_potential_v: 0.0,
        amplitude_mv: 10.0,
        freq_hz: 100000.0,
        comp_level_pct: 85.0,
        average_n: 5,
      };
    case "MOTT_SCHOTTKY":
      return {
        technique: "MOTT_SCHOTTKY",
        e_start_v: -0.5,
        e_end_v: 0.5,
        step_count: 11,
        f_start_hz: 10000,
        f_end_hz: 100,
        amplitude_mv: 10.0,
        points_per_decade: 4,
      };
    case "DPV":
      return {
        technique: "DPV",
        e_start_v: -0.2,
        e_end_v: 0.6,
        pulse_height_mv: 50,
        pulse_width_ms: 50,
        step_height_mv: 5,
        step_time_ms: 200,
      };
    case "SWV":
      return {
        technique: "SWV",
        e_start_v: -0.2,
        e_end_v: 0.6,
        pulse_height_mv: 25,
        pulse_width_ms: 25,
        step_height_mv: 4,
      };
    case "TAFEL":
      return {
        technique: "TAFEL",
        e_start_vs_ocv_v: -0.25,
        e_end_vs_ocv_v: 0.25,
        scan_rate_v_s: 0.001,
      };
    case "WAIT":
      return { technique: "WAIT", duration_s: 10 };
    case "CUSTOM_MPS":
      return { technique: "CUSTOM_MPS", template_path: "", summary_techniques: [] };
  }
}

function estimateEisSweepSec(fStartHz: number, fEndHz: number, ptsPerDec: number): number {
  const fHi = Math.max(fStartHz, fEndHz, 1e-4);
  const fLo = Math.max(Math.min(fStartHz, fEndHz), 1e-4);
  const decades = Math.max(0.5, Math.abs(Math.log10(fHi / fLo)));
  const nPts = Math.max(2, Math.ceil(decades * Math.max(1, ptsPerDec)));
  let total = 0;
  for (let k = 0; k < nPts; k++) {
    const frac = k / Math.max(1, nPts - 1);
    const f = fHi * Math.pow(fLo / fHi, frac);
    total += Math.min(45, 3 / f) + 0.15;
  }
  return total;
}

export function estimateStepDurationSec(step: ExperimentStep): number {
  switch (step.technique) {
    case "OCV":
    case "WAIT":
      return Math.max(0, step.duration_s);
    case "CA":
      return Math.max(0, step.duration_s) + Math.max(0, step.duration2_s ?? 0);
    case "CP":
      return Math.max(0, step.duration_s);
    case "CV": {
      const sr = Math.max(Math.abs(step.scan_rate_v_s), 1e-6);
      const firstLeg =
        Math.abs(step.e_vertex1_v - step.e_start_v) +
        Math.abs(step.e_vertex2_v - step.e_vertex1_v) +
        Math.abs(step.e_end_v - step.e_vertex2_v);
      const loopLeg = 2 * Math.abs(step.e_vertex1_v - step.e_vertex2_v);
      return (firstLeg + Math.max(0, step.cycles - 1) * loopLeg) / sr;
    }
    case "LSV":
      return Math.abs(step.e_end_v - step.e_start_v) / Math.max(Math.abs(step.scan_rate_v_s), 1e-6);
    case "TAFEL":
      return (
        Math.abs(step.e_end_vs_ocv_v - step.e_start_vs_ocv_v) /
        Math.max(Math.abs(step.scan_rate_v_s), 1e-6)
      );
    case "GCD": {
      const span = Math.max(0.1, Math.min(4.0, Math.abs(step.e_max_v - step.e_min_v)));
      return Math.max(1, step.cycles) * (60 * Math.max(0.5, span) + Math.max(0, step.rest_s));
    }
    case "MODULO_BAT": {
      const oneCycle = step.segments.reduce((acc, seg) => acc + Math.max(0, seg.duration_s), 0);
      return oneCycle * Math.max(1, step.cycles);
    }
    case "GITT":
      return (
        (Math.max(0, step.pulse_duration_s) + Math.max(0, step.relax_duration_s)) *
        Math.max(1, step.cycles)
      );
    case "PITT": {
      const nSteps = Math.max(1, Math.ceil(Math.abs(step.e_end_v - step.e_start_v) / Math.max(Math.abs(step.step_v), 1e-3)));
      return nSteps * (Math.max(0, step.step_duration_s) + Math.max(0, step.relax_duration_s));
    }
    case "ZIR": {
      const period = 1 / Math.max(Math.abs(step.freq_hz), 1);
      return Math.max(1, step.average_n ?? 5) * Math.max(0.25, period * 5) + 0.5;
    }
    case "PEIS":
    case "GEIS":
      return estimateEisSweepSec(step.f_start_hz, step.f_end_hz, step.points_per_decade);
    case "MOTT_SCHOTTKY":
      return (
        estimateEisSweepSec(step.f_start_hz, step.f_end_hz, step.points_per_decade) *
        Math.max(1, step.step_count)
      );
    case "DPV": {
      const nSteps = Math.max(
        1,
        Math.ceil((Math.abs(step.e_end_v - step.e_start_v) * 1e3) / Math.max(Math.abs(step.step_height_mv), 0.1))
      );
      return nSteps * (Math.max(1, step.step_time_ms) * 1e-3);
    }
    case "SWV": {
      const nSteps = Math.max(
        1,
        Math.ceil((Math.abs(step.e_end_v - step.e_start_v) * 1e3) / Math.max(Math.abs(step.step_height_mv), 0.1))
      );
      return nSteps * (2 * Math.max(0.5, step.pulse_width_ms) * 1e-3);
    }
    case "CUSTOM_MPS":
      return 0;
  }
}

export function formatDurationHuman(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0 s";
  if (seconds < 60) return `${seconds.toFixed(0)} s`;
  if (seconds < 3600) {
    const m = Math.floor(seconds / 60);
    const s = Math.round(seconds % 60);
    return `${m}m ${s}s`;
  }
  const h = Math.floor(seconds / 3600);
  const m = Math.round((seconds % 3600) / 60);
  return `${h}h ${m}m`;
}

function stepPotentialBounds(step: ExperimentStep): [number, number] | null {
  switch (step.technique) {
    case "OCV":
    case "GEIS":
    case "WAIT":
    case "CUSTOM_MPS":
      return null;
    case "CV": {
      const vs = [step.e_start_v, step.e_vertex1_v, step.e_vertex2_v, step.e_end_v];
      return [Math.min(...vs), Math.max(...vs)];
    }
    case "LSV":
    case "PITT":
    case "MOTT_SCHOTTKY":
      return [Math.min(step.e_start_v, step.e_end_v), Math.max(step.e_start_v, step.e_end_v)];
    case "DPV":
    case "SWV": {
      const ph = Math.abs(step.pulse_height_mv) * 1e-3;
      return [
        Math.min(step.e_start_v, step.e_end_v) - ph,
        Math.max(step.e_start_v, step.e_end_v) + ph,
      ];
    }
    case "TAFEL":
      return [
        Math.min(step.e_start_vs_ocv_v, step.e_end_vs_ocv_v),
        Math.max(step.e_start_vs_ocv_v, step.e_end_vs_ocv_v),
      ];
    case "GCD":
    case "GITT":
      return [Math.min(step.e_min_v, step.e_max_v), Math.max(step.e_min_v, step.e_max_v)];
    case "PEIS":
    case "ZIR": {
      const ampV = Math.abs(step.amplitude_mv) * 1e-3;
      return [step.dc_potential_v - ampV, step.dc_potential_v + ampV];
    }
    case "CA": {
      const e2 = step.e_step2_v ?? step.e_step_v;
      return [Math.min(step.e_step_v, e2), Math.max(step.e_step_v, e2)];
    }
    case "CP":
      if (step.e_min_v != null && step.e_max_v != null) {
        return [Math.min(step.e_min_v, step.e_max_v), Math.max(step.e_min_v, step.e_max_v)];
      }
      return null;
    case "MODULO_BAT": {
      let lo = Infinity;
      let hi = -Infinity;
      for (const seg of step.segments) {
        if (seg.mode.toUpperCase() === "CV") {
          lo = Math.min(lo, seg.value);
          hi = Math.max(hi, seg.value);
        }
        if (seg.cutoff_v != null) {
          lo = Math.min(lo, seg.cutoff_v);
          hi = Math.max(hi, seg.cutoff_v);
        }
      }
      return Number.isFinite(lo) && Number.isFinite(hi) ? [lo, hi] : null;
    }
  }
}

function stepPeakCurrentA(step: ExperimentStep): number | null {
  switch (step.technique) {
    case "GCD":
    case "CP":
    case "GITT":
      return Math.abs(step.current_a);
    case "PITT":
      return Math.abs(step.i_cutoff_a);
    case "GEIS":
      return Math.abs(step.dc_current_a) + Math.abs(step.amplitude_a);
    case "MODULO_BAT": {
      let peak: number | null = null;
      for (const seg of step.segments) {
        if (seg.mode.toUpperCase() === "CC") {
          const v = Math.abs(seg.value);
          peak = peak === null ? v : Math.max(peak, v);
        }
      }
      return peak;
    }
    default:
      return null;
  }
}

/**
 * Pure client-side mirror of Rust `SafetyInterlock::preflight_check` for instant zero-latency
 * green/red safety lamp feedback while editing steps (Rust still strictly enforces on dispatch).
 */
export function evaluateClientSafetyPreflight(
  channel: ChannelCapabilities | null,
  sequence: ExperimentSequence,
  estopLatched: boolean,
  options?: { allowEisOverride?: boolean }
): SafetyCheckReport {
  const est = sequence.steps.reduce((acc, s) => acc + estimateStepDurationSec(s), 0);
  const violations: SafetyViolation[] = [];
  const allowEisOverride = Boolean(options?.allowEisOverride);

  if (estopLatched) {
    violations.push({
      step_index: null,
      code: "instErr.ESTOP_ACTIVE",
      detail: "",
    });
  }

  if (!channel) {
    violations.push({
      step_index: null,
      code: "instErr.CONNECT_FIRST",
      detail: "",
    });
    return { ok: false, estimated_duration_s: est, violations };
  }

  if (channel.state === "Disconnected") {
    violations.push({ step_index: null, code: "instErr.CONNECT_FIRST", detail: channel.label });
  } else if (channel.state === "Running" || channel.state === "Armed") {
    violations.push({ step_index: null, code: "instErr.CHANNEL_BUSY", detail: channel.label });
  } else if (channel.state === "Fault") {
    violations.push({ step_index: null, code: "instErr.CHANNEL_FAULT", detail: channel.label });
  }

  if (sequence.steps.length === 0) {
    violations.push({ step_index: null, code: "instErr.EMPTY_SEQUENCE", detail: "" });
  }

  sequence.steps.forEach((step, idx) => {
    if (step.technique === "CUSTOM_MPS") {
      if (!step.template_path || !step.template_path.toLowerCase().endsWith(".mps")) {
        violations.push({
          step_index: idx,
          code: "instErr.MPS_TEMPLATE_INVALID",
          detail: `Step ${idx + 1}: select a valid .mps file`,
        });
      }
      return;
    }

    if (requiresEisTechnique(step.technique) && !channel.has_eis && !allowEisOverride) {
      violations.push({
        step_index: idx,
        code: "instErr.SAFETY_EIS_UNSUPPORTED",
        detail: `${channel.label} (${step.technique})`,
      });
    }

    const adv = step.advanced;
    const effEMin =
      adv?.e_safety_min_v != null
        ? Math.max(channel.e_min_v, adv.e_safety_min_v)
        : channel.e_min_v;
    const effEMax =
      adv?.e_safety_max_v != null
        ? Math.min(channel.e_max_v, adv.e_safety_max_v)
        : channel.e_max_v;
    const effIMax =
      adv?.i_safety_max_a != null
        ? Math.min(channel.i_max_a, Math.abs(adv.i_safety_max_a))
        : channel.i_max_a;

    const bounds = stepPotentialBounds(step);
    if (bounds && (bounds[0] < effEMin - 1e-9 || bounds[1] > effEMax + 1e-9)) {
      violations.push({
        step_index: idx,
        code: "instErr.SAFETY_VOLTAGE_LIMIT",
        detail: `Step ${idx + 1} [${bounds[0].toFixed(2)}, ${bounds[1].toFixed(2)}] V > [${effEMin.toFixed(1)}, ${effEMax.toFixed(1)}] V`,
      });
    }

    const peakI = stepPeakCurrentA(step);
    if (peakI !== null && peakI > effIMax + 1e-12) {
      violations.push({
        step_index: idx,
        code: "instErr.SAFETY_CURRENT_LIMIT",
        detail: `Step ${idx + 1} ${peakI.toFixed(4)} A > ${effIMax.toFixed(4)} A`,
      });
    }
  });

  return { ok: violations.length === 0, estimated_duration_s: est, violations };
}
