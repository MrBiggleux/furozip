import type { Translate } from "../i18n";
import type { AppError } from "./bindings/AppError";

/**
 * One message per error kind. The `never` check makes this function fail to
 * compile when Rust adds a kind that the UI does not handle yet. `size`
 * formats byte counts for the reader (`useFormat().size`).
 */
export function errorMessage(t: Translate, error: AppError, size: (bytes: number) => string = String): string {
  switch (error.kind) {
    case "wrongPasswordOrCorrupt":
      return t("error.wrongPasswordOrCorrupt");
    case "unreadable":
      return t("error.unreadable");
    case "archiveMissing":
      return t("error.archiveMissing", { name: error.name });
    case "archiveChanged":
      return t("error.archiveChanged", { name: error.name });
    case "nameTaken":
      return t("error.nameTaken", { name: error.name });
    case "invalidName":
      return t("error.invalidName");
    case "intoItself":
      return t("error.intoItself", { name: error.name });
    case "nothingToPaste":
      return t("error.nothingToPaste");
    case "unsupported":
      return t("error.unsupported");
    case "notEnoughSpace":
      return t("error.notEnoughSpace", { needed: size(error.needed), available: size(error.available) });
    case "unsafeEntries":
      return t("error.unsafeEntries");
    case "passwordRequired":
      return t("error.passwordRequired");
    case "invalidPassword":
      return t("error.invalidPassword");
    case "sourcesUnreadable":
      return t("error.sourcesUnreadable", { names: error.names.join(", ") });
    case "cancelled":
      return t("error.cancelled");
    case "engine":
      return t("error.engine", { code: error.code });
    case "io":
      return t("error.io", { detail: error.detail });
    default: {
      const unhandled: never = error;
      return String(unhandled);
    }
  }
}

/** A rejected `invoke` carries the serialised `AppError`, or a plain string from Tauri itself. */
export function asAppError(error: unknown): AppError {
  if (typeof error === "object" && error !== null && "kind" in error) return error as AppError;
  return { kind: "io", op: "ipc", detail: String(error) };
}
