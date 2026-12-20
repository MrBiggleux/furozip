import { useEffect, useState } from "react";
import { commands, type NodeId, type Sort, type ViewInfo } from "../../ipc";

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
): ViewInfo | null {
  const [view, setView] = useState<ViewInfo | null>(null);
  const { key, descending } = sort;
  useEffect(() => {
    let live = true;
    commands.openView(session, dir, { key, descending }, query === "" ? null : query).then(
      (info) => live && info && setView(info),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [session, dir, key, descending, query, macFiles]);
  return view;
}
