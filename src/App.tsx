import { useEffect, useState } from "react";
import { AboutDialog } from "./components/AboutDialog";
import { DropOverlay } from "./components/DropOverlay";
import { Unwrapping } from "./components/Furoshiki";
import { NextCard } from "./components/NextCard";
import { StatePanel } from "./components/StatePanel";
import { Welcome } from "./components/Welcome";
import { Browser } from "./features/browser/Browser";
import { CreateDialog } from "./features/create/CreateDialog";
import { ConflictDialog } from "./features/jobs/ConflictDialog";
import { JobPanel } from "./features/jobs/JobPanel";
import { PasswordDialog } from "./features/password/PasswordDialog";
import { PasswordForm } from "./features/password/PasswordForm";
import { UpdateCard } from "./features/update/UpdateCard";
import { useTheme } from "./hooks/useTheme";
import { I18nProvider, useT } from "./i18n";
import { useFormat } from "./i18n/format";
import {
  type CreateOffer,
  commands,
  type DragHover,
  inTauri,
  type Layout,
  type Preferences,
  useRustEvent,
} from "./ipc";
import { errorMessage } from "./ipc/errors";
import { nextOf } from "./state/archiveMachine";
import { type ArchiveHandle, useArchive } from "./state/useArchive";
import { type Jobs, useJobs } from "./state/useJobs";
import { useUpdate } from "./state/useUpdate";

/** Outside Tauri (plain `npm run dev` in a browser): follow the browser. */
const noDrag: DragHover = { active: false, canOpen: false, canAdd: false, zone: "compress" };

const browserPreferences: Preferences = {
  appearance: "system",
  palette: "ai",
  language: navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en",
  layout: { sidebar: true, inspector: true, sidebarWidth: 220, inspectorWidth: 300, mode: "details", macFiles: false },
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
  useTheme(preferences.appearance, preferences.palette);
  const [aboutOpen, setAboutOpen] = useState(false);
  useRustEvent("menu", (action) => {
    if (action === "about") setAboutOpen(true);
  });
  // the web view's own menu (« Reload »…) has no place in a desktop app;
  // text fields keep theirs, for the clipboard
  useEffect(() => {
    const onMenu = (e: MouseEvent) => {
      if (!(e.target instanceof Element && e.target.closest("input, textarea"))) e.preventDefault();
    };
    window.addEventListener("contextmenu", onMenu);
    return () => window.removeEventListener("contextmenu", onMenu);
  }, []);
  const archive = useArchive();
  // Each newly opened archive unfolds once; not when it is read again after
  // a change. Adjusted during render, as React recommends for
  // state that follows a prop: no effect, no extra frame.
  const opened = archive.state.status === "open" ? archive.state.session : null;
  const refreshed = archive.state.status === "open" && archive.state.refreshed;
  const [shown, setShown] = useState<number | null>(null);
  const [unwrapping, setUnwrapping] = useState(false);
  if (opened !== shown) {
    setShown(opened);
    setUnwrapping(opened !== null && !refreshed);
  }
  const next = nextOf(archive.state);
  // jobs outlive the archive view: an extraction goes on if another archive is opened
  const jobs = useJobs();
  // waits while a job card is shown, then takes its place: one card at a time
  const update = useUpdate();
  const [hover, setHover] = useState(noDrag);
  useRustEvent("drag-hover", setHover);
  // files offered by the panel or a drop: the latest offer replaces the form
  const [offer, setOffer] = useState<CreateOffer | null>(null);
  useRustEvent("create-request", setOffer);

  return (
    <main className="app">
      <ArchiveView archive={archive} jobs={jobs} layout={preferences.layout} />
      {unwrapping && <Unwrapping onDone={() => setUnwrapping(false)} />}
      <div className="cards">
        {next && <NextCard key={`${next.session} ${next.status}`} next={next} onDismiss={archive.dismissNext} />}
        <JobPanel jobs={jobs} />
        {jobs.state.status === "idle" && <UpdateCard update={update} busy={jobs.busy} />}
      </div>
      {jobs.state.status === "conflict" && (
        <ConflictDialog
          conflict={jobs.state.conflict}
          pasting={jobs.state.kind === "paste"}
          onAnswer={jobs.answer}
          onStop={jobs.cancel}
        />
      )}
      {jobs.state.status === "password" && (
        <PasswordDialog
          kind={jobs.state.kind}
          checking={jobs.state.checking}
          error={jobs.state.error}
          onSubmit={jobs.unlock}
          onCancel={jobs.abandon}
        />
      )}
      {offer && (
        <CreateDialog
          key={offer.offer}
          offer={offer}
          busy={jobs.busy}
          onCreate={(options, password) => jobs.create(offer.offer, options, password)}
          onClose={() => setOffer(null)}
        />
      )}
      <DropOverlay hover={hover} />
      {aboutOpen && <AboutDialog onClose={() => setAboutOpen(false)} />}
    </main>
  );
}

/** One screen per state; the `never` line proves every state has one. */
function ArchiveView({ archive, jobs, layout }: { archive: ArchiveHandle; jobs: Jobs; layout: Layout }) {
  const t = useT();
  const format = useFormat();
  const { state } = archive;
  switch (state.status) {
    case "idle":
      return <Welcome />;
    case "analyzing":
      return <StatePanel kind="busy" title={t("analyzing.title", { name: state.name })} />;
    // one screen for both: the form stays in place while Rust checks
    case "locked":
    case "unlocking":
      return (
        <StatePanel kind="locked" title={t("locked.title", { name: state.name })}>
          <p>{t("locked.body")}</p>
          <PasswordForm
            error={state.status === "locked" ? state.error : null}
            busy={state.status === "unlocking"}
            submitLabel={t("password.unlock")}
            onSubmit={archive.unlock}
          />
        </StatePanel>
      );
    case "failed":
      return (
        <StatePanel kind="failed" title={t("failed.title", { name: state.name })}>
          <p>{errorMessage(t, state.error, format.size)}</p>
        </StatePanel>
      );
    case "open":
      return (
        <Browser
          key={state.origin}
          session={state.session}
          summary={state.summary}
          startDir={state.dir}
          jobs={jobs}
          layout={layout}
        />
      );
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}
