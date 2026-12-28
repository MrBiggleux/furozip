import icon from "../../src-tauri/icons/app-icon.svg";
import { useT } from "../i18n";
import { commands, inTauri } from "../ipc";

/** The empty window, before any archive is open. */
export function Welcome() {
  const t = useT();
  return (
    <section className="welcome" aria-labelledby="welcome-title">
      <img className="welcome-icon" src={icon} alt="" width={128} height={128} />
      <h1 id="welcome-title">{t("welcome.title")}</h1>
      <p>{t("welcome.body")}</p>
      <p className="welcome-hint">{t("welcome.hint")}</p>
      {inTauri && (
        <div className="welcome-actions">
          <button type="button" className="primary" onClick={() => void commands.pickArchive()}>
            {t("welcome.open")}
          </button>
          <button type="button" className="secondary" onClick={() => void commands.pickSources()}>
            {t("welcome.create")}
          </button>
          <button type="button" className="secondary" onClick={() => void commands.offerEmptyArchive()}>
            {t("welcome.createEmpty")}
          </button>
        </div>
      )}
    </section>
  );
}
