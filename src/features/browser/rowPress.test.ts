import { afterEach, describe, expect, it, vi } from "vitest";
import type { MouseEvent } from "react";
import { press, rowPress } from "./rowPress";
import { emptySelection, type Selection, selectionReducer } from "./selection";

const ids = (s: ReadonlySet<number>) => [...s].sort((a, b) => a - b);
const plain = { toggle: false, extend: false };
const twoSelected: Selection = { active: 3, anchor: 1, selected: new Set([1, 2, 3]) };

describe("press", () => {
  it("selects an unselected row at once, and drags it alone", () => {
    const p = press(twoSelected, 5, plain);
    expect(p.now).toEqual({ type: "click", index: 5, ...plain });
    expect(p.onRelease).toBeNull();
    expect(ids(p.dragged)).toEqual([5]);
  });

  it("keeps the selection on a selected row: drags them all, or selects that row on release", () => {
    const p = press(twoSelected, 2, plain);
    expect(p.now).toBeNull();
    expect(ids(p.dragged)).toEqual([1, 2, 3]);
    expect(p.onRelease && ids(selectionReducer(twoSelected, p.onRelease).selected)).toEqual([2]);
  });

  it("applies Cmd and Shift at once, and drags the result", () => {
    expect(ids(press(twoSelected, 5, { toggle: true, extend: false }).dragged)).toEqual([1, 2, 3, 5]);
    expect(ids(press(twoSelected, 2, { toggle: true, extend: false }).dragged)).toEqual([1, 3]);
    expect(ids(press(emptySelection, 0, { toggle: false, extend: true }).dragged)).toEqual([0]);
  });
});

describe("rowPress", () => {
  afterEach(() => vi.restoreAllMocks());

  const down = (x: number, y: number) => ({ button: 0, clientX: x, clientY: y, metaKey: false, ctrlKey: false, shiftKey: false }) as MouseEvent;
  const pointer = (type: string, x: number, y: number) => window.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y }));

  it("drags once the pointer has moved a few pixels, then stops listening", () => {
    const dispatch = vi.fn();
    const onDrag = vi.fn();
    rowPress(twoSelected, dispatch, onDrag)(down(10, 10), 2);
    pointer("mousemove", 12, 11);
    expect(onDrag).not.toHaveBeenCalled();
    pointer("mousemove", 20, 10);
    expect(onDrag).toHaveBeenCalledWith([[1, 4]]);
    pointer("mouseup", 20, 10);
    pointer("mousemove", 40, 10);
    expect(onDrag).toHaveBeenCalledTimes(1);
    // the drag kept the selection: nothing collapsed it
    expect(dispatch).not.toHaveBeenCalled();
  });

  it("selects the pressed row alone when released without a drag", () => {
    const dispatch = vi.fn();
    const onDrag = vi.fn();
    rowPress(twoSelected, dispatch, onDrag)(down(10, 10), 2);
    pointer("mouseup", 11, 10);
    expect(onDrag).not.toHaveBeenCalled();
    expect(dispatch).toHaveBeenCalledWith({ type: "click", index: 2, ...plain });
  });
});
