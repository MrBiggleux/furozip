import { useCallback, useEffect, useReducer } from "react";
import { commands, inTauri, useRustEvent } from "../ipc";
import { asAppError } from "../ipc/errors";
import { type ArchiveState, archiveReducer, initialArchiveState, nextOf } from "./archiveMachine";

export interface ArchiveHandle {
  state: ArchiveState;
  /** Sends a password for a locked archive. Rust answers with `opened`, or the form asks again. */
  unlock: (password: string) => void;
  /** Puts away the card about an archive that did not open. */
  dismissNext: () => void;
}

/**
 * The archive state, driven by Rust's `archive` events. On mount it also asks
 * Rust where things stand: after a double-click in the Finder, the archive may
 * have started opening before this window was listening.
 */
export function useArchive(): ArchiveHandle {
  const [state, dispatch] = useReducer(archiveReducer, initialArchiveState);
  useRustEvent("archive", dispatch);
  useEffect(() => {
    if (!inTauri) return;
    commands.archiveState().then(
      (event) => event && dispatch(event),
      () => {},
    );
  }, []);

  const unlock = (password: string) => {
    if (state.status !== "locked") return;
    const { session } = state;
    dispatch({ kind: "unlock", session });
    commands.unlock(session, password).catch((error: unknown) => {
      dispatch({ kind: "unlockFailed", session, error: asAppError(error) });
    });
  };

  const nextSession = nextOf(state)?.session ?? null;
  // stable while the card is the same: its timer depends on it
  const dismissNext = useCallback(() => {
    if (nextSession !== null) dispatch({ kind: "dismissNext", session: nextSession });
  }, [nextSession]);

  return { state, unlock, dismissNext };
}
