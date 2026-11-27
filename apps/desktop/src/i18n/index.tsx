import { createContext, useContext, useMemo, type ReactNode } from "react";
import enCatalog from "../../../../locales/en.json";
import jaCatalog from "../../../../locales/ja.json";
import zhCnCatalog from "../../../../locales/zh-CN.json";
import type { LanguagePref } from "../types";

export type ResolvedLanguage = "zh-CN" | "en" | "ja";

const CATALOGS: Record<ResolvedLanguage, Record<string, string>> = {
  "zh-CN": zhCnCatalog,
  en: enCatalog,
  ja: jaCatalog,
};

export function resolveLanguage(pref: LanguagePref | string | undefined): ResolvedLanguage {
  if (pref === "zh-CN" || pref === "en" || pref === "ja") {
    return pref;
  }
  const nav = (typeof navigator !== "undefined" ? navigator.language : "en").toLowerCase();
  if (nav.startsWith("zh")) return "zh-CN";
  if (nav.startsWith("ja")) return "ja";
  return "en";
}

export function translate(
  resolved: ResolvedLanguage,
  key: string,
  vars?: Record<string, string | number>
): string {
  let text = CATALOGS[resolved][key] ?? CATALOGS.en[key] ?? key;
  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      text = text.replaceAll(`{{${k}}}`, String(v));
    }
  }
  return text;
}

interface I18nContextValue {
  lang: LanguagePref;
  resolvedLang: ResolvedLanguage;
  t: (key: string, vars?: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nContextValue>({
  lang: "system",
  resolvedLang: "zh-CN",
  t: (key, vars) => translate("zh-CN", key, vars),
});

export function I18nProvider({
  language,
  children,
}: {
  language: LanguagePref | undefined;
  children: ReactNode;
}) {
  const pref: LanguagePref = language ?? "system";
  const resolvedLang = resolveLanguage(pref);
  const value = useMemo<I18nContextValue>(
    () => ({
      lang: pref,
      resolvedLang,
      t: (key, vars) => translate(resolvedLang, key, vars),
    }),
    [pref, resolvedLang]
  );
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
