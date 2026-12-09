import type { LayoutChange } from "./protocol";

/**
 * The layout the service resolved (31.2e, `docs/spike/plugins.md` §5.5): every enabled
 * plugin's changes, then the user's own `layout` in the settings. The app only applies it, as
 * order and visibility: each slot shows its elements in the order given, and an element in no
 * slot is hidden.
 */
export type Layout = {
  slots: Record<string, string[]>;
  changes: LayoutChange[];
  problems: string[];
};

/** The places an element may go. */
export type Slot =
  | "titlebar.left"
  | "titlebar.right"
  | "statusbar.left"
  | "statusbar.right"
  | "panel.rail";

/**
 * Every element in its own slot, as the service sends it with no change (`hive::plugins::layout`'s
 * `ELEMENTS`): shown until its `layout` arrives.
 */
export const DEFAULT_LAYOUT: Layout = {
  slots: {
    "titlebar.left": [],
    "titlebar.right": ["titlebar.presence", "titlebar.update", "titlebar.pending"],
    "statusbar.left": ["statusbar.connection"],
    "statusbar.right": [
      "statusbar.joined",
      "statusbar.account",
      "statusbar.usage",
      "statusbar.version",
    ],
    "panel.rail": [
      "panel.files",
      "panel.changes",
      "panel.comments",
      "panel.scripts",
      "panel.references",
      "panel.pulls",
      "panel.actions",
      "panel.sessions",
    ],
  },
  changes: [],
  problems: [],
};

/** A slot the service did not send has nothing (one reference, so a selector stays stable). */
const EMPTY: string[] = [];

/** The elements of `slot`, in order. */
export const inSlot = (layout: Layout, slot: Slot): string[] => layout.slots[slot] ?? EMPTY;

/** How Settings names Hive's elements; a plugin's goes by its id. */
export const ELEMENT_NAMES: Record<string, string> = {
  "titlebar.presence": "Who is here",
  "titlebar.update": "Update button",
  "titlebar.pending": "Notifications bell",
  "statusbar.connection": "Connection",
  "statusbar.joined": "Joined Hive",
  "statusbar.account": "Claude account",
  "statusbar.usage": "Session usage",
  "statusbar.version": "Version",
  "panel.files": "Files view",
  "panel.changes": "Diff view",
  "panel.comments": "Comments view",
  "panel.scripts": "Scripts view",
  "panel.references": "References view",
  "panel.pulls": "PRs view",
  "panel.actions": "Actions view",
  "panel.sessions": "Sessions view",
};

const SLOT_NAMES: Record<string, string> = {
  "titlebar.left": "title bar, left",
  "titlebar.right": "title bar, right",
  "statusbar.left": "status bar, left",
  "statusbar.right": "status bar, right",
  "panel.rail": "side panel",
};

/** An element's name in Settings: "Update button (titlebar.update)", or a plugin's id. */
export function elementName(id: string): string {
  const name = ELEMENT_NAMES[id];
  return name ? `${name} (${id})` : id;
}

/**
 * What a change does, in words, with where the element is in `layout`: "Hidden", "Moved to
 * the status bar, left: 1 of 2".
 */
export function changeText(change: LayoutChange, layout: Layout): string {
  if (change.to === null) return "Hidden";
  const there = layout.slots[change.to] ?? EMPTY;
  const place = `${there.indexOf(change.id) + 1} of ${there.length}`;
  return `Moved to the ${SLOT_NAMES[change.to] ?? change.to}: ${place}`;
}
