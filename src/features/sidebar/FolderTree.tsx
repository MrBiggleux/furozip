import { useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { ChevronIcon, FolderIcon } from "../../components/Icons";
import { useT } from "../../i18n";
import { commands, type Crumb, type Folder, type NodeId } from "../../ipc";
import { flatten, missing, ROOT, treeKey } from "./folderTree";

const ROW = 24;

interface Props {
  session: number;
  archiveName: string;
  /** From the root to the folder shown; empty while a view loads. */
  breadcrumb: readonly Crumb[];
  onGo: (id: NodeId) => void;
}

/**
 * The archive's folders as a tree. Rust sends one folder's children at a time,
 * when a folder is expanded: a 100 000-entry archive costs a few rows here.
 *
 * The state is minimal: what is known (`children`), what is open (`expanded`)
 * and where the keyboard is (`cursor`). The visible rows are derived from it
 * on each render; they are never stored, so they can never disagree with it.
 */
export function FolderTree({ session, archiveName, breadcrumb, onGo }: Props) {
  const t = useT();
  const ids = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const [children, setChildren] = useState<ReadonlyMap<NodeId, readonly Folder[]>>(() => new Map());
  const [expanded, setExpanded] = useState<ReadonlySet<NodeId>>(() => new Set([ROOT]));
  const [cursor, setCursor] = useState<NodeId>(ROOT);

  // Another folder shown (from the list, the breadcrumb or here): open its
  // ancestors and put the cursor on it. Adjusted while rendering, so the
  // tree never shows a frame where the current folder is hidden.
  const current = breadcrumb.at(-1)?.id ?? null;
  const path = breadcrumb.map((crumb) => crumb.id).join("/");
  const [shownPath, setShownPath] = useState("");
  if (path !== "" && path !== shownPath) {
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
  const pending = useRef(new Set<NodeId>());
  useEffect(() => {
    if (wanted === "") return;
    for (const id of wanted.split(",").map(Number)) {
      if (pending.current.has(id)) continue;
      pending.current.add(id);
      commands.folders(session, id).then(
        (folders) => {
          pending.current.delete(id);
          if (folders) setChildren((known) => new Map(known).set(id, folders));
        },
        () => pending.current.delete(id),
      );
    }
  }, [session, wanted]);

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

  const onKeyDown = (e: KeyboardEvent) => {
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
                setCursor(row.id);
                onGo(row.id);
              }}
            >
              <span
                className={`twisty${row.expanded ? " open" : ""}`}
                // the mouse's way to expand; the keyboard uses the arrows
                onClick={(e) => {
                  e.stopPropagation();
                  if (row.hasFolders) toggle(row.id);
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
