import type { Dispatch, MouseEvent } from "react";
import { type Selection, type SelectionAction, selectionReducer, toRanges } from "./selection";

/** How far the pointer moves, button down, before a press becomes a drag. */
const DRAG_DISTANCE = 4;

export interface Press {
  /** Applied at once. */
  now: SelectionAction | null;
  /** Applied when the button comes up without a drag. */
  onRelease: SelectionAction | null;
  /** What a drag starting from this press carries. */
  dragged: ReadonlySet<number>;
}

/**
 * What pressing row `index` does, as in the Finder. A plain press on a row
 * that is already selected keeps the others, so that they can all be dragged
 * together; released without a drag, it selects that row alone.
 */
export function press(selection: Selection, index: number, keys: { toggle: boolean; extend: boolean }): Press {
  const click: SelectionAction = { type: "click", index, ...keys };
  if (!keys.toggle && !keys.extend && selection.selected.has(index)) {
    return { now: null, onRelease: click, dragged: selection.selected };
  }
  // the reducer is a pure function: the selection after the click is known now,
  // without waiting for React to render it
  return { now: click, onRelease: null, dragged: selectionReducer(selection, click).selected };
}

/**
 * The `onMouseDown` of rows and tiles: selects, then follows the pointer
 * until the button comes up. Moved a few pixels first, the selection is
 * dragged out of the window (`onDrag`, with Rust's ranges).
 */
export function rowPress(
  selection: Selection,
  dispatch: Dispatch<SelectionAction>,
  onDrag: (ranges: Array<[number, number]>) => void,
) {
  return (e: MouseEvent, index: number) => {
    if (e.button !== 0) return;
    const pressed = press(selection, index, { toggle: e.metaKey || e.ctrlKey, extend: e.shiftKey });
    if (pressed.now) dispatch(pressed.now);
    const from = { x: e.clientX, y: e.clientY };
    const stop = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    const move = (m: globalThis.MouseEvent) => {
      if (Math.hypot(m.clientX - from.x, m.clientY - from.y) < DRAG_DISTANCE) return;
      // the native drag takes the pointer from here: no mouseup will come
      stop();
      if (pressed.dragged.size > 0) onDrag(toRanges(pressed.dragged));
    };
    const up = () => {
      stop();
      if (pressed.onRelease) dispatch(pressed.onRelease);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };
}
