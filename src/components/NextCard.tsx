import { useEffect } from "react";
import { useT } from "../i18n";
import { useFormat } from "../i18n/format";
import { errorMessage } from "../ipc/errors";
import type { NextArchive } from "../state/archiveMachine";
import { WarningIcon } from "./Icons";

/** Long enough to read the reason; often a slip of the mouse, nothing to answer. */
const FAILED_MS = 10_000;

/**
 * Another archive opened over the one on screen: a card while it is read,
 * and if it does not open, why. The archive on screen stays as it is.
 */
export function NextCard({ next, onDismiss }: { next: NextArchive; onDismiss: () => void }) {
  const t = useT();
  const format = useFormat();
  const failed = next.status === "failed";

  useEffect(() => {
    if (!failed) return;
    const timer = window.setTimeout(onDismiss, FAILED_MS);
    return () => window.clearTimeout(timer);
  }, [failed, onDismiss]);

  if (next.status === "opening") {
    const title = t("analyzing.title", { name: next.name });
    return (
      // most archives open at once: the card only shows if it takes a while
      <section className="job job-delayed" aria-label={title}>
        <div className="job-head">
          <strong className="job-title">{title}</strong>
        </div>
        <progress aria-label={title} />
      </section>
    );
  }
  return (
    <section className="job job-end" role="alert">
      <WarningIcon className="job-icon job-error" />
      <div className="job-summary">
        <strong>{t("failed.title", { name: next.name })}</strong>
        <p>{errorMessage(t, next.error, format.size)}</p>
      </div>
      <button type="button" onClick={onDismiss}>
        {t("job.close")}
      </button>
    </section>
  );
}
