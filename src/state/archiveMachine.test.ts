import { describe, expect, it } from "vitest";
import type { ArchiveSummary } from "../ipc/bindings/ArchiveSummary";
import { archiveReducer, type ArchiveState, initialArchiveState } from "./archiveMachine";

const summary: ArchiveSummary = {
  name: "a.zip",
  format: "zip",
  encryption: "none",
  namesHidden: false,
  contentEncrypted: false,
  entries: 3,
  totalSize: 10,
  rootCount: 1,
  unsafeEntries: [],
};

describe("archiveReducer", () => {
  it("goes from idle to analyzing to open", () => {
    let state: ArchiveState = initialArchiveState;
    state = archiveReducer(state, { kind: "opening", session: 1, name: "a.zip" });
    expect(state).toEqual({ status: "analyzing", session: 1, name: "a.zip" });
    state = archiveReducer(state, { kind: "opened", session: 1, summary });
    expect(state).toEqual({ status: "open", session: 1, summary });
  });

  it("ignores a late answer about a replaced archive", () => {
    let state = archiveReducer(initialArchiveState, { kind: "opening", session: 1, name: "a.zip" });
    state = archiveReducer(state, { kind: "opening", session: 2, name: "b.7z" });
    const after = archiveReducer(state, { kind: "failed", session: 1, name: "a.zip", error: { kind: "unsupported" } });
    expect(after).toBe(state);
  });

  it("accepts a result whose opening it never saw", () => {
    const state = archiveReducer(initialArchiveState, { kind: "locked", session: 3, name: "secret.7z" });
    expect(state).toEqual({ status: "locked", session: 3, name: "secret.7z", error: null });
  });

  it("does not go back to analyzing when the start-up query answers late", () => {
    let state = archiveReducer(initialArchiveState, { kind: "opened", session: 4, summary });
    state = archiveReducer(state, { kind: "opening", session: 4, name: "a.zip" });
    expect(state.status).toBe("open");
  });

  describe("hidden names", () => {
    const locked = archiveReducer(initialArchiveState, { kind: "locked", session: 5, name: "x.7z" });
    const wrong = { kind: "wrongPasswordOrCorrupt" } as const;

    it("retries without reopening: locked, unlocking, locked with the error, unlocking, open", () => {
      let state = archiveReducer(locked, { kind: "unlock", session: 5 });
      expect(state).toEqual({ status: "unlocking", session: 5, name: "x.7z" });
      state = archiveReducer(state, { kind: "unlockFailed", session: 5, error: wrong });
      expect(state).toEqual({ status: "locked", session: 5, name: "x.7z", error: wrong });
      state = archiveReducer(state, { kind: "unlock", session: 5 });
      expect(state.status).toBe("unlocking");
      state = archiveReducer(state, { kind: "opened", session: 5, summary });
      expect(state).toEqual({ status: "open", session: 5, summary });
    });

    it("keeps the error when the start-up query repeats `locked`", () => {
      const failed = archiveReducer(
        archiveReducer(locked, { kind: "unlock", session: 5 }),
        { kind: "unlockFailed", session: 5, error: wrong },
      );
      expect(archiveReducer(failed, { kind: "locked", session: 5, name: "x.7z" })).toBe(failed);
    });

    it("ignores a refusal that arrives after another archive was opened", () => {
      let state = archiveReducer(locked, { kind: "unlock", session: 5 });
      state = archiveReducer(state, { kind: "opening", session: 6, name: "y.zip" });
      expect(archiveReducer(state, { kind: "unlockFailed", session: 5, error: wrong })).toBe(state);
    });

    it("only unlocks a locked archive, and drops a cancelled attempt", () => {
      const open = archiveReducer(initialArchiveState, { kind: "opened", session: 7, summary });
      expect(archiveReducer(open, { kind: "unlock", session: 7 })).toBe(open);
      const unlocking = archiveReducer(locked, { kind: "unlock", session: 5 });
      expect(archiveReducer(unlocking, { kind: "unlockFailed", session: 5, error: { kind: "cancelled" } })).toBe(
        unlocking,
      );
    });
  });
});
