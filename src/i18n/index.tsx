import React, { createContext, useContext, useEffect, useState } from "react";
import enUS from "./locales/en-US.json";
import zhTW from "./locales/zh-TW.json";
import zhCN from "./locales/zh-CN.json";
import jaJP from "./locales/ja-JP.json";

export type TranslationKey = keyof typeof enUS;
export type TranslationDict = Record<TranslationKey, string>;
export type BuiltinLocaleId = "en-US" | "zh-TW" | "zh-CN" | "ja-JP";
/** Extensible locale ID supporting built-in locales plus community-registered language packs (e.g. `ko-KR`, `de-DE`). */
export type LocaleId = BuiltinLocaleId | (string & {});

export interface LocalePack {
  label: string;
  dict: TranslationDict;
  fontStack: string;
  isCommunity?: boolean;
}

export { enUS, zhTW, zhCN, jaJP };

const DEFAULT_FONT_STACK = '"Inter", "Segoe UI", -apple-system, BlinkMacSystemFont, sans-serif';

export const LOCALES: Record<BuiltinLocaleId, LocalePack> & Record<string, LocalePack> = {
  "en-US": {
    label: "English",
    dict: enUS as TranslationDict,
    fontStack: DEFAULT_FONT_STACK,
  },
  "zh-TW": {
    label: "繁體中文",
    dict: zhTW as TranslationDict,
    fontStack: '"PingFang TC", "Microsoft JhengHei", "Noto Sans TC", sans-serif',
  },
  "zh-CN": {
    label: "简体中文",
    dict: zhCN as TranslationDict,
    fontStack: '"PingFang SC", "Microsoft YaHei", "Noto Sans SC", sans-serif',
  },
  "ja-JP": {
    label: "日本語",
    dict: jaJP as TranslationDict,
    fontStack: '"Hiragino Sans", "Yu Gothic UI", "Noto Sans JP", sans-serif',
  },
};

export const SUPPORTED_LOCALES: BuiltinLocaleId[] = ["en-US", "zh-TW", "zh-CN", "ja-JP"];

const communityListeners = new Set<() => void>();

/**
 * Translate a key using `dict` with automatic fallback to `en-US` whenever a key is
 * missing or empty in a community/partial translation pack.
 */
export function translateWithFallback(
  dict: Partial<TranslationDict> | Record<string, string>,
  key: TranslationKey
): string {
  const val = dict[key];
  if (typeof val === "string" && val.trim().length > 0) {
    return val;
  }
  return (enUS as TranslationDict)[key];
}

/**
 * Register a community-contributed or plugin locale pack at runtime (e.g. `ko-KR`, `de-DE`, `fr-FR`, `es-ES`).
 * Any omitted or empty keys automatically inherit `en-US` so the UI never displays raw keys or blank text.
 */
export function registerCommunityLocale(
  id: string,
  label: string,
  partialDict: Partial<Record<TranslationKey, string>>,
  fontStack = DEFAULT_FONT_STACK
): LocalePack {
  const merged = { ...(enUS as TranslationDict) };
  for (const [k, v] of Object.entries(partialDict)) {
    if (typeof v === "string" && v.trim().length > 0 && k in merged) {
      merged[k as TranslationKey] = v;
    }
  }
  const pack: LocalePack = {
    label,
    dict: merged,
    fontStack,
    isCommunity: true,
  };
  LOCALES[id] = pack;
  communityListeners.forEach((fn) => fn());
  return pack;
}

/** Remove a previously registered community locale pack (built-in 4 locales cannot be removed). */
export function unregisterCommunityLocale(id: string): boolean {
  if ((SUPPORTED_LOCALES as string[]).includes(id)) return false;
  if (!(id in LOCALES)) return false;
  delete LOCALES[id];
  communityListeners.forEach((fn) => fn());
  return true;
}

/** List all built-in + dynamically registered community locale IDs. */
export function getAvailableLocales(): LocaleId[] {
  const custom = Object.keys(LOCALES).filter(
    (id) => !(SUPPORTED_LOCALES as string[]).includes(id)
  );
  return [...SUPPORTED_LOCALES, ...custom];
}

interface I18nContextValue {
  locale: LocaleId;
  availableLocales: LocaleId[];
  setLocale: (loc: LocaleId) => void;
  t: (key: TranslationKey) => string;
  dict: TranslationDict;
}

const I18nContext = createContext<I18nContextValue>({
  locale: "en-US",
  availableLocales: [...SUPPORTED_LOCALES],
  setLocale: () => {},
  t: (k) => enUS[k],
  dict: enUS as TranslationDict,
});

export const I18nProvider: React.FC<{
  children: React.ReactNode;
  initialLocale?: LocaleId;
}> = ({ children, initialLocale }) => {
  const [registryTick, setRegistryTick] = useState(0);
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

  useEffect(() => {
    const onUpdate = () => setRegistryTick((n) => n + 1);
    communityListeners.add(onUpdate);
    return () => {
      communityListeners.delete(onUpdate);
    };
  }, []);

  const setLocale = (loc: LocaleId) => {
    const resolved = loc in LOCALES ? loc : "en-US";
    setLocaleState(resolved);
    try {
      localStorage.setItem("electrochem.locale", resolved);
    } catch {
      // ignore
    }
  };

  const activePack = LOCALES[locale] ?? LOCALES["en-US"];
  const availableLocales = getAvailableLocales();
  void registryTick;

  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.lang = locale;
      document.documentElement.style.setProperty("--ec-font-sans", activePack.fontStack);
    }
  }, [locale, activePack.fontStack]);

  const dict = activePack.dict;
  const t = (key: TranslationKey): string => translateWithFallback(dict, key);

  return (
    <I18nContext.Provider value={{ locale, availableLocales, setLocale, t, dict }}>
      {children}
    </I18nContext.Provider>
  );
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
