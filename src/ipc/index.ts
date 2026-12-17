// The only door to Rust. Types come from ./bindings, generated from the Rust
// structs by ts-rs during `cargo test`: never edit them by hand.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import type { About } from "./bindings/About";
import type { ArchiveEvent } from "./bindings/ArchiveEvent";
import type { MenuAction } from "./bindings/MenuAction";
import type { NodeId } from "./bindings/NodeId";
import type { Preferences } from "./bindings/Preferences";
import type { Row } from "./bindings/Row";
import type { Sort } from "./bindings/Sort";
import type { ViewInfo } from "./bindings/ViewInfo";

export type { About, ArchiveEvent, MenuAction, NodeId, Preferences, Row, Sort, ViewInfo };
export type { AppError } from "./bindings/AppError";
export type { ArchiveSummary } from "./bindings/ArchiveSummary";
export type { Crumb } from "./bindings/Crumb";
export type { RowKind } from "./bindings/RowKind";
export type { SortKey } from "./bindings/SortKey";

export const inTauri = isTauri();

export const commands = {
  about: () => invoke<About>("about"),
  preferences: () => invoke<Preferences>("preferences"),
  /** Rust shows the open panel; the result arrives as `archive` events. */
  pickArchive: () => invoke<void>("pick_archive"),
  archiveState: () => invoke<ArchiveEvent | null>("archive_state"),
  /** `null`: the archive was replaced meanwhile. */
  openView: (session: number, dir: NodeId, sort: Sort, query: string | null) =>
    invoke<ViewInfo | null>("open_view", { session, dir, sort, query }),
  /** `null`: the view was replaced meanwhile. */
  viewRows: (session: number, view: number, start: number, end: number) =>
    invoke<Row[] | null>("view_rows", { session, view, start, end }),
};

/** Events Rust emits, with their payloads. */
interface Events {
  menu: MenuAction;
  preferences: Preferences;
  archive: ArchiveEvent;
  /** Files are being dragged over the window. */
  "drag-hover": boolean;
}

/**
 * Listen to a Rust event while the component is mounted. The handler may change
 * on every render: a ref keeps the latest one, so we subscribe only once.
 */
export function useRustEvent<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void): void {
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    if (!inTauri) return;
    // listen() is async: unsubscribe once it has resolved, even if we unmount first
    const unlisten = listen<Events[K]>(event, (e) => latest.current(e.payload));
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [event]);
}
