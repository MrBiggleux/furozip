// The only door to Rust. Types come from ./bindings, generated from the Rust
// structs by ts-rs during `cargo test`: never edit them by hand.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import type { About } from "./bindings/About";
import type { MenuAction } from "./bindings/MenuAction";
import type { Preferences } from "./bindings/Preferences";

export type { About, MenuAction, Preferences };
export type { AppError } from "./bindings/AppError";

export const inTauri = isTauri();

export const commands = {
  about: () => invoke<About>("about"),
  preferences: () => invoke<Preferences>("preferences"),
};

/** Events Rust emits, with their payloads. */
interface Events {
  menu: MenuAction;
  preferences: Preferences;
}

/**
 * Listen to a Rust event while the component is mounted. The handler may change
 * on every render: a ref keeps the latest one, so we subscribe only once.
 */
export function useRustEvent<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void): void {
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    if (!inTauri) return;
    // listen() is async: unsubscribe once it has resolved, even if we unmount first
    const unlisten = listen<Events[K]>(event, (e) => latest.current(e.payload));
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [event]);
}
