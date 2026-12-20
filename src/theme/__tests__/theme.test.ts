import { describe, expect, it } from "vitest";
import {
  applyThemeTokensToDocument,
  DEFAULT_CUSTOM_TOKENS,
  isValidHexColor,
  resolveThemeTokens,
  THEME_PRESETS,
  type ThemeMode,
} from "../index";

describe("4-mode theme system token validation and switching", () => {
  const modes: ThemeMode[] = ["pure-black", "pure-white", "hybrid", "custom"];

  it("defines valid OLED pure-black, publication pure-white, hybrid, and custom tokens", () => {
    expect(THEME_PRESETS["pure-black"].bg).toBe("#000000");
    expect(THEME_PRESETS["pure-black"].plotBg).toBe("#000000");
    expect(THEME_PRESETS["pure-white"].bg).toBe("#FFFFFF");
    expect(THEME_PRESETS["pure-white"].plotBg).toBe("#FFFFFF");
    expect(THEME_PRESETS.hybrid.bg).not.toBe("#FFFFFF");
    expect(THEME_PRESETS.hybrid.plotBg).toBe("#FFFFFF");
  });

  for (const mode of modes) {
    it(`applies valid CSS custom properties cleanly for mode '${mode}'`, () => {
      const tokens = resolveThemeTokens(mode, DEFAULT_CUSTOM_TOKENS, false);
      expect(isValidHexColor(tokens.bg)).toBe(true);
      expect(isValidHexColor(tokens.surface)).toBe(true);
      expect(isValidHexColor(tokens.accent)).toBe(true);
      expect(isValidHexColor(tokens.text)).toBe(true);
      expect(isValidHexColor(tokens.plotBg)).toBe(true);
      expect(isValidHexColor(tokens.plotGrid)).toBe(true);
      expect(tokens.palette.length).toBeGreaterThanOrEqual(6);
      for (const hex of tokens.palette) {
        expect(isValidHexColor(hex)).toBe(true);
      }

      applyThemeTokensToDocument(mode, tokens, document);
      const root = document.documentElement;
      expect(root.getAttribute("data-theme")).toBe(mode);
      expect(root.style.getPropertyValue("--ec-bg")).toBe(tokens.bg);
      expect(root.style.getPropertyValue("--ec-plot-bg")).toBe(tokens.plotBg);
      expect(root.style.getPropertyValue("--ec-accent")).toBe(tokens.accent);
      expect(root.style.getPropertyValue("--ec-trace-0")).toBe(tokens.palette[0]);
    });
  }

  it("supports one-click Hybrid plot canvas inversion", () => {
    const normal = resolveThemeTokens("hybrid", DEFAULT_CUSTOM_TOKENS, false);
    const inverted = resolveThemeTokens("hybrid", DEFAULT_CUSTOM_TOKENS, true);
    expect(normal.plotBg).toBe("#FFFFFF");
    expect(inverted.plotBg).toBe("#000000");
    expect(inverted.bg).toBe(normal.bg);
  });
});
