import { describe, expect, it } from "vitest";
import en from "./locales/en.json";
import { locales, translate, translatePlural } from ".";

const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("locales", () => {
  it("are discovered from the folder", () => {
    expect(Object.keys(locales).sort()).toEqual(expect.arrayContaining(["en", "fr"]));
  });

  // A new language file must be complete: same keys, same placeholders.
  for (const [code, messages] of Object.entries(locales)) {
    it(`${code} has every English key and the same placeholders`, () => {
      // extra plural forms are allowed: Serbian has `few` where English has none
      const extra = Object.keys(messages).filter((key) => !(key in en));
      for (const key of extra) {
        const base = /^(.*)\.(zero|one|two|few|many)$/.exec(key)?.[1];
        expect(base && `${base}.other` in en, `${code}: unexpected key ${key}`).toBe(true);
      }
      expect(Object.keys(messages).filter((key) => key in en).sort()).toEqual(Object.keys(en).sort());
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
    expect(translate("fr", "about.engine", { version: "26.06" })).toBe("Moteur d’archives\u00a0: 7-Zip 26.06");
  });

  it("keeps an unknown placeholder visible", () => {
    expect(translate("en", "about.version")).toBe("Version {version}");
    expect(translate("en", "about.version", {})).toBe("Version {version}");
  });

  it("falls back to English for an unknown language", () => {
    expect(translate("xx", "about.close")).toBe("Close");
  });
});

describe("translatePlural", () => {
  it("picks the form and formats the count for the language", () => {
    expect(translatePlural("en", "status.items", 1)).toBe("1 item");
    expect(translatePlural("en", "status.items", 100000)).toBe("100,000 items");
    expect(translatePlural("fr", "status.items", 0)).toBe("0 élément");
    expect(translatePlural("fr", "status.items", 2)).toBe("2 éléments");
    // French groups thousands with a narrow no-break space
    expect(translatePlural("fr", "status.items", 100000)).toBe("100\u202f000 éléments");
  });
});
