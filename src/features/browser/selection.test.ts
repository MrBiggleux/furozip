import { describe, expect, it } from "vitest";
import { emptySelection, selectionReducer, toRanges } from "./selection";

const ids = (s: ReadonlySet<number>) => [...s].sort((a, b) => a - b);

describe("selectionReducer", () => {
  it("moves, extends with Shift and stays inside the list", () => {
    let s = selectionReducer(emptySelection, { type: "move", to: 2, extend: false, count: 5 });
    s = selectionReducer(s, { type: "move", to: 4, extend: true, count: 5 });
    expect(ids(s.selected)).toEqual([2, 3, 4]);
    s = selectionReducer(s, { type: "move", to: 99, extend: false, count: 5 });
    expect([s.active, ids(s.selected)]).toEqual([4, [4]]);
  });

  it("toggles with Cmd and extends with Shift on click", () => {
    let s = selectionReducer(emptySelection, { type: "click", index: 1, toggle: false, extend: false });
    s = selectionReducer(s, { type: "click", index: 3, toggle: true, extend: false });
    expect(ids(s.selected)).toEqual([1, 3]);
    s = selectionReducer(s, { type: "click", index: 3, toggle: true, extend: false });
    expect(ids(s.selected)).toEqual([1]);
    s = selectionReducer(s, { type: "click", index: 0, toggle: false, extend: true });
    expect(ids(s.selected)).toEqual([0, 1, 2, 3]);
  });

  it("selects all and clears", () => {
    let s = selectionReducer(emptySelection, { type: "all", count: 3 });
    expect(ids(s.selected)).toEqual([0, 1, 2]);
    s = selectionReducer(s, { type: "clear" });
    expect(s.selected.size).toBe(0);
  });

  it("resets for another folder", () => {
    const s = selectionReducer(emptySelection, { type: "all", count: 3 });
    expect(selectionReducer(s, { type: "reset" })).toBe(emptySelection);
  });
});

describe("toRanges", () => {
  it("packs indices into half-open ranges", () => {
    expect(toRanges(new Set())).toEqual([]);
    expect(toRanges(new Set([7, 0, 1, 2, 5, 8]))).toEqual([
      [0, 3],
      [5, 6],
      [7, 9],
    ]);
    const all = new Set(Array.from({ length: 100_000 }, (_, i) => i));
    expect(toRanges(all)).toEqual([[0, 100_000]]);
  });
});

describe("after a change to the archive", () => {
  const before = { active: 7, anchor: 7, selected: new Set([7, 8]) };

  it("selects what was changed", () => {
    const s = selectionReducer(before, { type: "restore", ranges: [[2, 4], [6, 7]], count: 9 });
    expect([...s.selected]).toEqual([2, 3, 6]);
    expect(s.active).toBe(2);
  });

  it("stays near the rows that were deleted", () => {
    expect(selectionReducer(before, { type: "restore", ranges: [], count: 5 })).toEqual({
      active: 4,
      anchor: 4,
      selected: new Set(),
    });
    expect(selectionReducer(before, { type: "restore", ranges: [], count: 0 }).active).toBe(-1);
  });
});
