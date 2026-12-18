import type { ReactNode } from "react";
import { useT } from "../i18n";
import { commands } from "../ipc";
import { Furoshiki } from "./Furoshiki";
import { LockIcon, WarningIcon } from "./Icons";

/** Reading, protected or failed: one message in the middle of the window. */
export function StatePanel({
  kind,
  title,
  children,
}: {
  kind: "busy" | "locked" | "failed";
  title: string;
  children?: ReactNode;
}) {
  const t = useT();
  return (
    <section className={`state state-${kind}`} role={kind === "failed" ? "alert" : "status"} aria-live="polite">
      <div className="state-icon" aria-hidden="true">
        {kind === "busy" ? (
          <Furoshiki mode="wrapped" size={56} breathe />
        ) : kind === "locked" ? (
          <LockIcon />
        ) : (
          <WarningIcon />
        )}
      </div>
      <h1>{title}</h1>
      {children}
      {kind !== "busy" && (
        <button
          type="button"
          // when locked, unlocking is the main action
          className={kind === "locked" ? "secondary" : "primary"}
          onClick={() => void commands.pickArchive()}
        >
          {t("failed.openOther")}
        </button>
      )}
    </section>
  );
}
