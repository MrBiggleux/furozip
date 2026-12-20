import type { AppError } from "../ipc/bindings/AppError";
import type { ArchiveEvent } from "../ipc/bindings/ArchiveEvent";
import type { ArchiveSummary } from "../ipc/bindings/ArchiveSummary";

/**
 * What the window shows. Each state carries exactly the data it needs: an
 * `open` state always has a summary, a `failed` one always has an error, and
 * TypeScript refuses to read `summary` before checking `status === "open"`.
 */
export type ArchiveState =
  | { status: "idle" }
  | { status: "analyzing"; session: number; name: string }
  /** Hidden names. `error`: the last password was refused. */
  | { status: "locked"; session: number; name: string; error: AppError | null }
  /** A password is on its way to Rust; the form waits. */
  | { status: "unlocking"; session: number; name: string }
  /**
   * `dir`: the folder to show first. `refreshed`: the same archive, read
   * again after files were added to it.
   */
  | { status: "open"; session: number; summary: ArchiveSummary; dir: number; refreshed: boolean }
  | { status: "failed"; session: number; name: string; error: AppError };

/**
 * Rust's `archive` events, plus the two steps of a password attempt seen from
 * here. Success needs no action of its own: Rust emits `opened`.
 */
export type ArchiveAction =
  | ArchiveEvent
  | { kind: "unlock"; session: number }
  | { kind: "unlockFailed"; session: number; error: AppError };

export const initialArchiveState: ArchiveState = { status: "idle" };

function sessionOf(state: ArchiveState): number {
  return state.status === "idle" ? 0 : state.session;
}

/**
 * Pure: same state and action, same result. Sessions only grow, so an action
 * about an older archive (a late answer after another one was opened) is ignored.
 */
export function archiveReducer(state: ArchiveState, action: ArchiveAction): ArchiveState {
  const current = sessionOf(state);
  if (action.session < current) return state;
  switch (action.kind) {
    case "opening":
      // the same `opening` seen twice (event + state query on startup): keep what we know
      if (action.session === current) return state;
      return { status: "analyzing", session: action.session, name: action.name };
    case "opened":
      return {
        status: "open",
        session: action.session,
        summary: action.summary,
        dir: action.dir,
        refreshed: action.refreshed,
      };
    case "locked":
      // already locked (a repeated state query): keep the error shown
      if (state.status === "locked" && action.session === current) return state;
      return { status: "locked", session: action.session, name: action.name, error: null };
    case "failed":
      return { status: "failed", session: action.session, name: action.name, error: action.error };
    case "unlock":
      if (state.status !== "locked" || action.session !== current) return state;
      return { status: "unlocking", session: state.session, name: state.name };
    case "unlockFailed":
      // `cancelled`: another archive replaced this one, its own events follow
      if (state.status !== "unlocking" || action.session !== current || action.error.kind === "cancelled") {
        return state;
      }
      return { status: "locked", session: state.session, name: state.name, error: action.error };
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}
