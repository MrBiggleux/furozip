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
  | { type: "clear" };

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
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}
