import { useEffect, useId, useRef, useState } from "react";
import icon from "../../src-tauri/icons/app-icon.svg";
import { type MessageKey, useT } from "../i18n";
import { type About, commands } from "../ipc";
import type { LicenseId } from "../ipc/bindings/LicenseId";

const licenseTitle: Record<LicenseId, MessageKey> = {
  furozip: "about.license.furozip",
  sevenZip: "about.license.sevenZip",
};

/**
 * A native modal <dialog>: focus trap, Escape and the backdrop come from the
 * browser. React only opens it once mounted and hears when it closes.
 */
export function AboutDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const titleId = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const [about, setAbout] = useState<About | null>(null);

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  useEffect(() => {
    let live = true;
    commands.about().then(
      (result) => live && setAbout(result),
      () => live && setAbout({ appVersion: "?", sevenZipVersion: null, licenses: [] }),
    );
    return () => {
      live = false;
    };
  }, []);

  return (
    <dialog ref={dialog} className="about" aria-labelledby={titleId} onClose={onClose}>
      <img className="about-icon" src={icon} alt="" width={88} height={88} />
      <h1 id={titleId}>{t("app.name")}</h1>
      {about && (
        <>
          <p className="about-version">{t("about.version", { version: about.appVersion })}</p>
          <p className="about-engine">
            {about.sevenZipVersion ? t("about.engine", { version: about.sevenZipVersion }) : t("about.engineUnavailable")}
          </p>
          <h2>{t("about.licenses")}</h2>
          {about.licenses.map((license) => (
            <details key={license.id}>
              <summary>{t(licenseTitle[license.id])}</summary>
              <pre>{license.text}</pre>
            </details>
          ))}
        </>
      )}
      <div className="about-actions">
        <button type="button" autoFocus onClick={() => dialog.current?.close()}>
          {t("about.close")}
        </button>
      </div>
    </dialog>
  );
}
