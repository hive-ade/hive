import { afterEach, beforeEach, expect, jest, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { notice } from "../test/notice";
import { detachAfterAll } from "../test/transport";
import { agentIn, putInPlace, recentAgents } from "./agentPlaces";
import { awayLines, awayText } from "./away";
import { CLOSED_MS, undoable, undoClose } from "./closed";
import { onMessage } from "./connect";
import { runScript } from "./scripts";
import { paletteCommands } from "./shell/Palette";
import { closeFile } from "./shell/RightPanel";
import { Toasts } from "./shell/Toasts";
import { goToPlace, nextPending } from "./shortcuts";
import {
  type Away,
  activateTab,
  initialState,
  noteOn,
  pendingAgents,
  select,
  setEdit,
  setEditing,
  setOpenFile,
  setSplit,
  showHost,
  type Tab,
  togglePin,
  useHive,
} from "./store";
import { barItems, fileKey, isPinned, paneIdOf, shownPane } from "./tabs";
import { closeTerminal, openTerminal, showTerminals, terminal } from "./terminals";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";
import { isDirty, toText } from "./viewer/buffer";
import { saveBuffer } from "./viewer/save";

detachAfterAll();

// 36.20: a closed tab comes back to its place while the service holds its terminal, a file's
// for as long.

const [shop] = MOCK_REPOS;
const [, fixLogin, checkout] = shop.worktrees;
const W = fixLogin.path;
const s = () => useHive.getState();
const a = { worktree: W, path: "src/a.ts" };
const bar = () => barItems(s()).map(paneIdOf);
const labels = () => undoable(s()).map((c) => c.label);
const tabOf = (id: number) => s().tabs.find((t) => t.id === id) as Tab;
/** The service's answers sent, `ms` later. */
const pass = (ms = 0) => act(() => void jest.advanceTimersByTime(ms));
const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

/** `count` terminals of `fix-login` open, the last one shown; the timers are the test's. */
async function terminals(count: number, worktree = W): Promise<number[]> {
  const ids = [];
  for (let i = 0; i < count; i++) ids.push(await openTerminal(worktree));
  await settle();
  jest.useFakeTimers();
  return ids;
}

beforeEach(async () => {
  useHive.setState(initialState, true);
  await transport.connect(onMessage);
  await transport.listProjects();
  await settle();
  select(fixLogin.id);
});
afterEach(async () => {
  jest.useRealTimers();
  cleanup();
  for (const tab of s().tabs) await transport.closeTerminal(tab.id);
  await settle();
  for (const tab of s().tabs) closeTerminal(tab.id);
});

test("a closed terminal is held out of the bar, its screen kept; Undo puts it back in its place", async () => {
  const [one, two, three] = await terminals(3);
  const [hold, undo] = [spyOn(transport, "holdTerminal"), spyOn(transport, "undoClose")];
  const close = spyOn(transport, "closeTerminal");
  activateTab(tabOf(two));
  const screenOf = terminal(two);
  closeTerminal(two);
  expect(hold.mock.calls).toEqual([[two]]);
  expect(bar()).toEqual([one, three]);
  // Undo is the service's to offer.
  expect(labels()).toEqual([]);
  undoClose();
  expect(undo).not.toHaveBeenCalled();
  pass();
  expect(labels()).toEqual(["fix-login"]);
  // It still takes its output.
  expect(terminal(two)).toBe(screenOf);
  undoClose();
  expect(undo.mock.calls).toEqual([[two]]);
  expect(bar()).toEqual([one, two, three]);
  expect(shownPane(s())).toBe(two);
  expect(terminal(two)).toBe(screenOf);
  expect(s().closed).toEqual([]);
  // Its time over later, nothing ends.
  pass(CLOSED_MS + 1000);
  expect(s().terminals[two]?.exited).toBe(false);
  expect(close).not.toHaveBeenCalled();
  for (const spy of [hold, undo, close]) spy.mockRestore();
});

test("a closed terminal's agent is nowhere until Undo, which brings it back with all it had", async () => {
  const { settings } = s();
  const notifications = { ...settings.notifications, volume: 0 };
  useHive.setState({ settings: { ...settings, notifications } });
  const [one, two] = await terminals(2);
  const type = (line: string) => transport.writeTerminal(one, `${line}\r`);
  for (const line of ["claude", "title Login", "state error rate_limit"]) await type(line);
  pass();
  const id = `mock-session-${one}`;
  const target = { kind: "session", id } as const;
  putInPlace(id, 3);
  onMessage({ type: "notes", items: [{ target, text: "test it" }] });
  activateTab(tabOf(two));
  useHive.setState({
    agentVisits: [id],
    away: { agents: [{ agent: id, ended: null, waits: true }], pulls: [], at: 1 },
  });
  const pending = () => pendingAgents(s()).map((a) => a.id);
  const shows = () => ({
    pending: pending(),
    recent: recentAgents(s()).map((a) => a.id),
    place: agentIn(s(), 3)?.id,
    title: s().agentTitles[id] as string | undefined,
    stop: s().agentStates[id]?.stop,
    note: noteOn(s(), null, target),
  });
  const before = shows();
  expect(before).toMatchObject({ pending: [id], recent: [id], place: id, title: "Login" });
  expect(before.stop?.reason).toBe("rate_limit");
  const [inbox, sound] = [s().inbox, spyOn(transport, "showNotification")];
  closeTerminal(one);
  pass();
  const nowhere = { pending: [], recent: [], place: undefined, title: undefined, stop: undefined };
  expect(shows()).toEqual({ ...before, ...nowhere });
  // F8 and its place go nowhere, and its close is no line of the summary, nor an alert.
  nextPending();
  goToPlace(3);
  expect(shownPane(s())).toBe(two);
  expect(awayText(awayLines(s().away as Away, pendingAgents(s())))).toBe("");
  undoClose();
  pass();
  activateTab(tabOf(two));
  // Stopped alone, its group was over with its tab: a plain row again.
  expect(shows()).toEqual({ ...before, stop: undefined });
  expect([s().inbox, sound.mock.calls]).toEqual([inbox, []]);
  goToPlace(3);
  expect(shownPane(s())).toBe(one);

  // Put off: its reminder waits for the Undo, then comes.
  await transport.markAgent(id, { kind: "remind", at_ms: Date.now() + 2000 }, null);
  pass();
  closeTerminal(one);
  pass(4000);
  expect([s().inbox, pending()]).toEqual([inbox, []]);
  undoClose();
  pass();
  expect(s().agentStates[id]?.remind_at).toBeNumber();
  pass(100);
  expect(pending()).toEqual([id]);
  expect(s().inbox).toHaveLength(inbox.length + 1);
  sound.mockRestore();
});

test("one stopped with others is in their group again after Undo, while one of them is open", async () => {
  const [one, two] = await terminals(2);
  for (const id of [one, two]) {
    await transport.writeTerminal(id, "claude\r");
    await transport.writeTerminal(id, "state error rate_limit\r");
  }
  pass();
  const stop = () => s().agentStates[`mock-session-${one}`]?.stop;
  const group = stop();
  expect(group?.reason).toBe("rate_limit");
  closeTerminal(one);
  pass();
  undoClose();
  pass();
  expect(stop()).toEqual(group);
  // Both closed: the group is over.
  closeTerminal(two);
  closeTerminal(one);
  pass();
  undoClose();
  pass();
  expect(s().agentStates[`mock-session-${one}`]?.state).toBe("error");
  expect(stop()).toBeUndefined();
});

test("one whose time is over, or that the service cannot hold, is gone with its screen", async () => {
  const [one, two] = await terminals(2);
  closeTerminal(one);
  pass();
  pass(CLOSED_MS - 1);
  expect(labels()).toHaveLength(1);
  pass(2);
  expect([labels(), terminal(one)]).toEqual([[], undefined]);
  // Not sent: nothing is held.
  const hold = spyOn(transport, "holdTerminal").mockImplementation(async () => {
    throw new Error("not connected");
  });
  closeTerminal(two);
  await Promise.resolve();
  await Promise.resolve();
  expect([s().closed, terminal(two)]).toEqual([[], undefined]);
  hold.mockRestore();
});

test("an exited terminal, and one this app has no screen of, close at once with nothing to undo", async () => {
  const [one] = await terminals(1);
  const [hold, close] = [spyOn(transport, "holdTerminal"), spyOn(transport, "closeTerminal")];
  onMessage({ type: "terminal_exited", channel: one, code: 1 });
  closeTerminal(one);
  expect(terminal(one)).toBeUndefined();
  closeTerminal(999);
  expect(hold).not.toHaveBeenCalled();
  expect(close.mock.calls).toEqual([[999]]);
  expect(s().closed).toEqual([]);
  hold.mockRestore();
  close.mockRestore();
});

test("several closes come back last one first, with their pair, their pin and their script", async () => {
  const [one, two, three] = await terminals(3);
  jest.useRealTimers();
  const run = await runScript(W, { name: "dev", command: "bun dev", source: "settings" });
  await settle();
  jest.useFakeTimers();
  setSplit({ left: one, right: two });
  togglePin(tabOf(three));
  for (const id of [one, two, three, run]) closeTerminal(id);
  pass();
  expect(bar()).toEqual([]);
  undoClose();
  expect(bar()).toEqual([run]);
  expect(s().scriptRuns[run]?.name).toBe("dev");
  undoClose();
  expect(bar()).toEqual([three, run]);
  expect([isPinned(s(), tabOf(three)), isPinned(s(), tabOf(run))]).toEqual([true, false]);
  undoClose();
  // Its partner is not there: alone.
  expect([bar(), s().splits]).toEqual([[two, three, run], []]);
  undoClose();
  expect(bar()).toEqual([one, two, three, run]);
  expect(s().splits).toEqual([{ left: one, right: two }]);
  expect(shownPane(s())).toBe(one);
  // Nothing left.
  const before = s();
  undoClose();
  expect(s()).toBe(before);
});

test("a tab whose partner was paired anew comes back alone, and the right one of a pair in it", async () => {
  const [one, two, three] = await terminals(3);
  setSplit({ left: one, right: two });
  closeTerminal(two);
  pass();
  undoClose();
  expect(s().splits).toEqual([{ left: one, right: two }]);
  closeTerminal(two);
  pass();
  setSplit({ left: one, right: three });
  undoClose();
  expect(s().splits).toEqual([{ left: one, right: three }]);
  expect(shownPane(s())).toBe(two);
});

test("a tab closed in another worktree comes back there, shown", async () => {
  const [one] = await terminals(1);
  closeTerminal(one);
  pass();
  select(checkout.id);
  undoClose();
  expect([s().selection, shownPane(s())]).toEqual([W, one]);
  // An agent selected there already stays so.
  onMessage({
    type: "agent_detected",
    channel: one,
    id: "s1",
    project: shop.id,
    worktree: W,
    cwd: W,
  });
  const other = { worktree: W, path: "src/b.ts" };
  select("s1");
  setOpenFile(other);
  closeFile(other);
  undoClose();
  expect([s().selection, shownPane(s())]).toEqual(["s1", fileKey(other)]);
});

test("a closed file's tab comes back as it was, its discarded edits too, for as long", async () => {
  const [one] = await terminals(1);
  setOpenFile(a);
  setEditing(true);
  const at = { saved: toText("x"), conflict: null, saving: null, error: null, recheck: 0 };
  setEdit({ ...a, doc: toText("y"), version: "1", ...at });
  const kept = s().edit;
  const dirty = !!kept && isDirty(kept);
  closeFile(a);
  // The question stays (3.5).
  expect(dirty).toBe(true);
  expect(s().modal).toBe("confirm");
  expect(s().closed).toEqual([]);
  s().question?.run();
  expect(bar()).toEqual([one]);
  expect(labels()).toEqual(["a.ts"]);
  undoClose();
  expect(bar()).toEqual([one, fileKey(a)]);
  expect([s().editing, s().edit]).toEqual([true, kept]);
  expect(s().openFiles[0]?.preview).toBe(false);
  // Opened again before its Undo: that tab shows.
  s().question?.run();
  setOpenFile(a);
  undoClose();
  expect(bar()).toEqual([one, fileKey(a)]);
  // Its time over; one closed twice (its tab is gone already) is remembered once.
  s().question?.run();
  s().question?.run();
  expect(labels()).toEqual(["a.ts"]);
  pass(CLOSED_MS - 1);
  expect(labels()).toEqual(["a.ts"]);
  pass(1);
  expect(labels()).toEqual([]);
});

/** `a`'s buffer: `text` over "x" on disk. */
const buffer = (text: string) => ({
  ...a,
  doc: toText(text),
  saved: toText("x"),
  version: "1",
  conflict: null,
  saving: null as ReturnType<typeof toText> | null,
  error: null,
  recheck: 0,
});
/** Closes `a`, its edits discarded: `edit` as it was then. */
function closeEdited(edit: ReturnType<typeof buffer>) {
  setOpenFile(a);
  setEditing(true);
  setEdit(edit);
  closeFile(a);
  s().question?.run();
}

test("a file opened again takes the edits back, unless it was edited again", () => {
  closeEdited(buffer("mine"));
  // Shown again, clean, as the preview: Undo puts the edits in it.
  setOpenFile(a);
  expect([s().edit, s().openFiles[0]?.preview]).toEqual([null, true]);
  undoClose();
  expect(s().openFiles).toHaveLength(1);
  expect([s().editing, s().edit?.doc.toString()]).toEqual([true, "mine"]);
  expect(s().openFiles[0]?.preview).toBe(false);
  // Closed again without edits: what the tab opened since shows stays.
  setEdit(buffer("x"));
  closeFile(a);
  setOpenFile(a);
  setEditing(true);
  const edit = s().edit;
  undoClose();
  expect([s().editing, s().edit]).toEqual([true, edit]);
  // Edited again, shown or behind another tab: no Undo that would replace the new edits.
  closeEdited(buffer("mine"));
  setOpenFile(a);
  setEditing(true);
  setEdit(buffer("newer"));
  expect(labels()).toEqual([]);
  setOpenFile({ worktree: W, path: "src/b.ts" });
  expect(labels()).toEqual([]);
  undoClose();
  expect(
    s()
      .openFiles.find((f) => f.path === a.path)
      ?.edit?.doc.toString(),
  ).toBe("newer");
  // Those edits saved, it is offered again.
  setOpenFile(a);
  setEdit(buffer("x"));
  expect(labels()).toEqual(["a.ts"]);
  useHive.setState({ closed: [] });
});

test("a table's edit still to be answered counts as one", () => {
  closeEdited(buffer("mine"));
  setOpenFile(a);
  expect(labels()).toEqual(["a.ts"]);
  // Given as a state: the app's own follower would answer the store's.
  expect(undoable({ ...s(), tableAsks: [{ ...a, edit: null }] })).toEqual([]);
  useHive.setState({ closed: [] });
});

test("a save answered once its tab closed is done when the tab comes back", () => {
  const saving = { ...buffer("mine"), saving: toText("mine") };
  const at = { worktree: a.worktree, path: a.path };
  closeEdited(saving);
  // Another file's, and another host's, are not its.
  onMessage({ type: "file_saved", ...at, path: "src/b.ts", version: "2" });
  onMessage({ type: "file_saved", ...at, version: "2", host: "gpu" });
  onMessage({ type: "file_saved", ...at, version: "2" });
  undoClose();
  expect(s().edit).toMatchObject({ saving: null, version: "2" });
  expect(isDirty(s().edit as NonNullable<ReturnType<typeof s>["edit"]>)).toBe(false);
  // Refused: it comes back with the reason, and can be saved again.
  closeEdited(saving);
  onMessage({ type: "save_failed", ...at, error: "io", message: "disk full" });
  undoClose();
  expect(s().edit).toMatchObject({ saving: null, error: "disk full", version: "1" });
  // A second answer changes nothing in one that waits for none.
  closeEdited(buffer("mine"));
  onMessage({ type: "save_failed", ...at, error: "io", message: "disk full" });
  undoClose();
  expect(s().edit?.error).toBeNull();
});

test("a save never sent fails in the closed tab too", async () => {
  const save = spyOn(transport, "saveFile").mockImplementation(async () => {
    throw new Error("not connected");
  });
  setOpenFile(a);
  setEditing(true);
  setEdit(buffer("mine"));
  saveBuffer(a);
  expect(s().edit?.saving).not.toBeNull();
  closeFile(a);
  s().question?.run();
  await settle();
  undoClose();
  expect(s().edit).toMatchObject({ saving: null, error: "Error: not connected" });
  save.mockRestore();
});

test("a closed file follows its rename, and so do the places of the others", async () => {
  const [one, two] = await terminals(2);
  setOpenFile(a);
  activateTab(tabOf(one));
  setSplit({ left: one, right: fileKey(a) });
  // The terminal's place is beside the file and in its pair.
  closeTerminal(one);
  pass();
  setOpenFile(a);
  closeEdited(buffer("mine"));
  const renamed = { type: "file_renamed", worktree: W, path: "src", to: "lib" } as const;
  onMessage({ ...renamed, host: "gpu" });
  expect(labels()).toEqual(["fix-login", "a.ts"]);
  onMessage(renamed);
  onMessage({ type: "file_renamed", worktree: W, path: "lib/a.ts", to: "lib/z.ts" });
  expect(labels()).toEqual(["fix-login", "z.ts"]);
  undoClose();
  const z = { worktree: W, path: "lib/z.ts" };
  expect(s().openFiles.map(({ path }) => path)).toEqual([z.path]);
  expect(s().edit).toMatchObject({ path: z.path });
  undoClose();
  expect(s().splits).toEqual([{ left: one, right: fileKey(z) }]);
  expect(bar()).toContain(two);
});

test("a file whose worktree went is not offered", () => {
  setOpenFile(a);
  closeFile(a);
  expect(labels()).toEqual(["a.ts"]);
  const worktrees = shop.worktrees.filter((w) => w.path !== W);
  onMessage({ type: "projects", projects: [{ ...shop, worktrees }] });
  expect(labels()).toEqual([]);
  useHive.setState({ closed: [] });
});

test("a lost service ends what it held; another's stays", async () => {
  const [one, two] = await terminals(2);
  const tab = { ...tabOf(two), host: "gpu" };
  useHive.setState((s) => ({ tabs: s.tabs.map((t) => (t.id === two ? tab : t)) }));
  const held = (channel: number) => onMessage({ type: "terminal_held", channel, held: true });
  const hold = spyOn(transport, "holdTerminal").mockImplementation(async () => {});
  closeTerminal(one);
  closeTerminal(two);
  held(one);
  held(two);
  const link = { type: "host_link", host: "gpu", reason: "", retry_secs: 1 } as const;
  onMessage({ ...link, state: "connected" });
  expect(labels()).toHaveLength(2);
  onMessage({ ...link, state: "reconnecting" });
  expect([terminal(one) !== undefined, terminal(two)]).toEqual([true, undefined]);
  // Undo shows the host the tab is on.
  showHost("gpu");
  undoClose();
  expect([s().host, bar()]).toEqual([null, [one]]);
  closeTerminal(one);
  held(one);
  onMessage({ type: "disconnected", reason: "gone", bundled: false });
  expect([s().closed, terminal(one)]).toEqual([[], undefined]);
  hold.mockRestore();
});

test("a shown terminal stops rendering while held, and an Undo that cannot be sent says so", async () => {
  const [one, two] = await terminals(2);
  const host = document.createElement("div");
  document.body.append(host);
  const { mountTerminals } = await import("./terminals");
  const unmount = mountTerminals(host);
  showTerminals([two], two);
  const pane = terminal(two)?.element?.parentElement;
  expect(pane?.hidden).toBe(false);
  closeTerminal(two);
  expect(pane?.hidden).toBe(true);
  pass();
  const undo = spyOn(transport, "undoClose").mockImplementation(async () => {
    throw new Error("not connected");
  });
  undoClose();
  for (let i = 0; i < 4; i++) await Promise.resolve();
  expect(notice()).toBe("Cannot reopen the terminal: Error: not connected");
  undo.mockRestore();
  expect(bar()).toEqual([one, two]);
  unmount();
  host.remove();
});

test("one notice says which tab closed last and how many more; its Undo and × are buttons", async () => {
  const [one, two] = await terminals(2);
  onMessage({
    type: "agent_detected",
    channel: two,
    id: "s2",
    project: shop.id,
    worktree: W,
    cwd: W,
  });
  onMessage({ type: "agent_title", channel: two, id: "s2", title: "Fix the login" });
  render(<Toasts />);
  const region = screen.getByRole("status", { name: "Messages" });
  act(() => closeTerminal(one));
  pass();
  const text = () => region.querySelector(".toast-text")?.textContent;
  expect([region.childElementCount, text()]).toEqual([1, "Closed fix-login"]);
  act(() => closeTerminal(two));
  pass();
  expect([region.childElementCount, text()]).toEqual([1, "Closed Fix the login and 1 more"]);
  // Read once, not again as the older ones are over.
  expect(region.querySelector(".toast-text [aria-hidden]")?.textContent).toBe(" and 1 more");
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(bar()).toEqual([two]);
  expect(text()).toBe("Closed fix-login");
  const close = spyOn(transport, "closeTerminal");
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(region.childElementCount).toBe(0);
  expect(close.mock.calls).toEqual([[one]]);
  expect([terminal(one), s().closed]).toEqual([undefined, []]);
  close.mockRestore();
});

test("the palette reopens the closed tab only while there is one", () => {
  const command = () => paletteCommands(s()).find((c) => c.label === "Reopen the closed tab");
  expect(command()).toBeUndefined();
  setOpenFile(a);
  closeFile(a);
  command()?.run();
  expect(bar()).toEqual([fileKey(a)]);
  expect(command()).toBeUndefined();
});
