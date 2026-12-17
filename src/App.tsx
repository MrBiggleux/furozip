import { useEffect, useState } from "react";
import { AboutDialog } from "./components/AboutDialog";
import { Welcome } from "./components/Welcome";
import { useTheme } from "./hooks/useTheme";
import { I18nProvider } from "./i18n";
import { commands, inTauri, type Preferences, useRustEvent } from "./ipc";

/** Outside Tauri (plain `npm run dev` in a browser): follow the browser. */
const browserPreferences: Preferences = {
  appearance: "system",
  language: navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en",
};

/** Rust owns the preferences: read them once, then follow the `preferences` event. */
function usePreferences(): Preferences | null {
  const [preferences, setPreferences] = useState<Preferences | null>(inTauri ? null : browserPreferences);
  useEffect(() => {
    if (!inTauri) return;
    let live = true;
    commands.preferences().then(
      (result) => live && setPreferences(result),
      () => live && setPreferences(browserPreferences),
    );
    return () => {
      live = false;
    };
  }, []);
  useRustEvent("preferences", setPreferences);
  return preferences;
}

export function App() {
  const preferences = usePreferences();
  if (!preferences) return null; // a few milliseconds, before the first answer from Rust
  return (
    <I18nProvider locale={preferences.language}>
      <Shell preferences={preferences} />
    </I18nProvider>
  );
}

function Shell({ preferences }: { preferences: Preferences }) {
  useTheme(preferences.appearance);
  const [aboutOpen, setAboutOpen] = useState(false);
  useRustEvent("menu", (action) => {
    if (action === "about") setAboutOpen(true);
  });

  return (
    <main className="app">
      <Welcome />
      {aboutOpen && <AboutDialog onClose={() => setAboutOpen(false)} />}
    </main>
  );
}
