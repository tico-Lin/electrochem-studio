import { describe, expect, it } from "vitest";
import { LOCALES } from "../i18n";
import { THEME_PRESETS, DEFAULT_CUSTOM_TOKENS, applyThemeTokensToDocument } from "../theme";

describe("ElectroChem Studio UI shell invariants", () => {
  it("provides CJK font stacks for zh-TW, zh-CN, and ja-JP", () => {
    expect(LOCALES["zh-TW"].fontStack).toContain("JhengHei");
    expect(LOCALES["zh-CN"].fontStack).toContain("YaHei");
    expect(LOCALES["ja-JP"].fontStack).toContain("Hiragino");
  });

  it("switches CSS custom properties seamlessly across all 4 modes in sequence", () => {
    const seq = [
      ["pure-black", THEME_PRESETS["pure-black"]],
      ["pure-white", THEME_PRESETS["pure-white"]],
      ["hybrid", THEME_PRESETS.hybrid],
      ["custom", DEFAULT_CUSTOM_TOKENS],
    ] as const;

    for (const [mode, tokens] of seq) {
      applyThemeTokensToDocument(mode, tokens, document);
      expect(document.documentElement.getAttribute("data-theme")).toBe(mode);
      expect(document.documentElement.style.getPropertyValue("--ec-surface")).toBe(tokens.surface);
    }
  });
});
