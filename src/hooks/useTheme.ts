import { useEffect } from "react";
import type { Appearance } from "../ipc/bindings/Appearance";
import type { Palette } from "../ipc/bindings/Palette";
import { useMediaQuery } from "./useMediaQuery";

export type Theme = "light" | "dark";

/**
 * The theme to draw: the user's choice of appearance, or the system's, and
 * the palette. Written to `<html data-theme data-palette>` for the CSS, which
 * holds every colour.
 */
export function useTheme(appearance: Appearance, palette: Palette): Theme {
  const systemDark = useMediaQuery("(prefers-color-scheme: dark)");
  const theme: Theme = appearance === "system" ? (systemDark ? "dark" : "light") : appearance;
  useEffect(() => {
    const root = document.documentElement.dataset;
    root["theme"] = theme;
    root["palette"] = palette;
  }, [theme, palette]);
  return theme;
}
