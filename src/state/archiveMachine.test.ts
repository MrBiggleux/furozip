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
    expect(state).toEqual({ status: "locked", session: 3, name: "secret.7z" });
  });

  it("does not go back to analyzing when the start-up query answers late", () => {
    let state = archiveReducer(initialArchiveState, { kind: "opened", session: 4, summary });
    state = archiveReducer(state, { kind: "opening", session: 4, name: "a.zip" });
    expect(state.status).toBe("open");
  });
});
