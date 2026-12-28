import type { AppError } from "../ipc/bindings/AppError";
import type { ArchiveEdit } from "../ipc/bindings/ArchiveEdit";
import type { Conflict } from "../ipc/bindings/Conflict";
import type { CreateOptions } from "../ipc/bindings/CreateOptions";
import type { ExtractTarget } from "../ipc/bindings/ExtractTarget";
import type { Items } from "../ipc/bindings/Items";
import type { JobEvent } from "../ipc/bindings/JobEvent";

/**
 * What was asked for: kept to ask again once the password is known. A
 * creation's password is not part of it: it goes to Rust once, never into state.
 */
export type JobRequest =
  | { kind: "extract"; session: number; target: ExtractTarget }
  | { kind: "open"; session: number; view: number; index: number }
  /** Rows dragged out of the window: a job only once they are dropped. */
  | { kind: "drag"; session: number; view: number; ranges: Array<[number, number]> }
  | { kind: "create"; offer: number; options: CreateOptions }
  /** Files Rust offered (`add-request`), into the folder `dir` shown. */
  | { kind: "add"; session: number; dir: number; offer: number }
  /** « delete », « rename », « newFolder » or « paste ». */
  | { kind: ArchiveEdit["kind"]; session: number; edit: ArchiveEdit }
  /** Onto the system clipboard. */
  | { kind: "copy"; session: number; items: Items };

export type JobKind = JobRequest["kind"];

/** Rust asks for a password only for an archive already open, never to create one. */
export type ReadRequest = Exclude<JobRequest, { kind: "create" }>;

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
  /**
   * Rust answered `passwordRequired`: the dialog asks, `unlock` checks, and the
   * same request starts again. `checking`: a password is on its way.
   */
  | { status: "password"; run: number; kind: JobKind; request: ReadRequest; checking: boolean; error: AppError | null }
  | ({ status: "running" } & Running)
  | ({ status: "conflict"; conflict: Conflict } & Running)
  | { status: "done"; run: number; kind: JobKind; job: number; destination: string; written: number; skipped: number }
  /** `name`: the archive's file name, perhaps with " 2" added. */
  | { status: "created"; run: number; kind: JobKind; job: number; name: string; size: number }
  | { status: "failed"; run: number; kind: JobKind; destination: string | null; error: AppError }
  | { status: "cancelled"; run: number; kind: JobKind };

export type JobAction =
  | { type: "start"; run: number; kind: JobKind }
  /** The command answered: `started` false means nothing will come (panel cancelled). */
  | { type: "settled"; run: number; started: boolean }
  | { type: "needsPassword"; run: number; request: ReadRequest }
  | { type: "checkPassword" }
  | { type: "passwordRejected"; error: AppError }
  /** The password was right, and nothing starts again: a drag cannot be replayed. */
  | { type: "unlocked" }
  /** The password dialog was cancelled. */
  | { type: "abandon" }
  | { type: "event"; run: number; event: JobEvent }
  /** The conflict was answered: back to running until the next event. */
  | { type: "answered" }
  | { type: "dismiss" };

export const initialJobState: JobState = { status: "idle", run: 0 };

export function isBusy(state: JobState): boolean {
  return (
    state.status === "waiting" ||
    state.status === "password" ||
    state.status === "running" ||
    state.status === "conflict"
  );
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
    case "needsPassword":
      if (action.run !== state.run || state.status !== "waiting") return state;
      return { status: "password", run: state.run, kind: state.kind, request: action.request, checking: false, error: null };
    case "checkPassword":
      return state.status === "password" && !state.checking ? { ...state, checking: true, error: null } : state;
    case "passwordRejected":
      if (state.status !== "password") return state;
      // `cancelled`: the archive was replaced meanwhile, nothing left to unlock
      if (action.error.kind === "cancelled") return { status: "idle", run: state.run };
      return { ...state, checking: false, error: action.error };
    case "unlocked":
      return state.status === "password" && state.checking ? { status: "idle", run: state.run } : state;
    case "abandon":
      return state.status === "password" && !state.checking ? { status: "idle", run: state.run } : state;
    case "answered": {
      const current = running(state);
      return state.status === "conflict" && current ? { status: "running", ...current } : state;
    }
    case "dismiss":
      return isBusy(state) ? state : { status: "idle", run: state.run };
    case "event":
      if (action.run !== state.run || state.status === "idle" || state.status === "password") return state;
      return onEvent(state, action.event);
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}

function onEvent(state: Exclude<JobState, { status: "idle" | "password" }>, event: JobEvent): JobState {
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
    case "created":
      return current ? { status: "created", run, kind, job: current.job, name: event.name, size: event.size } : state;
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
