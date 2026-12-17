import { describe, expect, it } from "vitest";
import { translate } from "../i18n";
import type { AppError } from "./bindings/AppError";
import { errorMessage } from "./errors";

const t = (key: Parameters<typeof translate>[1], vars?: Parameters<typeof translate>[2]) => translate("fr", key, vars);

describe("errorMessage", () => {
  it("uses the wording of the specification for a refused password", () => {
    expect(errorMessage(t, { kind: "wrongPasswordOrCorrupt" })).toBe("Mot de passe incorrect ou archive abîmée");
  });

  it("has a message for every kind", () => {
    const errors: AppError[] = [
      { kind: "wrongPasswordOrCorrupt" },
      { kind: "unreadable", detail: "x" },
      { kind: "unsupported" },
      { kind: "notEnoughSpace", needed: 2, available: 1 },
      { kind: "unsafeEntries", entries: [] },
      { kind: "invalidPassword" },
      { kind: "cancelled" },
      { kind: "engine", code: 2, detail: "x" },
      { kind: "io", op: "open archive", detail: "No such file" },
    ];
    for (const error of errors) {
      const message = errorMessage(t, error);
      expect(message).not.toMatch(/^error\./);
      expect(message).not.toMatch(/\{\w+\}/);
    }
  });
});
