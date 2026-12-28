import { type FormEvent, type SyntheticEvent, useEffect, useId, useRef, useState } from "react";
import { EntryIcon } from "../../components/EntryIcon";
import { CompressIcon, FolderIcon } from "../../components/Icons";
import { type MessageKey, useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import { type AppError, type CreateOffer, type CreateOptions, commands, type Format, type SourceItem } from "../../ipc";
import { errorMessage } from "../../ipc/errors";
import {
  compresses,
  EMPTY_FORMATS,
  EXTENSIONS,
  emptyEntry,
  encrypts,
  FORMATS,
  type FormState,
  initialForm,
  LEVELS,
  problem,
  protects,
  readEntry,
  visibleProblem,
} from "./createForm";
import { useModal } from "../../hooks/useModal";

interface Props {
  offer: CreateOffer;
  /** Another job runs: the form can be filled in, not sent. */
  busy: boolean;
  /** Resolves with Rust's refusal, or `null` once the job has started. */
  onCreate: (options: CreateOptions, password: string | null) => Promise<AppError | null>;
  onClose: () => void;
}

const FORMAT_LABELS: Record<Format, string> = {
  zip: "ZIP",
  sevenZip: "7z",
  tar: "TAR",
  tarGz: "TAR.GZ",
  tarBz2: "TAR.BZ2",
  tarXz: "TAR.XZ",
};

/** How many source names the header lists before "…". */
const LISTED = 3;

function ItemIcon({ item }: { item: SourceItem }) {
  return <EntryIcon kind={item.kind} name={item.name} className="create-item-icon" />;
}

/**
 * The creation form. Its state is the minimum the user chose (`FormState`);
 * the extension, what is enabled, the message and whether "Create" works are
 * all computed from it on each render, so they can never disagree.
 *
 * The two password fields stay uncontrolled: React only learns whether they
 * are filled, equal and ASCII, never what they hold.
 */
export function CreateDialog({ offer, busy, onCreate, onClose }: Props) {
  const t = useT();
  const format = useFormat();
  const dialog = useModal();
  const nameField = useRef<HTMLInputElement>(null);
  const password = useRef<HTMLInputElement>(null);
  const confirmation = useRef<HTMLInputElement>(null);
  const [form, setForm] = useState<FormState>(() => initialForm(offer.suggested));
  const [folder, setFolder] = useState(offer.folder);
  const [sending, setSending] = useState(false);
  const [refused, setRefused] = useState<AppError | null>(null);
  // one id per label/field pair, unique even if two forms were on screen
  const ids = {
    title: useId(),
    name: useId(),
    folder: useId(),
    level: useId(),
    password: useId(),
    confirmation: useId(),
    message: useId(),
  };

  useEffect(() => {
    // as in the Finder: the name is ready to be typed over
    nameField.current?.select();
  }, []);

  // derived on each render: nothing here is state
  const blocking = problem(form);
  const shown = visibleProblem(form);
  const protecting = protects(form);
  const canSend = blocking === null && !sending && !busy;

  const change = (patch: Partial<FormState>) => {
    setForm((current) => {
      const next = { ...current, ...patch };
      // the fields are about to disappear: what they held is gone too
      return protects(next) ? next : { ...next, entry: emptyEntry };
    });
    setRefused(null);
  };

  const readFields = () =>
    change({ entry: readEntry(password.current?.value ?? "", confirmation.current?.value ?? "") });

  const changeFolder = () => {
    commands.changeCreateFolder(offer.offer).then(
      (name) => name !== null && setFolder(name),
      () => {},
    );
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!canSend) return;
    const secret = protecting ? (password.current?.value ?? null) : null;
    // emptied before the answer, whatever it is
    if (password.current) password.current.value = "";
    if (confirmation.current) confirmation.current.value = "";
    setForm((current) => ({ ...current, entry: emptyEntry }));
    setSending(true);
    const options: CreateOptions = {
      name: form.name.trim(),
      format: form.format,
      level: form.level,
      excludeMac: form.excludeMac,
      hideNames: form.format === "sevenZip" && form.hideNames,
    };
    const error = await onCreate(options, secret);
    if (error === null) {
      onClose();
      return;
    }
    setSending(false);
    setRefused(error);
  };

  const cancel = (e: SyntheticEvent) => {
    e.preventDefault(); // Escape: closed by the owner, not by the browser
    if (!sending) onClose();
  };

  // Nothing offered: an empty archive, to add files to once open. Only the
  // formats that take files; no level and no password, nothing to apply them to.
  const empty = offer.items.length === 0;
  const formats = empty ? EMPTY_FORMATS : FORMATS;
  const [first] = offer.items;
  const listed = offer.items.slice(0, LISTED).map((item) => item.name);
  const summary =
    offer.items.length === 1 && first
      ? first.name
      : `${listed.join(", ")}${offer.items.length > LISTED ? "…" : ""}`;
  const message = refused ? errorMessage(t, refused, format.size) : shown ? t(shown) : null;

  return (
    <dialog ref={dialog} className="create-dialog" aria-labelledby={ids.title} onCancel={cancel}>
      <form onSubmit={submit} aria-busy={sending}>
        <header className="create-head">
          <div className="create-badge" aria-hidden="true">
            <CompressIcon width={22} height={22} />
          </div>
          <div>
            <h1 id={ids.title}>{t(empty ? "create.emptyTitle" : "create.title")}</h1>
            {empty ? (
              <p className="create-items">{t("create.emptyHint")}</p>
            ) : (
              <p className="create-items">
                {offer.items.length === 1 && first ? (
                  <ItemIcon item={first} />
                ) : (
                  <span className="create-count">{format.plural("create.items", offer.items.length)}</span>
                )}
                <span className="create-summary">{summary}</span>
              </p>
            )}
          </div>
        </header>

        <div className="create-grid">
          <label htmlFor={ids.name}>{t("create.name")}</label>
          <div className="create-name">
            <input
              ref={nameField}
              id={ids.name}
              type="text"
              value={form.name}
              spellCheck={false}
              autoComplete="off"
              aria-invalid={shown === "create.problem.name" || shown === "create.problem.slash" ? true : undefined}
              onChange={(e) => change({ name: e.target.value })}
            />
            <span className="create-ext" aria-hidden="true">
              .{EXTENSIONS[form.format]}
            </span>
          </div>

          <span id={ids.folder}>{t("create.folder")}</span>
          <div className="create-folder" aria-labelledby={ids.folder} role="group">
            <FolderIcon className="kind kind-dir create-item-icon" />
            <span className="create-folder-name">{folder}</span>
            <button type="button" className="secondary" onClick={changeFolder} disabled={sending}>
              {t("create.changeFolder")}
            </button>
          </div>

          <span>{t("create.format")}</span>
          <fieldset className="create-formats">
            <legend className="visually-hidden">{t("create.format")}</legend>
            {formats.map((value) => (
              <label key={value} className="segment">
                <input
                  type="radio"
                  name="format"
                  value={value}
                  checked={form.format === value}
                  onChange={() => change({ format: value })}
                />
                <span>{FORMAT_LABELS[value]}</span>
              </label>
            ))}
          </fieldset>
          <p className="create-hint create-wide">{t(`create.hint.${form.format}` as MessageKey)}</p>

          {!empty && (
            <>
              <label htmlFor={ids.level}>{t("create.level")}</label>
              <select
                id={ids.level}
                value={form.level}
                disabled={!compresses(form.format)}
                onChange={(e) => change({ level: e.target.value as FormState["level"] })}
              >
                {LEVELS.map((value) => (
                  <option key={value} value={value}>
                    {t(`create.level.${value}` as MessageKey)}
                  </option>
                ))}
              </select>

              <label className="create-check create-wide">
                <input
                  type="checkbox"
                  checked={form.excludeMac}
                  onChange={(e) => change({ excludeMac: e.target.checked })}
                />
                <span>{t("create.excludeMac")}</span>
              </label>

              <label className="create-check create-wide">
                <input
                  type="checkbox"
                  checked={protecting}
                  disabled={!encrypts(form.format)}
                  onChange={(e) => change({ protect: e.target.checked })}
                />
                <span>{t("create.protect")}</span>
              </label>

              {!encrypts(form.format) && (
                <p className="create-note create-wide">
                  {t("create.tarNoPassword")}{" "}
                  <button type="button" className="link" onClick={() => change({ format: "sevenZip", protect: true })}>
                    {t("create.useSevenZip")}
                  </button>
                </p>
              )}

              {protecting && (
                <div className="create-secret">
                  <label htmlFor={ids.password}>{t("create.password")}</label>
                  <input
                    ref={password}
                    id={ids.password}
                    type="password"
                    autoComplete="new-password"
                    autoCapitalize="off"
                    spellCheck={false}
                    aria-describedby={shown ? ids.message : undefined}
                    aria-invalid={shown === "create.problem.ascii" ? true : undefined}
                    onInput={readFields}
                  />
                  <label htmlFor={ids.confirmation}>{t("create.confirm")}</label>
                  <input
                    ref={confirmation}
                    id={ids.confirmation}
                    type="password"
                    autoComplete="new-password"
                    autoCapitalize="off"
                    spellCheck={false}
                    aria-describedby={shown ? ids.message : undefined}
                    aria-invalid={shown === "create.problem.mismatch" ? true : undefined}
                    onInput={readFields}
                  />
                  {form.format === "sevenZip" ? (
                    <label className="create-check create-wide">
                      <input
                        type="checkbox"
                        checked={form.hideNames}
                        onChange={(e) => change({ hideNames: e.target.checked })}
                      />
                      <span>{t("create.hideNames")}</span>
                    </label>
                  ) : (
                    <p className="create-note create-wide">{t("create.zipNames")}</p>
                  )}
                  <p className="create-hint create-wide">{t("create.aes")}</p>
                </div>
              )}
            </>
          )}
        </div>

        <p id={ids.message} className="create-message" role={refused ? "alert" : undefined} aria-live="polite">
          {message}
        </p>

        <div className="create-actions">
          <button type="button" className="secondary" onClick={() => !sending && onClose()}>
            {t("create.cancel")}
          </button>
          <button type="submit" className="primary" disabled={!canSend}>
            {sending ? <span className="spinner spinner-small" aria-hidden="true" /> : null}
            {t("create.create")}
          </button>
        </div>
        {busy && !sending && <p className="create-hint">{t("create.busy")}</p>}
      </form>
    </dialog>
  );
}
