export type ThemeMode = "pure-black" | "pure-white" | "hybrid" | "custom";

export interface ThemeTokens {
  bg: string;
  surface: string;
  surfaceElevated: string;
  border: string;
  text: string;
  textMuted: string;
  accent: string;
  accentFg: string;
  plotBg: string;
  plotText: string;
  plotAxis: string;
  plotGrid: string;
  palette: string[];
}

export const THEME_PRESETS: Record<Exclude<ThemeMode, "custom">, ThemeTokens> = {
  "pure-black": {
    bg: "#000000",
    surface: "#0D0D0D",
    surfaceElevated: "#161616",
    border: "#262626",
    text: "#F5F7FA",
    textMuted: "#9BA3AF",
    accent: "#38BDF8",
    accentFg: "#000000",
    plotBg: "#000000",
    plotText: "#E5E7EB",
    plotAxis: "#94A3B8",
    plotGrid: "#1F2937",
    palette: ["#38BDF8", "#F472B6", "#34D399", "#FBBF24", "#A78BFA", "#FB7185"],
  },
  "pure-white": {
    bg: "#FFFFFF",
    surface: "#F7F8FA",
    surfaceElevated: "#FFFFFF",
    border: "#E2E8F0",
    text: "#0F172A",
    textMuted: "#475569",
    accent: "#1F57A4",
    accentFg: "#FFFFFF",
    plotBg: "#FFFFFF",
    plotText: "#111827",
    plotAxis: "#1E293B",
    plotGrid: "#E2E8F0",
    palette: ["#1F57A4", "#C0262D", "#0D9488", "#D97706", "#6D28D9", "#059669"],
  },
  hybrid: {
    bg: "#090B0F",
    surface: "#11141B",
    surfaceElevated: "#191E28",
    border: "#272E3D",
    text: "#F1F5F9",
    textMuted: "#94A3B8",
    accent: "#38BDF8",
    accentFg: "#090B0F",
    plotBg: "#FFFFFF",
    plotText: "#111827",
    plotAxis: "#0F172A",
    plotGrid: "#E2E8F0",
    palette: ["#1F57A4", "#DC2626", "#0D9488", "#D97706", "#7C3AED", "#059669"],
  },
};

export const DEFAULT_CUSTOM_TOKENS: ThemeTokens = {
  ...THEME_PRESETS.hybrid,
  accent: "#10B981",
};

export function isValidHexColor(c: string): boolean {
  return /^#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})$/.test(c.trim());
}

export function applyThemeTokensToDocument(
  mode: ThemeMode,
  tokens: ThemeTokens,
  doc: Document = document
): void {
  const root = doc.documentElement;
  root.setAttribute("data-theme", mode);
  root.style.setProperty("--ec-bg", tokens.bg);
  root.style.setProperty("--ec-surface", tokens.surface);
  root.style.setProperty("--ec-surface-elevated", tokens.surfaceElevated);
  root.style.setProperty("--ec-border", tokens.border);
  root.style.setProperty("--ec-text", tokens.text);
  root.style.setProperty("--ec-text-muted", tokens.textMuted);
  root.style.setProperty("--ec-accent", tokens.accent);
  root.style.setProperty("--ec-accent-fg", tokens.accentFg);
  root.style.setProperty("--ec-plot-bg", tokens.plotBg);
  root.style.setProperty("--ec-plot-text", tokens.plotText);
  root.style.setProperty("--ec-plot-axis", tokens.plotAxis);
  root.style.setProperty("--ec-plot-grid", tokens.plotGrid);
  tokens.palette.forEach((hex, idx) => {
    root.style.setProperty(`--ec-trace-${idx}`, hex);
  });
}
