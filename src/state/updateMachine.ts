import type { UpdateEvent } from "../ipc/bindings/UpdateEvent";
import type { UpdateStep } from "../ipc/bindings/UpdateStep";

/**
 * What the update card shows. Rust owns the update itself; this only follows
 * its `update` events, plus « Later » and « Close », which hide the card.
 */
export type UpdateState =
  | { status: "hidden" }
  | { status: "available"; version: string }
  | { status: "downloading"; version: string; percent: number | null }
  | { status: "ready"; version: string }
  | { status: "upToDate"; version: string }
  /** `version`: the update still offered, so « Try Again » makes sense. */
  | { status: "failed"; step: UpdateStep; detail: string; version: string | null };

export type UpdateAction = { type: "event"; event: UpdateEvent } | { type: "dismiss" };

export const initialUpdateState: UpdateState = { status: "hidden" };

function offered(state: UpdateState): string | null {
  switch (state.status) {
    case "available":
    case "downloading":
    case "failed":
      return state.version;
    default:
      return null;
  }
}

export function updateReducer(state: UpdateState, action: UpdateAction): UpdateState {
  if (action.type === "dismiss") {
    // an installed update cannot be put off: it is there at the next launch anyway
    return state.status === "downloading" ? state : initialUpdateState;
  }
  const { event } = action;
  switch (event.kind) {
    case "available":
      return { status: "available", version: event.version };
    case "downloading":
      return { status: "downloading", version: event.version, percent: event.percent };
    case "ready":
      return { status: "ready", version: event.version };
    case "upToDate":
      return { status: "upToDate", version: event.version };
    case "failed":
      return {
        status: "failed",
        step: event.step,
        detail: event.detail,
        // a failed check offers nothing; a failed installation can be retried
        version: event.step === "check" ? null : offered(state),
      };
    default: {
      const unhandled: never = event;
      return unhandled;
    }
  }
}
