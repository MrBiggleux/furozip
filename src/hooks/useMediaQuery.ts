import { useCallback, useSyncExternalStore } from "react";

/**
 * A CSS media query as React state: `(prefers-color-scheme: dark)`,
 * `(prefers-reduced-motion: reduce)`… The browser owns the value; React only
 * subscribes to it, so every component reads the same value in the same render.
 */
export function useMediaQuery(query: string): boolean {
  const subscribe = useCallback(
    (onChange: () => void) => {
      const list = window.matchMedia(query);
      list.addEventListener("change", onChange);
      return () => list.removeEventListener("change", onChange);
    },
    [query],
  );
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches);
}
