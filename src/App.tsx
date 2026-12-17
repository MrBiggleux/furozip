import { useEffect, useState } from "react";
import { AboutDialog } from "./components/AboutDialog";
import { DropOverlay } from "./components/DropOverlay";
import { StatePanel } from "./components/StatePanel";
import { Welcome } from "./components/Welcome";
import { Browser } from "./features/browser/Browser";
import { ConflictDialog } from "./features/jobs/ConflictDialog";
import { JobPanel } from "./features/jobs/JobPanel";
import { useTheme } from "./hooks/useTheme";
import { I18nProvider, useT } from "./i18n";
import { useFormat } from "./i18n/format";
import { commands, inTauri, type Preferences, useRustEvent } from "./ipc";
import { errorMessage } from "./ipc/errors";
import type { ArchiveState } from "./state/archiveMachine";
import { useArchive } from "./state/useArchive";
import { type Jobs, useJobs } from "./state/useJobs";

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
  const archive = useArchive();
  // jobs outlive the archive view: an extraction goes on if another archive is opened
  const jobs = useJobs();
  const [dragging, setDragging] = useState(false);
  useRustEvent("drag-hover", setDragging);

  return (
    <main className="app">
      <ArchiveView state={archive} jobs={jobs} />
      <JobPanel jobs={jobs} />
      {jobs.state.status === "conflict" && (
        <ConflictDialog conflict={jobs.state.conflict} onAnswer={jobs.answer} onStop={jobs.cancel} />
      )}
      <DropOverlay visible={dragging} />
      {aboutOpen && <AboutDialog onClose={() => setAboutOpen(false)} />}
    </main>
  );
}

/** One screen per state; the `never` line proves every state has one. */
function ArchiveView({ state, jobs }: { state: ArchiveState; jobs: Jobs }) {
  const t = useT();
  const format = useFormat();
  switch (state.status) {
    case "idle":
      return <Welcome />;
    case "analyzing":
      return <StatePanel kind="busy" title={t("analyzing.title", { name: state.name })} />;
    case "locked":
      return (
        <StatePanel kind="locked" title={t("locked.title", { name: state.name })}>
          <p>{t("locked.body")}</p>
        </StatePanel>
      );
    case "failed":
      return (
        <StatePanel kind="failed" title={t("failed.title", { name: state.name })}>
          <p>{errorMessage(t, state.error, format.size)}</p>
        </StatePanel>
      );
    case "open":
      return <Browser key={state.session} session={state.session} summary={state.summary} jobs={jobs} />;
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}
