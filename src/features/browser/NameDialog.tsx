import { type FormEvent, type SyntheticEvent, useId, useRef, useState } from "react";
import { useModal } from "../../hooks/useModal";
import { useT } from "../../i18n";
import type { AppError } from "../../ipc";
import { errorMessage } from "../../ipc/errors";

interface Props {
  title: string;
  initial: string;
  submitLabel: string;
  /** Resolves with the refusal, shown under the field, or `null` once it is under way. */
  onSubmit: (name: string) => Promise<AppError | null>;
  onClose: () => void;
}

/** Asks for a folder's name: a new folder, or one of the sidebar to rename. */
export function NameDialog({ title, initial, submitLabel, onSubmit, onClose }: Props) {
  const t = useT();
  const titleId = useId();
  const fieldId = useId();
  const errorId = useId();
  const dialog = useModal();
  const field = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(initial);
  const [error, setError] = useState<AppError | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const refusal = await onSubmit(name.trim());
    if (refusal) {
      setError(refusal);
      field.current?.select();
    } else onClose();
  };
  const cancel = (e: SyntheticEvent) => {
    e.preventDefault(); // Escape: React removes the dialog, not the browser
    onClose();
  };

  return (
    <dialog ref={dialog} className="conflict name-dialog" aria-labelledby={titleId} onCancel={cancel}>
      <h1 id={titleId}>{title}</h1>
      <form onSubmit={(e) => void submit(e)}>
        <label className="visually-hidden" htmlFor={fieldId}>
          {t("name.label")}
        </label>
        <input
          ref={field}
          id={fieldId}
          data-autofocus
          value={name}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errorId : undefined}
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
        />
        <div className="name-notes">
          {error && (
            <p id={errorId} role="alert">
              {errorMessage(t, error)}
            </p>
          )}
        </div>
        <div className="conflict-actions">
          <button type="button" className="secondary" onClick={onClose}>
            {t("name.cancel")}
          </button>
          <button type="submit" disabled={name.trim() === ""}>
            {submitLabel}
          </button>
        </div>
      </form>
    </dialog>
  );
}
