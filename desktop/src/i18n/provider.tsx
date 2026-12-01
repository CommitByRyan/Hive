import React from "react";
import { enUS } from "./en-US";
import {
  DEFAULT_LANG,
  LANG_STORAGE_KEY,
  type Lang,
  type TranslationParams,
} from "./types";
import { zhCN, type TranslationKey } from "./zh-CN";

const DICTIONARIES: Record<Lang, Record<TranslationKey, string>> = {
  "zh-CN": zhCN,
  "en-US": enUS,
};

function readStoredLang(): Lang {
  try {
    if (typeof window !== "undefined" && window.localStorage) {
      const value = window.localStorage.getItem(LANG_STORAGE_KEY);
      if (value === "en-US" || value === "zh-CN") {
        return value;
      }
    }
  } catch {
    // Ignore storage access errors in restricted environments.
  }
  return DEFAULT_LANG;
}

function writeStoredLang(lang: Lang): void {
  try {
    if (typeof window !== "undefined" && window.localStorage) {
      window.localStorage.setItem(LANG_STORAGE_KEY, lang);
    }
  } catch {
    // Ignore storage access errors in restricted environments.
  }
}

export function formatMessage(
  lang: Lang,
  key: TranslationKey,
  params?: TranslationParams,
): string {
  const dict = DICTIONARIES[lang] ?? DICTIONARIES[DEFAULT_LANG];
  let template = dict[key] ?? DICTIONARIES[DEFAULT_LANG][key] ?? key;
  if (params) {
    for (const [paramKey, paramValue] of Object.entries(params)) {
      template = template.replaceAll(`{${paramKey}}`, String(paramValue));
    }
  }
  return template;
}

export type I18nContextValue = {
  lang: Lang;
  setLang: (next: Lang) => void;
  t: (key: TranslationKey, params?: TranslationParams) => string;
};

const I18nContext = React.createContext<I18nContextValue>({
  lang: DEFAULT_LANG,
  setLang: () => {},
  t: (key, params) => formatMessage(DEFAULT_LANG, key, params),
});

export function I18nProvider({ children }: { children: React.ReactNode }) {
  const [lang, setLangState] = React.useState<Lang>(() => readStoredLang());

  React.useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.lang = lang;
    }
  }, [lang]);

  const setLang = React.useCallback((next: Lang) => {
    setLangState(next);
    writeStoredLang(next);
  }, []);

  const t = React.useCallback(
    (key: TranslationKey, params?: TranslationParams) =>
      formatMessage(lang, key, params),
    [lang],
  );

  const value = React.useMemo<I18nContextValue>(
    () => ({ lang, setLang, t }),
    [lang, setLang, t],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  return React.useContext(I18nContext);
}
