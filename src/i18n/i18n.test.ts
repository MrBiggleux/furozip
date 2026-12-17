import { describe, expect, it } from "vitest";
import en from "./locales/en.json";
import { locales, translate } from ".";

const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("locales", () => {
  it("are discovered from the folder", () => {
    expect(Object.keys(locales).sort()).toEqual(expect.arrayContaining(["en", "fr"]));
  });

  // A new language file must be complete: same keys, same placeholders.
  for (const [code, messages] of Object.entries(locales)) {
    it(`${code} has every English key and the same placeholders`, () => {
      expect(Object.keys(messages).sort()).toEqual(Object.keys(en).sort());
      for (const [key, text] of Object.entries(en)) {
        const translated = messages[key as keyof typeof en] ?? "";
        expect(translated.trim(), `${code}: ${key}`).not.toBe("");
        expect(placeholders(translated), `${code}: ${key}`).toEqual(placeholders(text));
      }
    });
  }
});

describe("translate", () => {
  it("fills placeholders", () => {
    expect(translate("fr", "about.engine", { version: "26.06" })).toBe("Moteur d’archives : 7-Zip 26.06");
  });

  it("keeps an unknown placeholder visible", () => {
    expect(translate("en", "about.version")).toBe("Version {version}");
    expect(translate("en", "about.version", {})).toBe("Version {version}");
  });

  it("falls back to English for an unknown language", () => {
    expect(translate("xx", "about.close")).toBe("Close");
  });
});
