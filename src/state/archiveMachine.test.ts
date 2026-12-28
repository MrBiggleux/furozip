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
  updatable: true,
};

describe("archiveReducer", () => {
  it("goes from idle to analyzing to open", () => {
    let state: ArchiveState = initialArchiveState;
    state = archiveReducer(state, { kind: "opening", session: 1, name: "a.zip", keepsOpen: false });
    expect(state).toEqual({ status: "analyzing", session: 1, name: "a.zip" });
    state = archiveReducer(state, { kind: "opened", session: 1, summary, dir: 0, refreshed: false });
    expect(state).toEqual({ status: "open", session: 1, origin: 1, summary, dir: 0, refreshed: false, next: null });
  });

  it("shows an archive read again in its folder, on the same screen", () => {
    const open = archiveReducer(initialArchiveState, { kind: "opened", session: 3, summary, dir: 0, refreshed: false });
    const added = { ...summary, entries: 4 };
    const state = archiveReducer(open, { kind: "opened", session: 4, summary: added, dir: 7, refreshed: true });
    expect(state).toEqual({ status: "open", session: 4, origin: 3, summary: added, dir: 7, refreshed: true, next: null });
  });

  describe("another archive opened over the one on screen", () => {
    const open = archiveReducer(initialArchiveState, { kind: "opened", session: 3, summary, dir: 2, refreshed: false });
    const opening = archiveReducer(open, { kind: "opening", session: 5, name: "note.txt", keepsOpen: true });
    const error = { kind: "unsupported" } as const;

    it("keeps the archive while it is read, and when it does not open", () => {
      expect(opening).toEqual({ ...open, next: { status: "opening", session: 5, name: "note.txt" } });
      const failed = archiveReducer(opening, { kind: "failed", session: 5, name: "note.txt", error });
      expect(failed).toEqual({ ...open, next: { status: "failed", session: 5, name: "note.txt", error } });
      expect(archiveReducer(failed, { kind: "dismissNext", session: 5 })).toEqual(open);
    });

    it("gives way to it once open", () => {
      const b = { ...summary, name: "b.zip" };
      const state = archiveReducer(opening, { kind: "opened", session: 5, summary: b, dir: 0, refreshed: false });
      expect(state).toEqual({ status: "open", session: 5, origin: 5, summary: b, dir: 0, refreshed: false, next: null });
    });

    it("still hears about it after files were added to the archive on screen", () => {
      let state = archiveReducer(opening, { kind: "opened", session: 6, summary, dir: 2, refreshed: true });
      expect(state).toMatchObject({ session: 6, next: { status: "opening", session: 5 } });
      state = archiveReducer(state, { kind: "failed", session: 5, name: "note.txt", error });
      expect(state).toMatchObject({ status: "open", session: 6, next: { status: "failed" } });
    });

    it("keeps the password form too, even if the password is accepted meanwhile", () => {
      let state = archiveReducer(initialArchiveState, { kind: "locked", session: 3, name: "x.7z" });
      state = archiveReducer(state, { kind: "unlock", session: 3 });
      state = archiveReducer(state, { kind: "opening", session: 5, name: "note.txt", keepsOpen: true });
      expect(state).toMatchObject({ status: "unlocking", session: 3, next: { status: "opening" } });
      state = archiveReducer(state, { kind: "opened", session: 3, summary, dir: 0, refreshed: false });
      state = archiveReducer(state, { kind: "failed", session: 5, name: "note.txt", error });
      expect(state).toMatchObject({ status: "open", session: 3, next: { status: "failed", session: 5 } });
    });

    it("ignores one replaced by a third", () => {
      const third = archiveReducer(opening, { kind: "opening", session: 7, name: "c.zip", keepsOpen: true });
      expect(archiveReducer(third, { kind: "dismissNext", session: 5 })).toBe(third);
    });
  });

  it("ignores a late answer about a replaced archive", () => {
    let state = archiveReducer(initialArchiveState, { kind: "opening", session: 1, name: "a.zip", keepsOpen: false });
    state = archiveReducer(state, { kind: "opening", session: 2, name: "b.7z", keepsOpen: false });
    const after = archiveReducer(state, { kind: "failed", session: 1, name: "a.zip", error: { kind: "unsupported" } });
    expect(after).toBe(state);
  });

  it("accepts a result whose opening it never saw", () => {
    const state = archiveReducer(initialArchiveState, { kind: "locked", session: 3, name: "secret.7z" });
    expect(state).toEqual({ status: "locked", session: 3, name: "secret.7z", error: null, next: null });
  });

  it("does not go back to analyzing when the start-up query answers late", () => {
    let state = archiveReducer(initialArchiveState, { kind: "opened", session: 4, summary, dir: 0, refreshed: false });
    state = archiveReducer(state, { kind: "opening", session: 4, name: "a.zip", keepsOpen: false });
    expect(state.status).toBe("open");
  });

  describe("hidden names", () => {
    const locked = archiveReducer(initialArchiveState, { kind: "locked", session: 5, name: "x.7z" });
    const wrong = { kind: "wrongPasswordOrCorrupt" } as const;

    it("retries without reopening: locked, unlocking, locked with the error, unlocking, open", () => {
      let state = archiveReducer(locked, { kind: "unlock", session: 5 });
      expect(state).toEqual({ status: "unlocking", session: 5, name: "x.7z", next: null });
      state = archiveReducer(state, { kind: "unlockFailed", session: 5, error: wrong });
      expect(state).toEqual({ status: "locked", session: 5, name: "x.7z", error: wrong, next: null });
      state = archiveReducer(state, { kind: "unlock", session: 5 });
      expect(state.status).toBe("unlocking");
      state = archiveReducer(state, { kind: "opened", session: 5, summary, dir: 0, refreshed: false });
      expect(state).toEqual({ status: "open", session: 5, origin: 5, summary, dir: 0, refreshed: false, next: null });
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
      state = archiveReducer(state, { kind: "opening", session: 6, name: "y.zip", keepsOpen: false });
      expect(archiveReducer(state, { kind: "unlockFailed", session: 5, error: wrong })).toBe(state);
    });

    it("only unlocks a locked archive, and drops a cancelled attempt", () => {
      const open = archiveReducer(initialArchiveState, { kind: "opened", session: 7, summary, dir: 0, refreshed: false });
      expect(archiveReducer(open, { kind: "unlock", session: 7 })).toBe(open);
      const unlocking = archiveReducer(locked, { kind: "unlock", session: 5 });
      expect(archiveReducer(unlocking, { kind: "unlockFailed", session: 5, error: { kind: "cancelled" } })).toBe(
        unlocking,
      );
    });
  });
});
