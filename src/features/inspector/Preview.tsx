import { useEffect, useState } from "react";
import { LockIcon } from "../../components/Icons";
import { useT } from "../../i18n";
import { useFormat } from "../../i18n/format";
import { type AppError, commands, type NodeId, type PreviewKind } from "../../ipc";
import { asAppError } from "../../ipc/errors";
import { PasswordForm } from "../password/PasswordForm";
import { decodeText, looksBinary } from "./describe";

interface Props {
  session: number;
  node: NodeId;
  preview: PreviewKind;
  /** The session now has the password: the inspector asks again. */
  onUnlocked: () => void;
}

/** What the inspector can show of a file's data. Keyed by entry in the parent. */
export function Preview({ session, node, preview, onUnlocked }: Props) {
  const t = useT();
  const format = useFormat();
  switch (preview.kind) {
    case "none":
      return null;
    case "tooLarge":
      return <p className="preview-note">{t("preview.tooLarge", { size: format.size(preview.limit) })}</p>;
    case "locked":
      return <LockedPreview session={session} onUnlocked={onUnlocked} />;
    case "image":
      return <Loaded session={session} node={node} kind="image" mime={preview.mime} />;
    case "text":
      return <Loaded session={session} node={node} kind="text" mime="text/plain" truncated={preview.truncated} />;
    default: {
      const unhandled: never = preview;
      return unhandled;
    }
  }
}

type Loading =
  | { status: "loading" }
  | { status: "image"; url: string }
  | { status: "text"; text: string }
  | { status: "binary" }
  /** `missing`: the archive itself is gone. */
  | { status: "failed"; missing: boolean };

function Loaded({
  session,
  node,
  kind,
  mime,
  truncated = false,
}: {
  session: number;
  node: NodeId;
  kind: "image" | "text";
  mime: string;
  truncated?: boolean;
}) {
  const t = useT();
  const [state, setState] = useState<Loading>({ status: "loading" });
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);

  // The bytes come straight from 7zz's stdout through Rust, never from a
  // file. An image becomes a blob: URL that lives as long as this effect:
  // the cleanup revokes it, so moving through a folder of photos does not
  // keep every one of them in memory.
  useEffect(() => {
    let live = true;
    let url: string | null = null;
    commands.preview(session, node).then(
      (buffer) => {
        if (!live) return;
        const bytes = new Uint8Array(buffer);
        if (kind === "image") {
          url = URL.createObjectURL(new Blob([bytes], { type: mime }));
          setState({ status: "image", url });
        } else if (looksBinary(bytes)) {
          setState({ status: "binary" });
        } else {
          setState({ status: "text", text: decodeText(bytes) });
        }
      },
      (error: unknown) => {
        // a newer preview cancels this one: not a failure, nothing to show
        const { kind } = asAppError(error);
        if (live && kind !== "cancelled") setState({ status: "failed", missing: kind === "archiveMissing" });
      },
    );
    return () => {
      live = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [session, node, kind, mime]);

  switch (state.status) {
    case "loading":
      return (
        <div className="preview preview-loading" aria-busy="true">
          <span className="spinner spinner-small" aria-hidden="true" />
          <span className="visually-hidden">{t("preview.loading")}</span>
        </div>
      );
    case "image":
      return (
        <figure className="preview preview-image">
          <img
            src={state.url}
            alt=""
            draggable={false}
            onLoad={(e) => setSize({ width: e.currentTarget.naturalWidth, height: e.currentTarget.naturalHeight })}
            onError={() => setState({ status: "failed", missing: false })}
          />
          {/* a vector drawing has no size in pixels of its own */}
          {size && mime !== "image/svg+xml" && <figcaption>{t("preview.dimensions", size)}</figcaption>}
        </figure>
      );
    case "text":
      return (
        <div className="preview preview-text">
          {/* text may be selected and copied, unlike the rest of the window */}
          <pre tabIndex={0} aria-label={t("preview.label")}>
            {state.text}
          </pre>
          {truncated && <p className="preview-note">{t("preview.truncated")}</p>}
        </div>
      );
    case "binary":
      return <p className="preview-note">{t("preview.binary")}</p>;
    case "failed":
      return <p className="preview-note">{t(state.missing ? "preview.archiveMissing" : "preview.failed")}</p>;
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}

/**
 * An encrypted file and no password yet. The form appears on demand only:
 * moving through the list with the arrows must not pull the focus into a
 * password field.
 */
function LockedPreview({ session, onUnlocked }: { session: number; onUnlocked: () => void }) {
  const t = useT();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const unlock = (password: string) => {
    setBusy(true);
    commands.unlock(session, password).then(
      () => {
        setBusy(false);
        onUnlocked();
      },
      (e: unknown) => {
        setBusy(false);
        setError(asAppError(e));
      },
    );
  };

  return (
    <div className="preview preview-locked">
      <p className="preview-note">
        <LockIcon />
        {t("preview.locked")}
      </p>
      {asking ? (
        <PasswordForm
          error={error}
          busy={busy}
          submitLabel={t("password.unlock")}
          onSubmit={unlock}
          onCancel={() => {
            setAsking(false);
            setError(null);
          }}
        />
      ) : (
        <button type="button" className="secondary" onClick={() => setAsking(true)}>
          {t("preview.unlock")}
        </button>
      )}
    </div>
  );
}
