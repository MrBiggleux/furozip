import icon from "../../src-tauri/icons/app-icon.svg";
import { useT } from "../i18n";

/** The empty window, before any archive is open. */
export function Welcome() {
  const t = useT();
  return (
    <section className="welcome" aria-labelledby="welcome-title">
      <img className="welcome-icon" src={icon} alt="" width={128} height={128} />
      <h1 id="welcome-title">{t("welcome.title")}</h1>
      <p>{t("welcome.body")}</p>
    </section>
  );
}
