import { expect, it } from "vitest";
import { stemLength } from "./names";

it("leaves the extension out of the name to type", () => {
  const stem = (name: string) => name.slice(0, stemLength(name));
  expect(stem("photo.jpg")).toBe("photo");
  expect(stem("sources.tar.gz")).toBe("sources");
  expect(stem("notes v1.2 final")).toBe("notes v1.2 final");
  expect(stem(".profile")).toBe(".profile");
  expect(stem("README")).toBe("README");
});
