import { useEffect, useReducer, useRef, useState } from "react";
import { ExtractIcon, LockIcon, OpenIcon, WarningIcon } from "../../components/Icons";
import { useDebounced } from "../../hooks/useDebounced";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import { type ArchiveSummary, commands, type ExtractTarget, type NodeId, type Sort, useRustEvent } from "../../ipc";
import type { Jobs } from "../../state/useJobs";
import { Breadcrumb } from "./Breadcrumb";
import { FolderPane } from "./FolderPane";
import { SearchField } from "./SearchField";
import { emptySelection, selectionReducer, toRanges } from "./selection";
import { useView } from "./useView";

const ROOT: NodeId = 0;

/** "zip" → "ZIP", "tar.gz" → "TAR.GZ"; a disk image says what it holds. */
export function formatLabel(format: string, name: string): string {
  if (/\.dmg$/i.test(name) && format.toLowerCase() !== "dmg") return `DMG (${format})`;
  return format === "7z" ? "7z" : format.toUpperCase();
}

/** An open archive: toolbar, folder list, status bar. Keyed by session in App. */
export function Browser({ session, summary, jobs }: { session: number; summary: ArchiveSummary; jobs: Jobs }) {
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

  return (
    <div className="browser">
      <header className="toolbar">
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
      </header>

      {unsafe > 0 && (
        <div className="banner" role="status">
          <WarningIcon />
          <span>{format.plural("browser.unsafe", unsafe)}</span>
        </div>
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
                  format: formatLabel(summary.format, summary.name),
                  size: format.size(summary.totalSize),
                })}
              </span>
            </footer>
          )}
        />
      ) : (
        <div className="pane" aria-busy="true" />
      )}
    </div>
  );
}
