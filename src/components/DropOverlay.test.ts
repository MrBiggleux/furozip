import { describe, expect, it } from "vitest";
import { dropZones } from "./DropOverlay";

describe("dropZones", () => {
  it("lists the zones in the order Rust finds them under the pointer", () => {
    const hover = { active: true, zone: "compress" } as const;
    expect(dropZones({ ...hover, canOpen: true, canAdd: true })).toEqual(["open", "add", "compress"]);
    expect(dropZones({ ...hover, canOpen: false, canAdd: true })).toEqual(["add", "compress"]);
    expect(dropZones({ ...hover, canOpen: true, canAdd: false })).toEqual(["open", "compress"]);
    expect(dropZones({ ...hover, canOpen: false, canAdd: false })).toEqual(["compress"]);
  });
});
