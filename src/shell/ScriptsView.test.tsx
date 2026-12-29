import { afterEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { App } from "../App";
import type { Script } from "../protocol";
import { apply } from "../reduce";
import { askToPoint, initialState, select, setPanelView, useHive } from "../store";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { forgetViewPlaces } from "./panelPlace";

afterEach(() => {
  cleanup();
  forgetViewPlaces();
  useHive.setState(initialState, true);
});

const [shop] = MOCK_REPOS;
const [, login] = shop.worktrees;

const scripts: Script[] = [
  { name: "dev", command: "pnpm dev --port $PORT", source: "settings" },
  { name: "test", command: "pnpm run test", source: "package_json" },
  { name: "up", command: "task up", source: "taskfile" },
  { name: "build", command: "make build", source: "makefile" },
];

/** The app with shop, fix-login selected and the right panel on Scripts. */
function show() {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop] }));
  act(() => {
    select(login.id);
    setPanelView("scripts");
  });
}

const view = () => screen.getByRole("region", { name: "Scripts" });
const listed = (list: Script[], problems: string[] = [], port: number | null = 20_010) =>
  act(() => apply({ type: "scripts", path: login.path, scripts: list, problems, port }));

test("the tab asks for the worktree's scripts and lists them by source with their command", () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  show();
  expect(list).toHaveBeenCalledWith(login.path);
  expect(within(view()).getByText("Loading…")).toBeTruthy();
  listed(scripts, ["Makefile: 1 script left out (a name Hive cannot type as one word)"]);
  // Each group headed by its source as written, and how many it lists (35.2).
  expect(
    within(view())
      .getAllByRole("heading", { level: 3 })
      .map((h) => h.textContent),
  ).toEqual(["Settings 1", "package.json 1", "Taskfile 1", "Makefile 1"]);
  const groups = within(view()).getAllByRole("region");
  expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual([
    "Settings",
    "package.json",
    "Taskfile",
    "Makefile",
  ]);
  const rows = within(view()).getAllByRole("button", { name: /^/ });
  const runs = rows.filter((b) => b.classList.contains("script-main"));
  expect(runs.map((b) => [b.textContent, b.title])).toEqual(
    scripts.map((s) => [`${s.name}${s.command}`, `Run in a new terminal: ${s.command}`]),
  );
  expect(view().querySelector(".scripts-ports")?.textContent).toBe(
    "Ports 20010–20019$PORT 20010$HIVE_PORT 20010Preview",
  );
  expect(view().querySelector(".scripts-problem")?.textContent).toBe(
    "Makefile: 1 script left out (a name Hive cannot type as one word)",
  );
  // No block of ports: no strip.
  listed(scripts, [], null);
  expect(view().querySelector(".scripts-ports")).toBeNull();
  list.mockRestore();
});

test("a click runs a script in a new terminal; it shows as running, its terminal, and stops", async () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  const open = spyOn(transport, "openTerminal").mockResolvedValue(9);
  const write = spyOn(transport, "writeTerminal").mockResolvedValue();
  show();
  listed(scripts);
  fireEvent.click(within(view()).getByTitle("Run in a new terminal: task up"));
  await waitFor(() => expect(write).toHaveBeenCalledWith(9, "task up\r"));
  expect(open.mock.calls[0]?.[0]).toBe(login.path);
  const running = () => within(view()).queryByRole("region", { name: "Running" });
  await waitFor(() => expect(running()).not.toBeNull());
  expect(running()?.querySelector(".script")?.textContent).toBe("uptask up");
  // Another tab shown: the row's button shows the script's again.
  act(() => useHive.setState({ activeTab: null }));
  fireEvent.click(within(running() as HTMLElement).getByTitle("Show the terminal of up"));
  expect(useHive.getState().activeTab).toBe(9);
  fireEvent.click(within(running() as HTMLElement).getByTitle("Stop up (sends Ctrl+C)"));
  expect(write).toHaveBeenLastCalledWith(9, "\x03");
  expect(running()).toBeNull();
  list.mockRestore();
  open.mockRestore();
  write.mockRestore();
});

test("without scripts it points to Settings, opened on the project's scripts", () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  show();
  listed([]);
  expect(view().querySelector(".scripts-empty")?.textContent).toContain("No scripts.");
  fireEvent.click(within(view()).getByRole("button", { name: "Open Settings" }));
  expect([useHive.getState().modal, useHive.getState().modalProject]).toEqual([
    "settings",
    shop.id,
  ]);
  const dialog = screen.getByRole("dialog");
  // On the Projects section, this project picked.
  const picked = within(dialog).getByRole("combobox", { name: "Project" });
  expect(picked.textContent).toContain(shop.name);
  act(() => useHive.setState({ modal: null, modalProject: null }));
  // With scripts, the footer's link does the same.
  listed(scripts);
  fireEvent.click(
    within(view()).getByRole("button", { name: "Edit this project's scripts in Settings" }),
  );
  expect(useHive.getState().modalProject).toBe(shop.id);
  list.mockRestore();
});

test("Preview shows the dev server at a port of the block in a sandboxed frame, and back", () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  show();
  listed(scripts);
  const toggle = within(view()).getByRole("button", { name: "Preview" });
  expect(toggle.getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(toggle);
  expect(toggle.getAttribute("aria-pressed")).toBe("true");
  const frame = () => view().querySelector("iframe.page-frame");
  expect([frame()?.getAttribute("src"), frame()?.getAttribute("sandbox")]).toEqual([
    "http://localhost:20010/",
    "allow-scripts allow-same-origin allow-forms",
  ]);
  expect(frame()?.getAttribute("title")).toBe("Dev server at localhost:20010");
  // The frame cannot tell nothing listening from a blank page: the bar's words are true of both.
  expect(within(view()).getByText("Blank if no server answers on this port.")).toBeTruthy();
  // The scripts give way to the page.
  expect(within(view()).queryByRole("region", { name: "Settings" })).toBeNull();
  // Another port of the block, then a reload: a new frame at the same port.
  const port = within(view()).getByRole("combobox", { name: "Port" });
  expect(port.textContent).toContain("localhost:20010 ($PORT)");
  fireEvent.mouseDown(port);
  const ports = screen.getAllByRole("option").map((o) => o.textContent);
  expect([ports.length, ports.at(-1)]).toEqual([10, "localhost:20019"]);
  fireEvent.click(screen.getByRole("option", { name: "localhost:20013" }));
  expect(frame()?.getAttribute("src")).toBe("http://localhost:20013/");
  const before = frame();
  fireEvent.click(within(view()).getByRole("button", { name: "Reload the preview" }));
  expect(frame()).not.toBe(before);
  expect(frame()?.getAttribute("src")).toBe("http://localhost:20013/");
  fireEvent.click(toggle);
  expect(frame()).toBeNull();
  expect(within(view()).getByRole("region", { name: "Settings" })).toBeTruthy();
  list.mockRestore();
});

test("the preview's button points at the page's elements, on a macOS that can (38.14)", async () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  show();
  listed(scripts);
  fireEvent.click(within(view()).getByRole("button", { name: "Preview" }));
  const button = () =>
    within(view()).queryByRole<HTMLButtonElement>("button", { name: "Point at an element" });
  const layer = () =>
    within(view()).queryByRole("button", { name: "Point at an element of the page" });
  act(() => useHive.setState({ elementPicker: null }));
  expect(button()).toBeNull();
  act(() => apply({ type: "element_picker", ready: false }));
  expect([button()?.disabled, button()?.title]).toEqual([
    true,
    "Pointing at an element needs macOS 14 or later",
  ]);
  act(() => apply({ type: "element_picker", ready: true }));
  expect([button()?.disabled, button()?.title]).toEqual([false, "Point at an element"]);
  const frameOf = () => view().querySelector("iframe");
  const frame = frameOf();
  // A click on it takes the focus from nothing.
  expect(fireEvent.mouseDown(button() as HTMLButtonElement)).toBe(false);
  fireEvent.click(button() as HTMLButtonElement);
  expect(button()?.getAttribute("aria-pressed")).toBe("true");
  // Over the same frame, which is not loaded again.
  expect(view().querySelector("iframe")).toBe(frame);
  fireEvent.keyDown(layer() as HTMLElement, { key: "Escape" });
  expect(layer()).toBeNull();
  // Another worktree's page is not pointed at.
  fireEvent.click(button() as HTMLButtonElement);
  expect(layer()).toBeTruthy();
  act(() => select(shop.worktrees[0].id));
  act(() => select(login.id));
  expect(layer()).toBeNull();
  // The preview closed, or its port gone: opened again, it is not pointed at.
  const toggle = () => fireEvent.click(within(view()).getByRole("button", { name: "Preview" }));
  fireEvent.click(button() as HTMLButtonElement);
  expect([layer() !== null, frameOf()?.hasAttribute("inert")]).toEqual([true, true]);
  toggle();
  toggle();
  expect([layer(), frameOf()?.hasAttribute("inert")]).toEqual([null, false]);
  fireEvent.click(button() as HTMLButtonElement);
  const { scripts: known } = useHive.getState();
  act(() => useHive.setState({ scripts: {} }));
  act(() => useHive.setState({ scripts: known }));
  expect(frameOf()).toBeTruthy();
  expect(layer()).toBeNull();
  // A page that goes on taking the keyboard is closed until it is no longer pointed at.
  spyOn(document, "hasFocus").mockReturnValue(true);
  const waited = () => act(() => new Promise((done) => setTimeout(done, 5)));
  fireEvent.click(button() as HTMLButtonElement);
  await waited();
  for (let i = 0; i < 3; i++) {
    const page = frameOf() as HTMLIFrameElement;
    page.tabIndex = 0;
    // `inert` keeps no page of a browser from it, only this DOM's.
    page.inert = false;
    page.focus();
    expect(document.activeElement).toBe(page);
    fireEvent.blur(window);
    await waited();
    expect(document.activeElement).toBe(layer());
  }
  expect(frameOf()).toBeNull();
  expect(within(view()).getByRole("status").textContent).toBe(
    "The page took the keyboard, so Hive closed it until you leave (Esc).",
  );
  spyOn(document, "hasFocus").mockRestore();
  fireEvent.keyDown(layer() as HTMLElement, { key: "Escape" });
  expect([layer(), frameOf() !== null]).toEqual([null, true]);
  // Asked from the palette before the ports are known: pointed at once they are.
  act(() => useHive.setState({ scripts: {} }));
  act(() => askToPoint(login.path));
  expect(layer()).toBeNull();
  act(() => useHive.setState({ scripts: known }));
  expect(layer()).toBeTruthy();
  expect(useHive.getState().pointAsked).toBeNull();
  list.mockRestore();
});

test("a remote space's dev server is not previewed: it is not on this Mac's localhost (26.18)", () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  show();
  listed(scripts);
  act(() => useHive.setState({ host: "gpu-box" }));
  expect(within(view()).queryByRole("button", { name: "Preview" })).toBeNull();
  list.mockRestore();
});

test("a Viewer of a joined Hive is never sent its scripts: it asks none and says so (29.13c)", () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  const you = { name: "bob", display: "Bob", role: "viewer" } as const;
  useHive.setState({
    host: "alice@gpu",
    links: { "alice@gpu": { state: "connected", since: 0, owner: "alice", you } },
  });
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop], host: "alice@gpu" }));
  act(() => {
    select(login.id);
    setPanelView("scripts");
  });
  expect(within(view()).getByText("A Viewer of this Hive runs no scripts.")).toBeTruthy();
  expect(within(view()).queryByText("Loading…")).toBeNull();
  expect(list).not.toHaveBeenCalled();
  list.mockRestore();
});
