import { describe, expect, it } from "vitest";
import { emptySelection, selectionReducer } from "./selection";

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
});
