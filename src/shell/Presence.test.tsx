import { afterEach, beforeEach, expect, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { PresencePerson, Project } from "../protocol";
import { type HiveState, initialState, useHive } from "../store";
import { paletteCommands } from "./Palette";
import { FilePresence, TerminalPresence, TitlePresence, WorktreePresence } from "./Presence";

// 29.15: the chips of the people on a shared Hive, and Follow.

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const web: Project = {
  id: "/r/web",
  name: "web",
  path: "/r/web",
  error: null,
  worktrees: [
    {
      id: "/r/web",
      name: "main",
      path: "/r/web",
      branch: "main",
      main: true,
      claude: false,
      status: null,
    },
  ],
};

const person = (name: string, more: Partial<PresencePerson> = {}): PresencePerson => ({
  name,
  display: `${name[0]?.toUpperCase()}${name.slice(1)} Lee`,
  app: "a1",
  color: 2,
  worktree: "/r/web",
  tab: { kind: "file", path: "src/a.ts" },
  line: 3,
  focused: true,
  away: false,
  reconnecting: false,
  ...more,
});

function joined(list: PresencePerson[]) {
  const links = { gpu: { state: "connected", since: 0 } } as unknown as HiveState["links"];
  useHive.setState({ host: "gpu", links, presence: list, projects: { [web.id]: web } });
}

test("the title bar has a chip per person; a click follows them, Stop ends it", () => {
  // Nobody there: nothing at all.
  const { container } = render(<TitlePresence />);
  expect(container.innerHTML).toBe("");
  act(() => joined([person("bob"), person("carol", { away: true, color: 5 })]));
  const chips = screen.getByRole("list", { name: "People here" });
  const [bob, carol] = Array.from(chips.querySelectorAll("button"));
  expect(bob?.textContent).toBe("BL");
  expect(bob?.getAttribute("aria-label")).toBe("Follow Bob Lee · main · src/a.ts:3 · BL");
  expect(bob?.getAttribute("title")).toBe("Bob Lee · main · src/a.ts:3\nClick to follow");
  expect(bob?.style.getPropertyValue("--chip")).toBe("var(--presence-2)");
  expect(bob?.dataset.state).toBeUndefined();
  expect(carol?.dataset.state).toBe("away");
  // The region is there before its words (38.16): they are read out as they come.
  const said = screen.getByRole("status");
  expect(said.childNodes).toHaveLength(0);
  act(() => fireEvent.click(bob as HTMLElement));
  expect(useHive.getState().following).toEqual({ host: "gpu", name: "bob", app: "a1" });
  expect(said.textContent).toBe("Following Bob Lee · Stop");
  act(() => fireEvent.click(screen.getByRole("button", { name: "Stop" })));
  expect(useHive.getState().following).toBeNull();
  expect(said.childNodes).toHaveLength(0);
  // Reconnecting shows as such.
  act(() => joined([person("bob", { reconnecting: true })]));
  expect(chips.querySelector("button")?.dataset.state).toBe("reconnecting");
});

test("a worktree's row and a file's tab mark who is there, named for a screen reader", () => {
  const file = { worktree: "/r/web", path: "src/a.ts" };
  render(
    <>
      <WorktreePresence path="/r/web" />
      <FilePresence file={file} />
      <FilePresence file={{ ...file, path: "other.ts" }} />
    </>,
  );
  expect(screen.queryAllByRole("img")).toHaveLength(0);
  act(() => joined([person("bob")]));
  expect(screen.getAllByRole("img").map((m) => m.getAttribute("aria-label"))).toEqual([
    "Bob Lee is here",
    "Bob Lee is here",
  ]);
  act(() =>
    joined([
      person("bob"),
      person("carol", { tab: { kind: "terminal" } }),
      person("dave", { tab: { kind: "diff", path: "src/a.ts" } }),
    ]),
  );
  const [row, tab] = screen.getAllByRole("img");
  expect(row?.getAttribute("aria-label")).toBe("Bob Lee, Carol Lee and Dave Lee are here");
  expect(tab?.getAttribute("aria-label")).toBe("Bob Lee and Dave Lee are here");
  // A mark only: no button to tab to inside a row or a tab.
  expect(row?.querySelectorAll("button")).toHaveLength(0);
  expect(row?.querySelector(".presence-chip")?.getAttribute("title")).toBe(
    "Bob Lee · main · src/a.ts:3",
  );
});

test("a shared terminal's tab and agent row mark who is on it, by its id (29.14b)", () => {
  render(
    <>
      <TerminalPresence id={42} />
      <TerminalPresence id={undefined} />
    </>,
  );
  act(() =>
    joined([
      person("bob", { tab: { kind: "terminal", id: 42 } }),
      person("carol", { tab: { kind: "terminal", id: 7 } }),
      person("dave", { tab: { kind: "terminal" } }),
    ]),
  );
  expect(screen.getAllByRole("img").map((m) => m.getAttribute("aria-label"))).toEqual([
    "Bob Lee is here",
  ]);
});

test("the palette offers to follow each person", () => {
  joined([person("bob"), person("carol", { app: "a2", worktree: null, tab: null })]);
  const follows = paletteCommands(useHive.getState()).filter((c) => c.label.startsWith("Follow"));
  expect(follows.map((c) => [c.label, c.detail])).toEqual([
    ["Follow Bob Lee", "Bob Lee · main · src/a.ts:3"],
    ["Follow Carol Lee", "Carol Lee"],
  ]);
  follows[1]?.run();
  expect(useHive.getState().following).toEqual({ host: "gpu", name: "carol", app: "a2" });
});
