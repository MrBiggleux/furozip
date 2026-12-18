import { type FormEvent, type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import type { AppError } from "../../ipc";
import { errorMessage } from "../../ipc/errors";

interface Props {
  /** Shown under the field; a new error object shakes the form and selects the field again. */
  error: AppError | null;
  /** The password is on its way: the form waits. */
  busy: boolean;
  submitLabel: string;
  onSubmit: (password: string) => void;
  /** A Cancel button, for the dialog. */
  onCancel?: () => void;
}

const shake: Keyframe[] = [0, -8, 7, -5, 3, 0].map((x) => ({ transform: `translateX(${x}px)` }));

/**
 * The password field is uncontrolled: React state never holds the password.
 * The DOM keeps the only copy until it is sent, then the field is emptied at
 * once, whatever Rust answers. A controlled `<input value={password}>` would
 * keep it in state, in every render's props, and in the developer tools.
 */
export function PasswordForm({ error, busy, submitLabel, onSubmit, onCancel }: Props) {
  const t = useT();
  const format = useFormat();
  const form = useRef<HTMLFormElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [capsLock, setCapsLock] = useState(false);
  const fieldId = useId();
  const errorId = useId();
  const capsId = useId();

  useEffect(() => {
    field.current?.focus();
    if (!error) return;
    if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      form.current?.animate(shake, { duration: 360, easing: "ease-out" });
    }
  }, [error]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const input = field.current;
    if (!input || busy || input.value === "") return;
    const password = input.value;
    input.value = "";
    onSubmit(password);
  };

  // the Caps Lock state is only known from key events: checked on each key
  const watchCaps = (e: KeyboardEvent) => setCapsLock(e.getModifierState("CapsLock"));

  const describedBy = [error ? errorId : null, capsLock ? capsId : null].filter(Boolean).join(" ") || undefined;

  return (
    <form ref={form} className="password-form" onSubmit={submit} aria-busy={busy}>
      <label htmlFor={fieldId}>{t("password.label")}</label>
      <input
        ref={field}
        id={fieldId}
        type="password"
        required
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        readOnly={busy}
        aria-invalid={error ? true : undefined}
        aria-describedby={describedBy}
        onKeyDown={watchCaps}
        onKeyUp={watchCaps}
      />
      <div className="password-notes">
        {error && (
          <p id={errorId} className="password-error" role="alert">
            {errorMessage(t, error, format.size)}
          </p>
        )}
        {capsLock && (
          <p id={capsId} className="password-caps">
            {t("password.capsLock")}
          </p>
        )}
      </div>
      <div className="password-actions">
        {onCancel && (
          <button type="button" className="secondary" onClick={onCancel}>
            {t("password.cancel")}
          </button>
        )}
        <button type="submit" disabled={busy}>
          {busy ? <span className="spinner spinner-small" aria-hidden="true" /> : null}
          {submitLabel}
        </button>
      </div>
    </form>
  );
}
