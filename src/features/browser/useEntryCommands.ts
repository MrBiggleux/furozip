import { type RefObject, useEffect, useRef } from "react";
import { type EntryCommand, entryCommand } from "./navigation";

const CLIPBOARD = ["copy", "cut", "paste"] as const;

/** A text field inside the list (a name being typed) keeps its own keys. */
function inField(e: Event): boolean {
  return e.target instanceof HTMLInputElement;
}

/**
 * Rename, delete, copy, cut and paste for the element that has the focus.
 *
 * Twice, because they come by two roads: as keys, and from the Edit menu,
 * which on macOS makes the web view fire `copy`, `cut` or `paste`. It only
 * offers them when there is text selected… or when the page answers
 * `beforecopy` with `preventDefault()`: « I have something to copy ».
 * React has no prop for these three events, hence plain listeners.
 */
export function useEntryCommands(element: RefObject<HTMLElement | null>, onCommand: (command: EntryCommand) => void) {
  // the latest handler without subscribing again on each render
  const latest = useRef(onCommand);
  useEffect(() => {
    latest.current = onCommand;
  });
  useEffect(() => {
    const node = element.current;
    if (!node) return;
    const listeners = new AbortController();
    const { signal } = listeners;
    const run = (e: Event, command: EntryCommand | null) => {
      if (!command || inField(e)) return;
      e.preventDefault();
      latest.current(command);
    };
    node.addEventListener("keydown", (e) => run(e, entryCommand(e)), { signal });
    for (const command of CLIPBOARD) {
      node.addEventListener(command, (e) => run(e, command), { signal });
      node.addEventListener(
        `before${command}`,
        (e) => {
          if (!inField(e)) e.preventDefault();
        },
        { signal },
      );
    }
    // one call removes them all
    return () => listeners.abort();
  }, [element]);
}
