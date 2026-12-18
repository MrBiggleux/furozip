import { useMemo } from "react";
import { type PluralKey, translatePlural, useLocale, type Vars } from ".";

const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;

/** Sizes in decimal units, like the Finder: 17.2 MB, 17,2 Mo. */
export function formatSize(locale: string, bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return new Intl.NumberFormat(locale, {
    style: "unit",
    unit: UNITS[unit] ?? "byte",
    unitDisplay: unit === 0 ? "long" : "short",
    maximumFractionDigits: unit === 0 ? 0 : 1,
  }).format(value);
}

/**
 * Archive dates are wall-clock times with no time zone (7zz prints them as
 * stored). Rust sends them as if they were UTC; show them in UTC so that the
 * clock reads exactly what the archive says.
 */
export function formatDate(locale: string, seconds: number): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" }).format(
    seconds * 1000,
  );
}

export interface Formatters {
  size: (bytes: number) => string;
  /** An archive date: wall clock, as stored. */
  date: (seconds: number) => string;
  /** A real instant (a file on disk): shown in the Mac's time zone. */
  instant: (seconds: number) => string;
  plural: (key: PluralKey, count: number, vars?: Vars) => string;
}

/** Formatters for the current language, rebuilt only when it changes. */
export function useFormat(): Formatters {
  const locale = useLocale();
  return useMemo(() => {
    const dates = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" });
    const instants = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });
    return {
      size: (bytes) => formatSize(locale, bytes),
      date: (seconds) => dates.format(seconds * 1000),
      instant: (seconds) => instants.format(seconds * 1000),
      plural: (key, count, vars) => translatePlural(locale, key, count, vars),
    };
  }, [locale]);
}
