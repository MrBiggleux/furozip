// The only door to Rust. Types come from ./bindings, generated from the Rust
// structs by ts-rs during `cargo test`: never edit them by hand.
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import type { About } from "./bindings/About";
import type { AddOffer } from "./bindings/AddOffer";
import type { AfterOpen } from "./bindings/AfterOpen";
import type { ArchiveEdit } from "./bindings/ArchiveEdit";
import type { ArchiveEvent } from "./bindings/ArchiveEvent";
import type { ConflictChoice } from "./bindings/ConflictChoice";
import type { ContextEntry } from "./bindings/ContextEntry";
import type { CreateOffer } from "./bindings/CreateOffer";
import type { CreateOptions } from "./bindings/CreateOptions";
import type { DragHover } from "./bindings/DragHover";
import type { ExtractTarget } from "./bindings/ExtractTarget";
import type { Folder } from "./bindings/Folder";
import type { Inspection } from "./bindings/Inspection";
import type { Items } from "./bindings/Items";
import type { JobEvent } from "./bindings/JobEvent";
import type { Layout } from "./bindings/Layout";
import type { MenuAction } from "./bindings/MenuAction";
import type { NodeId } from "./bindings/NodeId";
import type { Preferences } from "./bindings/Preferences";
import type { Row } from "./bindings/Row";
import type { Sort } from "./bindings/Sort";
import type { UpdateEvent } from "./bindings/UpdateEvent";
import type { ViewInfo } from "./bindings/ViewInfo";

export type {
  About,
  AddOffer,
  AfterOpen,
  ArchiveEdit,
  ArchiveEvent,
  ConflictChoice,
  ContextEntry,
  CreateOffer,
  CreateOptions,
  DragHover,
  ExtractTarget,
  Folder,
  Inspection,
  Items,
  JobEvent,
  Layout,
  MenuAction,
  NodeId,
  Preferences,
  Row,
  Sort,
  UpdateEvent,
  ViewInfo,
};
export { Channel };
export type { AppError } from "./bindings/AppError";
export type { ArchiveSummary } from "./bindings/ArchiveSummary";
export type { Conflict } from "./bindings/Conflict";
export type { Contents } from "./bindings/Contents";
export type { Crumb } from "./bindings/Crumb";
export type { Details } from "./bindings/Details";
export type { DropZone } from "./bindings/DropZone";
export type { Format } from "./bindings/Format";
export type { Level } from "./bindings/Level";
export type { SourceItem } from "./bindings/SourceItem";
export type { PreviewKind } from "./bindings/PreviewKind";
export type { Summary } from "./bindings/Summary";
export type { ItemInfo } from "./bindings/ItemInfo";
export type { RowKind } from "./bindings/RowKind";
export type { SortKey } from "./bindings/SortKey";
export type { ViewMode } from "./bindings/ViewMode";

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
  /**
   * Rust asks where with the folder panel, then reports on `events`.
   * `false`: nothing started (panel cancelled, another job running).
   */
  extract: (session: number, target: ExtractTarget, events: Channel<JobEvent>) =>
    invoke<boolean>("extract", { session, target, events }),
  /**
   * Drags rows of a view out of the window (macOS): Rust starts a native drag,
   * and extracts the rows where they are dropped, reporting on `events` from
   * then on. Call it while the mouse button is down. `false`: no drag.
   */
  dragOut: (session: number, view: number, ranges: Array<[number, number]>, events: Channel<JobEvent>) =>
    invoke<boolean>("drag_out", { session, view, ranges, events }),
  /** Opens a file of a view in its default app, from a read-only copy. */
  openEntry: (session: number, view: number, index: number, events: Channel<JobEvent>) =>
    invoke<boolean>("open_entry", { session, view, index, events }),
  /**
   * Gives the session its password: opens an archive with hidden names (Rust
   * then emits `opened`), or checks it on encrypted content. Rejects with
   * `wrongPasswordOrCorrupt` to ask again.
   */
  unlock: (session: number, password: string) => invoke<void>("unlock", { session, password }),
  /** Panels shown or hidden, widths after a drag. Rust answers with `preferences`. */
  setLayout: (layout: Layout) => invoke<void>("set_layout", { layout }),
  /** The folders inside `dir`, for the sidebar. `null`: the archive was replaced. */
  folders: (session: number, dir: NodeId) => invoke<Folder[] | null>("folders", { session, dir }),
  /** The selected rows as half-open ranges; none: the folder shown. */
  inspect: (session: number, view: number, ranges: [number, number][]) =>
    invoke<Inspection | null>("inspect", { session, view, ranges }),
  /** Raw bytes of a previewable file: Rust answers with an ArrayBuffer, not JSON. */
  preview: (session: number, node: NodeId) => invoke<ArrayBuffer>("preview", { session, node }),
  /**
   * Raw bytes of an image for the grid view, up to 8 MiB. Rejects with
   * `cancelled` once another view replaces this one.
   */
  thumbnail: (session: number, view: number, node: NodeId) =>
    invoke<ArrayBuffer>("thumbnail", { session, view, node }),
  resolveConflict: (job: number, choice: ConflictChoice, applyToAll: boolean) =>
    invoke<void>("resolve_conflict", { job, choice, applyToAll }),
  cancelJob: (job: number) => invoke<void>("cancel_job", { job }),
  /** Shows what a finished job wrote, selected in the Finder. */
  revealJob: (job: number) => invoke<void>("reveal_job", { job }),
  /** Rust shows the panel to choose files and folders; the choice arrives as `create-request`. */
  pickSources: () => invoke<void>("pick_sources"),
  /** The folder panel for an offer. The new folder's name, or `null` if cancelled. */
  changeCreateFolder: (offer: number) => invoke<string | null>("change_create_folder", { offer }),
  /**
   * Writes the offered files into a new archive, reporting on `events`.
   * Rejects before starting when the form cannot work (name, password, source
   * gone). `false`: the offer was replaced, or another job runs.
   */
  createArchive: (offer: number, options: CreateOptions, password: string | null, events: Channel<JobEvent>) =>
    invoke<boolean>("create_archive", { offer, options, password, events }),
  /** Offers an empty archive to the creation form: it arrives as `create-request`. */
  offerEmptyArchive: () => invoke<void>("offer_empty_archive"),
  /** Rust shows the panel to choose what to add; the choice arrives as `add-request`. */
  pickAdditions: () => invoke<void>("pick_additions"),
  /**
   * Adds an offer's files into the folder `dir` of the archive, reporting on
   * `events`. Once they are in, Rust shows the archive again (`opened`, new
   * session, that folder), then sends `done`. Rejects with `passwordRequired`
   * (the offer stays: unlock, then call again) or when the archive cannot take
   * them. `false`: the offer or the archive was replaced, or another job runs.
   */
  addFiles: (session: number, dir: NodeId, offer: number, events: Channel<JobEvent>) =>
    invoke<boolean>("add_files", { session, dir, offer, events }),
  /**
   * Deletes, renames, creates a folder or pastes, reporting on `events`; the
   * archive is then shown again as after `addFiles`. Rejects with
   * `passwordRequired`, or at once when it cannot work (`nameTaken`…).
   */
  editArchive: (session: number, edit: ArchiveEdit, events: Channel<JobEvent>) =>
    invoke<boolean>("edit_archive", { session, edit, events }),
  /** The next paste moves these entries. Their ids, to dim them. */
  cutEntries: (session: number, items: Items) => invoke<NodeId[]>("cut_entries", { session, items }),
  /** Puts entries on the system clipboard, extracted first: a job like any other. */
  copyEntries: (session: number, items: Items, events: Channel<JobEvent>) =>
    invoke<boolean>("copy_entries", { session, items, events }),
  /** Where folders of session `from` are now that the archive was read again; those gone are left out. */
  followFolders: (session: number, from: number, folders: NodeId[]) =>
    invoke<NodeId[]>("follow_folders", { session, from, folders }),
  /** A native menu under the pointer (`null`: a separator). The choice arrives as `context-menu`. */
  contextMenu: (entries: Array<ContextEntry | null>) => invoke<void>("context_menu", { entries }),
  /** Asked once when an archive is shown: the Finder opened it to be extracted. */
  afterOpen: (session: number) => invoke<AfterOpen | null>("after_open", { session }),
  /** Opens the archive a finished creation wrote. */
  openJob: (job: number) => invoke<void>("open_job", { job }),
  /** The update offered, downloading or installed, for a window that loads after the event. */
  updateState: () => invoke<UpdateEvent | null>("update_state"),
  /** Rust downloads, verifies and installs it; progress arrives as `update` events. */
  installUpdate: () => invoke<void>("install_update"),
  /** Starts the installed version. `false`: a job runs, nothing happened. */
  restartToUpdate: () => invoke<boolean>("restart_to_update"),
  /** Opens the release page of the version offered, in the browser. */
  updateNotes: () => invoke<void>("update_notes"),
};

/** Events Rust emits, with their payloads. */
interface Events {
  menu: MenuAction;
  /** Chosen in the context menu shown last. */
  "context-menu": MenuAction;
  preferences: Preferences;
  archive: ArchiveEvent;
  /** Files are being dragged over the window: which zone is under the pointer. */
  "drag-hover": DragHover;
  /** Files and folders to compress: open the creation form. */
  "create-request": CreateOffer;
  /** Files and folders to add to the open archive, in the folder shown. */
  "add-request": AddOffer;
  /** An update is offered, downloading, installed, or a check from the menu answered. */
  update: UpdateEvent;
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
