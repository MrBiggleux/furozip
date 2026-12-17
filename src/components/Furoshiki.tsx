import { type AnimationEvent, type CSSProperties, useEffect, useRef } from "react";

/**
 * The wrapping cloth, seen from above: the contents in the middle, the cloth
 * laid out as a diamond around them. Each corner is a flap hinged on one side
 * of the contents; folding the four over them and tying the knot wraps the
 * bundle.
 *
 * - `wrapped`: tied, still (or gently breathing with `breathe`);
 * - `wrap`: folds and ties once, about 600 ms;
 * - `unwrap`: unties, unfolds, then fades away and calls `onDone`.
 *
 * Everything moves in CSS; with « Réduire les animations », it only fades.
 */
export type FuroshikiMode = "wrapped" | "wrap" | "unwrap";

interface Props {
  mode: FuroshikiMode;
  /** Side of the contents, in px; the cloth is twice as wide. */
  size?: number;
  breathe?: boolean;
  className?: string;
}

const FLAPS = ["left", "right", "top", "bottom"] as const;

export function Furoshiki({ mode, size = 48, breathe = false, className }: Props) {
  const style = { "--fz": `${size}px` } as CSSProperties;
  return (
    <div
      className={`fz fz-${mode}${breathe ? " fz-breathe" : ""}${className ? ` ${className}` : ""}`}
      style={style}
      aria-hidden="true"
    >
      <div className="fz-contents">
        <span className="fz-item fz-item-1" />
        <span className="fz-item fz-item-2" />
        <span className="fz-item fz-item-3" />
      </div>
      {FLAPS.map((side) => (
        <div key={side} className={`fz-flap fz-${side}`} />
      ))}
      <svg className="fz-knot" viewBox="340 240 344 290">
        <g stroke="#14233F" strokeWidth="12" strokeLinejoin="round" fill="#5F82C2">
          <path d="M494 468 C416 446 344 360 352 250 C452 254 526 352 530 452 Z" />
          <path d="M530 468 C608 446 680 360 672 250 C572 254 498 352 494 452 Z" />
        </g>
        <ellipse cx="512" cy="472" rx="58" ry="48" fill="#3F609E" stroke="#14233F" strokeWidth="12" />
        <ellipse cx="496" cy="458" rx="20" ry="12" fill="#FFFFFF" fillOpacity="0.3" />
      </svg>
    </div>
  );
}

/** The last animation of an unwrap: the whole overlay fading away. */
const VANISH = "fz-vanish";

/**
 * Covers the window while the bundle opens, then removes itself through
 * `onDone`. The content underneath is already there: when the cloth fades,
 * it is simply revealed. Clicks go through all along.
 */
export function Unwrapping({ onDone }: { onDone: () => void }) {
  const done = useRef(onDone);
  useEffect(() => {
    done.current = onDone;
  });

  // a window in the background may never run the animation: do not wait forever
  useEffect(() => {
    const timer = window.setTimeout(() => done.current(), 1500);
    return () => window.clearTimeout(timer);
  }, []);

  // `animationend` bubbles: only the overlay's own fade counts
  const ended = (e: AnimationEvent) => {
    if (e.target === e.currentTarget && e.animationName === VANISH) done.current();
  };

  return (
    <div className="unwrapping" aria-hidden="true" onAnimationEnd={ended}>
      <Furoshiki mode="unwrap" size={56} />
    </div>
  );
}
