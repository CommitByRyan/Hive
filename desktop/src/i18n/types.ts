export type Lang = "zh-CN" | "en-US";

export const LANG_STORAGE_KEY = "hive.lang";
export const DEFAULT_LANG: Lang = "zh-CN";

export type TranslationParams = Record<string, string | number>;
