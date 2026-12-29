/**
 * Selection in a list of `count` rows, by index. `anchor` is where a Shift
 * extension starts; `active` is the row with keyboard focus.
 */
export interface Selection {
  active: number;
  anchor: number;
  selected: ReadonlySet<number>;
}

export const emptySelection: Selection = { active: -1, anchor: -1, selected: new Set() };

function range(a: number, b: number): Set<number> {
  const set = new Set<number>();
  for (let i = Math.min(a, b); i <= Math.max(a, b); i += 1) set.add(i);
  return set;
}

export type SelectionAction =
  | { type: "move"; to: number; extend: boolean; count: number }
  | { type: "click"; index: number; toggle: boolean; extend: boolean }
  | { type: "all"; count: number }
  | { type: "clear" }
  /** Another folder or search result: nothing selected, no focus. */
  | { type: "reset" }
  /**
   * The same folder after a change to the archive: selects what was changed.
   * Nothing (after a deletion): the keyboard stays near where it was.
   */
  | { type: "restore"; ranges: ReadonlyArray<readonly [number, number]>; count: number };

export function selectionReducer(state: Selection, action: SelectionAction): Selection {
  switch (action.type) {
    case "move": {
      if (action.count === 0) return state;
      const to = Math.max(0, Math.min(action.count - 1, action.to));
      if (action.extend && state.anchor >= 0) return { ...state, active: to, selected: range(state.anchor, to) };
      return { active: to, anchor: to, selected: new Set([to]) };
    }
    case "click": {
      if (action.extend && state.anchor >= 0) {
        return { ...state, active: action.index, selected: range(state.anchor, action.index) };
      }
      if (action.toggle) {
        const selected = new Set(state.selected);
        if (selected.has(action.index)) selected.delete(action.index);
        else selected.add(action.index);
        return { active: action.index, anchor: action.index, selected };
      }
      return { active: action.index, anchor: action.index, selected: new Set([action.index]) };
    }
    case "all":
      return action.count === 0
        ? state
        : { active: Math.max(state.active, 0), anchor: 0, selected: range(0, action.count - 1) };
    case "clear":
      return { ...state, selected: new Set() };
    case "reset":
      return emptySelection;
    case "restore": {
      const selected = new Set(action.ranges.flatMap(([start, end]) => [...range(start, end - 1)]));
      const first = action.ranges[0]?.[0] ?? Math.min(state.active, action.count - 1);
      return { active: first, anchor: first, selected };
    }
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}

/**
 * Selected indices as half-open `[start, end)` ranges, which is how Rust takes
 * them: "everything" in a 100,000-row folder is one pair, not 100,000 numbers.
 */
export function toRanges(selected: ReadonlySet<number>): Array<[number, number]> {
  const ranges: Array<[number, number]> = [];
  for (const index of [...selected].sort((a, b) => a - b)) {
    const last = ranges.at(-1);
    if (last && last[1] === index) last[1] = index + 1;
    else ranges.push([index, index + 1]);
  }
  return ranges;
}
