import { useT } from "../../i18n";
import type { Crumb, NodeId } from "../../ipc";

/** Where we are in the archive. Every level but the last is a button. */
export function Breadcrumb({ crumbs, onGo }: { crumbs: readonly Crumb[]; onGo: (id: NodeId) => void }) {
  const t = useT();
  return (
    <nav className="breadcrumb" aria-label={t("breadcrumb.label")}>
      <ol>
        {crumbs.map((crumb, i) => {
          const last = i === crumbs.length - 1;
          return (
            <li key={crumb.id}>
              {last ? (
                <span aria-current="location" title={crumb.name}>
                  {crumb.name}
                </span>
              ) : (
                <button type="button" onClick={() => onGo(crumb.id)} title={crumb.name}>
                  {crumb.name}
                </button>
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
