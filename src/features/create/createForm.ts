import type { Format, Level } from "../../ipc";

/** In the order the form shows them. */
export const FORMATS: readonly Format[] = ["zip", "sevenZip", "tar", "tarGz", "tarBz2", "tarXz"];
/** The formats files can be added to later: the only ones an empty archive is made in. */
export const EMPTY_FORMATS: readonly Format[] = ["zip", "sevenZip", "tar"];
export const LEVELS: readonly Level[] = ["store", "fast", "normal", "maximum"];

export const EXTENSIONS: Record<Format, string> = {
  zip: "zip",
  sevenZip: "7z",
  tar: "tar",
  tarGz: "tar.gz",
  tarBz2: "tar.bz2",
  tarXz: "tar.xz",
};

/** ZIP and 7z can be protected; TAR has no encryption at all. */
export const encrypts = (format: Format): boolean => format === "zip" || format === "sevenZip";

/** A plain TAR only gathers files: nothing to compress. */
export const compresses = (format: Format): boolean => format !== "tar";

/**
 * What the two password fields hold, as booleans only: the fields are
 * uncontrolled and the passwords themselves never enter React state.
 */
export interface PasswordEntry {
  filled: boolean;
  confirmed: boolean;
  same: boolean;
  /** Printable ASCII only: required by ZIP. */
  ascii: boolean;
}

export const emptyEntry: PasswordEntry = { filled: false, confirmed: false, same: true, ascii: true };

export function readEntry(password: string, confirmation: string): PasswordEntry {
  return {
    filled: password !== "",
    confirmed: confirmation !== "",
    same: password === confirmation,
    ascii: /^[\x20-\x7e]*$/.test(password),
  };
}

/** The minimal state of the form: everything else is computed from it. */
export interface FormState {
  name: string;
  format: Format;
  level: Level;
  excludeMac: boolean;
  protect: boolean;
  hideNames: boolean;
  entry: PasswordEntry;
}

export function initialForm(suggested: string): FormState {
  return {
    name: suggested,
    format: "zip",
    level: "normal",
    excludeMac: true,
    protect: false,
    hideNames: true,
    entry: emptyEntry,
  };
}

/** Why the form cannot be sent yet; each one is a translation key. */
export type Problem =
  | "create.problem.name"
  | "create.problem.slash"
  | "create.problem.password"
  | "create.problem.confirm"
  | "create.problem.mismatch"
  | "create.problem.ascii";

/** A password is asked for only where it can work. */
export const protects = (form: FormState): boolean => form.protect && encrypts(form.format);

/**
 * The first thing to fix, or `null` when the form can be sent. Rust checks
 * the same rules again: this only saves a round trip and explains.
 */
export function problem(form: FormState): Problem | null {
  const name = form.name.trim();
  if (name === "" || name === "." || name === "..") return "create.problem.name";
  if (form.name.includes("/")) return "create.problem.slash";
  if (!protects(form)) return null;
  const { entry } = form;
  if (!entry.filled) return "create.problem.password";
  if (form.format === "zip" && !entry.ascii) return "create.problem.ascii";
  if (!entry.confirmed) return "create.problem.confirm";
  if (!entry.same) return "create.problem.mismatch";
  return null;
}

/**
 * A problem worth showing now: an empty field the user has not reached yet
 * is no error, only a disabled button.
 */
export function visibleProblem(form: FormState): Problem | null {
  const found = problem(form);
  return found === "create.problem.password" || found === "create.problem.confirm" ? null : found;
}
