import { useEffect } from "react";
import { Furoshiki } from "../../components/Furoshiki";
import { CheckIcon, WarningIcon } from "../../components/Icons";
import { type MessageKey, useLocale, useT } from "../../i18n";
import type { UpdateStep } from "../../ipc/bindings/UpdateStep";
import type { UpdateHandle } from "../../state/useUpdate";

/** « Up to date » needs no answer. */
const UP_TO_DATE_MS = 5000;

const failedTitle: Record<UpdateStep, MessageKey> = {
  check: "update.failed.check",
  install: "update.failed.install",
  location: "update.failed.location",
  package: "update.failed.package",
};

/** A sentence that says what to do, instead of the technical detail. */
const failedBody: Partial<Record<UpdateStep, MessageKey>> = {
  location: "update.failed.locationBody",
  package: "update.failed.packageBody",
};

/**
 * A card in the corner, like the job card (it waits for that one to go): a
 * new version wrapped and ready, its download, then the restart. It never
 * takes the focus, and « Later » puts it away until the next launch.
 */
export function UpdateCard({ update, busy }: { update: UpdateHandle; busy: boolean }) {
  const t = useT();
  const locale = useLocale();
  const { state, dismiss } = update;

  useEffect(() => {
    if (state.status !== "upToDate") return;
    const timer = window.setTimeout(dismiss, UP_TO_DATE_MS);
    return () => window.clearTimeout(timer);
  }, [state.status, dismiss]);

  switch (state.status) {
    case "hidden":
      return null;
    case "available":
      return (
        <section className="job update" role="status">
          <div className="update-head">
            <Furoshiki mode="wrapped" size={14} breathe className="job-fz" />
            <div className="update-text">
              <strong>{t("update.available", { version: state.version })}</strong>
              <p>{t("update.availableBody")}</p>
            </div>
          </div>
          <div className="update-actions">
            <button type="button" className="link" onClick={update.notes}>
              {t("update.notes")}
            </button>
            <button type="button" className="secondary" onClick={dismiss}>
              {t("update.later")}
            </button>
            <button type="button" onClick={update.install}>
              {t("update.install")}
            </button>
          </div>
        </section>
      );
    case "downloading": {
      const title = t("update.downloading", { version: state.version });
      return (
        <section className="job update" aria-label={title}>
          <div className="update-head">
            <Furoshiki mode="wrapped" size={14} breathe className="job-fz" />
            <strong className="job-title">{title}</strong>
            {state.percent !== null && (
              <span className="update-percent">
                {new Intl.NumberFormat(locale, { style: "percent" }).format(state.percent / 100)}
              </span>
            )}
          </div>
          {state.percent === null ? (
            <progress aria-label={title} />
          ) : (
            <progress aria-label={title} max={100} value={state.percent} />
          )}
        </section>
      );
    }
    case "ready":
      return (
        <section className="job update update-ready" role="status">
          <div className="update-head">
            {/* the new version, wrapped and tied before our eyes */}
            <Furoshiki mode="wrap" size={14} className="job-fz" />
            <div className="update-text">
              <strong>{t("update.ready", { version: state.version })}</strong>
              <p>{busy ? t("update.readyBusy") : t("update.readyBody")}</p>
            </div>
          </div>
          <div className="update-actions">
            <button type="button" className="secondary" onClick={dismiss}>
              {t("update.later")}
            </button>
            <button type="button" disabled={busy} onClick={update.restart}>
              {t("update.restart")}
            </button>
          </div>
        </section>
      );
    case "upToDate":
      return (
        <section className="job job-end update" role="status">
          <CheckIcon className="job-icon job-ok" />
          <div className="update-text job-summary">
            <strong>{t("update.upToDate")}</strong>
            <p>{t("update.upToDateBody", { version: state.version })}</p>
          </div>
          <button type="button" onClick={dismiss}>
            {t("update.close")}
          </button>
        </section>
      );
    case "failed": {
      const retry = state.step === "install" && state.version !== null;
      const body = failedBody[state.step];
      return (
        <section className="job update" role="alert">
          <div className="update-head">
            <WarningIcon className="job-icon update-warning" />
            <div className="update-text">
              <strong>{t(failedTitle[state.step])}</strong>
              {body ? (
                <p>{t(body)}</p>
              ) : (
                <p className="update-detail" title={state.detail}>
                  {state.detail}
                </p>
              )}
            </div>
          </div>
          <div className="update-actions">
            <button type="button" className={retry ? "secondary" : undefined} onClick={dismiss}>
              {t("update.close")}
            </button>
            {retry && (
              <button type="button" onClick={update.install}>
                {t("update.retry")}
              </button>
            )}
          </div>
        </section>
      );
    }
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}
