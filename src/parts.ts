import { useEffect, useSyncExternalStore } from "react";
import { useHive } from "./store";

// The heavy code the first screen does not show (38.26): each part is a chunk of its own, loaded
// in the background once that screen is painted (`loadParts`), or at once when something needs it
// sooner. Loaded, a part is there to use without a wait: `now()` in code, `Late` in the UI.

/** A part's code once it came, and how many times it failed to since something asked for it. */
export type PartState<T> = { code: T | null; failed: number };

export type Part<T> = {
  /** As the message of a failed load names it ("Hive could not load the editor."). */
  name: string;
  /** Its code; null until it came. */
  now(): T | null;
  /** Loads it, once, whoever asks: its code, or null when it could not be loaded. */
  load(): Promise<T | null>;
  /** For `usePart`: the same object until something changes. */
  state(): PartState<T>;
  subscribe(tell: () => void): () => void;
};

export function part<T>(name: string, fetch: () => Promise<T>): Part<T> {
  let state: PartState<T> = { code: null, failed: 0 };
  let coming: Promise<T | null> | null = null;
  const tells = new Set<() => void>();
  const set = (next: PartState<T>) => {
    state = next;
    for (const tell of tells) tell();
  };
  return {
    name,
    now: () => state.code,
    load() {
      coming ??= fetch().then(
        (code) => {
          set({ code, failed: 0 });
          return code;
        },
        () => {
          // Asked again, it is fetched again.
          coming = null;
          set({ code: null, failed: state.failed + 1 });
          return null;
        },
      );
      return coming;
    },
    state: () => state,
    subscribe(tell) {
      tells.add(tell);
      return () => tells.delete(tell);
    },
  };
}

/** CodeMirror and what is built on it: a file's text, diff and table, a prompt, an output. */
export const editorPart = part("the editor", () => import("./viewer/editorPart"));
/** The Markdown renderer, with its parser and the sanitiser of the HTML in it. */
export const markdownPart = part("the Markdown view", () => import("./shell/Markdown"));
/** What Settings' sections hold. */
export const settingsPart = part("the settings", () => import("./shell/SettingsSections"));

/** Every part, the one needed soonest first. */
export const PARTS: Part<unknown>[] = [editorPart, markdownPart, settingsPart];

/** `part`'s state; shown, it loads now if it has not yet (or failed to, in the background). */
export function usePart<T>(part: Part<T>): PartState<T> {
  const state = useSyncExternalStore(part.subscribe, part.state);
  useEffect(() => void part.load(), [part]);
  return state;
}

/** Runs `then` once the next frame is painted. */
const painted = (then: () => void): void => {
  requestAnimationFrame(() => setTimeout(then));
};

/**
 * Loads the parts one after the other once the first screen, with the projects (or why there are
 * none), is painted: a task each, so a key or a click goes between them. A part that fails says
 * nothing here: it is tried again where it is needed.
 */
export function loadParts(parts: Part<unknown>[] = PARTS, after = painted): () => void {
  let left: Part<unknown>[] = [...parts];
  const next = () => {
    const [part, ...rest] = left;
    left = rest;
    void part?.load().then(() => left.length > 0 && setTimeout(next));
  };
  const ready = () => {
    const { projects, connection } = useHive.getState();
    const { status } = connection;
    return projects !== null || status === "disconnected" || status === "version_mismatch";
  };
  let unsubscribe = () => {};
  const start = () => {
    unsubscribe();
    after(next);
  };
  if (ready()) start();
  else
    unsubscribe = useHive.subscribe(() => {
      if (ready()) start();
    });
  return () => {
    unsubscribe();
    left = [];
  };
}
