import { type KeyboardEvent, type SyntheticEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useT } from "../../i18n";
import { type AppError } from "../../ipc";
import { errorMessage } from "../../ipc/errors";
import { stemLength } from "./names";

/** The row whose name is being typed (`pending: null`), or was just typed and is being written. */
export interface Naming {
  index: number;
  pending: string | null;
}

interface Props {
  name: string;
  isFolder: boolean;
  /** Resolves with the refusal, or `null` once the archive is being rewritten. */
  onRename: (name: string) => Promise<AppError | null>;
  /** `keyboard`: the list should take the focus back. */
  onClose: (keyboard: boolean) => void;
}

const stop = (e: SyntheticEvent) => e.stopPropagation();

/**
 * A name edited in place, as in the Finder: the extension is left out of the
 * selection, Enter or a click elsewhere renames, Escape gives up. A name that
 * is refused stays in the field, with the reason under it.
 */
export function NameField({ name, isFolder, onRename, onClose }: Props) {
  const t = useT();
  const field = useRef<HTMLInputElement>(null);
  const [refused, setRefused] = useState<{ name: string; message: string; left: number; top: number } | null>(null);
  // a commit is on its way: Enter, then the blur it causes, must count once
  const settled = useRef(false);

  // before the first paint: no frame shows the whole name selected
  useLayoutEffect(() => {
    field.current?.focus({ preventScroll: true });
    field.current?.setSelectionRange(0, isFolder ? name.length : stemLength(name));
  }, [name, isFolder]);

  useEffect(() => {
    if (refused) field.current?.select();
  }, [refused]);

  const commit = async (keyboard: boolean) => {
    const input = field.current;
    if (!input || settled.current) return;
    const typed = input.value.trim();
    // leaving the field after a refusal: enough said
    if (typed === "" || typed === name || (!keyboard && typed === refused?.name)) {
      settled.current = true;
      onClose(keyboard);
      return;
    }
    settled.current = true;
    const error = await onRename(typed);
    if (!error) {
      onClose(keyboard);
      return;
    }
    settled.current = false;
    const box = input.getBoundingClientRect();
    setRefused({ name: typed, message: errorMessage(t, error), left: box.left, top: box.bottom + 4 });
  };

  const onKeyDown = (e: KeyboardEvent) => {
    e.stopPropagation(); // the arrows move in the text, not in the list
    if (e.key === "Enter") {
      e.preventDefault();
      void commit(true);
    } else if (e.key === "Escape") {
      e.preventDefault();
      settled.current = true;
      onClose(true);
    }
  };

  return (
    <>
      <input
        ref={field}
        className="name-field"
        defaultValue={name}
        aria-label={t("name.label")}
        aria-invalid={refused ? true : undefined}
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        onKeyDown={onKeyDown}
        onBlur={() => void commit(false)}
        onChange={() => refused && setRefused(null)}
        onMouseDown={stop}
        onDoubleClick={stop}
        onContextMenu={stop}
      />
      {/* outside the row, which would cut it off */}
      {refused &&
        createPortal(
          <p className="name-refused" role="alert" style={{ left: refused.left, top: refused.top }}>
            {refused.message}
          </p>,
          document.body,
        )}
    </>
  );
}
