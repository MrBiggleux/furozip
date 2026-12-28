import { describe, expect, it } from "vitest";
import { entryCommand, navigate, type Place } from "./navigation";

const none = { cmd: false, shift: false };
const shift = { cmd: false, shift: true };
const cmd = { cmd: true, shift: false };

const rows: Place = { active: 5, count: 20, columns: 1, page: 8 };
// 4 per line: 0-3, 4-7, 8-9 (a short last line)
const tiles: Place = { active: 5, count: 10, columns: 4, page: 8 };

describe("rows", () => {
  it("move one at a time and ignore ← →", () => {
    expect(navigate("ArrowDown", none, rows)).toEqual({ type: "move", to: 6, extend: false });
    expect(navigate("ArrowUp", shift, rows)).toEqual({ type: "move", to: 4, extend: true });
    expect(navigate("ArrowLeft", none, rows)).toBeNull();
    expect(navigate("ArrowRight", none, rows)).toBeNull();
  });

  it("start at the first row when nothing has the focus", () => {
    const fresh = { ...rows, active: -1 };
    expect(navigate("ArrowDown", none, fresh)).toEqual({ type: "move", to: 0, extend: false });
    expect(navigate("ArrowUp", none, fresh)).toEqual({ type: "move", to: 0, extend: false });
  });

  it("open, go up, select all, clear", () => {
    expect(navigate("ArrowDown", cmd, rows)).toEqual({ type: "open" });
    expect(navigate("Enter", none, rows)).toEqual({ type: "open" });
    expect(navigate("ArrowUp", cmd, rows)).toEqual({ type: "parent" });
    expect(navigate("Backspace", none, rows)).toEqual({ type: "parent" });
    expect(navigate("a", cmd, rows)).toEqual({ type: "all" });
    expect(navigate("a", none, rows)).toBeNull();
    expect(navigate("Escape", none, rows)).toEqual({ type: "clear" });
  });

  it("jump by pages and to both ends", () => {
    expect(navigate("PageDown", none, rows)).toEqual({ type: "move", to: 13, extend: false });
    expect(navigate("PageUp", none, rows)).toEqual({ type: "move", to: -3, extend: false });
    expect(navigate("End", shift, rows)).toEqual({ type: "move", to: 19, extend: true });
    expect(navigate("Home", none, rows)).toEqual({ type: "move", to: 0, extend: false });
  });
});

describe("tiles", () => {
  it("move by one sideways and by a line up and down", () => {
    expect(navigate("ArrowRight", none, tiles)).toEqual({ type: "move", to: 6, extend: false });
    expect(navigate("ArrowLeft", none, tiles)).toEqual({ type: "move", to: 4, extend: false });
    expect(navigate("ArrowUp", none, tiles)).toEqual({ type: "move", to: 1, extend: false });
    expect(navigate("ArrowDown", none, tiles)).toEqual({ type: "move", to: 9, extend: false });
  });

  it("land on the last item when the line below is short", () => {
    expect(navigate("ArrowDown", none, { ...tiles, active: 7 })).toEqual({ type: "move", to: 9, extend: false });
  });

  it("stay put on the first line", () => {
    expect(navigate("ArrowUp", none, { ...tiles, active: 2 })).toEqual({ type: "move", to: 2, extend: false });
  });
});

describe("commands on entries", () => {
  const press = (key: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "shiftKey" | "altKey", boolean>> = {}) =>
    entryCommand({ key, metaKey: false, ctrlKey: false, shiftKey: false, altKey: false, ...mods });

  it("need ⌘ (or Ctrl), but for F2 and Delete", () => {
    expect(press("c", { metaKey: true })).toBe("copy");
    expect(press("x", { ctrlKey: true })).toBe("cut");
    expect(press("v", { metaKey: true })).toBe("paste");
    expect(press("v")).toBeNull();
    expect(press("F2")).toBe("rename");
    expect(press("Delete")).toBe("delete");
  });

  it("leave a plain Backspace, and other shortcuts, alone", () => {
    expect(press("Backspace")).toBeNull();
    expect(press("Backspace", { metaKey: true })).toBe("delete");
    expect(press("c", { metaKey: true, shiftKey: true })).toBeNull();
  });
});
