import { useVirtualizer } from "@tanstack/react-virtual";
import { type Dispatch, type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useId, useRef } from "react";
import { EntryIcon } from "../../components/EntryIcon";
import { LockIcon, SortArrow } from "../../components/Icons";
import { type MessageKey, useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import type { NodeId, Row, Sort, SortKey, ViewInfo } from "../../ipc";
import type { Selection, SelectionAction } from "./selection";
import { useRowPages } from "./useRowPages";

const ROW = 26;
const HEADER = 28;

interface Column {
  key: SortKey | "location" | "encrypted";
  label: MessageKey;
  sortable: boolean;
}

const COLUMNS: readonly Column[] = [
  { key: "name", label: "column.name", sortable: true },
  { key: "location", label: "column.location", sortable: false },
  { key: "size", label: "column.size", sortable: true },
  { key: "packed", label: "column.packed", sortable: true },
  { key: "modified", label: "column.modified", sortable: true },
  { key: "encrypted", label: "column.encrypted", sortable: false },
];

interface Props {
  session: number;
  view: ViewInfo;
  query: string;
  sort: Sort;
  onSort: (sort: Sort) => void;
  /** Owned by Browser, which extracts it; reset there for each new view. */
  selection: Selection;
  dispatch: Dispatch<SelectionAction>;
  onOpenDir: (id: NodeId) => void;
  /** A file: open a read-only copy in its default app. */
  onOpenFile: (index: number) => void;
  onParent: () => void;
  footer: (selected: number) => ReactNode;
}

/**
 * One folder (or search result) as a virtualized grid: only the rows on screen
 * exist in the DOM, and only their pages are fetched from Rust. The pane is
 * keyed by the view id, so a new folder starts scrolled to the top.
 */
export function FolderPane({
  session,
  view,
  query,
  sort,
  onSort,
  selection,
  dispatch,
  onOpenDir,
  onOpenFile,
  onParent,
  footer,
}: Props) {
  const t = useT();
  const format = useFormat();
  const ids = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const searching = query !== "";
  const columns = COLUMNS.filter((c) => searching || c.key !== "location");

  const virtualizer = useVirtualizer({
    count: view.count,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 12,
    paddingStart: HEADER,
    scrollPaddingStart: HEADER,
  });
  const items = virtualizer.getVirtualItems();
  const rowAt = useRowPages(session, view, items[0]?.index ?? 0, items.at(-1)?.index ?? 0);

  // keyboard first: the list takes the focus unless the user is typing elsewhere
  useEffect(() => {
    const active = document.activeElement;
    if (!active || active === document.body) scroller.current?.focus();
  }, []);

  useEffect(() => {
    if (selection.active >= 0) virtualizer.scrollToIndex(selection.active, { align: "auto" });
  }, [selection.active, virtualizer]);

  const rowId = (index: number) => `${ids}-row-${index}`;

  const open = (index: number) => {
    const row = rowAt(index);
    if (row?.kind === "dir") onOpenDir(row.id);
    else if (row?.kind === "file") onOpenFile(index);
  };

  const move = (to: number, extend: boolean) => dispatch({ type: "move", to, extend, count: view.count });

  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor(((scroller.current?.clientHeight ?? ROW) - HEADER) / ROW) - 1);
    const cmd = e.metaKey || e.ctrlKey;
    const at = selection.active;
    switch (e.key) {
      case "ArrowDown":
        if (cmd) open(at);
        else move(at < 0 ? 0 : at + 1, e.shiftKey);
        break;
      case "ArrowUp":
        if (cmd) onParent();
        else move(at < 0 ? 0 : at - 1, e.shiftKey);
        break;
      case "PageDown":
        move(Math.max(at, 0) + page, e.shiftKey);
        break;
      case "PageUp":
        move(Math.max(at, 0) - page, e.shiftKey);
        break;
      case "Home":
        move(0, e.shiftKey);
        break;
      case "End":
        move(view.count - 1, e.shiftKey);
        break;
      case "Enter":
        open(at);
        break;
      case "Backspace":
        onParent();
        break;
      case "Escape":
        dispatch({ type: "clear" });
        break;
      case "a":
        if (!cmd) return;
        dispatch({ type: "all", count: view.count });
        break;
      default:
        return;
    }
    e.preventDefault();
  };

  const onRowMouseDown = (e: MouseEvent, index: number) => {
    dispatch({ type: "click", index, toggle: e.metaKey || e.ctrlKey, extend: e.shiftKey });
  };

  const sortBy = (key: SortKey) => {
    if (key === sort.key) onSort({ key, descending: !sort.descending });
    // names read best A→Z; sizes and dates biggest and newest first
    else onSort({ key, descending: key !== "name" });
  };

  const empty = view.count === 0;

  return (
    <div className="pane">
      <div
        ref={scroller}
        className={`grid ${searching ? "searching" : ""}`}
        role="grid"
        tabIndex={0}
        aria-label={t("list.label")}
        aria-rowcount={view.count + 1}
        aria-multiselectable="true"
        aria-activedescendant={selection.active >= 0 ? rowId(selection.active) : undefined}
        onKeyDown={onKeyDown}
      >
        <div className="grid-header" role="row" aria-rowindex={1}>
          {columns.map((column) => {
            const sorted = column.key === sort.key;
            return (
              <div
                key={column.key}
                role="columnheader"
                className={`cell col-${column.key}`}
                aria-sort={sorted ? (sort.descending ? "descending" : "ascending") : undefined}
              >
                {column.sortable ? (
                  <button type="button" tabIndex={-1} onClick={() => sortBy(column.key as SortKey)}>
                    {t(column.label)}
                    {sorted && <SortArrow descending={sort.descending} />}
                  </button>
                ) : column.key === "encrypted" ? (
                  <LockIcon className="header-lock" role="img" aria-label={t(column.label)} aria-hidden="false" />
                ) : (
                  <span>{t(column.label)}</span>
                )}
              </div>
            );
          })}
        </div>

        <div className="grid-body" style={{ height: virtualizer.getTotalSize() }}>
          {items.map((item) => {
            const row = rowAt(item.index);
            const selected = selection.selected.has(item.index);
            const active = selection.active === item.index;
            return (
              <div
                key={item.key}
                id={rowId(item.index)}
                role="row"
                aria-rowindex={item.index + 2}
                aria-selected={selected}
                className={`grid-row${selected ? " selected" : ""}${active ? " active" : ""}${row ? "" : " loading"}`}
                style={{ transform: `translateY(${item.start}px)` }}
                onMouseDown={(e) => onRowMouseDown(e, item.index)}
                onDoubleClick={() => open(item.index)}
              >
                {row ? <Cells row={row} searching={searching} format={format} t={t} /> : <span className="cell placeholder" />}
              </div>
            );
          })}
        </div>

        {empty && (
          <p className="grid-empty">{searching ? t("list.noResults", { query }) : t("list.empty")}</p>
        )}
      </div>
      {footer(selection.selected.size)}
    </div>
  );
}

function Cells({
  row,
  searching,
  format,
  t,
}: {
  row: Row;
  searching: boolean;
  format: ReturnType<typeof useFormat>;
  t: ReturnType<typeof useT>;
}) {
  return (
    <>
      <div role="gridcell" className="cell col-name">
        <EntryIcon
          kind={row.kind}
          name={row.name}
          {...(row.kind === "link" ? { role: "img", "aria-hidden": false, "aria-label": t("list.link") } : {})}
        />
        <span className="name" title={row.name}>
          {row.name}
        </span>
      </div>
      {searching && (
        <div role="gridcell" className="cell col-location" title={row.location ?? ""}>
          {row.location}
        </div>
      )}
      <div role="gridcell" className="cell col-size">
        {row.size === null ? "—" : format.size(row.size)}
      </div>
      <div role="gridcell" className="cell col-packed">
        {row.packed === null ? "—" : format.size(row.packed)}
      </div>
      <div role="gridcell" className="cell col-modified">
        {row.modified === null ? "—" : format.date(row.modified)}
      </div>
      <div role="gridcell" className="cell col-encrypted">
        {row.encrypted && <LockIcon role="img" aria-hidden="false" aria-label={t("column.encrypted")} />}
      </div>
    </>
  );
}
