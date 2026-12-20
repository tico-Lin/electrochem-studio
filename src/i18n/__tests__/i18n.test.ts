import { describe, expect, it } from "vitest";
import { LOCALES, SUPPORTED_LOCALES, type LocaleId } from "../index";
import { enUS } from "../locales/en-US";

describe("i18n 4-locale key parity and domain terminology", () => {
  const referenceKeys = Object.keys(enUS).sort();

  it("supports exactly zh-TW, zh-CN, ja-JP, and en-US", () => {
    expect([...SUPPORTED_LOCALES].sort()).toEqual(["en-US", "ja-JP", "zh-CN", "zh-TW"]);
  });

  for (const locale of SUPPORTED_LOCALES as LocaleId[]) {
    it(`has 100% identical keys and zero empty strings in ${locale}`, () => {
      const dict = LOCALES[locale].dict;
      const keys = Object.keys(dict).sort();
      expect(keys).toEqual(referenceKeys);

      for (const k of referenceKeys) {
        const val = dict[k as keyof typeof dict];
        expect(typeof val).toBe("string");
        expect(val.trim().length, `Empty translation for ${locale}:${k}`).toBeGreaterThan(0);
      }
    });
  }

  it("uses accurate domain-standard electrochemistry terminology in all 4 locales", () => {
    expect(LOCALES["zh-TW"].dict["gcd.ce"]).toContain("庫倫效率");
    expect(LOCALES["zh-CN"].dict["gcd.ce"]).toContain("库仑效率");
    expect(LOCALES["ja-JP"].dict["gcd.ce"]).toContain("クーロン効率");
    expect(LOCALES["en-US"].dict["gcd.ce"]).toContain("Coulombic Efficiency");

    expect(LOCALES["zh-TW"].dict["cv.pseudocapacitance"]).toBe("擬電容");
    expect(LOCALES["zh-CN"].dict["cv.pseudocapacitance"]).toBe("赝电容");
    expect(LOCALES["ja-JP"].dict["cv.pseudocapacitance"]).toBe("擬似容量");
    expect(LOCALES["en-US"].dict["cv.pseudocapacitance"]).toBe("Pseudocapacitance");
  });
});
