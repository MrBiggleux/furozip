import { describe, expect, it } from "vitest";
import { decodeText, looksBinary, permissions, ratio } from "./describe";

describe("inspector descriptions", () => {
  it("shows permissions like ls", () => {
    expect(permissions(0o755)).toBe("rwxr-xr-x (755)");
    expect(permissions(0o644)).toBe("rw-r--r-- (644)");
    expect(permissions(0o4755)).toBe("rwsr-xr-x (4755)");
    expect(permissions(0o2644)).toBe("rw-r-Sr-- (2644)");
    expect(permissions(0o1777)).toBe("rwxrwxrwt (1777)");
    expect(permissions(0o100600)).toBe("rw------- (600)"); // file type bits ignored
  });

  it("gives the compression ratio only when it means something", () => {
    expect(ratio(200, 50)).toBe(0.25);
    expect(ratio(0, 0)).toBeNull();
    expect(ratio(100, null)).toBeNull();
    expect(ratio(null, 10)).toBeNull();
    expect(ratio(101, 736)).toBeNull(); // a solid block counted on one file
  });

  it("tells text from binary", () => {
    const text = new TextEncoder().encode("ligne accentuée\n");
    expect(looksBinary(text)).toBe(false);
    expect(decodeText(text)).toBe("ligne accentuée\n");
    expect(looksBinary(new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0, 0]))).toBe(true);
    // a multi-byte character cut by the size limit does not break decoding
    expect(decodeText(text.subarray(0, 14))).toBe("ligne accentu\uFFFD");
  });
});
