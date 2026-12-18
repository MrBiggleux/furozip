/**
 * What a key does in the folder shown, whatever the view mode. Rows (details,
 * list) are one column; tiles (compact, grid) flow left to right in `columns`
 * columns, so ↑ and ↓ jump a whole line and ← → move by one.
 */
export type Navigation =
  | { type: "move"; to: number; extend: boolean }
  | { type: "open" }
  | { type: "parent" }
  | { type: "clear" }
  | { type: "all" };

export interface Place {
  /** The focused item, -1 for none. */
  active: number;
  count: number;
  /** Items per line: 1 for rows. */
  columns: number;
  /** Items on one screen, for Page Up and Page Down. */
  page: number;
}

export function navigate(key: string, mods: { cmd: boolean; shift: boolean }, place: Place): Navigation | null {
  const { active: at, count, columns, page } = place;
  const tiles = columns > 1;
  const from = Math.max(at, 0);
  const move = (to: number): Navigation => ({ type: "move", to: at < 0 ? 0 : to, extend: mods.shift });
  switch (key) {
    case "ArrowDown":
      if (mods.cmd) return { type: "open" };
      // the last line may be short: ↓ from above it lands on the last item
      return move(Math.min(from + columns, count - 1));
    case "ArrowUp":
      if (mods.cmd) return { type: "parent" };
      return move(from - columns < 0 ? from : from - columns);
    case "ArrowRight":
      return tiles ? move(from + 1) : null;
    case "ArrowLeft":
      return tiles ? move(from - 1) : null;
    case "PageDown":
      return { type: "move", to: from + page, extend: mods.shift };
    case "PageUp":
      return { type: "move", to: from - page, extend: mods.shift };
    case "Home":
      return { type: "move", to: 0, extend: mods.shift };
    case "End":
      return { type: "move", to: count - 1, extend: mods.shift };
    case "Enter":
      return { type: "open" };
    case "Backspace":
      return { type: "parent" };
    case "Escape":
      return { type: "clear" };
    case "a":
      return mods.cmd ? { type: "all" } : null;
    default:
      return null;
  }
}
