import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { EditorView } from "@codemirror/view";
import { cleanup, render } from "@testing-library/react";
import { follow, followed, followPerson, stopFollowing, stopOnInput } from "./following";
import type { HostMessage, PresencePerson, Project } from "./protocol";
import { apply } from "./reduce";
import { addTab, type HiveState, initialState, useHive } from "./store";
import { closeTerminal } from "./terminals";
import { transport } from "./transport";
import { useFollowTop } from "./viewer/followTop";

// 29.15: following a person on a shared Hive, as UI state, until a click, a key or a scroll.

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const worktree = (path: string, name: string, main = false) => ({
  id: path,
  name,
  path,
  branch: name,
  main,
  claude: !main,
  status: null,
});
const web: Project = {
  id: "/r/web",
  name: "web",
  path: "/r/web",
  error: null,
  worktrees: [worktree("/r/web", "main", true), worktree("/r/web/.claude/worktrees/x", "x")],
};

const bob = (more: Partial<PresencePerson> = {}): PresencePerson => ({
  name: "bob",
  display: "Bob",
  app: "a1",
  color: 3,
  worktree: "/r/web",
  tab: { kind: "file", path: "src/a.ts" },
  line: 12,
  focused: true,
  away: false,
  reconnecting: false,
  ...more,
});

/** The host `gpu` shown and connected, with `list` in presence. */
function joined(list: PresencePerson[]) {
  const links = { gpu: { state: "connected", since: 0 } } as unknown as HiveState["links"];
  useHive.setState({ host: "gpu", links, presence: list, projects: { [web.id]: web } });
}

test("following shows where the person is: their worktree, their file and its top line", () => {
  joined([bob()]);
  expect(followed(useHive.getState())).toBeNull();
  follow(bob());
  const s = useHive.getState();
  expect(s.following).toEqual({ host: "gpu", name: "bob", app: "a1" });
  expect(followed(s)).toEqual(bob());
  expect(s.selection).toBe("/r/web");
  expect(s.openFile).toEqual({ worktree: "/r/web", path: "src/a.ts" });
  expect(s.fileShown).toBe(true);
  expect(s.followTop).toEqual({ worktree: "/r/web", path: "src/a.ts", line: 12 });
  // A diff the same way, and no line to bring up without one.
  useHive.setState({ followTop: null });
  follow(bob({ tab: { kind: "diff", path: "b.ts" }, line: null }));
  expect(useHive.getState().openFile?.path).toBe("b.ts");
  expect(useHive.getState().followTop).toBeNull();
});

test("a terminal shows this app's own one there, else the worktree; nowhere it may not see, nothing", () => {
  joined([]);
  const x = "/r/web/.claude/worktrees/x";
  follow(bob({ worktree: x, tab: { kind: "terminal" }, line: null }));
  expect(useHive.getState()).toMatchObject({ selection: x, activeTab: null });
  // One of this app's terminals in that worktree (on the host shown) shows.
  addTab(7, "/r/web", "gpu");
  addTab(8, x, "gpu");
  addTab(9, x, "other");
  useHive.setState({ selection: null, activeTab: 7, fileShown: true });
  follow(bob({ worktree: x, tab: { kind: "terminal" }, line: null }));
  expect(useHive.getState()).toMatchObject({ selection: x, activeTab: 8, fileShown: false });
  // No tab: the worktree only.
  useHive.setState({ selection: null });
  follow(bob({ worktree: x, tab: null, line: null }));
  expect(useHive.getState().selection).toBe(x);
  // A worktree this app was not sent (outside the shared spaces), or none: nothing moves.
  const before = useHive.getState().selection;
  useHive.setState({ selection: "/r/web" });
  follow(bob({ worktree: "/home/alice/private" }));
  follow(bob({ worktree: null }));
  expect(useHive.getState().selection).toBe("/r/web");
  expect(before).toBe(x);
});

test("a shared terminal they are on is watched, or its tab shown when this app watches it already (29.14b)", async () => {
  joined([]);
  const x = "/r/web/.claude/worktrees/x";
  const shared = {
    id: 42,
    opener: "bob",
    opener_name: "Bob",
    driver: "bob",
    driver_name: "Bob",
    cwd: x,
    worktree: x,
    cols: 80,
    rows: 24,
    account: "Default",
  };
  useHive.setState({ sharedTerminals: [shared] });
  const watch = spyOn(transport, "watchTerminal").mockResolvedValue(77);
  // Moving again while the watch opens starts no second one.
  follow(bob({ worktree: x, tab: { kind: "terminal", id: 42 }, line: null }));
  follow(bob({ worktree: x, tab: { kind: "terminal", id: 42 }, line: 1 }));
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(watch).toHaveBeenCalledTimes(1);
  expect(watch).toHaveBeenCalledWith(42, x, expect.any(Function), "gpu");
  watch.mockRestore();
  // Watched now, in a tab here: that tab shows, with no second watch.
  useHive.setState({ activeTab: null });
  const again = spyOn(transport, "watchTerminal");
  follow(bob({ worktree: x, tab: { kind: "terminal", id: 42 }, line: null }));
  expect(useHive.getState().activeTab).toBe(77);
  expect(again).not.toHaveBeenCalled();
  again.mockRestore();
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
});

test("a followed person's moves are followed; gone, they are followed no more", () => {
  joined([bob()]);
  const stop = followPerson();
  follow(bob());
  // Moves: shown as they go.
  useHive.setState({ presence: [bob({ line: 40 })] });
  expect(useHive.getState().followTop?.line).toBe(40);
  // Nothing of theirs changed (another's move): nothing moves here.
  useHive.setState({ followTop: null, presence: [bob({ line: 40 }), bob({ app: "a2" })] });
  expect(useHive.getState().followTop).toBeNull();
  // Reconnecting: still followed.
  useHive.setState({ presence: [bob({ line: 40, reconnecting: true })] });
  expect(useHive.getState().following).not.toBeNull();
  // Another host shown: left as it is, followed again once back.
  useHive.setState({ host: null });
  expect(useHive.getState().following).not.toBeNull();
  useHive.setState({ host: "gpu" });
  // Gone from presence: the follow ends.
  useHive.setState({ presence: [bob({ app: "a2" })] });
  expect(useHive.getState().following).toBeNull();
  // Not following: presence changes move nothing.
  useHive.setState({ selection: null, presence: [bob({ line: 3 })] });
  expect(useHive.getState().selection).toBeNull();
  stop();
  // Its link down: nobody is there to follow.
  follow(bob());
  useHive.setState({ links: {} });
  expect(followed(useHive.getState())).toBeNull();
});

test("a click, a key or a scroll stops following; stopping twice is nothing", () => {
  joined([bob()]);
  // A page of its own: the app's (`main.tsx`, which another test loads) listens on `window`.
  const root = document.createElement("div");
  const page = root as unknown as Window;
  const unsubscribe = stopOnInput(page);
  for (const event of [
    new Event("pointerdown"),
    new KeyboardEvent("keydown", { key: "a" }),
    new Event("wheel"),
    new Event("touchmove"),
  ]) {
    follow(bob());
    expect(useHive.getState().following).not.toBeNull();
    page.dispatchEvent(event);
    expect(useHive.getState().following).toBeNull();
  }
  const before = useHive.getState();
  stopFollowing();
  expect(useHive.getState()).toBe(before);
  // A modifier alone (⌘ before ⌘Tab) is no move.
  follow(bob());
  for (const key of ["Meta", "Control", "Alt", "Shift"]) {
    page.dispatchEvent(new KeyboardEvent("keydown", { key }));
  }
  expect(useHive.getState().following).not.toBeNull();
  // In the "Following … · Stop" bar: its Stop does it (the bar stays until its click).
  const bar = document.createElement("span");
  bar.dataset.following = "";
  const stopButton = document.createElement("button");
  bar.append(stopButton);
  root.append(bar);
  follow(bob());
  stopButton.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  stopButton.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  expect(useHive.getState().following).not.toBeNull();
  // Anywhere else in the page, it stops.
  root.dispatchEvent(new Event("pointerdown"));
  expect(useHive.getState().following).toBeNull();
  unsubscribe();
  follow(bob());
  page.dispatchEvent(new Event("pointerdown"));
  expect(useHive.getState().following).not.toBeNull();
});

/** A view of `doc`, in a page that shows it. */
function editor(doc: string) {
  const parent = document.createElement("div");
  document.body.append(parent);
  return new EditorView({ doc, parent });
}

function Top({ view, ready }: { view: EditorView; ready: unknown }) {
  useFollowTop(() => view, { worktree: "/r/web", path: "a.ts" }, ready);
  return null;
}

test("the followed top line goes to the top of its file's view once its text shows, then is taken", () => {
  const view = editor(Array.from({ length: 50 }, (_, i) => `line ${i + 1}`).join("\n"));
  const top = { worktree: "/r/web", path: "a.ts", line: 30 };
  // Another file's line, or no text yet: left waiting.
  useHive.setState({ followTop: { ...top, path: "b.ts" } });
  const { rerender } = render(<Top view={view} ready="text" />);
  expect(useHive.getState().followTop).not.toBeNull();
  useHive.setState({ followTop: top });
  rerender(<Top view={view} ready={null} />);
  expect(useHive.getState().followTop).toEqual(top);
  rerender(<Top view={view} ready="text" />);
  expect(useHive.getState().followTop).toBeNull();
  view.destroy();
});

test("a link that leaves `connected` forgets who was there and ends a follow there", () => {
  joined([bob()]);
  follow(bob());
  apply({ type: "host_link", host: "gpu", state: "connected" } as HostMessage);
  expect(useHive.getState().presence).toHaveLength(1);
  const reason = "gone";
  const down = { type: "host_link", host: "gpu", state: "reconnecting", reason, retry_secs: 5 };
  apply(down as HostMessage);
  expect(useHive.getState()).toMatchObject({ presence: [], following: null });
  // Another host's link: the shown host's presence and its follow stay.
  apply({ type: "host_link", host: "gpu", state: "connected" } as HostMessage);
  useHive.setState({ presence: [bob()] });
  follow(bob());
  const other = { type: "host_link", host: "box", state: "connected" };
  apply(other as HostMessage);
  apply({ ...other, state: "disconnected", reason, kind: "network" } as HostMessage);
  expect(useHive.getState().presence).toHaveLength(1);
  expect(useHive.getState().following).not.toBeNull();
});
