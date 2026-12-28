import { type SyntheticEvent, useId } from "react";
import { useModal } from "../../hooks/useModal";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";

interface Props {
  /** The name of the single entry to delete; `null`: there are several. */
  name: string | null;
  count: number;
  onDelete: () => void;
  onClose: () => void;
}

/** An archive has no Trash: deleting is confirmed first, and Enter alone does not do it. */
export function DeleteDialog({ name, count, onDelete, onClose }: Props) {
  const t = useT();
  const format = useFormat();
  const titleId = useId();
  const dialog = useModal();
  const cancel = (e: SyntheticEvent) => {
    e.preventDefault();
    onClose();
  };
  return (
    <dialog ref={dialog} className="conflict" role="alertdialog" aria-labelledby={titleId} onCancel={cancel}>
      <h1 id={titleId}>{name === null ? format.plural("delete.titleMany", count) : t("delete.title", { name })}</h1>
      <p>{t(name === null ? "delete.bodyMany" : "delete.body")}</p>
      <div className="conflict-actions">
        <button type="button" className="secondary" data-autofocus onClick={onClose}>
          {t("delete.cancel")}
        </button>
        <button
          type="button"
          className="danger"
          onClick={() => {
            onClose();
            onDelete();
          }}
        >
          {t("delete.confirm")}
        </button>
      </div>
    </dialog>
  );
}
