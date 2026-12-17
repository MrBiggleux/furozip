import { type CSSProperties, useEffect, useMemo, useReducer, useRef, useState } from "react";
import { CompressIcon, ExtractIcon, LockIcon, OpenIcon, PanelIcon, WarningIcon } from "../../components/Icons";
import { useDebounced } from "../../hooks/useDebounced";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import {
  type ArchiveSummary,
  commands,
  type ExtractTarget,
  type Layout,
  type NodeId,
  type Sort,
  useRustEvent,
} from "../../ipc";
import type { Jobs } from "../../state/useJobs";
import { Inspector } from "../inspector/Inspector";
import { FolderTree } from "../sidebar/FolderTree";
import { Breadcrumb } from "./Breadcrumb";
import { FolderPane } from "./FolderPane";
import { SearchField } from "./SearchField";
import { emptySelection, selectionReducer, toRanges } from "./selection";
import { Splitter } from "./Splitter";
import { useView } from "./useView";

const ROOT: NodeId = 0;

/** The same bounds as Rust's `Layout::clamped`, and its defaults. */
const SIDEBAR = { min: 160, max: 420, initial: 220 };
const INSPECTOR = { min: 220, max: 560, initial: 300 };

/** "zip" → "ZIP", "tar.gz" → "TAR.GZ"; a disk image says what it holds. */
export function formatLabel(format: string, name: string): string {
  if (/\.dmg$/i.test(name) && format.toLowerCase() !== "dmg") return `DMG (${format})`;
  return format === "7z" ? "7z" : format.toUpperCase();
}

interface Props {
  session: number;
  summary: ArchiveSummary;
  jobs: Jobs;
  /** Panels shown and their widths, from the preferences Rust keeps. */
  layout: Layout;
}

/**
 * An open archive: toolbar, then the folder tree, the list and the inspector
 * side by side. Keyed by session in App.
 */
export function Browser({ session, summary, jobs, layout }: Props) {
  const t = useT();
  const format = useFormat();
  const [dir, setDir] = useState<NodeId>(ROOT);
  const [sort, setSort] = useState<Sort>({ key: "name", descending: false });
  const [search, setSearch] = useState("");
  const query = useDebounced(search.trim(), 150);
  const view = useView(session, dir, sort, query);
  const searchField = useRef<HTMLInputElement>(null);

  // The selection lives here, where the Extract button needs it. A new view
  // (folder, sort, search) starts with nothing selected: that is adjusted
  // while rendering, not in an effect, so no frame shows the old selection.
  const [selection, dispatch] = useReducer(selectionReducer, emptySelection);
  const [selectionView, setSelectionView] = useState(view?.view);
  if (view?.view !== selectionView) {
    setSelectionView(view?.view);
    dispatch({ type: "reset" });
  }

  // ⌘F: search, like everywhere on the Mac
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "f") {
        e.preventDefault();
        searchField.current?.focus();
        searchField.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Widths follow the pointer while a splitter is dragged, and are saved
  // once, when it is released. Rust then sends the preferences back: when
  // they change, this local copy is adjusted while rendering (no effect, no
  // extra frame), the same way the selection follows the view above.
  const [widths, setWidths] = useState({ sidebar: layout.sidebarWidth, inspector: layout.inspectorWidth });
  const [savedWidths, setSavedWidths] = useState(widths);
  if (savedWidths.sidebar !== layout.sidebarWidth || savedWidths.inspector !== layout.inspectorWidth) {
    const saved = { sidebar: layout.sidebarWidth, inspector: layout.inspectorWidth };
    setSavedWidths(saved);
    setWidths(saved);
  }
  const saveLayout = (change: Partial<Layout>) =>
    void commands
      .setLayout({ ...layout, sidebarWidth: widths.sidebar, inspectorWidth: widths.inspector, ...change })
      .catch(() => {});

  // the inspector receives ranges, recomputed only when the selection changes
  const ranges = useMemo(() => toRanges(selection.selected), [selection.selected]);

  const go = (id: NodeId) => {
    setDir(id);
    setSearch("");
  };
  const parent = () => {
    const crumbs = view?.breadcrumb ?? [];
    const up = crumbs.at(-2);
    if (up) go(up.id);
  };

  const unsafe = summary.unsafeEntries.length;
  // "mixed": some entries use ZipCrypto too, and the weakest one counts
  const weak = summary.encryption === "zipCrypto" || summary.encryption === "mixed";
  const selected = selection.selected.size;
  const canExtract = unsafe === 0 && !jobs.busy;

  const extract = (what: "all" | "selection") => {
    if (!canExtract) return;
    let target: ExtractTarget = { kind: "all" };
    if (what === "selection") {
      if (!view || selected === 0) return;
      target = { kind: "selection", view: view.view, ranges: toRanges(selection.selected) };
    }
    jobs.extract(session, target);
  };

  useRustEvent("menu", (action) => {
    if (action === "extractAll") extract("all");
    else if (action === "extractSelection") extract("selection");
  });

  // the toolbar button: what is selected, or everything (as in 7-Zip)
  const extractLabel = selected > 0 ? t("toolbar.extractSelection") : t("toolbar.extractAll");
  const label = formatLabel(summary.format, summary.name);

  // The side columns grow up to their width; the list keeps at least 280 px
  // and takes the rest. A narrow window squeezes the panels before the list.
  const columns: string[] = [];
  if (layout.sidebar) columns.push(`minmax(120px, ${widths.sidebar}px)`, "auto");
  columns.push("minmax(280px, 1fr)");
  if (layout.inspector) columns.push("auto", `minmax(180px, ${widths.inspector}px)`);
  const panes: CSSProperties = { gridTemplateColumns: columns.join(" ") };

  return (
    <div className="browser">
      <header className="toolbar">
        <button
          type="button"
          className="tool"
          title={t("toolbar.sidebar")}
          aria-label={t("toolbar.sidebar")}
          aria-pressed={layout.sidebar}
          onClick={() => saveLayout({ sidebar: !layout.sidebar })}
        >
          <PanelIcon side="left" />
        </button>
        <button
          type="button"
          className="tool"
          title={t("toolbar.open")}
          aria-label={t("toolbar.open")}
          onClick={() => void commands.pickArchive()}
        >
          <OpenIcon />
        </button>
        <button
          type="button"
          className="tool"
          title={t("toolbar.create")}
          aria-label={t("toolbar.create")}
          onClick={() => void commands.pickSources()}
        >
          <CompressIcon />
        </button>
        <button
          type="button"
          className="tool tool-label"
          title={extractLabel}
          aria-label={extractLabel}
          disabled={!canExtract}
          onClick={() => extract(selected > 0 ? "selection" : "all")}
        >
          <ExtractIcon />
          <span aria-hidden="true">{t("toolbar.extract")}</span>
        </button>
        <Breadcrumb crumbs={view?.breadcrumb ?? []} onGo={go} />
        {weak && (
          <span className="badge badge-weak" title={t("browser.weakHint")}>
            <LockIcon />
            {t("browser.weak")}
            <span className="visually-hidden">{t("browser.weakHint")}</span>
          </span>
        )}
        <SearchField ref={searchField} value={search} onChange={setSearch} />
        <button
          type="button"
          className="tool"
          title={t("toolbar.inspector")}
          aria-label={t("toolbar.inspector")}
          aria-pressed={layout.inspector}
          onClick={() => saveLayout({ inspector: !layout.inspector })}
        >
          <PanelIcon side="right" />
        </button>
      </header>

      {unsafe > 0 && (
        <div className="banner" role="status">
          <WarningIcon />
          <span>{format.plural("browser.unsafe", unsafe)}</span>
        </div>
      )}

      <div className="panes" style={panes}>
        {layout.sidebar && (
          <>
            <nav className="sidebar" aria-label={t("sidebar.label")}>
              <FolderTree session={session} archiveName={summary.name} breadcrumb={view?.breadcrumb ?? []} onGo={go} />
            </nav>
            <Splitter
              side="left"
              width={widths.sidebar}
              {...SIDEBAR}
              label={t("splitter.sidebar")}
              onResize={(sidebar) => setWidths((w) => ({ ...w, sidebar }))}
              onCommit={(sidebarWidth) => saveLayout({ sidebarWidth })}
            />
          </>
        )}
        {view ? (
          <FolderPane
            key={view.view}
            session={session}
            view={view}
            query={query}
            sort={sort}
            onSort={setSort}
            selection={selection}
            dispatch={dispatch}
            onOpenDir={go}
            onOpenFile={(index) => jobs.open(session, view.view, index)}
            onParent={parent}
            footer={(count) => (
              <footer className="statusbar">
                <span>
                  {format.plural(query ? "status.results" : "status.items", view.count)}
                  {count > 0 && ` · ${format.plural("status.selected", count)}`}
                </span>
                <span className="statusbar-archive">
                  {t("status.archive", {
                    format: label,
                    size: format.size(summary.totalSize),
                  })}
                </span>
              </footer>
            )}
          />
        ) : (
          <div className="pane" aria-busy="true" />
        )}
        {layout.inspector && (
          <>
            <Splitter
              side="right"
              width={widths.inspector}
              {...INSPECTOR}
              label={t("splitter.inspector")}
              onResize={(inspector) => setWidths((w) => ({ ...w, inspector }))}
              onCommit={(inspectorWidth) => saveLayout({ inspectorWidth })}
            />
            <Inspector
              session={session}
              archiveName={summary.name}
              formatLabel={label}
              view={view?.view ?? null}
              ranges={ranges}
            />
          </>
        )}
      </div>
    </div>
  );
}
