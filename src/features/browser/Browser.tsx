import { type CSSProperties, type ReactNode, useEffect, useMemo, useReducer, useRef, useState } from "react";
import {
  AddIcon,
  CompressIcon,
  ExtractIcon,
  LockIcon,
  OpenIcon,
  PanelIcon,
  ViewModeIcon,
  WarningIcon,
} from "../../components/Icons";
import { useDebounced } from "../../hooks/useDebounced";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import {
  type ArchiveSummary,
  commands,
  type ExtractTarget,
  inTauri,
  type Layout,
  type NodeId,
  type Sort,
  useRustEvent,
  type ViewMode,
} from "../../ipc";
import type { Jobs } from "../../state/useJobs";
import { Inspector } from "../inspector/Inspector";
import { FolderTree } from "../sidebar/FolderTree";
import { Breadcrumb } from "./Breadcrumb";
import { FolderPane } from "./FolderPane";
import { SearchField } from "./SearchField";
import { emptySelection, selectionReducer, toRanges } from "./selection";
import { Splitter } from "./Splitter";
import { TilePane } from "./TilePane";
import { useView } from "./useView";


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
  /** The folder shown first: the root, or where files were just added. */
  startDir: NodeId;
  jobs: Jobs;
  /** Panels shown and their widths, from the preferences Rust keeps. */
  layout: Layout;
}

/**
 * An open archive: toolbar, then the folder tree, the list and the inspector
 * side by side. Keyed by session in App.
 */
export function Browser({ session, summary, startDir, jobs, layout }: Props) {
  const t = useT();
  const format = useFormat();
  const [dir, setDir] = useState<NodeId>(startDir);
  const [sort, setSort] = useState<Sort>({ key: "name", descending: false });
  const [search, setSearch] = useState("");
  const query = useDebounced(search.trim(), 150);
  const view = useView(session, dir, sort, query, layout.macFiles);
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

  const extract = (what: "all" | "here" | "selection") => {
    if (!canExtract) return;
    let target: ExtractTarget = { kind: what === "here" ? "here" : "all" };
    if (what === "selection") {
      if (!view || selected === 0) return;
      target = { kind: "selection", view: view.view, ranges: toRanges(selection.selected) };
    }
    jobs.extract(session, target);
  };

  // Files chosen in the panel or dropped on the « Add » zone: into the folder
  // shown (Rust's answer, in case the one asked for no longer exists)
  const canAdd = summary.updatable && !jobs.busy;
  useRustEvent("add-request", (offer) => {
    if (offer.session === session && canAdd) jobs.add(session, view?.dir ?? dir, offer.offer);
  });

  useRustEvent("menu", (action) => {
    if (action === "extractAll") extract("all");
    else if (action === "extractSelection") extract("selection");
  });

  // Opened from the Finder's Services menu to be extracted: do it now. Rust
  // answers once per archive, so StrictMode's second mount finds nothing.
  const latestExtract = useRef(extract);
  useEffect(() => {
    latestExtract.current = extract;
  });
  useEffect(() => {
    if (!inTauri) return;
    commands.afterOpen(session).then(
      (then) => {
        if (then) latestExtract.current(then === "extractHere" ? "here" : "all");
      },
      () => {},
    );
  }, [session]);

  // the toolbar button: what is selected, or everything (as in 7-Zip)
  const extractHint = selected > 0 ? t("toolbar.extractSelection") : t("toolbar.extractAll");
  const label = formatLabel(summary.format, summary.name);

  const footer = (count: number) => (
    <footer className="statusbar">
      <span>
        {format.plural(query ? "status.results" : "status.items", view?.count ?? 0)}
        {count > 0 && ` · ${format.plural("status.selected", count)}`}
      </span>
      <span className="statusbar-archive">
        {t("status.archive", {
          format: label,
          size: format.size(summary.totalSize),
        })}
      </span>
    </footer>
  );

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
        <Tool
          icon={<PanelIcon side="left" />}
          label={t("tool.sidebar")}
          hint={t("toolbar.sidebar")}
          pressed={layout.sidebar}
          onClick={() => saveLayout({ sidebar: !layout.sidebar })}
        />
        <Tool
          icon={<OpenIcon />}
          label={t("tool.open")}
          hint={t("toolbar.open")}
          onClick={() => void commands.pickArchive()}
        />
        <Tool
          icon={<CompressIcon />}
          label={t("tool.create")}
          hint={t("toolbar.create")}
          onClick={() => void commands.pickSources()}
        />
        <Tool
          icon={<ExtractIcon />}
          label={selected > 0 ? t("tool.extractSelection") : t("tool.extractAll")}
          hint={extractHint}
          disabled={!canExtract}
          onClick={() => extract(selected > 0 ? "selection" : "all")}
        />
        {summary.updatable && (
          <Tool
            icon={<AddIcon />}
            label={t("tool.add")}
            hint={t("toolbar.add")}
            disabled={!canAdd}
            onClick={() => void commands.pickAdditions()}
          />
        )}
        <span className="toolbar-space" />
        <SearchField ref={searchField} value={search} onChange={setSearch} />
        <Tool
          icon={<PanelIcon side="right" />}
          label={t("tool.inspector")}
          hint={t("toolbar.inspector")}
          pressed={layout.inspector}
          onClick={() => saveLayout({ inspector: !layout.inspector })}
        />
      </header>
      <div className="pathbar">
        <Breadcrumb crumbs={view?.breadcrumb ?? []} onGo={go} />
        {weak && (
          <span className="badge badge-weak" title={t("browser.weakHint")}>
            <LockIcon />
            {t("browser.weak")}
            <span className="visually-hidden">{t("browser.weakHint")}</span>
          </span>
        )}
        <ModeSwitch mode={layout.mode} onChange={(mode) => saveLayout({ mode })} />
      </div>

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
              {/* a new key starts the tree afresh when macOS files are shown or hidden */}
              <FolderTree
                key={String(layout.macFiles)}
                session={session}
                archiveName={summary.name}
                breadcrumb={view?.breadcrumb ?? []}
                onGo={go}
              />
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
        {!view ? (
          <div className="pane" aria-busy="true" />
        ) : layout.mode === "details" || layout.mode === "list" ? (
          <FolderPane
            key={view.view}
            session={session}
            mode={layout.mode}
            view={view}
            query={query}
            sort={sort}
            onSort={setSort}
            selection={selection}
            dispatch={dispatch}
            onOpenDir={go}
            onOpenFile={(index) => jobs.open(session, view.view, index)}
            onDrag={(ranges) => jobs.drag(session, view.view, ranges)}
            onParent={parent}
            footer={footer}
          />
        ) : (
          <TilePane
            key={view.view}
            session={session}
            mode={layout.mode}
            view={view}
            query={query}
            selection={selection}
            dispatch={dispatch}
            onOpenDir={go}
            onOpenFile={(index) => jobs.open(session, view.view, index)}
            onDrag={(ranges) => jobs.drag(session, view.view, ranges)}
            onParent={parent}
            footer={footer}
          />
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

/**
 * A toolbar button: its icon in the palette's colour, then its name. The
 * tooltip adds the keyboard shortcut. In a narrow window only the icon
 * remains, and the name is still read out by VoiceOver.
 */
function Tool({
  icon,
  label,
  hint,
  pressed,
  disabled = false,
  onClick,
}: {
  icon: ReactNode;
  label: string;
  hint: string;
  /** For a panel switch: shown or not. */
  pressed?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="tool"
      title={hint}
      aria-label={label}
      aria-pressed={pressed}
      disabled={disabled}
      onClick={onClick}
    >
      <span className="tool-icon">{icon}</span>
      <span className="tool-text" aria-hidden="true">
        {label}
      </span>
    </button>
  );
}

const MODES: readonly ViewMode[] = ["details", "list", "compact", "grid"];

/** The four view modes as one segmented control; ⌘1 to ⌘4 in the View menu. */
function ModeSwitch({ mode, onChange }: { mode: ViewMode; onChange: (mode: ViewMode) => void }) {
  const t = useT();
  return (
    <div className="mode-switch" role="radiogroup" aria-label={t("mode.label")}>
      {MODES.map((value, i) => {
        const name = t(`mode.${value}`);
        return (
          <button
            key={value}
            type="button"
            role="radio"
            aria-checked={mode === value}
            title={t("mode.hint", { mode: name, key: String(i + 1) })}
            onClick={() => onChange(value)}
          >
            <ViewModeIcon mode={value} />
            <span>{name}</span>
          </button>
        );
      })}
    </div>
  );
}
