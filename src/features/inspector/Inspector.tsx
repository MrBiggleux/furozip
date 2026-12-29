import { type ReactNode, useEffect, useState } from "react";
import { EntryIcon, FileTypeIcon } from "../../components/EntryIcon";
import { FileIcon, LockIcon } from "../../components/Icons";
import { useDebounced } from "../../hooks/useDebounced";
import { useLocale, useT } from "../../i18n";
import { type Formatters, useFormat } from "../../i18n/format";
import { type Contents, commands, type Details, type Inspection, type Summary } from "../../ipc";
import { permissions, ratio } from "./describe";
import { Preview } from "./Preview";

interface Props {
  session: number;
  archiveName: string;
  /** "ZIP", "7z"…, shown for the archive's root. */
  formatLabel: string;
  /** The view shown and its selected rows as half-open ranges; none: the folder itself. */
  view: number | null;
  ranges: readonly (readonly [number, number])[];
}

/**
 * Details of the selection, and a preview when it is one file. The request
 * waits until the selection has settled for a moment: holding an arrow key
 * down through a list asks Rust once, for the row where it stops.
 */
export function Inspector({ session, archiveName, formatLabel, view, ranges }: Props) {
  const t = useT();
  // a string, so that the debounce restarts only when the selection really changes
  const wanted = useDebounced(view === null ? "" : JSON.stringify([view, ranges]), 120);
  // with the session it came from: the same id is another entry in the next one
  const [answer, setAnswer] = useState<{ session: number; inspection: Inspection } | null>(null);
  const inspection = answer?.inspection;
  // bumped when the password arrives: the same selection is asked again
  const [generation, setGeneration] = useState(0);

  useEffect(() => {
    if (wanted === "") return;
    const [viewId, selected] = JSON.parse(wanted) as [number, [number, number][]];
    // the answer to an older request must not replace a newer one
    let live = true;
    commands.inspect(session, viewId, selected).then(
      (result) => {
        if (live && result) setAnswer({ session, inspection: result });
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [session, wanted, generation]);

  return (
    <aside className="inspector" aria-label={t("inspector.label")}>
      {inspection?.kind === "entry" && (
        <Entry
          key={`${answer?.session}:${inspection.details.id}:${generation}`}
          session={answer?.session ?? session}
          details={inspection.details}
          archiveName={archiveName}
          formatLabel={formatLabel}
          onUnlocked={() => setGeneration((n) => n + 1)}
        />
      )}
      {inspection?.kind === "many" && <Many summary={inspection.summary} />}
    </aside>
  );
}

function Entry({
  session,
  details,
  archiveName,
  formatLabel,
  onUnlocked,
}: {
  session: number;
  details: Details;
  archiveName: string;
  formatLabel: string;
  onUnlocked: () => void;
}) {
  const t = useT();
  const format = useFormat();
  const locale = useLocale();
  const root = details.name === "";
  const share = ratio(details.size, details.packed);
  // two significant digits: 62 %, but 0.41 % rather than 0 % for a text that packs well
  const percent = new Intl.NumberFormat(locale, { style: "percent", maximumSignificantDigits: 2 });

  const kind = root
    ? t("inspector.kind.archive", { format: formatLabel })
    : t(
        details.kind === "dir"
          ? "inspector.kind.dir"
          : details.kind === "link"
            ? "inspector.kind.link"
            : "inspector.kind.file",
      );

  return (
    <div className="inspector-entry">
      <header className="inspector-head">
        {root ? (
          <FileTypeIcon file="archive" className="inspector-icon" width="32" height="32" />
        ) : (
          <EntryIcon kind={details.kind} name={details.name} className="inspector-icon" width="32" height="32" />
        )}
        <div>
          <h2 title={root ? archiveName : details.name}>{root ? archiveName : details.name}</h2>
          {!root && <p title={details.folder || archiveName}>{details.folder || archiveName}</p>}
        </div>
      </header>

      <Preview session={session} node={details.id} preview={details.preview} onUnlocked={onUnlocked} />

      <dl className="facts">
        <Fact label={t("inspector.kind")}>{kind}</Fact>
        {details.contents && <Fact label={t("inspector.contents")}>{contents(format, details.contents)}</Fact>}
        {details.size !== null && <Fact label={t("inspector.size")}>{format.size(details.size)}</Fact>}
        {details.packed !== null && (
          <Fact label={t("inspector.packed")}>
            {format.size(details.packed)}
            {share !== null && <span className="fact-extra"> · {percent.format(share)}</span>}
          </Fact>
        )}
        {details.modified !== null && <Fact label={t("inspector.modified")}>{format.date(details.modified)}</Fact>}
        {details.method && details.kind !== "dir" && <Fact label={t("inspector.method")}>{details.method}</Fact>}
        {details.crc && (
          <Fact label={t("inspector.crc")} mono>
            {details.crc}
          </Fact>
        )}
        {details.mode !== null && (
          <Fact label={t("inspector.permissions")} mono>
            {permissions(details.mode)}
          </Fact>
        )}
        {details.encrypted && (
          <Fact label={t("inspector.encryption")}>
            <LockIcon className="fact-icon" />
            {t("inspector.encrypted")}
          </Fact>
        )}
        {details.link !== null && (
          <Fact label={t("inspector.link")} mono>
            {details.link}
          </Fact>
        )}
      </dl>
    </div>
  );
}

function Many({ summary }: { summary: Summary }) {
  const t = useT();
  const format = useFormat();
  return (
    <div className="inspector-entry">
      <header className="inspector-head">
        <span className="inspector-stack" aria-hidden="true">
          <FileIcon width="32" height="32" />
          <FileIcon width="32" height="32" />
        </span>
        <div>
          <h2>{format.plural("inspector.items", summary.items)}</h2>
        </div>
      </header>
      <dl className="facts">
        <Fact label={t("inspector.contents")}>{contents(format, summary.contents)}</Fact>
        <Fact label={t("inspector.size")}>{format.size(summary.size)}</Fact>
        {summary.packed > 0 && <Fact label={t("inspector.packed")}>{format.size(summary.packed)}</Fact>}
      </dl>
    </div>
  );
}

function contents(format: Formatters, { files, folders }: Contents): string {
  const parts = [format.plural("inspector.files", files)];
  if (folders > 0) parts.push(format.plural("inspector.folders", folders));
  return parts.join(", ");
}

function Fact({ label, mono = false, children }: { label: string; mono?: boolean; children: ReactNode }) {
  return (
    <div className="fact">
      <dt>{label}</dt>
      <dd className={mono ? "mono" : undefined}>{children}</dd>
    </div>
  );
}
