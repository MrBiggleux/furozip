import type { AppError } from "../ipc/bindings/AppError";
import type { ArchiveEvent } from "../ipc/bindings/ArchiveEvent";
import type { ArchiveSummary } from "../ipc/bindings/ArchiveSummary";

/**
 * Another archive opened while one is on screen: it takes its place once
 * read. `failed`: it did not open, a card says so and the archive stays.
 */
export type NextArchive =
  | { status: "opening"; session: number; name: string }
  | { status: "failed"; session: number; name: string; error: AppError };

/**
 * What the window shows. Each state carries exactly the data it needs: an
 * `open` state always has a summary, a `failed` one always has an error, and
 * TypeScript refuses to read `summary` before checking `status === "open"`.
 */
export type ArchiveState =
  | { status: "idle" }
  | { status: "analyzing"; session: number; name: string }
  /** Hidden names. `error`: the last password was refused. */
  | { status: "locked"; session: number; name: string; error: AppError | null; next: NextArchive | null }
  /** A password is on its way to Rust; the form waits. */
  | { status: "unlocking"; session: number; name: string; next: NextArchive | null }
  /**
   * `dir`: the folder to show first. `refreshed`: the same archive, read
   * again after a change; `origin` is then still the session it was first
   * opened in: the screen is keyed by it, and stays in place.
   */
  | {
      status: "open";
      session: number;
      origin: number;
      summary: ArchiveSummary;
      dir: number;
      refreshed: boolean;
      next: NextArchive | null;
    }
  | { status: "failed"; session: number; name: string; error: AppError };

/**
 * Rust's `archive` events, plus the two steps of a password attempt seen from
 * here (success needs no action of its own: Rust emits `opened`), and the
 * card about an archive that did not open put away.
 */
export type ArchiveAction =
  | ArchiveEvent
  | { kind: "unlock"; session: number }
  | { kind: "unlockFailed"; session: number; error: AppError }
  | { kind: "dismissNext"; session: number };

export const initialArchiveState: ArchiveState = { status: "idle" };

/** The other archive being opened, or that did not open; none unless one is on screen. */
export function nextOf(state: ArchiveState): NextArchive | null {
  return "next" in state ? state.next : null;
}

function sessionOf(state: ArchiveState): number {
  return state.status === "idle" ? 0 : state.session;
}

/**
 * Pure: same state and action, same result. Sessions only grow, so an action
 * about an older archive (a late answer after another one was opened) is ignored.
 */
export function archiveReducer(state: ArchiveState, action: ArchiveAction): ArchiveState {
  const current = sessionOf(state);
  if ("next" in state) {
    // about the other archive, whatever happened to the one on screen since
    const { next } = state;
    if (action.kind === "opening" && action.keepsOpen) {
      return { ...state, next: { status: "opening", session: action.session, name: action.name } };
    }
    if (action.kind === "failed" && next?.session === action.session) {
      return { ...state, next: { status: "failed", session: action.session, name: action.name, error: action.error } };
    }
    if (action.kind === "dismissNext") {
      return next?.session === action.session && next.status === "failed" ? { ...state, next: null } : state;
    }
  }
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
        origin: action.refreshed && state.status === "open" ? state.origin : action.session,
        summary: action.summary,
        dir: action.dir,
        refreshed: action.refreshed,
        // the archive on screen, unlocked or read again: the other one is still being read
        next: action.refreshed || action.session === current ? nextOf(state) : null,
      };
    case "locked":
      // already locked (a repeated state query): keep the error shown
      if (state.status === "locked" && action.session === current) return state;
      return { status: "locked", session: action.session, name: action.name, error: null, next: null };
    case "failed":
      return { status: "failed", session: action.session, name: action.name, error: action.error };
    case "unlock":
      if (state.status !== "locked" || action.session !== current) return state;
      return { status: "unlocking", session: state.session, name: state.name, next: state.next };
    case "unlockFailed":
      // `cancelled`: another archive replaced this one, its own events follow
      if (state.status !== "unlocking" || action.session !== current || action.error.kind === "cancelled") {
        return state;
      }
      return { status: "locked", session: state.session, name: state.name, error: action.error, next: state.next };
    case "dismissNext":
      return state;
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}
