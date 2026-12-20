import { describe, expect, it } from "vitest";
import type { JobEvent } from "../ipc/bindings/JobEvent";
import { initialJobState, isBusy, type JobState, jobReducer, type ReadRequest } from "./jobMachine";

const event = (run: number, e: JobEvent) => ({ type: "event", run, event: e }) as const;
const conflict = {
  name: "a.txt",
  folder: "Photos",
  existing: { kind: "file", size: 5, modified: 1 },
  incoming: { kind: "file", size: 6, modified: 2 },
  replacesFolders: false,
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

  it("follows a creation to the archive written", () => {
    const s = play(
      { type: "start", run: 1, kind: "create" },
      event(1, { kind: "started", job: 4, destination: "Photos.zip" }),
      event(1, { kind: "progress", percent: 60, current: "été.jpg" }),
      event(1, { kind: "created", name: "Photos 2.zip", size: 1234 }),
    );
    expect(s).toEqual({ status: "created", run: 1, kind: "create", job: 4, name: "Photos 2.zip", size: 1234 });
    expect(isBusy(s)).toBe(false);
    // a creation refused before it started (the form shows why): nothing on screen
    const refused = play({ type: "start", run: 2, kind: "create" }, { type: "settled", run: 2, started: false });
    expect(refused).toEqual({ status: "idle", run: 2 });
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

  describe("password at the first extraction", () => {
    const request = { kind: "extract", session: 3, target: { kind: "all" } } as const;
    const asked = play({ type: "start", run: 1, kind: "extract" }, { type: "needsPassword", run: 1, request });

    it("asks, refuses a wrong password, then starts the same request again", () => {
      expect(asked).toEqual({ status: "password", run: 1, kind: "extract", request, checking: false, error: null });
      expect(isBusy(asked)).toBe(true);
      let s = jobReducer(asked, { type: "checkPassword" });
      expect(s).toMatchObject({ checking: true });
      expect(jobReducer(s, { type: "abandon" })).toBe(s); // not while Rust checks
      s = jobReducer(s, { type: "passwordRejected", error: { kind: "wrongPasswordOrCorrupt" } });
      expect(s).toMatchObject({ status: "password", checking: false, error: { kind: "wrongPasswordOrCorrupt" } });
      s = jobReducer(s, { type: "checkPassword" });
      expect(s).toMatchObject({ checking: true, error: null });
      s = jobReducer(s, { type: "start", run: 2, kind: "extract" });
      expect(s).toEqual({ status: "waiting", run: 2, kind: "extract" });
    });

    it("can be abandoned, and ends when the archive was replaced", () => {
      expect(jobReducer(asked, { type: "abandon" })).toEqual({ status: "idle", run: 1 });
      const checking = jobReducer(asked, { type: "checkPassword" });
      expect(jobReducer(checking, { type: "passwordRejected", error: { kind: "cancelled" } })).toEqual({
        status: "idle",
        run: 1,
      });
    });

    it("ignores a late request for an older run", () => {
      const s = play({ type: "start", run: 1, kind: "extract" }, { type: "start", run: 2, kind: "open" });
      expect(jobReducer(s, { type: "needsPassword", run: 1, request })).toBe(s);
    });
  });

  describe("a drag", () => {
    it("is a job once dropped, with the Finder's folder as destination", () => {
      const s = play(
        { type: "start", run: 4, kind: "drag" },
        { type: "event", run: 4, event: { kind: "started", job: 9, destination: "Bureau" } },
        { type: "event", run: 4, event: { kind: "done", written: 3, skipped: 0 } },
      );
      expect(s).toMatchObject({ status: "done", kind: "drag", destination: "Bureau", written: 3 });
    });

    it("needs dragging again once the password is known", () => {
      const request: ReadRequest = { kind: "drag", session: 3, view: 2, ranges: [[0, 2]] };
      let s = play({ type: "start", run: 5, kind: "drag" }, { type: "needsPassword", run: 5, request });
      expect(jobReducer(s, { type: "unlocked" })).toBe(s); // only once Rust has checked it
      s = jobReducer(s, { type: "checkPassword" });
      expect(jobReducer(s, { type: "unlocked" })).toEqual({ status: "idle", run: 5 });
    });
  });

  describe("an addition", () => {
    it("keeps its offer while the password is asked, to start again with it", () => {
      const request: ReadRequest = { kind: "add", session: 3, dir: 7, offer: 2 };
      const s = play({ type: "start", run: 6, kind: "add" }, { type: "needsPassword", run: 6, request });
      expect(s).toMatchObject({ status: "password", kind: "add", request });
    });

    it("names the folder the files went into, with what was skipped", () => {
      const s = play(
        { type: "start", run: 7, kind: "add" },
        { type: "event", run: 7, event: { kind: "started", job: 11, destination: "Photos" } },
        { type: "event", run: 7, event: { kind: "conflict", conflict: { ...conflict, replacesFolders: true } } },
        { type: "answered" },
        { type: "event", run: 7, event: { kind: "done", written: 2, skipped: 1 } },
      );
      expect(s).toEqual({ status: "done", run: 7, kind: "add", job: 11, destination: "Photos", written: 2, skipped: 1 });
    });
  });
});
