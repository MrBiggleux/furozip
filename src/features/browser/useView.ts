import { useEffect, useState } from "react";
import { commands, type NodeId, type Sort, type ViewInfo } from "../../ipc";

/** A view, and the session it belongs to: older than the archive's for the instant a new view takes to arrive. */
export interface ShownView extends ViewInfo {
  session: number;
  /**
   * Counts the places shown: another folder, sort or search is a new one, the
   * same folder after a change to the archive is not. The list is keyed by it,
   * and keeps its scroll position and the focus.
   */
  place: number;
}

/**
 * Ask Rust for one folder, sorted and filtered. The previous view stays on
 * screen until the new one arrives, so the list never flashes empty; an answer
 * that arrives after the inputs changed again is dropped.
 *
 * `macFiles` is not sent: Rust reads it from the preferences. It is only a
 * dependency, so the folder is asked for again when it changes.
 */
export function useView(
  session: number,
  dir: NodeId,
  sort: Sort,
  query: string,
  macFiles: boolean,
): ShownView | null {
  const [view, setView] = useState<ShownView | null>(null);
  const { key, descending } = sort;
  useEffect(() => {
    let live = true;
    commands.openView(session, dir, { key, descending }, query === "" ? null : query).then(
      (info) => {
        if (!live || !info) return;
        setView((before) => {
          const same = before !== null && before.session !== session;
          return { ...info, session, place: same ? before.place : (before?.place ?? 0) + 1 };
        });
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [session, dir, key, descending, query, macFiles]);
  return view;
}
