import type { ContextEntry, MenuAction, RowKind } from "../../ipc";

/** What is possible now: extracting (nothing unsafe, no job running), changing the archive. */
export interface Can {
  extract: boolean;
  edit: boolean;
}

type Entries = Array<ContextEntry | null>;

const entry = (action: MenuAction, enabled: boolean): ContextEntry => ({ action, enabled });

/** On rows. `kind`: of the only one, `null` when there are several. */
export function rowMenu(can: Can, kind: RowKind | null): Entries {
  return [
    entry("open", kind === "dir" || (kind === "file" && can.extract)),
    entry("extractSelection", can.extract),
    null,
    entry("copy", can.extract),
    entry("cut", can.edit),
    entry("paste", can.edit),
    null,
    entry("rename", can.edit && kind !== null),
    entry("delete", can.edit),
  ];
}

/** Beside the rows: about the folder shown. */
export function shownMenu(can: Can): Entries {
  return [
    entry("newFolder", can.edit),
    entry("addFiles", can.edit),
    entry("paste", can.edit),
    null,
    entry("extractAll", can.extract),
  ];
}

/** On a folder of the sidebar; the root is the archive itself. */
export function folderMenu(can: Can, root: boolean): Entries {
  if (root) return [entry("newFolder", can.edit), entry("paste", can.edit), null, entry("extractAll", can.extract)];
  return [
    entry("open", true),
    entry("extractSelection", can.extract),
    null,
    entry("newFolder", can.edit),
    entry("copy", can.extract),
    entry("cut", can.edit),
    entry("paste", can.edit),
    null,
    entry("rename", can.edit),
    entry("delete", can.edit),
  ];
}
