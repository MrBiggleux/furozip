import { createContext, use, useCallback, useEffect, type ReactNode } from "react";
import en from "./locales/en.json";

/** English is the reference: every key exists there, so keys are typed from it. */
export type MessageKey = keyof typeof en;
export type Messages = Partial<Record<MessageKey, string>>;
export type Vars = Readonly<Record<string, string | number>>;
export type Translate = (key: MessageKey, vars?: Vars) => string;

// Every JSON file in locales/ is a language: adding sr.json is all it takes
// (Rust's build.rs reads the same files for the native menus).
const files = import.meta.glob<Messages>("./locales/*.json", { eager: true, import: "default" });

export const locales: Readonly<Record<string, Messages>> = Object.fromEntries(
  Object.entries(files).map(([path, messages]) => [path.slice(path.lastIndexOf("/") + 1, -".json".length), messages]),
);

/** `{name}` placeholders are replaced by `vars.name`; a missing text falls back to English. */
export function translate(locale: string, key: MessageKey, vars?: Vars): string {
  const template = locales[locale]?.[key] ?? en[key];
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) => String(vars[name] ?? match));
}

const LocaleContext = createContext("en");

export function I18nProvider({ locale, children }: { locale: string; children: ReactNode }) {
  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);
  // React 19: the context itself is the provider
  return <LocaleContext value={locale}>{children}</LocaleContext>;
}

/** The translate function for the current language. Stable until the language changes. */
export function useT(): Translate {
  const locale = use(LocaleContext);
  return useCallback<Translate>((key, vars) => translate(locale, key, vars), [locale]);
}
