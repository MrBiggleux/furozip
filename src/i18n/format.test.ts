import { describe, expect, it } from "vitest";
import { formatDate, formatSize } from "./format";

describe("formatSize", () => {
  it("uses decimal units and the language's separators", () => {
    expect(formatSize("en", 0)).toBe("0 bytes");
    expect(formatSize("en", 999)).toBe("999 bytes");
    expect(formatSize("en", 17172615)).toBe("17.2 MB");
    expect(formatSize("fr", 17172615)).toBe("17,2\u202fMo"); // narrow no-break space, as French typography wants
  });
});

describe("formatDate", () => {
  it("shows the archive's wall-clock time unchanged", () => {
    // 2020-11-08 15:03 as stored in the archive
    const seconds = Date.UTC(2020, 10, 8, 15, 3) / 1000;
    expect(formatDate("en", seconds)).toContain("3:03");
    expect(formatDate("fr", seconds)).toContain("15:03");
  });
});
