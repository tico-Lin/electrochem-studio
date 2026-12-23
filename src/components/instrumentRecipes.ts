import type {
  ChannelCapabilities,
  ExperimentSequence,
  ExperimentStep,
  SafetyCheckReport,
  SafetyViolation,
} from "../types/electrochem";

export const RECIPE_SCHEMA_VERSION = "1.5.0";

/**
 * Built-in 6 classic electrochemistry experiment presets (mirroring Rust `builtin_recipe_presets()`),
 * available immediately on initial render and in browser/test environments without waiting on IPC.
 */
export const DEFAULT_RECIPE_PRESETS: ExperimentSequence[] = [
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Supercapacitor Multi-Rate CV",
    description: "OCV rest followed by 10, 25, and 50 mV/s CV scans across 0.0–1.0 V",
    preset_id: "supercap_cv",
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
    name: "Battery Galvanostatic Cycling (GCD)",
    description: "Constant-current charge/discharge cycling across 0.0–1.0 V",
    preset_id: "battery_gcd",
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
    name: "Battery Rate Capability (1x → 2x → 5x → 1x)",
    description: "Sequential multi-rate GCD test returning to initial current to measure recovery %",
    preset_id: "battery_rate",
    steps: [
      { technique: "GCD", current_a: 0.001, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
      { technique: "GCD", current_a: 0.002, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
      { technique: "GCD", current_a: 0.005, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
      { technique: "GCD", current_a: 0.001, e_min_v: 0.0, e_max_v: 1.0, cycles: 3, rest_s: 1.0 },
    ],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Standard PEIS (100 kHz → 0.1 Hz)",
    description: "OCV stabilization followed by potentiostatic EIS with 10 mV AC perturbation",
    preset_id: "standard_peis",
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
    name: "Electrocatalysis LSV (HER/OER)",
    description: "Slow linear sweep polarization (5 mV/s) for Tafel & overpotential evaluation",
    preset_id: "catalysis_lsv",
    steps: [{ technique: "LSV", e_start_v: 1.0, e_end_v: 1.8, scan_rate_v_s: 0.005 }],
    created_at_iso8601: "",
  },
  {
    schema_version: RECIPE_SCHEMA_VERSION,
    name: "Open-Circuit Potential Rest (OCV)",
    description: "Monitor resting potential & drift stability prior to perturbation",
    preset_id: "ocv_rest",
    steps: [{ technique: "OCV", duration_s: 30, sample_interval_s: 0.5 }],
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
      };
    case "LSV":
      return { technique: "LSV", e_start_v: 0.0, e_end_v: 1.2, scan_rate_v_s: 0.01 };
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
  }
}

export function estimateStepDurationSec(step: ExperimentStep): number {
  switch (step.technique) {
    case "OCV":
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
    case "GCD": {
      const span = Math.max(0.1, Math.min(4.0, Math.abs(step.e_max_v - step.e_min_v)));
      return Math.max(1, step.cycles) * (60 * Math.max(0.5, span) + Math.max(0, step.rest_s));
    }
    case "PEIS":
    case "GEIS": {
      const fHi = Math.max(step.f_start_hz, step.f_end_hz, 1e-4);
      const fLo = Math.max(Math.min(step.f_start_hz, step.f_end_hz), 1e-4);
      const decades = Math.max(0.5, Math.abs(Math.log10(fHi / fLo)));
      const nPts = Math.max(2, Math.ceil(decades * Math.max(1, step.points_per_decade)));
      let total = 0;
      for (let k = 0; k < nPts; k++) {
        const frac = k / Math.max(1, nPts - 1);
        const f = fHi * Math.pow(fLo / fHi, frac);
        total += Math.min(45, 3 / f) + 0.15;
      }
      return total;
    }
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

/**
 * Pure client-side mirror of Rust `SafetyInterlock::preflight_check` for instant zero-latency
 * green/red safety lamp feedback while editing steps (Rust still strictly enforces on dispatch).
 */
export function evaluateClientSafetyPreflight(
  channel: ChannelCapabilities | null,
  sequence: ExperimentSequence,
  estopLatched: boolean
): SafetyCheckReport {
  const est = sequence.steps.reduce((acc, s) => acc + estimateStepDurationSec(s), 0);
  const violations: SafetyViolation[] = [];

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
    const requiresEis = step.technique === "PEIS" || step.technique === "GEIS";
    if (requiresEis && !channel.has_eis) {
      violations.push({
        step_index: idx,
        code: "instErr.SAFETY_EIS_UNSUPPORTED",
        detail: `${channel.label} (${step.technique})`,
      });
    }

    let bounds: [number, number] | null = null;
    if (step.technique === "CV") {
      const vs = [step.e_start_v, step.e_vertex1_v, step.e_vertex2_v, step.e_end_v];
      bounds = [Math.min(...vs), Math.max(...vs)];
    } else if (step.technique === "LSV") {
      bounds = [Math.min(step.e_start_v, step.e_end_v), Math.max(step.e_start_v, step.e_end_v)];
    } else if (step.technique === "GCD") {
      bounds = [Math.min(step.e_min_v, step.e_max_v), Math.max(step.e_min_v, step.e_max_v)];
    } else if (step.technique === "PEIS") {
      const ampV = Math.abs(step.amplitude_mv) * 1e-3;
      bounds = [step.dc_potential_v - ampV, step.dc_potential_v + ampV];
    }

    if (
      bounds &&
      (bounds[0] < channel.e_min_v - 1e-9 || bounds[1] > channel.e_max_v + 1e-9)
    ) {
      violations.push({
        step_index: idx,
        code: "instErr.SAFETY_VOLTAGE_LIMIT",
        detail: `Step ${idx + 1} [${bounds[0].toFixed(2)}, ${bounds[1].toFixed(2)}] V > [${channel.e_min_v.toFixed(1)}, ${channel.e_max_v.toFixed(1)}] V`,
      });
    }

    const peakI =
      step.technique === "GCD"
        ? Math.abs(step.current_a)
        : step.technique === "GEIS"
        ? Math.abs(step.dc_current_a) + Math.abs(step.amplitude_a)
        : null;
    if (peakI !== null && peakI > channel.i_max_a + 1e-12) {
      violations.push({
        step_index: idx,
        code: "instErr.SAFETY_CURRENT_LIMIT",
        detail: `Step ${idx + 1} ${peakI.toFixed(4)} A > ${channel.i_max_a.toFixed(4)} A`,
      });
    }
  });

  return { ok: violations.length === 0, estimated_duration_s: est, violations };
}
