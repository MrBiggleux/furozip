import { type KeyboardEvent, type PointerEvent, useRef } from "react";

interface Props {
  /** Which panel it resizes: dragging away from that side makes it wider. */
  side: "left" | "right";
  width: number;
  min: number;
  max: number;
  /** The default, restored by a double-click. */
  initial: number;
  label: string;
  /** While dragging: the window follows, nothing is saved yet. */
  onResize: (width: number) => void;
  /** Once the drag (or key press) is over: Rust saves it. */
  onCommit: (width: number) => void;
}

const STEP = 16;

/** The line between two panels, as a focusable WAI-ARIA window splitter. */
export function Splitter({ side, width, min, max, initial, label, onResize, onCommit }: Props) {
  const drag = useRef<{ x: number; width: number; last: number } | null>(null);
  const clamp = (value: number) => Math.round(Math.min(max, Math.max(min, value)));
  const direction = side === "left" ? 1 : -1;

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    // the splitter keeps receiving the moves even when the pointer leaves it
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, width, last: width };
  };

  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start) return;
    const next = clamp(start.width + (e.clientX - start.x) * direction);
    if (next === start.last) return;
    start.last = next;
    onResize(next);
  };

  const onPointerUp = (e: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start) return;
    drag.current = null;
    e.currentTarget.releasePointerCapture(e.pointerId);
    if (start.last !== start.width) onCommit(start.last);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    let next: number;
    switch (e.key) {
      case "ArrowLeft":
        next = width - STEP * direction;
        break;
      case "ArrowRight":
        next = width + STEP * direction;
        break;
      case "Home":
        next = min;
        break;
      case "End":
        next = max;
        break;
      case "Enter":
        next = initial;
        break;
      default:
        return;
    }
    e.preventDefault();
    next = clamp(next);
    onResize(next);
    onCommit(next);
  };

  return (
    // a <div>: an <hr> can be neither focused nor dragged
    <div
      className={`splitter splitter-${side}`}
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={width}
      aria-valuemin={min}
      aria-valuemax={max}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onDoubleClick={() => {
        onResize(initial);
        onCommit(initial);
      }}
      onKeyDown={onKeyDown}
    />
  );
}
