import { useCallback, useEffect, useReducer, useRef } from "react";
import { Channel, type ConflictChoice, commands, type ExtractTarget, type JobEvent } from "../ipc";
import { asAppError } from "../ipc/errors";
import { initialJobState, isBusy, type JobRequest, type JobState, jobReducer } from "./jobMachine";

export interface Jobs {
  state: JobState;
  busy: boolean;
  extract: (session: number, target: ExtractTarget) => void;
  open: (session: number, view: number, index: number) => void;
  /** Answers the password dialog: checked by Rust, then the request starts again. */
  unlock: (password: string) => void;
  /** Closes the password dialog without extracting. */
  abandon: () => void;
  answer: (choice: ConflictChoice, applyToAll: boolean) => void;
  cancel: () => void;
  reveal: () => void;
  dismiss: () => void;
}

const ignore = () => {};

function call(request: JobRequest, events: Channel<JobEvent>): Promise<boolean> {
  switch (request.kind) {
    case "extract":
      return commands.extract(request.session, request.target, events);
    case "open":
      return commands.openEntry(request.session, request.view, request.index, events);
    default: {
      const unhandled: never = request;
      return unhandled;
    }
  }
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

  // No busy check here: retrying after a password starts from the `password` state.
  const launch = (request: JobRequest) => {
    runs.current += 1;
    const run = runs.current;
    if (channel.current) channel.current.onmessage = ignore;
    // the handler is set before the channel travels to Rust: nothing is missed
    const events = new Channel<JobEvent>((event) => dispatch({ type: "event", run, event }));
    channel.current = events;
    dispatch({ type: "start", run, kind: request.kind });
    call(request, events).then(
      (started) => dispatch({ type: "settled", run, started }),
      (reason: unknown) => {
        const error = asAppError(reason);
        if (error.kind === "passwordRequired") dispatch({ type: "needsPassword", run, request });
        else dispatch({ type: "event", run, event: { kind: "failed", error } });
      },
    );
  };

  const job = "job" in state ? state.job : null;
  // stable: components may list it in effect dependencies
  const dismiss = useCallback(() => dispatch({ type: "dismiss" }), []);

  return {
    state,
    busy: isBusy(state),
    extract: (session, target) => {
      if (!isBusy(state)) launch({ kind: "extract", session, target });
    },
    open: (session, view, index) => {
      if (!isBusy(state)) launch({ kind: "open", session, view, index });
    },
    unlock: (password) => {
      if (state.status !== "password" || state.checking) return;
      const { request } = state;
      dispatch({ type: "checkPassword" });
      commands.unlock(request.session, password).then(
        () => launch(request),
        (reason: unknown) => dispatch({ type: "passwordRejected", error: asAppError(reason) }),
      );
    },
    abandon: () => dispatch({ type: "abandon" }),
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
