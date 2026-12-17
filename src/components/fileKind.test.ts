import { describe, expect, it } from "vitest";
import { fileKind } from "./fileKind";

describe("fileKind", () => {
  it("reads the last extension, whatever its case", () => {
    expect(fileKind("Été.JPG")).toBe("image");
    expect(fileKind("site.tar.gz")).toBe("archive");
    expect(fileKind("rapport.pdf")).toBe("pdf");
    expect(fileKind("Budget 2026.xlsx")).toBe("spreadsheet");
    expect(fileKind("App.tsx")).toBe("code");
    expect(fileKind("Installer.dmg")).toBe("disk");
  });

  it("knows nothing about names without an extension", () => {
    expect(fileKind("README")).toBe("other");
    expect(fileKind(".gitignore")).toBe("other");
    expect(fileKind("trailing.")).toBe("other");
    expect(fileKind("archive.unknown")).toBe("other");
  });
});
