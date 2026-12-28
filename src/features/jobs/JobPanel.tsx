import { useEffect } from "react";
import { Furoshiki } from "../../components/Furoshiki";
import { CheckIcon, WarningIcon } from "../../components/Icons";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import { errorMessage } from "../../ipc/errors";
import type { Jobs } from "../../state/useJobs";

/** How long "cancelled" stays on screen: it needs no answer. */
const CANCELLED_MS = 5000;

/**
 * A card at the bottom of the window: progress while a job runs, then how it
 * ended. It never takes the focus: the list stays usable meanwhile.
 */
export function JobPanel({ jobs }: { jobs: Jobs }) {
  const t = useT();
  const format = useFormat();
  const { state, dismiss } = jobs;

  // the file is open in its app: nothing left to say
  const openedFile = state.status === "done" && state.kind === "open";
  useEffect(() => {
    if (openedFile) dismiss();
  }, [openedFile, dismiss]);

  useEffect(() => {
    if (state.status !== "cancelled") return;
    const timer = window.setTimeout(dismiss, CANCELLED_MS);
    return () => window.clearTimeout(timer);
  }, [state.status, dismiss]);

  switch (state.status) {
    case "idle":
    case "waiting":
    case "password":
      return null;
    case "running":
    case "conflict": {
      const title =
        state.kind === "open"
          ? t("job.opening", { name: state.destination })
          : state.kind === "create"
            ? t("job.creating", { name: state.destination })
            : state.kind === "add"
              ? t("job.adding", { folder: state.destination })
              : t("job.extracting", { folder: state.destination });
      return (
        // opening a small file is instant: the card only shows if it takes a while
        <section className={`job${state.kind === "open" ? " job-delayed" : ""}`} aria-label={title}>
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
          <p className="job-detail">{state.current ?? t("job.preparing")}</p>
        </section>
      );
    }
    case "done":
      if (state.kind === "open") return null;
      return (
        <section className="job job-end" role="status">
          <CheckIcon className="job-icon job-ok" />
          <p className="job-summary">
            {state.kind === "add"
              ? format.plural("job.added", state.written, { folder: state.destination })
              : format.plural("job.done", state.written)}
            {state.skipped > 0 && ` · ${format.plural("job.skipped", state.skipped)}`}
          </p>
          {/* dropped in a Finder window, or added to the archive shown: already on screen */}
          {state.kind !== "drag" && state.kind !== "add" && (
            <button type="button" className="secondary" onClick={jobs.reveal}>
              {t("job.reveal")}
            </button>
          )}
          <button type="button" onClick={dismiss}>
            {t("job.close")}
          </button>
        </section>
      );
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
            <strong>
              {state.kind === "open"
                ? t("job.openFailed", { name: state.destination ?? "" })
                : state.kind === "create"
                  ? t("job.createFailed")
                  : state.kind === "add"
                    ? t("job.addFailed")
                    : t("job.failed")}
            </strong>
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
          <p className="job-summary">
            {t(
              state.kind === "create"
                ? "job.createCancelled"
                : state.kind === "add"
                  ? "job.addCancelled"
                  : "job.cancelled",
            )}
          </p>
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
