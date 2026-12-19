import { describe, expect, it } from "vitest";
import type { UpdateEvent } from "../ipc/bindings/UpdateEvent";
import { initialUpdateState, type UpdateState, updateReducer } from "./updateMachine";

const event = (e: UpdateEvent) => ({ type: "event", event: e }) as const;

function play(...actions: Parameters<typeof updateReducer>[1][]): UpdateState {
  return actions.reduce(updateReducer, initialUpdateState);
}

describe("updateReducer", () => {
  it("follows an update from the offer to the restart", () => {
    let s = play(event({ kind: "available", version: "0.2.0" }));
    expect(s).toEqual({ status: "available", version: "0.2.0" });
    s = updateReducer(s, event({ kind: "downloading", version: "0.2.0", percent: null }));
    expect(s).toEqual({ status: "downloading", version: "0.2.0", percent: null });
    s = updateReducer(s, event({ kind: "downloading", version: "0.2.0", percent: 57 }));
    expect(s).toMatchObject({ percent: 57 });
    s = updateReducer(s, event({ kind: "ready", version: "0.2.0" }));
    expect(s).toEqual({ status: "ready", version: "0.2.0" });
  });

  it("keeps the version after a failed installation, so it can be retried", () => {
    const s = play(
      event({ kind: "available", version: "0.2.0" }),
      event({ kind: "downloading", version: "0.2.0", percent: 10 }),
      event({ kind: "failed", step: "install", detail: "signature" }),
    );
    expect(s).toEqual({ status: "failed", step: "install", detail: "signature", version: "0.2.0" });
  });

  it("offers nothing after a failed check", () => {
    const s = play(event({ kind: "failed", step: "check", detail: "offline" }));
    expect(s).toEqual({ status: "failed", step: "check", detail: "offline", version: null });
  });

  it("hides on Later and Close, but not during a download", () => {
    expect(play(event({ kind: "available", version: "0.2.0" }), { type: "dismiss" })).toEqual(initialUpdateState);
    expect(play(event({ kind: "upToDate", version: "0.1.0" }), { type: "dismiss" })).toEqual(initialUpdateState);
    const downloading = play(event({ kind: "downloading", version: "0.2.0", percent: 3 }), { type: "dismiss" });
    expect(downloading.status).toBe("downloading");
  });
});
