import type { Folder, NodeId } from "../../ipc";

export const ROOT: NodeId = 0;

/** One visible line of the tree. */
export interface TreeRow {
  id: NodeId;
  /** The root shows the archive's name. */
  name: string;
  depth: number;
  /** `true` until the children are known: the triangle shows until proven empty. */
  hasFolders: boolean;
  expanded: boolean;
  parent: NodeId | null;
  /** 1-based place among its siblings, and their number: a virtualized tree must tell screen readers. */
  position: number;
  siblings: number;
}

/**
 * The visible lines: the root, then depth-first every folder whose parent is
 * expanded and loaded. Derived from the state on each render, never stored:
 * expanding a folder is one change to `expanded`, and the rows follow.
 */
export function flatten(
  rootName: string,
  children: ReadonlyMap<NodeId, readonly Folder[]>,
  expanded: ReadonlySet<NodeId>,
): TreeRow[] {
  const rootChildren = children.get(ROOT);
  const rows: TreeRow[] = [
    {
      id: ROOT,
      name: rootName,
      depth: 0,
      hasFolders: rootChildren ? rootChildren.length > 0 : true,
      expanded: expanded.has(ROOT),
      parent: null,
      position: 1,
      siblings: 1,
    },
  ];
  const visit = (parent: NodeId, depth: number) => {
    if (!expanded.has(parent)) return;
    const folders = children.get(parent) ?? [];
    folders.forEach((folder, index) => {
      const known = children.get(folder.id);
      const hasFolders = known ? known.length > 0 : folder.hasFolders;
      const open = hasFolders && expanded.has(folder.id);
      rows.push({
        id: folder.id,
        name: folder.name,
        depth,
        hasFolders,
        expanded: open,
        parent,
        position: index + 1,
        siblings: folders.length,
      });
      visit(folder.id, depth + 1);
    });
  };
  visit(ROOT, 1);
  return rows;
}

/** Expanded folders whose children are not loaded yet. */
export function missing(children: ReadonlyMap<NodeId, readonly Folder[]>, rows: readonly TreeRow[]): NodeId[] {
  return rows.filter((row) => row.expanded && !children.has(row.id)).map((row) => row.id);
}

export type TreeMove = { cursor: number } | { expand: NodeId } | { collapse: NodeId } | { open: NodeId } | null;

/** What a key does in a tree, as the WAI-ARIA tree pattern describes it. */
export function treeKey(rows: readonly TreeRow[], at: number, key: string): TreeMove {
  const row = rows[at];
  if (!row) return rows.length > 0 ? { cursor: 0 } : null;
  switch (key) {
    case "ArrowDown":
      return { cursor: Math.min(rows.length - 1, at + 1) };
    case "ArrowUp":
      return { cursor: Math.max(0, at - 1) };
    case "Home":
      return { cursor: 0 };
    case "End":
      return { cursor: rows.length - 1 };
    case "ArrowRight":
      if (!row.hasFolders) return null;
      if (!row.expanded) return { expand: row.id };
      // the first child, if already listed
      return rows[at + 1]?.parent === row.id ? { cursor: at + 1 } : null;
    case "ArrowLeft": {
      if (row.expanded && row.hasFolders) return { collapse: row.id };
      const parent = rows.findIndex((r) => r.id === row.parent);
      return parent >= 0 ? { cursor: parent } : null;
    }
    case "Enter":
    case " ":
      return { open: row.id };
    default:
      return null;
  }
}
