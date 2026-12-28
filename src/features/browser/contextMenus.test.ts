import { describe, expect, it } from "vitest";
import { folderMenu, rowMenu, shownMenu } from "./contextMenus";

const enabled = (menu: ReturnType<typeof rowMenu>) => menu.flatMap((e) => (e?.enabled ? [e.action] : []));

describe("context menus", () => {
  it("rename and open one entry only", () => {
    const can = { extract: true, edit: true };
    expect(enabled(rowMenu(can, "file"))).toContain("rename");
    expect(enabled(rowMenu(can, null))).toEqual(["extractSelection", "copy", "cut", "paste", "delete"]);
    expect(enabled(rowMenu(can, "link"))).not.toContain("open");
  });

  it("offer nothing that changes an archive Furozip cannot write", () => {
    const can = { extract: true, edit: false };
    expect(enabled(rowMenu(can, "dir"))).toEqual(["open", "extractSelection", "copy"]);
    expect(enabled(shownMenu(can))).toEqual(["extractAll"]);
    expect(enabled(folderMenu(can, false))).toEqual(["open", "extractSelection", "copy"]);
  });

  it("never offer to delete, rename or move the archive itself", () => {
    expect(folderMenu({ extract: true, edit: true }, true).map((e) => e?.action)).toEqual([
      "newFolder",
      "paste",
      undefined,
      "extractAll",
    ]);
  });
});
