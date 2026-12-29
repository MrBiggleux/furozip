import { useEffect } from "react";
import { Furoshiki } from "../../components/Furoshiki";
import { CheckIcon, WarningIcon } from "../../components/Icons";
import { type MessageKey, type PluralKey, type Translate, useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import { errorMessage } from "../../ipc/errors";
import type { JobKind } from "../../state/jobMachine";
import type { Jobs } from "../../state/useJobs";

/** How long a card that needs no answer stays on screen. */
const SHORT_MS = 5000;

/** What each kind of job says; `null`: the outcome is already on screen. */
const TEXTS: Record<JobKind, { failed: MessageKey; cancelled: MessageKey; done: PluralKey | null }> = {
  extract: { failed: "job.failed", cancelled: "job.cancelled", done: "job.done" },
  drag: { failed: "job.failed", cancelled: "job.cancelled", done: "job.done" },
  open: { failed: "job.openFailed", cancelled: "job.cancelled", done: null },
  create: { failed: "job.createFailed", cancelled: "job.createCancelled", done: "job.done" },
  add: { failed: "job.addFailed", cancelled: "job.addCancelled", done: "job.added" },
  delete: { failed: "job.deleteFailed", cancelled: "job.editCancelled", done: "job.deleted" },
  rename: { failed: "job.renameFailed", cancelled: "job.editCancelled", done: null },
  newFolder: { failed: "job.newFolderFailed", cancelled: "job.editCancelled", done: null },
  paste: { failed: "job.pasteFailed", cancelled: "job.editCancelled", done: "job.pasted" },
  copy: { failed: "job.copyFailed", cancelled: "job.copyCancelled", done: "job.copied" },
};

/** While it runs. `name`: what Rust named — a folder, a file, or nothing when there are several. */
function runningTitle(t: Translate, kind: JobKind, name: string): string {
  switch (kind) {
    case "open":
      return t("job.opening", { name });
    case "create":
      return t("job.creating", { name });
    case "add":
    case "paste":
      return t("job.adding", { folder: name });
    case "delete":
      return name === "" ? t("job.deletingMany") : t("job.deleting", { name });
    case "rename":
      return t("job.renaming", { name });
    case "newFolder":
      return t("job.makingFolder", { name });
    case "copy":
      return name === "" ? t("job.copyingMany") : t("job.copying", { name });
    case "extract":
    case "drag":
      return t("job.extracting", { folder: name });
    default: {
      const unhandled: never = kind;
      return unhandled;
    }
  }
}

/** Instant on a small archive: their card only shows if they take a while. */
const DELAYED: ReadonlySet<JobKind> = new Set<JobKind>(["open", "delete", "rename", "newFolder", "paste", "copy"]);
/** They rewrite the archive: 7zz names no file meanwhile. */
const REWRITES: ReadonlySet<JobKind> = new Set<JobKind>(["delete", "rename", "newFolder", "paste"]);
/** What they did can be looked at in the Finder. */
const REVEALS: ReadonlySet<JobKind> = new Set<JobKind>(["extract", "create"]);

/**
 * A card at the bottom of the window: progress while a job runs, then how it
 * ended. It never takes the focus: the list stays usable meanwhile.
 */
export function JobPanel({ jobs }: { jobs: Jobs }) {
  const t = useT();
  const format = useFormat();
  const { state, dismiss } = jobs;

  // the file is open in its app, the new name is in the list: nothing left to say
  const silent = state.status === "done" && TEXTS[state.kind].done === null;
  useEffect(() => {
    if (silent) dismiss();
  }, [silent, dismiss]);

  const short =
    state.status === "cancelled" ||
    (state.status === "done" && (state.kind === "delete" || state.kind === "paste" || state.kind === "copy"));
  useEffect(() => {
    if (!short) return;
    const timer = window.setTimeout(dismiss, SHORT_MS);
    return () => window.clearTimeout(timer);
  }, [short, dismiss]);

  switch (state.status) {
    case "idle":
    case "waiting":
    case "password":
      return null;
    case "running":
    case "conflict": {
      const title = runningTitle(t, state.kind, state.destination);
      return (
        <section className={`job${DELAYED.has(state.kind) ? " job-delayed" : ""}`} aria-label={title}>
          <div className="job-head">
            {(state.kind === "create" || state.kind === "add") && (
              <Furoshiki mode="wrapped" size={14} breathe className="job-fz" />
            )}
            <strong className="job-title">{title}</strong>
            <button type="button" className="secondary" onClick={jobs.cancel}>
              {t("job.cancel")}
            </button>
          </div>
          {state.percent === null ? (
            <progress aria-label={title} />
          ) : (
            <progress aria-label={title} max={100} value={state.percent} />
          )}
          <p className="job-detail">{state.current ?? t(REWRITES.has(state.kind) ? "job.rewriting" : "job.preparing")}</p>
        </section>
      );
    }
    case "done": {
      const text = TEXTS[state.kind].done;
      if (text === null) return null;
      return (
        <section className="job job-end" role="status">
          <CheckIcon className="job-icon job-ok" />
          <p className="job-summary">
            {format.plural(text, state.written, { folder: state.destination })}
            {state.skipped > 0 && ` · ${format.plural("job.skipped", state.skipped)}`}
          </p>
          {REVEALS.has(state.kind) && (
            <button type="button" className="secondary" onClick={jobs.reveal}>
              {t("job.reveal")}
            </button>
          )}
          <button type="button" onClick={dismiss}>
            {t("job.close")}
          </button>
        </section>
      );
    }
    case "created":
      return (
        <section className="job job-end job-created" role="status">
          <Furoshiki mode="wrap" size={14} className="job-fz" />
          <p className="job-summary">
            <strong>{t("job.created", { name: state.name })}</strong>
            <span className="job-size">{format.size(state.size)}</span>
          </p>
          <button type="button" className="secondary" onClick={jobs.reveal}>
            {t("job.reveal")}
          </button>
          <button type="button" className="secondary" onClick={jobs.openCreated}>
            {t("job.openCreated")}
          </button>
          <button type="button" onClick={dismiss}>
            {t("job.close")}
          </button>
        </section>
      );
    case "failed":
      return (
        <section className="job job-end" role="alert">
          <WarningIcon className="job-icon job-error" />
          <div className="job-summary">
            <strong>{t(TEXTS[state.kind].failed, { name: state.destination ?? "" })}</strong>
            <p>{errorMessage(t, state.error, format.size)}</p>
          </div>
          <button type="button" onClick={dismiss}>
            {t("job.close")}
          </button>
        </section>
      );
    case "cancelled":
      return (
        <section className="job job-end" role="status">
          <p className="job-summary">{t(TEXTS[state.kind].cancelled)}</p>
          <button type="button" onClick={dismiss}>
            {t("job.close")}
          </button>
        </section>
      );
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}
