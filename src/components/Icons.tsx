// Small 16 px icons drawn with currentColor, so they follow the theme.
import type { SVGProps } from "react";

type IconProps = SVGProps<SVGSVGElement>;

function Icon({ children, ...props }: IconProps) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" focusable="false" {...props}>
      {children}
    </svg>
  );
}

export function FolderIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M1.5 4.2c0-.8.6-1.4 1.4-1.4h3.3l1.5 1.5h5.4c.8 0 1.4.6 1.4 1.4v6.6c0 .8-.6 1.4-1.4 1.4H2.9c-.8 0-1.4-.6-1.4-1.4z" fill="currentColor" />
    </Icon>
  );
}

export function FileIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M3.5 1.5h5.6l3.4 3.4v9.1h-9z" fill="none" stroke="currentColor" strokeWidth="1.1" strokeLinejoin="round" />
      <path d="M9 1.6v3.4h3.4" fill="none" stroke="currentColor" strokeWidth="1.1" strokeLinejoin="round" />
    </Icon>
  );
}

export function LinkIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M3.5 1.5h5.6l3.4 3.4v9.1h-9z" fill="none" stroke="currentColor" strokeWidth="1.1" strokeLinejoin="round" />
      <path d="M6 11.5 10 7.5M7 7.5h3v3" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" />
    </Icon>
  );
}

export function LockIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <rect x="3" y="7" width="10" height="7.5" rx="1.6" fill="currentColor" />
      <path d="M5.2 7V5.2a2.8 2.8 0 0 1 5.6 0V7" fill="none" stroke="currentColor" strokeWidth="1.4" />
    </Icon>
  );
}

export function SearchIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <circle cx="7" cy="7" r="4.3" fill="none" stroke="currentColor" strokeWidth="1.4" />
      <path d="m10.3 10.3 3.6 3.6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    </Icon>
  );
}

export function OpenIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M1.8 4.2c0-.7.6-1.3 1.3-1.3h3l1.4 1.4h4.8c.7 0 1.3.6 1.3 1.3v1" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinejoin="round" />
      <path d="M1.8 12.8 3.6 7.4h11L12.8 13H1.8z" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinejoin="round" />
    </Icon>
  );
}

export function WarningIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M8 1.8 15 14H1z" fill="currentColor" />
      <path d="M8 6v4" stroke="var(--surface)" strokeWidth="1.5" strokeLinecap="round" />
      <circle cx="8" cy="12" r=".9" fill="var(--surface)" />
    </Icon>
  );
}

export function SortArrow({ descending }: { descending: boolean }) {
  return (
    <Icon className="sort-arrow" width="10" height="10">
      <path d={descending ? "M3.5 6 8 10.5 12.5 6" : "M3.5 10 8 5.5 12.5 10"} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </Icon>
  );
}

/** An open box with an arrow coming out: extract. */
export function ExtractIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        d="M2 8.5v4.2c0 .7.6 1.3 1.3 1.3h9.4c.7 0 1.3-.6 1.3-1.3V8.5"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
      />
      <path
        d="M8 10.5V2M5 5l3-3 3 3"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </Icon>
  );
}

export function CheckIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        d="m3.5 8.4 3 3 6-6.6"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </Icon>
  );
}

/** A window with a panel on one side: the sidebar (left) or the inspector (right). */
export function PanelIcon({ side, ...props }: IconProps & { side: "left" | "right" }) {
  const x = side === "left" ? 5.6 : 10.4;
  const fill = side === "left" ? "M2.5 3.5h3.1v9H2.5z" : "M10.4 3.5h3.1v9h-3.1z";
  return (
    <Icon {...props}>
      <rect x="1.8" y="2.8" width="12.4" height="10.4" rx="2" fill="none" stroke="currentColor" strokeWidth="1.2" />
      <path d={fill} fill="currentColor" opacity="0.35" />
      <path d={`M${x} 3v10`} stroke="currentColor" strokeWidth="1.2" />
    </Icon>
  );
}

export function ChevronIcon(props: IconProps) {
  return (
    <Icon width="10" height="10" {...props}>
      <path
        d="m6 3.5 4.5 4.5L6 12.5"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </Icon>
  );
}

export function CompressIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        d="M2 8.5v4.2c0 .7.6 1.3 1.3 1.3h9.4c.7 0 1.3-.6 1.3-1.3V8.5"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
      />
      <path
        d="M8 2v8.5M5 7.5l3 3 3-3"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </Icon>
  );
}

/** A folder with a plus: files go into the archive's folder shown. */
export function AddIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path
        d="M14 8V5.3c0-.7-.6-1.3-1.3-1.3H8L6.6 2.5H3.3C2.6 2.5 2 3.1 2 3.8v8.4c0 .7.6 1.3 1.3 1.3H8.5"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path d="M12.5 10v5M10 12.5h5" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" />
    </Icon>
  );
}

/** The four view modes, for the switch under the toolbar. */
export function ViewModeIcon({ mode, ...props }: IconProps & { mode: "details" | "list" | "compact" | "grid" }) {
  const line = { stroke: "currentColor", strokeWidth: 1.4, strokeLinecap: "round" as const };
  switch (mode) {
    case "details":
      return (
        <Icon {...props}>
          <path d="M2 4h4.5M2 8h4.5M2 12h4.5M9 4h5M9 8h5M9 12h5" {...line} />
        </Icon>
      );
    case "list":
      return (
        <Icon {...props}>
          <circle cx="2.8" cy="4" r="1.1" fill="currentColor" />
          <circle cx="2.8" cy="8" r="1.1" fill="currentColor" />
          <circle cx="2.8" cy="12" r="1.1" fill="currentColor" />
          <path d="M6 4h8M6 8h8M6 12h8" {...line} />
        </Icon>
      );
    case "compact":
      return (
        <Icon {...props}>
          <path d="M2 4h4M2 8h4M2 12h4M10 4h4M10 8h4M10 12h4" {...line} />
        </Icon>
      );
    case "grid":
      return (
        <Icon {...props}>
          <rect x="2" y="2" width="5" height="5" rx="1.2" fill="currentColor" />
          <rect x="9" y="2" width="5" height="5" rx="1.2" fill="currentColor" />
          <rect x="2" y="9" width="5" height="5" rx="1.2" fill="currentColor" />
          <rect x="9" y="9" width="5" height="5" rx="1.2" fill="currentColor" />
        </Icon>
      );
    default: {
      const unhandled: never = mode;
      return unhandled;
    }
  }
}
