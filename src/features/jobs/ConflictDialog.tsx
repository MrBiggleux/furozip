import { type SyntheticEvent, useEffect, useId, useRef, useState } from "react";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import type { Conflict, ConflictChoice, ItemInfo } from "../../ipc";

interface Props {
  conflict: Conflict;
  onAnswer: (choice: ConflictChoice, applyToAll: boolean) => void;
  onStop: () => void;
}

/**
 * "x already exists": a native modal <dialog>, like About. Escape means Stop,
 * as Cancel does in the Finder's own copy dialogs. Mounted for one question:
 * the job machine leaves the `conflict` state as soon as it is answered.
 */
export function ConflictDialog({ conflict, onAnswer, onStop }: Props) {
  const t = useT();
  const titleId = useId();
  const allId = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const [applyToAll, setApplyToAll] = useState(false);
  const folderKept = conflict.existing.kind === "dir";

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  const answer = (choice: ConflictChoice) => onAnswer(choice, applyToAll);
  const onCancel = (e: SyntheticEvent) => {
    e.preventDefault(); // Escape: the job decides what happens next
    onStop();
  };

  return (
    <dialog ref={dialog} className="conflict" aria-labelledby={titleId} onCancel={onCancel}>
      <h1 id={titleId}>{t("conflict.title", { name: conflict.name, folder: conflict.folder })}</h1>
      <p>{t("conflict.body")}</p>
      <dl className="conflict-items">
        <Item label={t("conflict.existing")} item={conflict.existing} />
        <Item label={t("conflict.incoming")} item={conflict.incoming} />
      </dl>
      {folderKept && <p className="conflict-note">{t("conflict.folderKept")}</p>}
      <label className="conflict-all" htmlFor={allId}>
        <input id={allId} type="checkbox" checked={applyToAll} onChange={(e) => setApplyToAll(e.target.checked)} />
        {t("conflict.applyToAll")}
      </label>
      <div className="conflict-actions">
        <button type="button" className="secondary conflict-stop" onClick={onStop}>
          {t("conflict.stop")}
        </button>
        <button type="button" className="secondary" onClick={() => answer("skip")}>
          {t("conflict.skip")}
        </button>
        <button type="button" className="secondary" onClick={() => answer("keepBoth")}>
          {t("conflict.keepBoth")}
        </button>
        <button type="button" autoFocus onClick={() => answer(folderKept ? "keepBoth" : "replace")}>
          {t("conflict.replace")}
        </button>
      </div>
    </dialog>
  );
}

function Item({ label, item }: { label: string; item: ItemInfo }) {
  const t = useT();
  const format = useFormat();
  const kind =
    item.kind === "dir" ? t("conflict.folder") : item.kind === "link" ? t("conflict.link") : null;
  const parts = [
    kind ?? (item.size === null ? null : format.size(item.size)),
    item.modified === null ? null : format.instant(item.modified),
  ].filter((part) => part !== null);
  return (
    <div>
      <dt>{label}</dt>
      <dd>{parts.join(" · ") || "—"}</dd>
    </div>
  );
}
