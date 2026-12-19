import { useCallback, useEffect, useReducer, useRef } from "react";
import { commands, inTauri, useRustEvent } from "../ipc";
import { initialUpdateState, type UpdateState, updateReducer } from "./updateMachine";

export interface UpdateHandle {
  state: UpdateState;
  install: () => void;
  /** Refused by Rust while a job runs: the card says to wait meanwhile. */
  restart: () => void;
  notes: () => void;
  dismiss: () => void;
}

/**
 * The update offered by Rust. Read once at mount (the window may load after
 * the event), then follow the `update` event.
 */
export function useUpdate(): UpdateHandle {
  const [state, dispatch] = useReducer(updateReducer, initialUpdateState);
  // an event heard before the answer is newer than it
  const heard = useRef(false);

  useEffect(() => {
    if (!inTauri) return;
    let live = true;
    commands.updateState().then(
      (event) => live && !heard.current && event && dispatch({ type: "event", event }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, []);
  useRustEvent("update", (event) => {
    heard.current = true;
    dispatch({ type: "event", event });
  });

  return {
    state,
    install: () => void commands.installUpdate(),
    restart: () => void commands.restartToUpdate(),
    notes: () => void commands.updateNotes(),
    dismiss: useCallback(() => dispatch({ type: "dismiss" }), []),
  };
}
