import { useVirtualizer } from "@tanstack/react-virtual";
import { type Dispatch, type KeyboardEvent, type ReactNode, useEffect, useId, useRef } from "react";
import { EntryIcon } from "../../components/EntryIcon";
import { LockIcon, SortArrow } from "../../components/Icons";
import { type MessageKey, useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import type { NodeId, Row, Sort, SortKey, ViewInfo } from "../../ipc";
import { navigate } from "./navigation";
import { rowPress } from "./rowPress";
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
  /** Details: every column. List: the name only. */
  mode: "details" | "list";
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
  /** Rows dragged out of the window, as Rust's ranges. */
  onDrag: (ranges: Array<[number, number]>) => void;
  onParent: () => void;
  footer: (selected: number) => ReactNode;
}

/**
 * One folder (or search result) as rows, in a virtualized grid: only the rows on screen
 * exist in the DOM, and only their pages are fetched from Rust. The pane is
 * keyed by the view id, so a new folder starts scrolled to the top.
 */
export function FolderPane({
  session,
  mode,
  view,
  query,
  sort,
  onSort,
  selection,
  dispatch,
  onOpenDir,
  onOpenFile,
  onDrag,
  onParent,
  footer,
}: Props) {
  const t = useT();
  const format = useFormat();
  const ids = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const searching = query !== "";
  const columns =
    mode === "list"
      ? COLUMNS.filter((c) => c.key === "name")
      : COLUMNS.filter((c) => searching || c.key !== "location");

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

  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor(((scroller.current?.clientHeight ?? ROW) - HEADER) / ROW) - 1);
    const action = navigate(
      e.key,
      { cmd: e.metaKey || e.ctrlKey, shift: e.shiftKey },
      { active: selection.active, count: view.count, columns: 1, page },
    );
    if (!action) return;
    e.preventDefault();
    switch (action.type) {
      case "move":
        dispatch({ ...action, count: view.count });
        break;
      case "open":
        open(selection.active);
        break;
      case "parent":
        onParent();
        break;
      case "clear":
        dispatch({ type: "clear" });
        break;
      case "all":
        dispatch({ type: "all", count: view.count });
        break;
      default: {
        const unhandled: never = action;
        return unhandled;
      }
    }
  };

  const onRowMouseDown = rowPress(selection, dispatch, onDrag);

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
        className={`grid mode-${mode}${searching && mode === "details" ? " searching" : ""}`}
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
                {!row ? (
                  <span className="cell placeholder" />
                ) : mode === "list" ? (
                  <NameCell row={row} t={t} />
                ) : (
                  <Cells row={row} searching={searching} format={format} t={t} />
                )}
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
      <NameCell row={row} t={t} />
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

/** The icon and the name; in a search, the tooltip also says where it is. */
function NameCell({ row, t }: { row: Row; t: ReturnType<typeof useT> }) {
  return (
    <div role="gridcell" className="cell col-name">
      <EntryIcon
        kind={row.kind}
        name={row.name}
        {...(row.kind === "link" ? { role: "img", "aria-hidden": false, "aria-label": t("list.link") } : {})}
      />
      <span className="name" title={row.location ? `${row.location}/${row.name}` : row.name}>
        {row.name}
      </span>
    </div>
  );
}
