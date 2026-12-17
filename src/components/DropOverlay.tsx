import { useT } from "../i18n";
import { OpenIcon } from "./Icons";

/** Shown while files are dragged over the window; Rust receives the drop. */
export function DropOverlay({ visible }: { visible: boolean }) {
  const t = useT();
  if (!visible) return null;
  return (
    <div className="drop" aria-hidden="true">
      <div className="drop-card">
        <OpenIcon width={28} height={28} />
        <span>{t("drop.title")}</span>
      </div>
    </div>
  );
}
