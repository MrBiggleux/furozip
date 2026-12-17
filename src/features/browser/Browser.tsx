import { useEffect, useRef, useState } from "react";
import { OpenIcon, WarningIcon } from "../../components/Icons";
import { useDebounced } from "../../hooks/useDebounced";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import { type ArchiveSummary, commands, type NodeId, type Sort } from "../../ipc";
import { Breadcrumb } from "./Breadcrumb";
import { FolderPane } from "./FolderPane";
import { SearchField } from "./SearchField";
import { useView } from "./useView";

const ROOT: NodeId = 0;

/** "zip" → "ZIP", "tar.gz" → "TAR.GZ"; a disk image says what it holds. */
export function formatLabel(format: string, name: string): string {
  if (/\.dmg$/i.test(name) && format.toLowerCase() !== "dmg") return `DMG (${format})`;
  return format === "7z" ? "7z" : format.toUpperCase();
}

/** An open archive: toolbar, folder list, status bar. Keyed by session in App. */
export function Browser({ session, summary }: { session: number; summary: ArchiveSummary }) {
  const t = useT();
  const format = useFormat();
  const [dir, setDir] = useState<NodeId>(ROOT);
  const [sort, setSort] = useState<Sort>({ key: "name", descending: false });
  const [search, setSearch] = useState("");
  const query = useDebounced(search.trim(), 150);
  const view = useView(session, dir, sort, query);
  const searchField = useRef<HTMLInputElement>(null);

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

  return (
    <div className="browser">
      <header className="toolbar">
        <button type="button" className="tool" title={t("toolbar.open")} aria-label={t("toolbar.open")} onClick={() => void commands.pickArchive()}>
          <OpenIcon />
        </button>
        <Breadcrumb crumbs={view?.breadcrumb ?? []} onGo={go} />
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
          onOpenDir={go}
          onParent={parent}
          footer={(selected) => (
            <footer className="statusbar">
              <span>
                {format.plural(query ? "status.results" : "status.items", view.count)}
                {selected > 0 && ` · ${format.plural("status.selected", selected)}`}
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
