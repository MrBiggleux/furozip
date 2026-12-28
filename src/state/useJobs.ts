import { useCallback, useEffect, useReducer, useRef } from "react";
import {
  type AppError,
  type ArchiveEdit,
  Channel,
  type ConflictChoice,
  type CreateOptions,
  commands,
  type ExtractTarget,
  type Items,
  type JobEvent,
  type NodeId,
} from "../ipc";
import { asAppError } from "../ipc/errors";
import { initialJobState, isBusy, type JobRequest, type JobState, jobReducer } from "./jobMachine";

export interface Jobs {
  state: JobState;
  busy: boolean;
  extract: (session: number, target: ExtractTarget) => void;
  open: (session: number, view: number, index: number) => void;
  /**
   * Drags rows out of the window, while the mouse button is down. Nothing
   * shows until they are dropped; then the extraction runs like any other.
   */
  drag: (session: number, view: number, ranges: Array<[number, number]>) => void;
  /**
   * Creates an archive from a `create-request` offer. Resolves with the error
   * when Rust refuses it before starting (the form shows it), else `null`.
   */
  create: (offer: number, options: CreateOptions, password: string | null) => Promise<AppError | null>;
  /**
   * Adds the files of an `add-request` offer into the folder `dir` shown.
   * Rust then shows the archive again, in that folder.
   */
  add: (session: number, dir: NodeId, offer: number) => void;
  /**
   * Deletes, renames, creates a folder or pastes. Resolves with the error when
   * the name typed is refused (the field shows it), else `null`.
   */
  edit: (session: number, edit: ArchiveEdit) => Promise<AppError | null>;
  /** Puts entries on the system clipboard. */
  copy: (session: number, items: Items) => void;
  /** Answers the password dialog: checked by Rust, then the request starts again. */
  unlock: (password: string) => void;
  /** Closes the password dialog without extracting. */
  abandon: () => void;
  answer: (choice: ConflictChoice, applyToAll: boolean) => void;
  cancel: () => void;
  reveal: () => void;
  /** Opens the archive just created. */
  openCreated: () => void;
  dismiss: () => void;
}

const ignore = () => {};

function call(request: JobRequest, events: Channel<JobEvent>, password: string | null): Promise<boolean> {
  switch (request.kind) {
    case "extract":
      return commands.extract(request.session, request.target, events);
    case "open":
      return commands.openEntry(request.session, request.view, request.index, events);
    case "drag":
      // never replayed: the button that started it is up by now
      return Promise.resolve(false);
    case "create":
      return commands.createArchive(request.offer, request.options, password, events);
    case "add":
      return commands.addFiles(request.session, request.dir, request.offer, events);
    case "copy":
      return commands.copyEntries(request.session, request.items, events);
    case "delete":
    case "rename":
    case "newFolder":
    case "paste":
      return commands.editArchive(request.session, request.edit, events);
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
  const launch = (request: JobRequest, password: string | null = null): Promise<AppError | null> => {
    runs.current += 1;
    const run = runs.current;
    if (channel.current) channel.current.onmessage = ignore;
    // the handler is set before the channel travels to Rust: nothing is missed
    const events = new Channel<JobEvent>((event) => dispatch({ type: "event", run, event }));
    channel.current = events;
    dispatch({ type: "start", run, kind: request.kind });
    return call(request, events, password).then(
      (started) => {
        dispatch({ type: "settled", run, started });
        return null;
      },
      (reason: unknown) => {
        const error = asAppError(reason);
        if (request.kind === "create" || error.kind === "nameTaken" || error.kind === "invalidName") {
          // refused before it started: the form or the field is still open and says why
          dispatch({ type: "settled", run, started: false });
          return error;
        }
        if (error.kind === "passwordRequired") dispatch({ type: "needsPassword", run, request });
        else dispatch({ type: "event", run, event: { kind: "failed", error } });
        return null;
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
      if (!isBusy(state)) void launch({ kind: "extract", session, target });
    },
    open: (session, view, index) => {
      if (!isBusy(state)) void launch({ kind: "open", session, view, index });
    },
    drag: (session, view, ranges) => {
      if (isBusy(state)) return;
      runs.current += 1;
      const run = runs.current;
      if (channel.current) channel.current.onmessage = ignore;
      // no job yet: the first event, at the drop, starts one
      let dropped = false;
      const events = new Channel<JobEvent>((event) => {
        if (!dropped) {
          dropped = true;
          dispatch({ type: "start", run, kind: "drag" });
        }
        dispatch({ type: "event", run, event });
      });
      channel.current = events;
      commands.dragOut(session, view, ranges, events).then(ignore, (reason: unknown) => {
        const error = asAppError(reason);
        dispatch({ type: "start", run, kind: "drag" });
        if (error.kind === "passwordRequired") {
          dispatch({ type: "needsPassword", run, request: { kind: "drag", session, view, ranges } });
        } else {
          dispatch({ type: "event", run, event: { kind: "failed", error } });
        }
      });
    },
    add: (session, dir, offer) => {
      if (!isBusy(state)) void launch({ kind: "add", session, dir, offer });
    },
    edit: (session, edit) =>
      isBusy(state) ? Promise.resolve(null) : launch({ kind: edit.kind, session, edit }),
    copy: (session, items) => {
      if (!isBusy(state)) void launch({ kind: "copy", session, items });
    },
    create: (offer, options, password) =>
      isBusy(state) ? Promise.resolve(null) : launch({ kind: "create", offer, options }, password),
    unlock: (password) => {
      if (state.status !== "password" || state.checking) return;
      const { request } = state;
      dispatch({ type: "checkPassword" });
      commands.unlock(request.session, password).then(
        // a drag starts again only by dragging again
        () => (request.kind === "drag" ? dispatch({ type: "unlocked" }) : void launch(request)),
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
    openCreated: () => {
      if (state.status !== "created") return;
      void commands.openJob(state.job);
      dispatch({ type: "dismiss" });
    },
    dismiss,
  };
}
