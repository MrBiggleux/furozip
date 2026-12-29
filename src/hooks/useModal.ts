import { type RefObject, useEffect, useRef } from "react";

/**
 * A native modal `<dialog>` shown as soon as it is mounted. The browser traps
 * the focus inside and handles Escape. `data-autofocus` marks what gets the
 * focus first. When the component goes away, the focus
 * goes back where it was (the list, a button), so the keyboard user carries
 * on from there instead of starting again from the top of the window.
 */
export function useModal(): RefObject<HTMLDialogElement | null> {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.current?.showModal();
    // React's `autoFocus` focuses while mounting, and `showModal` then moves
    // the focus elsewhere: the element is marked, and focused after it
    const first = dialog.current?.querySelector<HTMLElement>("[data-autofocus]");
    first?.focus();
    if (first instanceof HTMLInputElement) first.select();
    return () => {
      if (previous?.isConnected) previous.focus({ preventScroll: true });
    };
  }, []);
  return dialog;
}
