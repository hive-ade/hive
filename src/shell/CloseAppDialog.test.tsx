import { afterEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { App } from "../App";
import { promptsAtStake, promptTyped, sendAll } from "../prompts";
import type { AgentState, Project } from "../protocol";
import { apply } from "../reduce";
import {
  DEFAULT_SETTINGS,
  initialState,
  openModal,
  setEdit,
  setOpenFile,
  showHost,
  useHive,
} from "../store";
import { transport } from "../transport";
import { agentStatus } from "../transport/mock";
import { startEdit, toText } from "../viewer/buffer";
import {
  FILES_NAMED,
  followUnsaved,
  installUpdate,
  remoteAgents,
  requestQuit,
  requestUpdate,
  unsavedFiles,
} from "./CloseAppDialog";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
  delete document.documentElement.dataset.closed;
});

const closed = () => document.documentElement.dataset.closed !== undefined;
const agent = (id: string, state: AgentState = "working") => {
  apply({ type: "agent_detected", channel: 1, id, project: null, worktree: null, cwd: null });
  apply({ type: "agent_state", id, ...agentStatus(state), subagents: [] });
};

function closeWith(agents: string[]) {
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  for (const id of agents) act(() => agent(id));
  fireEvent.click(screen.getByTitle("Close"));
}

const dialog = () => screen.getByRole("dialog", { name: "Close Hive?" }) as HTMLDialogElement;
const confirm = () => screen.getByRole("button", { name: "Close Hive" });

test("with no agent the app closes at once", () => {
  closeWith([]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(closed()).toBe(true);
});

test("with agents the close waits for a confirmation, focused on Cancel (32.18)", () => {
  closeWith(["a"]);
  expect(closed()).toBe(false);
  expect(dialog().open).toBe(true);
  expect(dialog().textContent).toContain("1 agent is running.");
  // Enter on it cancels: it ends no agent by accident.
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  act(() => agent("b"));
  expect(dialog().textContent).toContain("2 agents are running.");
  fireEvent.click(confirm());
  expect(closed()).toBe(true);
});

test("with confirm_close off the app closes at once, agents or not", () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.agents.confirm_close = false;
  apply({ type: "settings", settings });
  closeWith(["a"]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(closed()).toBe(true);
});

/** Settings with a save unanswered and a text just typed; then `ask` puts a question in its place. */
function typedThen(ask: () => void) {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    agent("a");
    openModal("settings");
  });
  const set = spyOn(transport, "setSettings").mockImplementation(async () => {});
  fireEvent.click(screen.getByLabelText("Copy on select"));
  fireEvent.change(screen.getByLabelText("Font size"), { target: { value: "16" } });
  act(ask);
  expect(screen.queryByLabelText("Font size")).toBeNull();
  // The text waits for the answer to the save before it.
  expect(set).toHaveBeenCalledTimes(1);
  return set;
}

test("confirming the close sends the settings that wait for an answer (37.21)", async () => {
  const set = typedThen(requestQuit);
  fireEvent.click(confirm());
  await waitFor(() => expect(closed()).toBe(true));
  expect(set.mock.lastCall?.[0].terminal).toMatchObject({ copy_on_select: true, font_size: 16 });
  expect(set).toHaveBeenCalledTimes(2);
  act(() => apply({ type: "settings", settings: DEFAULT_SETTINGS }));
  set.mockRestore();
});

test("so does an update that restarts the app, before it is installed (37.21)", () => {
  const set = typedThen(requestUpdate);
  const sent: number[] = [];
  const install = spyOn(transport, "installUpdate").mockImplementation(async () => {
    sent.push(set.mock.calls.length);
  });
  act(installUpdate);
  expect(set.mock.lastCall?.[0].terminal).toMatchObject({ copy_on_select: true, font_size: 16 });
  expect(sent).toEqual([2]);
  act(() => apply({ type: "settings", settings: DEFAULT_SETTINGS }));
  install.mockRestore();
  set.mockRestore();
});

test("cancel and Esc keep the app open", () => {
  closeWith(["a"]);
  expect(document.querySelector("button kbd")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(screen.getByTitle("Close"));
  act(() => dialog().close());
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(closed()).toBe(false);
});

test("a removed agent no longer asks", () => {
  closeWith(["a"]);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  act(() => apply({ type: "agent_removed", channel: 1, id: "a" }));
  fireEvent.click(screen.getByTitle("Close"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(closed()).toBe(true);
});

test("only working, with-subagents and waiting agents ask; a state change counts at once (#18)", () => {
  render(<App />);
  act(() => {
    apply({
      type: "agent_detected",
      channel: 1,
      id: "new",
      project: null,
      worktree: null,
      cwd: null,
    });
    for (const state of ["idle", "error", "ended"] as const) agent(state, state);
  });
  fireEvent.click(screen.getByTitle("Close"));
  expect(closed()).toBe(true);
  delete document.documentElement.dataset.closed;
  act(() => {
    agent("idle", "waiting_permission");
    agent("error", "waiting_you");
    agent("ended", "with_subagents");
  });
  fireEvent.click(screen.getByTitle("Close"));
  expect(closed()).toBe(false);
  expect(dialog().textContent).toContain("3 agents are running.");
});

test("a quit request (⌘Q) shows the same dialog while agents run; confirming quits", () => {
  render(<App />);
  act(() => agent("a"));
  act(() => requestQuit());
  expect(dialog().open).toBe(true);
  expect(closed()).toBe(false);
  fireEvent.click(confirm());
  expect(closed()).toBe(true);
});

/** Agents of remote host `host`, linked (26.18). */
function remote(host: string, ids: string[], state: AgentState = "working") {
  apply({ type: "host_link", host, state: "connected" });
  for (const id of ids) {
    apply({
      type: "agent_detected",
      channel: 9,
      id,
      project: null,
      worktree: null,
      cwd: null,
      host,
    });
    apply({ type: "agent_state", id, ...agentStatus(state), subagents: [], host });
  }
}

test("quitting asks whether each host's agents keep running, keep first (26.18, Q2)", async () => {
  const bye = spyOn(transport, "byeHosts").mockResolvedValue();
  render(<App />);
  act(() => {
    remote("gpu-box", ["a"]);
    remote("lab", ["b", "c"]);
    remote("idle", ["d"], "idle");
  });
  expect(remoteAgents(useHive.getState())).toEqual(["gpu-box\n1", "lab\n2"]);
  // No local agent, yet it asks: they would keep running.
  act(() => requestQuit());
  expect(dialog().textContent).not.toContain("running. Closing Hive ends");
  const gpu = screen.getByRole("checkbox", { name: "Keep 1 agent running on gpu-box?" });
  const lab = screen.getByRole("checkbox", { name: "Keep 2 agents running on lab?" });
  expect([(gpu as HTMLInputElement).checked, (lab as HTMLInputElement).checked]).toEqual([
    true,
    true,
  ]);
  expect(dialog().textContent).toContain("Settings → Hosts");
  fireEvent.click(lab);
  fireEvent.click(lab);
  fireEvent.click(gpu);
  fireEvent.click(confirm());
  await act(async () => {});
  expect(bye.mock.calls).toEqual([
    [
      [
        ["gpu-box", true],
        ["lab", false],
      ],
    ],
  ]);
  expect(closed()).toBe(true);
  bye.mockRestore();
});

test("a host whose link is down is not asked about", () => {
  remote("gpu-box", ["a"]);
  apply({ type: "host_link", host: "gpu-box", state: "reconnecting", reason: "x", retry_secs: 1 });
  expect(remoteAgents(useHive.getState())).toEqual([]);
});

// 33.18: unsaved edits are named before a quit or an update's restart, which would lose them.

/** Opens file `path` of worktree `worktree` for editing, edited (`changed`) or as on disk. */
function edited(path: string, worktree = "/r", changed = true) {
  setOpenFile({ worktree, path }, true);
  const file = {
    worktree,
    path,
    content: "on disk\n",
    base: null,
    version: "v1",
    binary: false,
    too_large: false,
    error: null,
    media: null,
  };
  apply({ type: "file", ...file });
  const edit = startEdit(file);
  if (edit && changed) setEdit({ ...edit, doc: toText("edited\n") });
}

const unsaved = () => unsavedFiles(useHive.getState());

/** Project `id` with its worktrees, each `[id (its folder), name]`. */
const project = (id: string, worktrees: [string, string][]): Project => ({
  id,
  name: id,
  path: worktrees[0]?.[0] ?? "",
  worktrees: worktrees.map(([path, name], i) => ({
    id: path,
    name,
    path,
    branch: name,
    main: i === 0,
    claude: false,
    status: null,
  })),
  error: null,
});

test("the files with unsaved edits are every host's, the open one first, clean ones left out", () => {
  expect(unsaved()).toEqual([]);
  edited("a.ts");
  expect(unsaved()).toEqual(["a.ts"]);
  // Another file shown: the first keeps its edits in its tab.
  edited("clean.ts", "/r", false);
  edited("b.ts", "/r/wt");
  expect(unsaved()).toEqual(["b.ts", "a.ts"]);
  // The same path in two worktrees is two files, each named with its worktree (33.19): by the
  // name the tree shows, by its folder while no project lists it.
  edited("a.ts", "/r/wt");
  expect(unsaved()).toEqual(["a.ts · /r/wt", "a.ts · /r", "b.ts"]);
  useHive.setState({
    projects: {
      r: project("r", [
        ["/r", "main"],
        ["/r/wt", "fix-login"],
      ]),
    },
  });
  expect(unsaved()).toEqual(["a.ts · fix-login", "a.ts · main", "b.ts"]);
  // A remote host shown: this Mac's are kept aside, and still lost by quitting.
  apply({ type: "host_link", host: "gpu-box", state: "connected" });
  act(() => showHost("gpu-box"));
  expect(unsaved()).toEqual(["a.ts · fix-login", "a.ts · main", "b.ts"]);
  edited("remote.ts", "/home/me/r");
  expect(unsaved()).toEqual(["a.ts · fix-login", "a.ts · main", "b.ts", "remote.ts"]);
  // Saved (the text is the one on disk again): no longer named.
  const edit = useHive.getState().edit;
  if (edit) setEdit({ ...edit, doc: toText("on disk\n") });
  expect(unsaved()).toEqual(["a.ts · fix-login", "a.ts · main", "b.ts"]);
  // The same path on this Mac and on a host: the host's says where it is.
  edited("a.ts", "/home/me/r");
  expect(unsaved()).toEqual([
    "a.ts · fix-login",
    "a.ts · main",
    "b.ts",
    "a.ts · /home/me/r on gpu-box",
  ]);
});

test("two worktrees of one name holding the same path are told apart by their folders", () => {
  useHive.setState({
    projects: {
      web: project("web", [["/web", "main"]]),
      api: project("api", [["/api", "main"]]),
    },
  });
  edited("README.md", "/web");
  edited("README.md", "/api");
  edited("only.md", "/api");
  expect(unsaved()).toEqual(["only.md", "README.md · /web", "README.md · /api"]);
  closeWith([]);
  const list = screen.getByRole("list", { name: "Files with unsaved changes" });
  expect([...list.querySelectorAll("li")].map((li) => li.textContent)).toEqual([
    "only.md",
    "README.md · /web",
    "README.md · /api",
  ]);
});

test("with confirm_close off, a question asked for unsaved edits names no agent (33.19)", async () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.agents.confirm_close = false;
  apply({ type: "settings", settings });
  const bye = spyOn(transport, "byeHosts").mockResolvedValue();
  render(<App />);
  act(() => {
    agent("a");
    remote("gpu-box", ["b"]);
    edited("a.ts");
  });
  act(() => requestQuit());
  const text = dialog().textContent;
  expect(text).not.toContain("running");
  expect(text).toContain("Closing Hive loses the unsaved changes in 1 file");
  expect(screen.queryByRole("checkbox")).toBeNull();
  // The agents are not asked about: the host keeps its own, as with nothing asked.
  fireEvent.click(confirm());
  await act(async () => {});
  expect(bye.mock.calls).toEqual([[[["gpu-box", false]]]]);
  expect(closed()).toBe(true);
  bye.mockRestore();
});

test("closing with unsaved edits asks and names them, whatever confirm_close says", () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.agents.confirm_close = false;
  apply({ type: "settings", settings });
  edited("src/a.ts");
  edited("src/b.ts");
  closeWith([]);
  expect(closed()).toBe(false);
  const text = dialog().textContent;
  expect(text).toContain(
    "Closing Hive loses the unsaved changes in 2 files; save them first to keep them:",
  );
  expect(text).not.toContain("running");
  const list = screen.getByRole("list", { name: "Files with unsaved changes" });
  expect([...list.querySelectorAll("li")].map((li) => li.textContent)).toEqual([
    "src/b.ts",
    "src/a.ts",
  ]);
  // Opens on Cancel: Enter loses nothing.
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  fireEvent.click(confirm());
  expect(closed()).toBe(true);
});

test("a quit request with one unsaved file and agents names both", () => {
  render(<App />);
  act(() => {
    agent("a");
    edited("a.ts");
  });
  act(() => requestQuit());
  const text = dialog().textContent;
  expect(text).toContain("1 agent is running. Closing Hive ends every terminal");
  expect(text).toContain(
    "Closing Hive loses the unsaved changes in 1 file; save it first to keep it:a.ts",
  );
});

test("past the files it names, the question counts the rest", () => {
  for (let i = 0; i < FILES_NAMED + 2; i++) edited(`f${i}.ts`);
  closeWith([]);
  const items = [...screen.getByRole("list").querySelectorAll("li")].map((li) => li.textContent);
  expect(items).toHaveLength(FILES_NAMED + 1);
  expect(items.at(-1)).toBe("and 2 more files");
  expect(dialog().textContent).toContain(`in ${FILES_NAMED + 2} files;`);
  act(() => {
    const edit = useHive.getState().edit;
    if (edit) setEdit({ ...edit, doc: toText("on disk\n") });
  });
  expect(screen.getByRole("list").querySelector("li:last-child")?.textContent).toBe(
    "and 1 more file",
  );
});

test("the update asks with only unsaved edits, and then waits for them to be saved", () => {
  const install = spyOn(transport, "installUpdate").mockResolvedValue();
  render(<App />);
  act(() => {
    apply({ type: "update_ready", version: "0.2.0" });
    edited("a.ts");
  });
  act(() => requestUpdate());
  const asked = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(asked.textContent).not.toContain("running");
  expect(asked.textContent).toContain(
    "Updating restarts Hive, which loses the unsaved changes in 1 file; save it first to keep it:a.ts",
  );
  expect(asked.textContent).toContain(
    "Update when saved: Hive restarts by itself once every file is saved, after a 10-second countdown you can stop.",
  );
  // An agent too: both are waited for.
  act(() => agent("b"));
  expect(asked.textContent).toContain("1 agent is running.");
  expect(asked.textContent).toContain(
    "Update when they finish: Hive restarts by itself once no agent is in the middle of a turn and every file is saved, after",
  );
  act(() => apply({ type: "agent_removed", channel: 1, id: "b" }));
  fireEvent.click(screen.getByRole("button", { name: "Update when saved" }));
  expect(install).toHaveBeenCalledWith(true);
  // Nothing at risk, nothing unsaved: it installs without asking.
  act(() => {
    const edit = useHive.getState().edit;
    if (edit) setEdit({ ...edit, doc: toText("on disk\n") });
  });
  act(() => requestUpdate());
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(install).toHaveBeenLastCalledWith();
  install.mockRestore();
});

/** A prompt of Claude's (38.11) on `host`, typed in unless told. */
function prompted(prompt: string, host?: string, text = "typed") {
  apply({ type: "prompt_opened", channel: 1, prompt, content: "", ...(host && { host }) });
  if (text) promptTyped({ prompt, host: host ?? null }, toText(text));
}

test("⌘Q asks about a prompt being typed, with no agent at work and confirm_close off (38.11)", () => {
  const set = spyOn(transport, "setPrompt").mockResolvedValue();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.agents.confirm_close = false;
  apply({ type: "settings", settings });
  render(<App />);
  act(() => prompted("1"));
  act(() => requestQuit());
  expect(closed()).toBe(false);
  expect(dialog().textContent).toContain(
    "Closing Hive loses what you typed in 1 prompt to Claude; finish or copy it first to keep it:Prompt to Terminal",
  );
  // One that Claude no longer waits for has text all the same.
  act(() => {
    prompted("2");
    apply({ type: "prompt_ended", prompt: "2" });
  });
  expect(dialog().textContent).toContain("in 2 prompts to Claude; finish or copy them first");
  fireEvent.click(confirm());
  expect(closed()).toBe(true);
  expect(set).toHaveBeenCalledWith("1", "typed", null);
  set.mockRestore();
});

test("a prompt not typed in, and a remote's that its service has, ask nothing (38.11)", () => {
  const set = spyOn(transport, "setPrompt").mockResolvedValue();
  prompted("1", undefined, "");
  prompted("2", "gpu");
  const lost = () => promptsAtStake(useHive.getState()).map((p) => p.prompt);
  expect(lost()).toEqual([]);
  // What is typed there goes before the app does.
  act(() => requestQuit());
  expect(set).toHaveBeenCalledWith("2", "typed", "gpu");
  expect(closed()).toBe(true);
  // One that was not saved, or whose host is not reached, is only here.
  const failed = { type: "prompt_failed", prompt: "2", message: "no", host: "gpu" } as const;
  apply(failed);
  expect(lost()).toEqual(["2"]);
  promptTyped({ prompt: "2", host: "gpu" }, toText("typed on"));
  expect(lost()).toEqual([]);
  apply({ type: "host_link", host: "gpu", state: "connecting" });
  expect(lost()).toEqual(["2"]);
  sendAll();
  set.mockRestore();
});

test("an update's restart asks about a prompt being typed, and waits for it (38.11)", () => {
  const set = spyOn(transport, "setPrompt").mockResolvedValue();
  const install = spyOn(transport, "installUpdate").mockResolvedValue();
  const count = spyOn(transport, "unsavedEdits").mockResolvedValue();
  const stop = followUnsaved();
  render(<App />);
  act(() => {
    apply({ type: "update_ready", version: "0.2.0" });
    prompted("1");
  });
  // The app side restarts only once this is none.
  expect(count.mock.calls).toEqual([[0], [1]]);
  act(() => requestUpdate());
  expect(install).not.toHaveBeenCalled();
  const asked = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(asked.textContent).toContain(
    "Updating restarts Hive, which loses what you typed in 1 prompt to Claude",
  );
  expect(asked.textContent).toContain(
    "Update when done: Hive restarts by itself once every prompt is closed, after",
  );
  act(() => edited("a.ts"));
  expect(asked.textContent).toContain("once every file is saved and every prompt is closed, after");
  fireEvent.click(screen.getByRole("button", { name: "Update when done" }));
  expect(install.mock.calls).toEqual([[true]]);
  act(() => apply({ type: "prompt_closed", prompt: "1" }));
  expect(count.mock.calls.at(-1)).toEqual([1]);
  stop();
  sendAll();
  for (const spy of [set, install, count]) spy.mockRestore();
});

test("past the prompts it names, the question counts the rest (38.11)", () => {
  render(<App />);
  act(() => {
    for (let i = 0; i <= FILES_NAMED; i++) {
      prompted(`${i}`);
      apply({ type: "prompt_ended", prompt: `${i}` });
    }
  });
  act(() => requestQuit());
  const list = () => screen.getByRole("list", { name: "Prompts you typed in" });
  expect(list().lastElementChild?.textContent).toBe("and 1 more prompt");
  act(() => prompted("more"));
  expect(list().lastElementChild?.textContent).toBe("and 2 more prompts");
  sendAll();
});

test("the app side is told the count of unsaved files when it changes, again after a failure", async () => {
  const sent: number[] = [];
  let fail = false;
  const stop = followUnsaved(async (count) => {
    sent.push(count);
    if (fail) throw new Error("down");
  });
  expect(sent).toEqual([0]);
  edited("a.ts");
  expect(sent).toEqual([0, 1]);
  // Another change of the store, or of the files that keeps the count: nothing sent.
  useHive.setState({ modal: "settings" });
  edited("clean.ts", "/r", false);
  expect(sent).toEqual([0, 1]);
  fail = true;
  edited("b.ts");
  expect(sent).toEqual([0, 1, 2]);
  await Promise.resolve();
  // The failed count goes again at the next change of the store.
  fail = false;
  useHive.setState({ modal: null });
  expect(sent).toEqual([0, 1, 2, 2]);
  stop();
  edited("c.ts");
  expect(sent).toEqual([0, 1, 2, 2]);
});

test("the default send is the transport's", () => {
  const send = spyOn(transport, "unsavedEdits").mockResolvedValue();
  const stop = followUnsaved();
  expect(send).toHaveBeenCalledWith(0);
  stop();
  send.mockRestore();
});
