import React, { createContext, useContext, useEffect, useMemo, useState } from "react";
import {
  applyThemeTokensToDocument,
  DEFAULT_CUSTOM_TOKENS,
  isValidHexColor,
  THEME_PRESETS,
  type ThemeMode,
  type ThemeTokens,
} from "./presets";

interface ThemeContextValue {
  mode: ThemeMode;
  tokens: ThemeTokens;
  customTokens: ThemeTokens;
  hybridPlotInverted: boolean;
  setMode: (mode: ThemeMode) => void;
  setCustomTokens: (tokens: ThemeTokens) => void;
  toggleHybridCanvasInvert: () => void;
  exportCustomPresetJson: () => string;
  importCustomPresetJson: (raw: string) => boolean;
}

const ThemeContext = createContext<ThemeContextValue>({
  mode: "hybrid",
  tokens: THEME_PRESETS.hybrid,
  customTokens: DEFAULT_CUSTOM_TOKENS,
  hybridPlotInverted: false,
  setMode: () => {},
  setCustomTokens: () => {},
  toggleHybridCanvasInvert: () => {},
  exportCustomPresetJson: () => "{}",
  importCustomPresetJson: () => false,
});

export function resolveThemeTokens(
  mode: ThemeMode,
  customTokens: ThemeTokens,
  hybridPlotInverted: boolean
): ThemeTokens {
  if (mode === "custom") {
    return customTokens;
  }
  const base = THEME_PRESETS[mode];
  if (mode === "hybrid" && hybridPlotInverted) {
    return {
      ...base,
      plotBg: "#000000",
      plotText: "#F1F5F9",
      plotAxis: "#94A3B8",
      plotGrid: "#1E293B",
      palette: THEME_PRESETS["pure-black"].palette,
    };
  }
  return base;
}

export const ThemeProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [mode, setModeState] = useState<ThemeMode>(() => {
    try {
      const saved = localStorage.getItem("electrochem.theme.mode") as ThemeMode | null;
      if (saved === "pure-black" || saved === "pure-white" || saved === "hybrid" || saved === "custom") {
        return saved;
      }
    } catch {
      // ignore
    }
    return "hybrid";
  });

  const [customTokens, setCustomTokensState] = useState<ThemeTokens>(() => {
    try {
      const raw = localStorage.getItem("electrochem.theme.custom");
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<ThemeTokens>;
        if (parsed.bg && isValidHexColor(parsed.bg)) {
          return { ...DEFAULT_CUSTOM_TOKENS, ...parsed };
        }
      }
    } catch {
      // ignore
    }
    return DEFAULT_CUSTOM_TOKENS;
  });

  const [hybridPlotInverted, setHybridPlotInverted] = useState(false);

  const tokens = useMemo(
    () => resolveThemeTokens(mode, customTokens, hybridPlotInverted),
    [mode, customTokens, hybridPlotInverted]
  );

  useEffect(() => {
    if (typeof document !== "undefined") {
      applyThemeTokensToDocument(mode, tokens, document);
    }
  }, [mode, tokens]);

  const setMode = (next: ThemeMode) => {
    setModeState(next);
    try {
      localStorage.setItem("electrochem.theme.mode", next);
    } catch {
      // ignore
    }
  };

  const setCustomTokens = (next: ThemeTokens) => {
    setCustomTokensState(next);
    try {
      localStorage.setItem("electrochem.theme.custom", JSON.stringify(next));
    } catch {
      // ignore
    }
  };

  const toggleHybridCanvasInvert = () => {
    setHybridPlotInverted((prev) => !prev);
  };

  const exportCustomPresetJson = (): string =>
    JSON.stringify({ mode: "custom", tokens: customTokens }, null, 2);

  const importCustomPresetJson = (raw: string): boolean => {
    try {
      const parsed = JSON.parse(raw) as { tokens?: Partial<ThemeTokens> } & Partial<ThemeTokens>;
      const candidate = parsed.tokens ?? parsed;
      const merged: ThemeTokens = {
        ...DEFAULT_CUSTOM_TOKENS,
        ...candidate,
        palette: Array.isArray(candidate.palette) && candidate.palette.length >= 3
          ? candidate.palette.filter(isValidHexColor)
          : DEFAULT_CUSTOM_TOKENS.palette,
      };
      if (
        isValidHexColor(merged.bg) &&
        isValidHexColor(merged.surface) &&
        isValidHexColor(merged.accent) &&
        isValidHexColor(merged.text) &&
        isValidHexColor(merged.plotBg) &&
        isValidHexColor(merged.plotGrid)
      ) {
        setCustomTokens(merged);
        setMode("custom");
        return true;
      }
      return false;
    } catch {
      return false;
    }
  };

  return (
    <ThemeContext.Provider
      value={{
        mode,
        tokens,
        customTokens,
        hybridPlotInverted,
        setMode,
        setCustomTokens,
        toggleHybridCanvasInvert,
        exportCustomPresetJson,
        importCustomPresetJson,
      }}
    >
      {children}
    </ThemeContext.Provider>
  );
};

export function useTheme(): ThemeContextValue {
  return useContext(ThemeContext);
}

export { THEME_PRESETS, DEFAULT_CUSTOM_TOKENS, applyThemeTokensToDocument, isValidHexColor };
export type { ThemeMode, ThemeTokens };
