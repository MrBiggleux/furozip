import { describe, expect, it } from "vitest";
import type { JobEvent } from "../ipc/bindings/JobEvent";
import { initialJobState, isBusy, type JobState, jobReducer } from "./jobMachine";

const event = (run: number, e: JobEvent) => ({ type: "event", run, event: e }) as const;
const conflict = {
  name: "a.txt",
  folder: "Photos",
  existing: { kind: "file", size: 5, modified: 1 },
  incoming: { kind: "file", size: 6, modified: 2 },
} as const;

function play(...actions: Parameters<typeof jobReducer>[1][]): JobState {
  return actions.reduce(jobReducer, initialJobState);
}

describe("jobReducer", () => {
  it("follows an extraction from start to finish", () => {
    let s = play({ type: "start", run: 1, kind: "extract" });
    expect(s.status).toBe("waiting");
    expect(isBusy(s)).toBe(true);
    s = jobReducer(s, event(1, { kind: "started", job: 7, destination: "Bureau" }));
    s = jobReducer(s, event(1, { kind: "progress", percent: 40, current: "a.txt" }));
    expect(s).toMatchObject({ status: "running", job: 7, percent: 40, current: "a.txt" });
    s = jobReducer(s, event(1, { kind: "conflict", conflict }));
    expect(s).toMatchObject({ status: "conflict", conflict: { name: "a.txt" } });
    s = jobReducer(s, { type: "answered" });
    expect(s).toMatchObject({ status: "running", percent: 40 });
    s = jobReducer(s, event(1, { kind: "done", written: 3, skipped: 1 }));
    expect(s).toEqual({ status: "done", run: 1, kind: "extract", job: 7, destination: "Bureau", written: 3, skipped: 1 });
    expect(isBusy(s)).toBe(false);
    expect(jobReducer(s, { type: "dismiss" })).toEqual({ status: "idle", run: 1 });
  });

  it("goes back to idle when the folder panel is cancelled", () => {
    const s = play({ type: "start", run: 1, kind: "extract" }, { type: "settled", run: 1, started: false });
    expect(s).toEqual({ status: "idle", run: 1 });
    // started: the events decide, whatever arrives first
    const t = play(
      { type: "start", run: 2, kind: "extract" },
      event(2, { kind: "started", job: 1, destination: "x" }),
      { type: "settled", run: 2, started: true },
    );
    expect(t.status).toBe("running");
  });

  it("ignores events from an older run", () => {
    const s = play(
      { type: "start", run: 1, kind: "open" },
      { type: "start", run: 2, kind: "extract" },
      event(1, { kind: "failed", error: { kind: "cancelled" } }),
      { type: "settled", run: 1, started: false },
    );
    expect(s).toEqual({ status: "waiting", run: 2, kind: "extract" });
  });

  it("cannot be dismissed while it runs", () => {
    const s = play({ type: "start", run: 1, kind: "extract" }, event(1, { kind: "started", job: 1, destination: "x" }));
    expect(jobReducer(s, { type: "dismiss" })).toBe(s);
  });

  it("keeps the destination of a failure", () => {
    const s = play(
      { type: "start", run: 1, kind: "extract" },
      event(1, { kind: "started", job: 1, destination: "Bureau" }),
      event(1, { kind: "failed", error: { kind: "passwordRequired" } }),
    );
    expect(s).toEqual({
      status: "failed",
      run: 1,
      kind: "extract",
      destination: "Bureau",
      error: { kind: "passwordRequired" },
    });
  });
});
