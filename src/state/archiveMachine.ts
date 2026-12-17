import type { AppError } from "../ipc/bindings/AppError";
import type { ArchiveEvent } from "../ipc/bindings/ArchiveEvent";
import type { ArchiveSummary } from "../ipc/bindings/ArchiveSummary";

/**
 * What the window shows. Each state carries exactly the data it needs: an
 * `open` state always has a summary, a `failed` one always has an error, and
 * TypeScript refuses to read `summary` before checking `status === "open"`.
 * (`unlocking` arrives with the password form.)
 */
export type ArchiveState =
  | { status: "idle" }
  | { status: "analyzing"; session: number; name: string }
  | { status: "locked"; session: number; name: string }
  | { status: "open"; session: number; summary: ArchiveSummary }
  | { status: "failed"; session: number; name: string; error: AppError };

/** Everything that can happen comes from Rust, as an `archive` event. */
export type ArchiveAction = ArchiveEvent;

export const initialArchiveState: ArchiveState = { status: "idle" };

function sessionOf(state: ArchiveState): number {
  return state.status === "idle" ? 0 : state.session;
}

/**
 * Pure: same state and event, same result. Sessions only grow, so an event
 * about an older archive (a late answer after another one was opened) is ignored.
 */
export function archiveReducer(state: ArchiveState, event: ArchiveAction): ArchiveState {
  const current = sessionOf(state);
  if (event.session < current) return state;
  // the same `opening` seen twice (event + state query on startup): keep what we know
  if (event.kind === "opening" && event.session === current) return state;
  switch (event.kind) {
    case "opening":
      return { status: "analyzing", session: event.session, name: event.name };
    case "opened":
      return { status: "open", session: event.session, summary: event.summary };
    case "locked":
      return { status: "locked", session: event.session, name: event.name };
    case "failed":
      return { status: "failed", session: event.session, name: event.name, error: event.error };
    default: {
      const unhandled: never = event;
      return unhandled;
    }
  }
}
