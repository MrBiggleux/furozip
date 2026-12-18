import { useT } from "../i18n";
import type { DragHover } from "../ipc";
import { CompressIcon, OpenIcon } from "./Icons";

/**
 * Shown while files are dragged over the window; Rust receives the drop and
 * says which zone is under the pointer. One file: open it (left) or compress
 * it (right). Anything else: compress only.
 */
export function DropOverlay({ hover }: { hover: DragHover }) {
  const t = useT();
  if (!hover.active) return null;
  return (
    <div className={`drop${hover.canOpen ? " drop-split" : ""}`} aria-hidden="true">
      {hover.canOpen && (
        <div className={`drop-zone${hover.zone === "open" ? " drop-zone-active" : ""}`}>
          <div className="drop-card">
            <OpenIcon width={28} height={28} />
            <span>{t("drop.open")}</span>
          </div>
        </div>
      )}
      <div className={`drop-zone${hover.zone === "compress" ? " drop-zone-active" : ""}`}>
        <div className="drop-card">
          <CompressIcon width={28} height={28} />
          <span>{t("drop.compress")}</span>
        </div>
      </div>
    </div>
  );
}
