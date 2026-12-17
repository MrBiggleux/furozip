import type { Translate } from "../i18n";
import type { AppError } from "./bindings/AppError";

/**
 * One message per error kind. The `never` check makes this function fail to
 * compile when Rust adds a kind that the UI does not handle yet.
 */
export function errorMessage(t: Translate, error: AppError): string {
  switch (error.kind) {
    case "wrongPasswordOrCorrupt":
      return t("error.wrongPasswordOrCorrupt");
    case "unreadable":
      return t("error.unreadable");
    case "unsupported":
      return t("error.unsupported");
    case "notEnoughSpace":
      return t("error.notEnoughSpace", { needed: error.needed, available: error.available });
    case "unsafeEntries":
      return t("error.unsafeEntries");
    case "invalidPassword":
      return t("error.invalidPassword");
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
