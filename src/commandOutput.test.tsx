import { afterEach, beforeAll, beforeEach, expect, type Mock, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { notice } from "../test/notice";
import { endQuote } from "../test/quote";
import { detachAfterAll } from "../test/transport";
import {
  copyOutput,
  MISSING,
  openOutput,
  outputOf,
  pasteOutput,
  QUOTE_LIMIT,
  WHY,
} from "./commandOutput";
import type { Output } from "./marks";
import { apply } from "./reduce";
import { OutputDialog } from "./shell/CommandOutput";
import { TerminalArea } from "./shell/TerminalArea";
import { COMMANDS, commandHolds } from "./shortcuts";
import { activateTab, initialState, openModal, select, useHive } from "./store";
import {
  closeTerminal,
  commandAt,
  EXIT_QUIET_MS,
  marksOf,
  onExited,
  openTerminal,
  terminal,
} from "./terminals";
import { transport } from "./transport";
import type { Quote } from "./viewer/quote";
import { savedPick, savePick } from "./viewer/target";

// 38.12: a command's output copied, opened and pasted into an agent, from its bar and the palette.

detachAfterAll();

const wt = "/home/u/shop";
const A = "\x1b]133;A\x07";
const ran = (output: string, url = "bun%20test", exit = 1) =>
  `${A}$ cmd\r\n\x1b]133;C;cmdline_url=${url}\x07${output}\x1b]133;D;${exit}\x07`;
const parsed = (id: number, data: string) =>
  act(() => new Promise<void>((resolve) => terminal(id)?.write(data, resolve)));
const agent = (id: string, terminal: number) => ({
  id,
  terminal,
  project: wt,
  worktree: wt,
  cwd: wt,
});

let copied: Mock<typeof navigator.clipboard.writeText>;
let quoted: Mock<typeof transport.quoteForAgent>;
const sent = () => quoted.mock.calls.at(-1)?.[1] as Extract<Quote, { kind: "command_output" }>;

beforeAll(async () => {
  await transport.connect(apply);
  await new Promise((resolve) => setTimeout(resolve, 0));
});

beforeEach(() => {
  copied = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  quoted = spyOn(transport, "quoteForAgent").mockResolvedValue();
});

afterEach(() => {
  copied.mockRestore();
  endQuote();
  cleanup();
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
  localStorage.clear();
  act(() => useHive.setState(initialState, true));
});

/** A terminal at the mock shell's first prompt, which comes after it opened. */
async function open() {
  const id = await act(() => openTerminal(wt));
  for (let n = 0; n < 100 && marksOf(id)?.list().length === 0; n++)
    await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
  expect(marksOf(id)?.list()).toHaveLength(1);
  return id;
}

test("the output is copied, and what it is missing is said", async () => {
  const id = await open();
  await parsed(id, `${ran("one\r\ntwo\r\n")}${A}$ `);
  await act(async () => copyOutput(id));
  expect(copied).toHaveBeenLastCalledWith("one\ntwo");
  expect(notice()).toBe("Copied the output");
  await parsed(id, `\r\n${ran("x\x1b[H\x1b[2Jnew\r\n")}${A}$ `);
  await act(async () => copyOutput(id));
  expect(copied).toHaveBeenLastCalledWith("new");
  expect(notice()).toBe("Copied the output, from when it cleared the screen");
  await parsed(id, `\r\n${ran("y\r\n".repeat(20_000))}${A}$ `);
  await act(async () => copyOutput(id));
  expect(notice()).toBe("Copied the output, but its beginning is gone from the scrollback");
});

test("without an output, each action says why, and nothing is copied, opened or sent", async () => {
  const id = await open();
  await parsed(id, `\r\n${A}$ cmd\r\n\x1b]133;C\x07so far\r\n`);
  for (const [act_, what] of [
    [copyOutput, "copy"],
    [openOutput, "open"],
    [pasteOutput, "paste"],
  ] as const) {
    act(() => act_(id));
    expect(notice()).toBe(`Cannot ${what} the output: The command is still running`);
  }
  expect(copied).not.toHaveBeenCalled();
  expect(quoted).not.toHaveBeenCalled();
  expect(useHive.getState().modal).toBeNull();
  // Its shell ended with it: what it printed is there.
  act(() => onExited(id));
  await act(async () => copyOutput(id));
  expect(copied).toHaveBeenLastCalledWith("so far");
  // Nor is the line that says it ended (39.14) a part of it.
  await act(() => new Promise((resolve) => setTimeout(resolve, EXIT_QUIET_MS + 40)));
  await act(async () => copyOutput(id));
  expect(copied).toHaveBeenCalledTimes(2);
  expect(copied).toHaveBeenLastCalledWith("so far");
  // A terminal that is gone.
  expect(outputOf(id + 1000)).toBe("unmarked");
});

test("it is pasted as a quote of its own, its end when it is long", async () => {
  const id = await open();
  await parsed(id, `${ran("1 fail\r\n")}${A}$ `);
  // With no agent there, nothing is asked.
  act(() => pasteOutput(id));
  expect(quoted).not.toHaveBeenCalled();
  act(() => useHive.setState({ agents: { a: agent("a", id) } }));
  act(() => pasteOutput(id));
  expect(quoted.mock.calls.at(-1)?.[2]).toBe(id);
  expect(sent()).toEqual({
    kind: "command_output",
    command: "bun test",
    exit: 1,
    output: "1 fail",
    cut: false,
  });
  // The beginning gone from the terminal, then too long to send.
  await parsed(id, `\r\n${ran("x\x1b[H\x1b[2Jnew\r\n")}${A}$ `);
  act(() => pasteOutput(id));
  expect(sent()).toMatchObject({ output: "new", cut: true });
  await parsed(id, `\r\n${ran(`${"z".repeat(QUOTE_LIMIT)}end\r\n`)}${A}$ `);
  act(() => pasteOutput(id));
  expect(sent().output).toHaveLength(QUOTE_LIMIT);
  expect(sent().output).toEndWith("zend");
  expect(sent().cut).toBe(true);
});

test("the palette's three commands act on the terminal shown; a guest pastes into no agent", async () => {
  const id = await open();
  await parsed(id, `${ran("out\r\n")}${A}$ `);
  act(() => useHive.setState({ agents: { a: agent("a", id) } }));
  const command = (name: string) =>
    COMMANDS.find((c) => c.id === name) as (typeof COMMANDS)[number];
  const names = ["copy-output", "open-output", "paste-output"];
  const holds = () => names.map((n) => commandHolds(command(n), useHive.getState()));
  expect(holds()).toEqual([true, true, true]);
  await act(async () => command("copy-output").run());
  expect(copied).toHaveBeenLastCalledWith("out");
  act(() => command("paste-output").run());
  expect(sent().output).toBe("out");
  act(() => command("open-output").run());
  expect(useHive.getState()).toMatchObject({
    modal: "command-output",
    commandOutput: { worktree: wt, output: { text: "out" } },
  });
  // Closed, nothing of it is kept.
  act(() => openModal(null));
  expect(useHive.getState().commandOutput).toBeNull();
  // On a teammate's Hive.
  const link = { status: "connected", owner: "bob", role: "collaborator" };
  act(() => useHive.setState({ host: "bob@box", links: { "bob@box": link } as never }));
  expect(commandHolds(command("paste-output"), useHive.getState())).toBe(false);
  // Without a terminal shown.
  act(() => useHive.setState({ ...initialState }));
  expect(holds()).toEqual([false, false, false]);
});

/** The terminal area with a terminal whose command printed `output`; its bar, clicked. */
async function clicked(output: string, agents = 1, then = `${A}$ `) {
  act(() => select(wt));
  const view = render(<TerminalArea />);
  const ids: number[] = [];
  for (let n = 0; n < Math.max(1, agents); n++) ids.push(await open());
  const [id] = ids as [number];
  act(() => {
    const running = ids.slice(0, agents).map((t, n) => [`a${n}`, agent(`a${n}`, t)]);
    useHive.setState({ agents: Object.fromEntries(running) });
    const tab = useHive.getState().tabs.find((t) => t.id === id);
    if (tab) activateTab(tab);
  });
  const pane = view.container.querySelector(`[data-terminal="${id}"]`) as HTMLElement;
  // xterm draws decorations only where it has a size: this one's element comes from here.
  const bar = pane.appendChild(document.createElement("div"));
  const term = terminal(id) as NonNullable<ReturnType<typeof terminal>>;
  const drawn = spyOn(term, "registerDecoration");
  drawn.mockReturnValueOnce({ onRender: (draw: (el: HTMLElement) => void) => draw(bar) } as never);
  await parsed(id, `${ran(output)}${then}`);
  // What the press would reach, xterm's selection too: it is stopped above them.
  const pressed = mock();
  bar.addEventListener("mousedown", pressed);
  const press = fireEvent.mouseDown(bar);
  act(() => void fireEvent.click(bar, { clientX: 5, clientY: 6 }));
  return { id, ids, bar, press, pressed, pane, term };
}
const items = () => screen.getAllByRole("menuitem").map((i) => i.textContent);
const item = (name: string) => screen.getByRole("menuitem", { name }) as HTMLButtonElement;

test("a click on a bar opens its command's menu; the terminal does not see it", async () => {
  const { id, bar, press, pressed, pane, term } = await clicked("one\r\n");
  expect(press).toBe(false);
  expect(pressed).not.toHaveBeenCalled();
  expect(commandAt(bar)?.id).toBe(id);
  expect(commandAt(pane)).toBeNull();
  expect(commandAt(null)).toBeNull();
  expect(screen.getByRole("menu", { name: "Command output" })).toBeDefined();
  expect(screen.getByText("bun test")).toBeDefined();
  expect(items()).toEqual(["Copy output", "Open output", "Paste into agent"]);
  const focus = spyOn(term, "focus");
  await act(async () => item("Copy output").click());
  expect(copied).toHaveBeenLastCalledWith("one");
  expect(focus).toHaveBeenCalled();
  expect(screen.queryByRole("menu")).toBeNull();
  // The Enter that chose it, held, runs nothing in the terminal that has the keyboard again.
  const input = term.textarea as HTMLTextAreaElement;
  expect(fireEvent.keyDown(input, { key: "Enter", repeat: true })).toBe(false);
  fireEvent.keyUp(input, { key: "Enter" });
  // It is that command's, whatever ran since.
  await parsed(id, `\r\n${ran("later\r\n")}${A}$ `);
  act(() => void fireEvent.click(bar));
  act(() => item("Paste into agent").click());
  expect(sent().output).toBe("one");
  act(() => void fireEvent.click(bar));
  act(() => item("Open output").click());
  expect(useHive.getState().commandOutput?.output.text).toBe("one");
  // Another button's press, and a press beside the bar, are the terminal's.
  expect(fireEvent.mouseDown(bar, { button: 2 })).toBe(true);
  expect(pressed).toHaveBeenCalledTimes(1);
  act(() => void fireEvent.click(pane));
  expect(screen.queryByRole("menu")).toBeNull();
});

test("several agents are listed in the menu, the last picked first", async () => {
  savePick(wt, "a1");
  const { ids } = await clicked("one\r\n", 2);
  expect(items().slice(0, 2)).toEqual(["Copy output", "Open output"]);
  expect(screen.getByText("Paste into")).toBeDefined();
  const agents = screen.getAllByRole("menuitem").slice(2);
  expect(agents).toHaveLength(2);
  // The second listed is the first agent.
  const write = spyOn(transport, "writeTerminal");
  act(() => agents[1]?.click());
  expect(savedPick(wt)).toBe("a0");
  expect(sent().output).toBe("one");
  expect(write).not.toHaveBeenCalled();
  expect(ids).toHaveLength(2);
  write.mockRestore();
});

test("the menu says why it has nothing to give, or no agent to give it to", async () => {
  await clicked("");
  expect(screen.getByText(WHY.empty)).toBeDefined();
  expect(screen.getAllByRole("menuitem").every((i) => (i as HTMLButtonElement).disabled)).toBe(
    true,
  );
  expect(item("Paste into agent").title).toBe("");
  cleanup();
  await clicked("one\r\n", 0);
  expect(item("Copy output").disabled).toBe(false);
  expect(item("Paste into agent").disabled).toBe(true);
  expect(item("Paste into agent").title).toBe("No agent in this worktree");
  // In words too: a menu's item that is off gets no keyboard, so no tooltip (38.15).
  expect(screen.getByText("No agent in this worktree")).toBeDefined();
});

test("several agents and nothing to give: one item, off", async () => {
  await clicked("", 2);
  expect(items()).toEqual(["Copy output", "Open output", "Paste into agent"]);
});

const output = (more: Partial<Output> = {}): Output => ({
  command: "bun test",
  exit: 1,
  text: "one\ntwo",
  missing: null,
  ...more,
});
function dialog(more?: Partial<Output>) {
  act(() => {
    openModal("command-output");
    useHive.setState({ commandOutput: { worktree: wt, output: output(more) } });
  });
  render(<OutputDialog />);
}

test("the dialog shows the output in the editor, read-only, from its end", async () => {
  dialog();
  expect(screen.getByRole("heading", { name: "Command output" })).toBeDefined();
  expect(screen.getByText("bun test").title).toBe("bun test");
  expect(screen.getByText("exit status").nextSibling?.textContent).toBe("1");
  expect(screen.queryByRole("note")).toBeNull();
  const text = screen.getByRole("textbox", { name: "Output" });
  expect(text.getAttribute("aria-readonly")).toBe("true");
  expect([...text.querySelectorAll(".cm-line")].map((l) => l.textContent)).toEqual(["one", "two"]);
  await act(async () => screen.getByRole("button", { name: "Copy" }).click());
  expect(copied).toHaveBeenLastCalledWith("one\ntwo");
  // No agent in the worktree.
  const paste = screen.getByRole("button", { name: "Paste into agent" }) as HTMLButtonElement;
  expect(paste.disabled).toBe(true);
  act(() => screen.getByRole("button", { name: "Close" }).click());
  expect(useHive.getState().modal).toBeNull();
});

test("the dialog says what is missing, and leaves out what the shell did not tell", () => {
  for (const missing of ["dropped", "cleared", "long"] as const) {
    dialog({ missing, command: null, exit: null });
    expect(screen.getByRole("note").textContent).toBe(MISSING[missing]);
    expect(document.querySelector(".dialog-subject")).toBeNull();
    expect(document.querySelector("footer .fact")).toBeNull();
    cleanup();
  }
});

test("the dialog closes and pastes into the agent; a guest's has no such button", async () => {
  const id = await open();
  act(() => useHive.setState({ agents: { a: agent("a", id) } }));
  dialog();
  act(() => screen.getByRole("button", { name: "Paste into agent" }).click());
  expect(useHive.getState().modal).toBeNull();
  expect(sent()).toMatchObject({ command: "bun test", output: "one\ntwo", cut: false });
  cleanup();
  const link = { status: "connected", owner: "bob", role: "viewer" };
  act(() => useHive.setState({ host: "bob@box", links: { "bob@box": link } as never }));
  dialog();
  expect(screen.queryByRole("button", { name: "Paste into agent" })).toBeNull();
  expect(screen.getByRole("button", { name: "Copy" })).toBeDefined();
});
