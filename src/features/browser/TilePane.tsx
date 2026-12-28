import { useVirtualizer } from "@tanstack/react-virtual";
import {
  type Dispatch,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type RefObject,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { EntryIcon } from "../../components/EntryIcon";
import { LockIcon } from "../../components/Icons";
import { useT } from "../../i18n";
import type { NodeId, Row, ViewInfo } from "../../ipc";
import { navigate } from "./navigation";
import { rowPress } from "./rowPress";
import type { Selection, SelectionAction } from "./selection";
import { imageMime, type Thumbnail, type ThumbnailCache, thumbnailCache } from "./thumbnails";
import { useRowPages } from "./useRowPages";

/** Tile sizes in CSS pixels, gaps included. Kept in step with global.css. */
const TILE = {
  compact: { width: 220, height: 28 },
  grid: { width: 120, height: 132 },
} as const;
const PADDING = 10;

interface Props {
  session: number;
  /** Compact: small icons and names. Grid: large icons, thumbnails of images. */
  mode: "compact" | "grid";
  view: ViewInfo;
  query: string;
  selection: Selection;
  dispatch: Dispatch<SelectionAction>;
  onOpenDir: (id: NodeId) => void;
  onOpenFile: (index: number) => void;
  /** Tiles dragged out of the window, as Rust's ranges. */
  onDrag: (ranges: Array<[number, number]>) => void;
  onParent: () => void;
  footer: (selected: number) => ReactNode;
}

/** The width of an element, followed as the window and the panels change. */
function useWidth(element: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  // measured before the first paint, so the first frame already has its columns
  useLayoutEffect(() => {
    const node = element.current;
    if (!node) return;
    setWidth(node.clientWidth);
    const observer = new ResizeObserver(() => setWidth(node.clientWidth));
    observer.observe(node);
    return () => observer.disconnect();
  }, [element]);
  return width;
}

/**
 * One folder (or search result) as tiles flowing left to right. Only the
 * lines on screen exist in the DOM, as in the details view; the number of
 * columns follows the pane's width. Keyed by view id in Browser.
 */
export function TilePane({
  session,
  mode,
  view,
  query,
  selection,
  dispatch,
  onOpenDir,
  onOpenFile,
  onDrag,
  onParent,
  footer,
}: Props) {
  const t = useT();
  const ids = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const tile = TILE[mode];
  const width = useWidth(scroller);
  const columns = Math.max(1, Math.floor((width - PADDING * 2) / tile.width));
  const lines = Math.ceil(view.count / columns);

  const virtualizer = useVirtualizer({
    count: lines,
    getScrollElement: () => scroller.current,
    estimateSize: () => tile.height,
    overscan: 3,
    paddingStart: PADDING,
    paddingEnd: PADDING,
  });
  const items = virtualizer.getVirtualItems();
  const first = (items[0]?.index ?? 0) * columns;
  const last = ((items.at(-1)?.index ?? 0) + 1) * columns - 1;
  const rowAt = useRowPages(session, view, first, last);

  // The thumbnails live as long as this view. The cache is made in an effect,
  // not during render, so its cleanup (which revokes the blob: URLs) pairs
  // with exactly one creation, StrictMode's double run included.
  const [thumbnails, setThumbnails] = useState<ThumbnailCache | null>(null);
  useEffect(() => {
    if (mode !== "grid") return;
    const cache = thumbnailCache(session, view.view);
    setThumbnails(cache);
    return () => cache.dispose();
  }, [mode, session, view.view]);

  useEffect(() => {
    const active = document.activeElement;
    if (!active || active === document.body) scroller.current?.focus();
  }, []);

  useEffect(() => {
    if (selection.active >= 0) virtualizer.scrollToIndex(Math.floor(selection.active / columns), { align: "auto" });
  }, [selection.active, columns, virtualizer]);

  const itemId = (index: number) => `${ids}-item-${index}`;

  const open = (index: number) => {
    const row = rowAt(index);
    if (row?.kind === "dir") onOpenDir(row.id);
    else if (row?.kind === "file") onOpenFile(index);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const visibleLines = Math.max(1, Math.floor((scroller.current?.clientHeight ?? tile.height) / tile.height));
    const action = navigate(
      e.key,
      { cmd: e.metaKey || e.ctrlKey, shift: e.shiftKey },
      { active: selection.active, count: view.count, columns, page: visibleLines * columns },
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

  const onTileMouseDown = rowPress(selection, dispatch, onDrag);

  // a click between the tiles clears the selection, as in the Finder
  const onBackground = (e: MouseEvent) => {
    if (e.target === e.currentTarget) dispatch({ type: "clear" });
  };

  return (
    <div className="pane">
      <div
        ref={scroller}
        className={`tiles tiles-${mode}`}
        role="listbox"
        tabIndex={0}
        aria-label={t("list.label")}
        aria-multiselectable="true"
        aria-activedescendant={selection.active >= 0 ? itemId(selection.active) : undefined}
        onKeyDown={onKeyDown}
        onMouseDown={onBackground}
      >
        <div className="tiles-body" style={{ height: virtualizer.getTotalSize() }} onMouseDown={onBackground}>
          {items.map((line) => (
            <div
              key={line.key}
              role="none"
              className="tiles-line"
              style={{
                transform: `translateY(${line.start}px)`,
                gridTemplateColumns: `repeat(${columns}, ${tile.width}px)`,
              }}
              onMouseDown={onBackground}
            >
              {Array.from({ length: columns }, (_, column) => {
                const index = line.index * columns + column;
                if (index >= view.count) return null;
                const row = rowAt(index);
                const selected = selection.selected.has(index);
                return (
                  <div
                    key={index}
                    id={itemId(index)}
                    role="option"
                    aria-selected={selected}
                    className={`tile${selected ? " selected" : ""}${selection.active === index ? " active" : ""}`}
                    title={row ? (row.location ? `${row.location}/${row.name}` : row.name) : undefined}
                    onMouseDown={(e) => onTileMouseDown(e, index)}
                    onDoubleClick={() => open(index)}
                  >
                    {row ? <TileContent row={row} mode={mode} thumbnails={thumbnails} /> : <span className="tile-placeholder" />}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
        {view.count === 0 && <p className="grid-empty">{query ? t("list.noResults", { query }) : t("list.empty")}</p>}
      </div>
      {footer(selection.selected.size)}
    </div>
  );
}

function TileContent({
  row,
  mode,
  thumbnails,
}: {
  row: Row;
  mode: "compact" | "grid";
  thumbnails: ThumbnailCache | null;
}) {
  const t = useT();
  const linkLabel = row.kind === "link" ? { role: "img", "aria-hidden": false, "aria-label": t("list.link") } : {};
  return (
    <>
      <span className="tile-icon">
        {mode === "grid" && row.kind === "file" ? (
          <TileThumbnail row={row} thumbnails={thumbnails} />
        ) : (
          <EntryIcon kind={row.kind} name={row.name} {...linkLabel} />
        )}
        {row.encrypted && (
          <LockIcon className="tile-lock" role="img" aria-hidden="false" aria-label={t("column.encrypted")} />
        )}
      </span>
      <span className="tile-name">{row.name}</span>
    </>
  );
}

/** An image's thumbnail once read and drawn; its type icon until then, or for good. */
function TileThumbnail({ row, thumbnails }: { row: Row; thumbnails: ThumbnailCache | null }) {
  const mime = imageMime(row.name);
  const [thumbnail, setThumbnail] = useState<Thumbnail | undefined>(undefined);

  useEffect(() => {
    if (!thumbnails || !mime) return;
    const known = thumbnails.get(row.id);
    if (known) {
      setThumbnail(known);
      return;
    }
    setThumbnail({ status: "loading" });
    // withdrawn if the tile leaves the screen before its turn
    return thumbnails.request(row.id, mime, setThumbnail);
  }, [thumbnails, row.id, mime]);

  if (thumbnail?.status === "ready") {
    return <img className="tile-thumbnail" src={thumbnail.url} alt="" draggable={false} />;
  }
  return (
    <span className={thumbnail?.status === "loading" ? "tile-waiting" : undefined}>
      <EntryIcon kind={row.kind} name={row.name} />
    </span>
  );
}
