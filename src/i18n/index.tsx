import React, { createContext, useContext, useEffect, useState } from "react";
import { enUS, type TranslationDict, type TranslationKey } from "./locales/en-US";
import { zhTW } from "./locales/zh-TW";
import { zhCN } from "./locales/zh-CN";
import { jaJP } from "./locales/ja-JP";

export type LocaleId = "en-US" | "zh-TW" | "zh-CN" | "ja-JP";

export const LOCALES: Record<LocaleId, { label: string; dict: TranslationDict; fontStack: string }> = {
  "en-US": {
    label: "English",
    dict: enUS,
    fontStack: '"Inter", "Segoe UI", -apple-system, BlinkMacSystemFont, sans-serif',
  },
  "zh-TW": {
    label: "繁體中文",
    dict: zhTW,
    fontStack: '"PingFang TC", "Microsoft JhengHei", "Noto Sans TC", sans-serif',
  },
  "zh-CN": {
    label: "简体中文",
    dict: zhCN,
    fontStack: '"PingFang SC", "Microsoft YaHei", "Noto Sans SC", sans-serif',
  },
  "ja-JP": {
    label: "日本語",
    dict: jaJP,
    fontStack: '"Hiragino Sans", "Yu Gothic UI", "Noto Sans JP", sans-serif',
  },
};

export const SUPPORTED_LOCALES: LocaleId[] = ["en-US", "zh-TW", "zh-CN", "ja-JP"];

interface I18nContextValue {
  locale: LocaleId;
  setLocale: (loc: LocaleId) => void;
  t: (key: TranslationKey) => string;
  dict: TranslationDict;
}

const I18nContext = createContext<I18nContextValue>({
  locale: "en-US",
  setLocale: () => {},
  t: (k) => enUS[k],
  dict: enUS,
});

export const I18nProvider: React.FC<{
  children: React.ReactNode;
  initialLocale?: LocaleId;
}> = ({ children, initialLocale }) => {
  const [locale, setLocaleState] = useState<LocaleId>(() => {
    if (initialLocale && initialLocale in LOCALES) return initialLocale;
    try {
      const saved = localStorage.getItem("electrochem.locale") as LocaleId | null;
      if (saved && saved in LOCALES) return saved;
    } catch {
      // Ignore storage access errors in sandboxed contexts
    }
    return "en-US";
  });

  const setLocale = (loc: LocaleId) => {
    setLocaleState(loc);
    try {
      localStorage.setItem("electrochem.locale", loc);
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.lang = locale;
      document.documentElement.style.setProperty("--ec-font-sans", LOCALES[locale].fontStack);
    }
  }, [locale]);

  const dict = LOCALES[locale].dict;
  const t = (key: TranslationKey): string => dict[key];

  return (
    <I18nContext.Provider value={{ locale, setLocale, t, dict }}>
      {children}
    </I18nContext.Provider>
  );
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}

export type { TranslationKey, TranslationDict };
