import { describe, expect, it } from "vitest";
import type { Folder } from "../../ipc";
import { flatten, missing, ROOT, treeKey } from "./folderTree";

const f = (id: number, name: string, hasFolders = false): Folder => ({ id, name, hasFolders });
const children = new Map<number, Folder[]>([
  [ROOT, [f(1, "docs", true), f(2, "photos")]],
  [1, [f(3, "drafts", true)]],
]);

describe("folder tree", () => {
  it("lists the root, then expanded folders depth-first", () => {
    const rows = flatten("Projet.zip", children, new Set([ROOT, 1]));
    expect(rows.map((r) => [r.name, r.depth, r.expanded])).toEqual([
      ["Projet.zip", 0, true],
      ["docs", 1, true],
      ["drafts", 2, false],
      ["photos", 1, false],
    ]);
    expect(rows[3]?.hasFolders).toBe(false);
  });

  it("asks for the children of expanded folders it does not know", () => {
    const expanded = new Set([ROOT, 1, 3]);
    const rows = flatten("x", children, expanded);
    expect(missing(children, rows)).toEqual([3]);
  });

  it("a folder found empty loses its triangle", () => {
    const known = new Map(children).set(3, []);
    const rows = flatten("x", known, new Set([ROOT, 1, 3]));
    expect(rows.find((r) => r.id === 3)).toMatchObject({ hasFolders: false, expanded: false });
  });

  it("moves like a native tree", () => {
    const rows = flatten("x", children, new Set([ROOT, 1]));
    expect(treeKey(rows, 0, "ArrowDown")).toEqual({ cursor: 1 });
    expect(treeKey(rows, 3, "ArrowDown")).toEqual({ cursor: 3 });
    expect(treeKey(rows, 1, "ArrowRight")).toEqual({ cursor: 2 }); // open: to the first child
    expect(treeKey(rows, 2, "ArrowRight")).toEqual({ expand: 3 });
    expect(treeKey(rows, 3, "ArrowRight")).toBeNull(); // no folders inside
    expect(treeKey(rows, 1, "ArrowLeft")).toEqual({ collapse: 1 });
    expect(treeKey(rows, 2, "ArrowLeft")).toEqual({ cursor: 1 }); // closed: to the parent
    expect(treeKey(rows, 2, "Enter")).toEqual({ open: 3 });
    expect(treeKey(rows, 0, "End")).toEqual({ cursor: 3 });
    expect(treeKey(rows, 0, "x")).toBeNull();
  });
});
