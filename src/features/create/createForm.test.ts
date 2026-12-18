import { describe, expect, it } from "vitest";
import { type FormState, initialForm, problem, protects, readEntry, visibleProblem } from "./createForm";

const form = (change: Partial<FormState>): FormState => ({ ...initialForm("Photos"), ...change });

describe("creation form", () => {
  it("is ready as soon as it opens, without a password", () => {
    expect(problem(initialForm("Photos"))).toBeNull();
  });

  it("refuses names that cannot be file names", () => {
    expect(problem(form({ name: "  " }))).toBe("create.problem.name");
    expect(problem(form({ name: ".." }))).toBe("create.problem.name");
    expect(problem(form({ name: "a/b" }))).toBe("create.problem.slash");
    expect(problem(form({ name: "Été 2026" }))).toBeNull();
  });

  it("asks for the password twice, quietly until something is wrong", () => {
    const empty = form({ protect: true });
    expect(problem(empty)).toBe("create.problem.password");
    expect(visibleProblem(empty)).toBeNull();
    const once = form({ protect: true, entry: readEntry("secret", "") });
    expect(problem(once)).toBe("create.problem.confirm");
    expect(visibleProblem(once)).toBeNull();
    expect(problem(form({ protect: true, entry: readEntry("secret", "secreT") }))).toBe("create.problem.mismatch");
    expect(problem(form({ protect: true, entry: readEntry("secret", "secret") }))).toBeNull();
  });

  it("keeps ZIP passwords to ASCII, but not 7z ones", () => {
    const entry = readEntry("café", "café");
    expect(visibleProblem(form({ protect: true, entry }))).toBe("create.problem.ascii");
    expect(problem(form({ protect: true, entry, format: "sevenZip" }))).toBeNull();
  });

  it("forgets the password for TAR, which cannot encrypt", () => {
    const tar = form({ protect: true, format: "tarGz" });
    expect(protects(tar)).toBe(false);
    expect(problem(tar)).toBeNull();
  });
});
