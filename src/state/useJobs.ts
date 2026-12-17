import { useCallback, useEffect, useReducer, useRef } from "react";
import {
  type AppError,
  Channel,
  type ConflictChoice,
  commands,
  type ExtractTarget,
  type JobEvent,
} from "../ipc";
import { initialJobState, isBusy, type JobKind, type JobState, jobReducer } from "./jobMachine";

export interface Jobs {
  state: JobState;
  busy: boolean;
  extract: (session: number, target: ExtractTarget) => void;
  open: (session: number, view: number, index: number) => void;
  answer: (choice: ConflictChoice, applyToAll: boolean) => void;
  cancel: () => void;
  reveal: () => void;
  dismiss: () => void;
}

const ignore = () => {};

/** A rejected `invoke` carries the serialised `AppError`, or a plain string from Tauri itself. */
function asAppError(error: unknown): AppError {
  if (typeof error === "object" && error !== null && "kind" in error) return error as AppError;
  return { kind: "io", op: "ipc", detail: String(error) };
}

/**
 * The current job. Each start opens a fresh `Channel`: Rust pushes progress,
 * conflicts and the outcome through it, in order. The previous channel is
 * muted, and so is the last one when the owner unmounts: a message that
 * arrives later has nowhere to go.
 */
export function useJobs(): Jobs {
  const [state, dispatch] = useReducer(jobReducer, initialJobState);
  const runs = useRef(0);
  const channel = useRef<Channel<JobEvent> | null>(null);

  useEffect(
    () => () => {
      if (channel.current) channel.current.onmessage = ignore;
    },
    [],
  );

  const start = (kind: JobKind, call: (events: Channel<JobEvent>) => Promise<boolean>) => {
    if (isBusy(state)) return;
    runs.current += 1;
    const run = runs.current;
    if (channel.current) channel.current.onmessage = ignore;
    // the handler is set before the channel travels to Rust: nothing is missed
    const events = new Channel<JobEvent>((event) => dispatch({ type: "event", run, event }));
    channel.current = events;
    dispatch({ type: "start", run, kind });
    call(events).then(
      (started) => dispatch({ type: "settled", run, started }),
      (error: unknown) => dispatch({ type: "event", run, event: { kind: "failed", error: asAppError(error) } }),
    );
  };

  const job = "job" in state ? state.job : null;
  // stable: components may list it in effect dependencies
  const dismiss = useCallback(() => dispatch({ type: "dismiss" }), []);

  return {
    state,
    busy: isBusy(state),
    extract: (session, target) => start("extract", (events) => commands.extract(session, target, events)),
    open: (session, view, index) => start("open", (events) => commands.openEntry(session, view, index, events)),
    answer: (choice, applyToAll) => {
      if (state.status !== "conflict") return;
      dispatch({ type: "answered" });
      void commands.resolveConflict(state.job, choice, applyToAll);
    },
    cancel: () => {
      if (job !== null) void commands.cancelJob(job);
    },
    reveal: () => {
      if (job !== null) void commands.revealJob(job);
    },
    dismiss,
  };
}
