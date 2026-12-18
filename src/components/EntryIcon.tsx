// Coloured icons by file type: a page tinted with its kind's colour, a small
// mark inside. Colours are CSS variables (`--type-image`…), so they follow the
// theme and turn white on a focused selection.
import type { ReactNode, SVGProps } from "react";
import type { RowKind } from "../ipc";
import { type FileKind, fileKind } from "./fileKind";
import { FolderIcon, LinkIcon } from "./Icons";

type IconProps = SVGProps<SVGSVGElement>;

const line = { fill: "none", stroke: "currentColor", strokeWidth: 1.1, strokeLinecap: "round", strokeLinejoin: "round" } as const;

/** The mark inside the page, drawn in a 16 × 16 box. */
const MARKS: Record<FileKind, ReactNode> = {
  image: (
    <>
      <path d="M5 12.6 7.2 9.9l1.4 1.5 1-1.1 1.9 2.3z" fill="currentColor" />
      <circle cx="9.9" cy="7.7" r="0.95" fill="currentColor" />
    </>
  ),
  video: <path d="M6.6 7.5v4.8l4-2.4z" fill="currentColor" />,
  audio: (
    <>
      <path d="M9.4 6.9v4.6l1.8-.6" {...line} />
      <ellipse cx="8.1" cy="11.6" rx="1.4" ry="1.05" fill="currentColor" />
    </>
  ),
  pdf: (
    <>
      <path d="M3.5 9.3h9v3.4h-9z" fill="currentColor" />
      <path d="M5.5 7.3h5" {...line} />
    </>
  ),
  text: <path d="M5.6 7.4h4.8M5.6 9.4h4.8M5.6 11.4h3" {...line} />,
  document: (
    <>
      <path d="M5.6 7.3h4.8" {...line} strokeWidth={1.7} />
      <path d="M5.6 9.7h4.8M5.6 11.6h3.4" {...line} />
    </>
  ),
  spreadsheet: <path d="M5.3 7.2h5.4v5.5H5.3zM5.3 9.05h5.4M5.3 10.9h5.4M8 7.2v5.5" {...line} strokeWidth={1} />,
  presentation: <path d="M6 12.6v-2.2M8 12.6V7.4M10 12.6V9" {...line} strokeWidth={1.5} />,
  code: <path d="M6.9 7.9 5.3 9.9l1.6 2M9.1 7.9l1.6 2-1.6 2" {...line} />,
  archive: (
    <>
      <path d="M8 2.2v.9M8 4.2v.9M8 6.2v.9" {...line} />
      <rect x="6.9" y="8.2" width="2.2" height="3" rx="0.6" fill="currentColor" />
    </>
  ),
  disk: (
    <>
      <circle cx="8" cy="9.9" r="2.6" {...line} />
      <circle cx="8" cy="9.9" r="0.75" fill="currentColor" />
    </>
  ),
  font: <path d="M5.7 12.6 8 7.2l2.3 5.4M6.5 10.8h3" {...line} />,
  app: <path d="m5.6 8.1 1.8 1.5-1.8 1.5M8.6 11.4h2" {...line} />,
  other: null,
};

/** A file of the given kind. `other`: the plain page, in the muted colour. */
export function FileTypeIcon({ file, className, ...props }: IconProps & { file: FileKind }) {
  const tinted = file !== "other";
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
      className={`ftype ftype-${file}${className ? ` ${className}` : ""}`}
      {...props}
    >
      <path
        d="M3.5 1.5h5.6l3.4 3.4v9.1h-9z"
        fill="currentColor"
        fillOpacity={tinted ? 0.14 : 0}
        stroke="currentColor"
        strokeWidth="1.1"
        strokeLinejoin="round"
      />
      <path d="M9 1.6v3.4h3.4" fill="none" stroke="currentColor" strokeWidth="1.1" strokeLinejoin="round" />
      {MARKS[file]}
    </svg>
  );
}

/** A row of an archive or a source: folder, link, or a file by its name. */
export function EntryIcon({ kind, name, className, ...props }: IconProps & { kind: RowKind; name: string }) {
  switch (kind) {
    case "dir":
      return <FolderIcon className={`kind kind-dir${className ? ` ${className}` : ""}`} {...props} />;
    case "link":
      return <LinkIcon className={`kind kind-link${className ? ` ${className}` : ""}`} {...props} />;
    default:
      return <FileTypeIcon file={fileKind(name)} className={`kind${className ? ` ${className}` : ""}`} {...props} />;
  }
}
