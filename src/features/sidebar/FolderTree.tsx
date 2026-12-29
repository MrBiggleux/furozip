import { useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { ChevronIcon, FolderIcon } from "../../components/Icons";
import { useT } from "../../i18n";
import { commands, type Crumb, type Folder, type NodeId } from "../../ipc";
import type { EntryCommand } from "../browser/navigation";
import { useEntryCommands } from "../browser/useEntryCommands";
import { flatten, missing, ROOT, treeKey } from "./treeRows";

const ROW = 24;

interface Props {
  session: number;
  archiveName: string;
  /** From the root to the folder shown; empty while a view loads. */
  breadcrumb: readonly Crumb[];
  /** The session the breadcrumb belongs to. */
  breadcrumbSession: number;
  onGo: (id: NodeId) => void;
  onCommand: (command: EntryCommand, folder: Folder) => void;
  /** A right-click on a folder. */
  onMenu: (folder: Folder) => void;
}

/** What is known of the tree, all from one reading of the archive: ids change with the session. */
interface Tree {
  session: number;
  children: ReadonlyMap<NodeId, readonly Folder[]>;
  expanded: ReadonlySet<NodeId>;
}

/**
 * The archive's folders as a tree. Rust sends one folder's children at a time,
 * when a folder is expanded: a 100 000-entry archive costs a few rows here.
 *
 * The state is minimal: what is known (`children`), what is open (`expanded`)
 * and where the keyboard is (`cursor`). The visible rows are derived from it
 * on each render; they are never stored, so they can never disagree with it.
 *
 * After a change to the archive, the old tree stays on screen (and ignores
 * clicks) until the same folders are known again: nothing folds or flickers.
 */
export function FolderTree({
  session,
  archiveName,
  breadcrumb,
  breadcrumbSession,
  onGo,
  onCommand,
  onMenu,
}: Props) {
  const t = useT();
  const ids = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const [tree, setTree] = useState<Tree>(() => ({ session, children: new Map(), expanded: new Set([ROOT]) }));
  const { children, expanded } = tree;
  const setExpanded = (next: ReadonlySet<NodeId>) => setTree((known) => ({ ...known, expanded: next }));
  const stale = tree.session !== session;
  const [cursor, setCursor] = useState<NodeId>(ROOT);

  // Another folder shown (from the list, the breadcrumb or here): open its
  // ancestors and put the cursor on it. Adjusted while rendering, so the
  // tree never shows a frame where the current folder is hidden.
  const current = breadcrumb.at(-1)?.id ?? null;
  const path = `${breadcrumbSession}:${breadcrumb.map((crumb) => crumb.id).join("/")}`;
  const [shownPath, setShownPath] = useState("");
  if (breadcrumb.length > 0 && breadcrumbSession === tree.session && path !== shownPath) {
    setShownPath(path);
    const ancestors = breadcrumb.slice(0, -1).map((crumb) => crumb.id);
    if (ancestors.some((id) => !expanded.has(id))) setExpanded(new Set([...expanded, ...ancestors]));
    if (current !== null) setCursor(current);
  }

  const rows = flatten(archiveName, children, expanded);
  const at = rows.findIndex((row) => row.id === cursor);

  // Load what is expanded but unknown. `pending` avoids asking twice while
  // an answer is on its way; the key turns the list into a stable dependency.
  const wanted = missing(children, rows).join(",");
  const pending = useRef(new Set<string>());
  useEffect(() => {
    if (wanted === "" || stale) return;
    for (const id of wanted.split(",").map(Number)) {
      const key = `${session}:${id}`;
      if (pending.current.has(key)) continue;
      pending.current.add(key);
      commands.folders(session, id).then(
        (folders) => {
          pending.current.delete(key);
          if (!folders) return;
          setTree((known) =>
            known.session === session ? { ...known, children: new Map(known.children).set(id, folders) } : known,
          );
        },
        () => pending.current.delete(key),
      );
    }
  }, [session, stale, wanted]);

  // The archive was read again: find the open folders in it, then swap.
  const old = useRef(tree);
  useEffect(() => {
    old.current = tree;
  });
  useEffect(() => {
    const before = old.current;
    if (before.session === session) return;
    let live = true;
    const follow = async (): Promise<Tree> => {
      const open = await commands.followFolders(session, before.session, [...before.expanded]);
      const lists = await Promise.all(
        open.map(async (id) => [id, (await commands.folders(session, id)) ?? []] as const),
      );
      return { session, children: new Map(lists), expanded: new Set([ROOT, ...open]) };
    };
    follow().then(
      (tree) => live && setTree(tree),
      () => live && setTree({ session, children: new Map(), expanded: new Set([ROOT]) }),
    );
    return () => {
      live = false;
    };
  }, [session]);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 8,
    paddingStart: 6,
    paddingEnd: 6,
  });

  useEffect(() => {
    if (at >= 0) virtualizer.scrollToIndex(at, { align: "auto" });
  }, [at, virtualizer]);

  const toggle = (id: NodeId) => {
    const next = new Set(expanded);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setExpanded(next);
  };

  useEntryCommands(scroller, (command) => {
    const row = rows[at];
    if (row && !stale) onCommand(command, row);
  });

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.defaultPrevented || stale) return;
    const move = treeKey(rows, at, e.key);
    if (!move) return;
    e.preventDefault();
    if ("cursor" in move) {
      const row = rows[move.cursor];
      if (row) setCursor(row.id);
    } else if ("expand" in move) toggle(move.expand);
    else if ("collapse" in move) toggle(move.collapse);
    else onGo(move.open);
  };

  const rowId = (id: NodeId) => `${ids}-folder-${id}`;

  return (
    <div
      ref={scroller}
      className="tree"
      role="tree"
      tabIndex={0}
      aria-label={t("sidebar.label")}
      aria-activedescendant={at >= 0 ? rowId(cursor) : undefined}
      onKeyDown={onKeyDown}
    >
      <div className="tree-body" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((item) => {
          const row = rows[item.index];
          if (!row) return null;
          const classes = ["tree-row"];
          if (row.id === current) classes.push("current");
          if (row.id === cursor) classes.push("cursor");
          return (
            <div
              key={row.id}
              id={rowId(row.id)}
              role="treeitem"
              aria-level={row.depth + 1}
              aria-posinset={row.position}
              aria-setsize={row.siblings}
              aria-expanded={row.hasFolders ? row.expanded : undefined}
              aria-selected={row.id === current}
              className={classes.join(" ")}
              style={{ transform: `translateY(${item.start}px)`, paddingLeft: 6 + row.depth * 14 }}
              onClick={() => {
                if (stale) return;
                setCursor(row.id);
                onGo(row.id);
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                if (stale) return;
                setCursor(row.id);
                onMenu(row);
              }}
            >
              <span
                className={`twisty${row.expanded ? " open" : ""}`}
                // the mouse's way to expand; the keyboard uses the arrows
                onClick={(e) => {
                  e.stopPropagation();
                  if (row.hasFolders && !stale) toggle(row.id);
                }}
              >
                {row.hasFolders && <ChevronIcon />}
              </span>
              <FolderIcon className="kind kind-dir" />
              <span className="tree-name" title={row.name}>
                {row.name}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
