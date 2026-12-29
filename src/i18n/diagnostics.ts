import type { Diagnostic } from "../types/electrochem";
import type { TranslationDict, TranslationKey } from "./index";

export const ALL_DIAGNOSTIC_CODES = [
  "diag.LINKK_VALID",
  "diag.LINKK_VIOLATION",
  "diag.EIS_FIT_HIGH_RESIDUAL",
  "diag.EIS_CIRCUIT_RECOMMENDED",
  "diag.DRT_PEAKS_DETECTED",
  "diag.DRT_INDUCTIVE_FILTERED",
  "diag.DRT_BOUNDARY_ARTIFACTS",
  "diag.MOTT_SCHOTTKY_FIT",
  "diag.GCD_VOLTAGE_FALLBACK",
  "diag.GCD_CE_OVER_105",
  "diag.GCD_LOW_RETENTION",
  "diag.DUNN_LOW_R2_POLARIZATION",
  "diag.DUNN_OVER_100_PCT",
  "diag.KINETIC_MODEL_RECOMMENDATION",
  "diag.CV_B_VALUE_OUT_OF_RANGE",
  "diag.CV_RANDLES_LOW_R2",
  "diag.LAVIRON_DELTA_EP_BELOW_200MV",
  "diag.LAVIRON_ALPHA_OUT_OF_RANGE",
  "diag.NICHOLSON_REVERSIBLE_LIMIT",
  "diag.TRASATTI_NONPOSITIVE_INTERCEPT",
  "diag.LSV_IR_COMPENSATED",
  "diag.TAFEL_LOW_R2",
  "diag.GITT_SUMMARY",
  "diag.PITT_DECAY",
  "diag.OCV_DRIFT_HIGH",
  "diag.PARAM_INFERRED_FROM_SIGNAL",
  "diag.PARAM_HEADER_MISMATCH",
  "diag.CHAIN_OHMIC_GROWTH",
  "diag.CHAIN_INTERFACIAL_DEGRADATION",
  "diag.CHAIN_STABLE_INTERFACE",
  "diag.CHAIN_RS_PROPAGATED",
] as const;

export const ALL_INSTRUMENT_ERROR_CODES = [
  "instErr.SDK_WINDOWS_ONLY",
  "instErr.SDK_NOT_FOUND",
  "instErr.CONNECT_FIRST",
  "instErr.NO_ACTIVE_MODE",
  "instErr.MISSING_NOX_PROCEDURE",
  "instErr.MISSING_HARDWARE_SETUP",
  "instErr.SDK_LOAD_FAILED",
  "instErr.WORKER_SPAWN_FAILED",
  "instErr.WORKER_EXIT_ERROR",
  "instErr.WATCH_DIR_INVALID",
  "instErr.ESTOP_ACTIVE",
  "instErr.CHANNEL_BUSY",
  "instErr.CHANNEL_FAULT",
  "instErr.CHANNEL_NOT_FOUND",
  "instErr.EMPTY_SEQUENCE",
  "instErr.INVALID_STEP_PARAM",
  "instErr.SAFETY_VOLTAGE_LIMIT",
  "instErr.SAFETY_CURRENT_LIMIT",
  "instErr.SAFETY_EIS_UNSUPPORTED",
  "instErr.OLECOM_WINDOWS_ONLY",
  "instErr.OLECOM_ECLAB_NOT_FOUND",
  "instErr.OLECOM_UNAVAILABLE",
  "instErr.OLECOM_NOT_REGISTERED",
  "instErr.OLECOM_ECLAB_NOT_RUNNING",
  "instErr.OLECOM_NO_CHANNELS",
  "instErr.OLECOM_INVALID_EXE_PATH",
  "instErr.OLECOM_UAC_CANCELLED",
  "instErr.OLECOM_REGISTER_FAILED",
  "instErr.OLECOM_REGISTER_OK",
  "instErr.OLECOM_UNREGISTER_OK",
  "instErr.ECLIB_WINDOWS_ONLY",
  "instErr.ECLIB_DLL_NOT_FOUND",
  "instErr.ECLIB_LOAD_FAILED",
  "instErr.ECLIB_CONNECT_FAILED",
  "instErr.ECLIB_NO_CHANNELS",
  "instErr.MPS_WRITE_FAILED",
  "instErr.PLUGIN_NOT_FOUND",
  "instErr.PLUGIN_SPAWN_FAILED",
  "instErr.PLUGIN_RPC_ERROR",
  "instErr.EXPLORER_UNSUPPORTED_IOS",
] as const;

export type DiagnosticCode = (typeof ALL_DIAGNOSTIC_CODES)[number];

export interface FormattedDiagnostic {
  message: string;
  actionHint: string | null;
  localized: boolean;
}

function formatParamValue(key: string, val: unknown, dict: TranslationDict): string {
  if (val === null || val === undefined) return "";
  if (typeof val === "boolean") return val ? "true" : "false";
  if (typeof val === "string") {
    if (key === "param") {
      const pk = `diag.param.${val}` as TranslationKey;
      if (pk in dict) return dict[pk];
    }
    if (key === "semicon_type") {
      const sk = `diag.semicon.${val}` as TranslationKey;
      if (sk in dict) return dict[sk];
    }
    return val;
  }
  if (typeof val === "number") {
    if (!Number.isFinite(val)) return String(val);
    if (Number.isInteger(val) && Math.abs(val) < 1e7) {
      return String(val);
    }
    if (
      key.includes("carrier") ||
      key.includes("_d") ||
      key === "d_chem" ||
      (Math.abs(val) > 0 && (Math.abs(val) < 1e-3 || Math.abs(val) >= 1e5))
    ) {
      return val.toExponential(2);
    }
    if (key === "r2" || key === "mean_r2") return val.toFixed(4);
    if (key.includes("alpha") || key === "avg_b" || key === "b") return val.toFixed(3);
    if (key.includes("rms") || key.includes("pct") || key.includes("res")) return val.toFixed(2);
    if (key.includes("mv") || key.includes("slope")) return val.toFixed(2);
    if (key.includes("ohm") || key === "e_fb") return val.toFixed(3);
    return val.toFixed(2);
  }
  return String(val);
}

function interpolate(
  template: string,
  params: Record<string, unknown> | undefined,
  dict: TranslationDict
): string {
  if (!params) return template;
  return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (_m, k: string) => {
    if (k in params) {
      return formatParamValue(k, params[k], dict);
    }
    return `{${k}}`;
  });
}

/**
 * Resolve any backend `Diagnostic` (`code` + `params`) into localized message + action hint.
 * Accepts both canonical `diag.<CODE>` and legacy `<CODE>` strings; falls back to `diag.message`
 * only if a completely unknown diagnostic code arrives.
 */
export function formatDiagnostic(
  diag: Diagnostic,
  dict: TranslationDict
): FormattedDiagnostic {
  const normalizedCode = diag.code.startsWith("diag.") ? diag.code : `diag.${diag.code}`;
  const msgKey = `${normalizedCode}.msg` as TranslationKey;
  const hintKey = `${normalizedCode}.hint` as TranslationKey;

  if (msgKey in dict) {
    const message = interpolate(dict[msgKey], diag.params, dict);
    const actionHint = hintKey in dict ? interpolate(dict[hintKey], diag.params, dict) : null;
    return { message, actionHint, localized: true };
  }
  return {
    message: diag.message,
    actionHint: null,
    localized: false,
  };
}

/**
 * Translate canonical instrument / watch-folder error codes returned by Rust (`instErr.<CODE>` or `instErr.<CODE>|<detail>`)
 * into the active UI locale.
 */
export function formatInstrumentError(raw: string, dict: TranslationDict): string {
  const cleaned = raw.trim().replace(/^Error:\s*/i, "");
  const sepIdx = cleaned.indexOf("|");
  const code = (sepIdx >= 0 ? cleaned.slice(0, sepIdx) : cleaned).trim();
  const detail = sepIdx >= 0 ? cleaned.slice(sepIdx + 1).trim() : "";

  if (code.startsWith("instErr.") && code in dict) {
    const base = dict[code as TranslationKey];
    return detail ? `${base} (${detail})` : base;
  }
  return cleaned;
}
