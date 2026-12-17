import { type SyntheticEvent, useEffect, useId, useRef } from "react";
import { LockIcon } from "../../components/Icons";
import { useT } from "../../i18n";
import type { AppError } from "../../ipc";
import type { JobKind } from "../../state/jobMachine";
import { PasswordForm } from "./PasswordForm";

interface Props {
  kind: JobKind;
  checking: boolean;
  error: AppError | null;
  onSubmit: (password: string) => void;
  onCancel: () => void;
}

/**
 * Asked at the first extraction (or opening) of encrypted content, once:
 * Rust keeps the password for the rest of the session.
 */
export function PasswordDialog({ kind, checking, error, onSubmit, onCancel }: Props) {
  const t = useT();
  const titleId = useId();
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  const cancel = (e: SyntheticEvent) => {
    e.preventDefault(); // Escape: closed by the job machine, not by the browser
    if (!checking) onCancel();
  };

  return (
    <dialog ref={dialog} className="password-dialog" aria-labelledby={titleId} onCancel={cancel}>
      <div className="password-dialog-icon" aria-hidden="true">
        <LockIcon />
      </div>
      <h1 id={titleId}>{t("password.title")}</h1>
      <p>{t(kind === "open" ? "password.bodyOpen" : "password.bodyExtract")}</p>
      <PasswordForm
        error={error}
        busy={checking}
        submitLabel={t("password.continue")}
        onSubmit={onSubmit}
        onCancel={onCancel}
      />
    </dialog>
  );
}
