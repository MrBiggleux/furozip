import type { ReactNode } from "react";
import { useT } from "../i18n";
import type { DragHover, DropZone } from "../ipc";
import { AddIcon, CompressIcon, OpenIcon } from "./Icons";

/** The zones side by side, left to right: the same order Rust uses to find the one under the pointer. */
export function dropZones(hover: DragHover): DropZone[] {
  const zones: DropZone[] = [];
  if (hover.canOpen) zones.push("open");
  if (hover.canAdd) zones.push("add");
  zones.push("compress");
  return zones;
}

/**
 * Shown while files are dragged over the window; Rust receives the drop and
 * says which zone is under the pointer. One file can be opened; anything can
 * be added to the open archive, in the folder shown, when it takes files; and
 * anything can be compressed into a new archive.
 */
export function DropOverlay({ hover }: { hover: DragHover }) {
  const t = useT();
  if (!hover.active) return null;
  const zones = dropZones(hover);
  const card: Record<DropZone, { icon: ReactNode; text: string }> = {
    open: { icon: <OpenIcon width={28} height={28} />, text: t("drop.open") },
    add: { icon: <AddIcon width={28} height={28} />, text: t("drop.add") },
    compress: { icon: <CompressIcon width={28} height={28} />, text: t("drop.compress") },
  };
  const split = zones.length > 1;
  return (
    <div
      className={`drop${split ? " drop-split" : ""}`}
      style={split ? { gridTemplateColumns: `repeat(${zones.length}, 1fr)` } : undefined}
      aria-hidden="true"
    >
      {zones.map((zone) => (
        <div key={zone} className={`drop-zone${hover.zone === zone ? " drop-zone-active" : ""}`}>
          <div className="drop-card">
            {card[zone].icon}
            <span>{card[zone].text}</span>
          </div>
        </div>
      ))}
    </div>
  );
}
