import { type RefObject, useEffect, useRef } from "react";

/**
 * A native modal `<dialog>` shown as soon as it is mounted. The browser traps
 * the focus inside and handles Escape. When the component goes away, the focus
 * goes back where it was (the list, a button), so the keyboard user carries
 * on from there instead of starting again from the top of the window.
 */
export function useModal(): RefObject<HTMLDialogElement | null> {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.current?.showModal();
    return () => {
      if (previous?.isConnected) previous.focus({ preventScroll: true });
    };
  }, []);
  return dialog;
}
