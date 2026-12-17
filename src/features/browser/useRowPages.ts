import { useCallback, useEffect, useMemo, useReducer } from "react";
import { commands, type Row, type ViewInfo } from "../../ipc";

const PAGE = 200;

interface Cache {
  pages: Map<number, Row[]>;
  pending: Set<number>;
}

/**
 * The rows of a view, fetched from Rust a page at a time, only for the part of
 * the list that is on screen. A folder of 100 000 files costs a few pages.
 *
 * Rendering stays pure: `rowAt` only reads the cache. Fetching happens in an
 * effect, when the visible range changes.
 */
export function useRowPages(session: number, view: ViewInfo | null, first: number, last: number) {
  // a new view gets a new, empty cache; answers for the old one land in the old cache
  const cache = useMemo<Cache>(() => ({ pages: new Map(), pending: new Set() }), [view?.view]);
  const [, loaded] = useReducer((n: number) => n + 1, 0);

  useEffect(() => {
    if (!view || view.count === 0) return;
    const from = Math.floor(Math.max(0, first) / PAGE);
    const to = Math.floor(Math.min(view.count - 1, Math.max(first, last)) / PAGE);
    for (let page = from; page <= to; page += 1) {
      if (cache.pages.has(page) || cache.pending.has(page)) continue;
      cache.pending.add(page);
      commands.viewRows(session, view.view, page * PAGE, (page + 1) * PAGE).then(
        (rows) => {
          cache.pending.delete(page);
          if (rows) {
            cache.pages.set(page, rows);
            loaded();
          }
        },
        () => cache.pending.delete(page),
      );
    }
  }, [cache, session, view, first, last]);

  return useCallback(
    (index: number): Row | undefined => cache.pages.get(Math.floor(index / PAGE))?.[index % PAGE],
    // `loaded` bumps a render; the cache object itself is mutated
    [cache],
  );
}
