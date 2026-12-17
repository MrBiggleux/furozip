import { useEffect } from "react";
import type { Appearance } from "../ipc/bindings/Appearance";
import { useMediaQuery } from "./useMediaQuery";

export type Theme = "light" | "dark";

/** The theme to draw: the user's choice, or the system's. Written to `<html data-theme>` for the CSS. */
export function useTheme(appearance: Appearance): Theme {
  const systemDark = useMediaQuery("(prefers-color-scheme: dark)");
  const theme: Theme = appearance === "system" ? (systemDark ? "dark" : "light") : appearance;
  useEffect(() => {
    document.documentElement.dataset["theme"] = theme;
  }, [theme]);
  return theme;
}
