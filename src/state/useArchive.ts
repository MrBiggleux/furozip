import { useEffect, useReducer } from "react";
import { commands, inTauri, useRustEvent } from "../ipc";
import { type ArchiveState, archiveReducer, initialArchiveState } from "./archiveMachine";

/**
 * The archive state, driven by Rust's `archive` events. On mount it also asks
 * Rust where things stand: after a double-click in the Finder, the archive may
 * have started opening before this window was listening.
 */
export function useArchive(): ArchiveState {
  const [state, dispatch] = useReducer(archiveReducer, initialArchiveState);
  useRustEvent("archive", dispatch);
  useEffect(() => {
    if (!inTauri) return;
    commands.archiveState().then(
      (event) => event && dispatch(event),
      () => {},
    );
  }, []);
  return state;
}
