import type { DisplayUnitPrefs, PhysicalMetadata } from "../types/electrochem";
import type { TranslationKey } from "../i18n/locales/en-US";

export const DEFAULT_DISPLAY_UNITS: DisplayUnitPrefs = {
  current_unit: "mA",
  potential_unit: "V",
  scan_rate_unit: "mV/s",
  capacity_unit: "mAh/g",
  capacitance_unit: "F/g",
  time_unit: "s",
};

export type ColumnPhysicalKind =
  | "time"
  | "potential"
  | "counter_potential"
  | "current"
  | "charge"
  | "frequency"
  | "z_re"
  | "z_im"
  | "neg_z_im"
  | "r_we"
  | "temperature"
  | "generic";

export function classifyColumn(col: string): ColumnPhysicalKind {
  switch (col) {
    case "time_s":
      return "time";
    case "e_we_v":
      return "potential";
    case "e_ce_v":
      return "counter_potential";
    case "current_a":
      return "current";
    case "charge_c":
      return "charge";
    case "freq_hz":
      return "frequency";
    case "z_re_ohm":
      return "z_re";
    case "z_im_ohm":
      return "z_im";
    case "neg_z_im_ohm":
      return "neg_z_im";
    case "r_we_ohm":
      return "r_we";
    case "temp_k":
      return "temperature";
    default:
      return "generic";
  }
}

export function getColumnUnitSymbol(col: string, units: DisplayUnitPrefs): string {
  switch (classifyColumn(col)) {
    case "time":
      return units.time_unit;
    case "potential":
    case "counter_potential":
      return units.potential_unit;
    case "current":
      return units.current_unit === "uA"
        ? "µA"
        : units.current_unit === "mA/cm2"
        ? "mA/cm²"
        : units.current_unit;
    case "charge":
      return "mAh";
    case "frequency":
      return "Hz";
    case "z_re":
    case "z_im":
    case "neg_z_im":
    case "r_we":
      return "Ω";
    case "temperature":
      return "K";
    default:
      return "";
  }
}

export function getColumnDisplayLabel(
  col: string,
  units: DisplayUnitPrefs,
  t: (k: TranslationKey) => string
): string {
  const unit = getColumnUnitSymbol(col, units);
  const kind = classifyColumn(col);
  const nameMap: Record<ColumnPhysicalKind, TranslationKey | null> = {
    time: "axis.time",
    potential: "axis.potential",
    counter_potential: "axis.counterPotential",
    current: "axis.current",
    charge: "axis.charge",
    frequency: "axis.frequency",
    z_re: "axis.zRe",
    z_im: "axis.zIm",
    neg_z_im: "axis.negZIm",
    r_we: "axis.rWe",
    temperature: "axis.temperature",
    generic: null,
  };
  const key = nameMap[kind];
  const baseName = key ? t(key) : col;
  return unit ? `${baseName} (${unit})` : baseName;
}

export function getSiToDisplayScale(
  col: string,
  units: DisplayUnitPrefs,
  meta?: PhysicalMetadata | null
): number {
  switch (classifyColumn(col)) {
    case "time":
      if (units.time_unit === "min") return 1 / 60;
      if (units.time_unit === "h") return 1 / 3600;
      return 1;
    case "potential":
    case "counter_potential":
      return units.potential_unit === "mV" ? 1e3 : 1;
    case "current": {
      switch (units.current_unit) {
        case "A":
          return 1;
        case "mA":
          return 1e3;
        case "uA":
          return 1e6;
        case "nA":
          return 1e9;
        case "mA/cm2":
          return 1e3 / Math.max(meta?.electrode_area_cm2 ?? 1.0, 1e-9);
        case "A/g":
          return 1 / Math.max(meta?.active_mass_g ?? 1e-3, 1e-12);
      }
      return 1e3;
    }
    case "charge":
      // C -> mAh (1 mAh = 3.6 C)
      return 1 / 3.6;
    default:
      return 1;
  }
}

export function convertSiArrayToDisplay(
  col: string,
  values: number[],
  units: DisplayUnitPrefs,
  meta?: PhysicalMetadata | null
): number[] {
  const scale = getSiToDisplayScale(col, units, meta);
  if (scale === 1) return values;
  return values.map((v) => (Number.isFinite(v) ? v * scale : v));
}

export function convertDisplayValueToSi(
  col: string,
  value: number,
  units: DisplayUnitPrefs,
  meta?: PhysicalMetadata | null
): number {
  const scale = getSiToDisplayScale(col, units, meta);
  return scale !== 0 ? value / scale : value;
}

export function convertSiValueToDisplay(
  col: string,
  value: number,
  units: DisplayUnitPrefs,
  meta?: PhysicalMetadata | null
): number {
  return value * getSiToDisplayScale(col, units, meta);
}
