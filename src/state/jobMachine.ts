import type { AppError } from "../ipc/bindings/AppError";
import type { Conflict } from "../ipc/bindings/Conflict";
import type { JobEvent } from "../ipc/bindings/JobEvent";

export type JobKind = "extract" | "open";

/** Where a running job stands, as last reported by Rust. */
interface Running {
  run: number;
  kind: JobKind;
  job: number;
  destination: string;
  /** `null` until 7zz reports a first percentage. */
  percent: number | null;
  current: string | null;
}

/**
 * One job at a time. `run` numbers each start on this side: an event from an
 * older run (a channel replaced meanwhile) is ignored, like stale sessions in
 * the archive machine.
 */
export type JobState =
  | { status: "idle"; run: number }
  /** Asked for; Rust may still be showing the folder panel. Nothing on screen yet. */
  | { status: "waiting"; run: number; kind: JobKind }
  | ({ status: "running" } & Running)
  | ({ status: "conflict"; conflict: Conflict } & Running)
  | { status: "done"; run: number; kind: JobKind; job: number; destination: string; written: number; skipped: number }
  | { status: "failed"; run: number; kind: JobKind; destination: string | null; error: AppError }
  | { status: "cancelled"; run: number; kind: JobKind };

export type JobAction =
  | { type: "start"; run: number; kind: JobKind }
  /** The command answered: `started` false means nothing will come (panel cancelled). */
  | { type: "settled"; run: number; started: boolean }
  | { type: "event"; run: number; event: JobEvent }
  /** The conflict was answered: back to running until the next event. */
  | { type: "answered" }
  | { type: "dismiss" };

export const initialJobState: JobState = { status: "idle", run: 0 };

export function isBusy(state: JobState): boolean {
  return state.status === "waiting" || state.status === "running" || state.status === "conflict";
}

function running(state: JobState): Running | null {
  return state.status === "running" || state.status === "conflict"
    ? {
        run: state.run,
        kind: state.kind,
        job: state.job,
        destination: state.destination,
        percent: state.percent,
        current: state.current,
      }
    : null;
}

export function jobReducer(state: JobState, action: JobAction): JobState {
  switch (action.type) {
    case "start":
      return { status: "waiting", run: action.run, kind: action.kind };
    case "settled":
      if (action.run !== state.run || action.started || state.status !== "waiting") return state;
      return { status: "idle", run: state.run };
    case "answered": {
      const current = running(state);
      return state.status === "conflict" && current ? { status: "running", ...current } : state;
    }
    case "dismiss":
      return isBusy(state) ? state : { status: "idle", run: state.run };
    case "event":
      if (action.run !== state.run || state.status === "idle") return state;
      return onEvent(state, action.event);
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}

function onEvent(state: Exclude<JobState, { status: "idle" }>, event: JobEvent): JobState {
  const { run, kind } = state;
  const current = running(state);
  switch (event.kind) {
    case "started":
      return {
        status: "running",
        run,
        kind,
        job: event.job,
        destination: event.destination,
        percent: null,
        current: null,
      };
    case "progress":
      return current ? { ...current, status: "running", percent: event.percent, current: event.current } : state;
    case "conflict":
      return current ? { ...current, status: "conflict", conflict: event.conflict } : state;
    case "done":
      return current
        ? {
            status: "done",
            run,
            kind,
            job: current.job,
            destination: current.destination,
            written: event.written,
            skipped: event.skipped,
          }
        : state;
    case "failed":
      return { status: "failed", run, kind, destination: current?.destination ?? null, error: event.error };
    case "cancelled":
      return { status: "cancelled", run, kind };
    default: {
      const unhandled: never = event;
      return unhandled;
    }
  }
}
