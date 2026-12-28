import { afterEach, beforeAll, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { version } from "../../package.json";
import { asMac } from "../../test/mac";
import { pluginInfo } from "../../test/plugins";
import { expectClearButton } from "../../test/searchClear";
import { detachAfterAll } from "../../test/transport";
import { App } from "../App";
import type { AccountInstructions } from "../protocol";
import { apply } from "../reduce";
import { COMMANDS } from "../shortcuts";
import { DEFAULT_SETTINGS, initialState, openModal, useHive } from "../store";
import { shownTheme } from "../theme";
import { transport } from "../transport";
import {
  MOCK_ACCOUNTS_DIR,
  MOCK_CLAUDE_DIR,
  MOCK_DIAGNOSTICS,
  MOCK_GROUP,
  MOCK_REPOS,
  MOCK_SHARED,
  MOCK_TIDY,
  mockLayout,
} from "../transport/mock";
import { mockThemes } from "../transport/mockThemes";
import { isMac } from "../window";
import { confirmClose } from "./CloseAppDialog";
import {
  projectChoices,
  requestSettings,
  SAVE_DELAY_MS,
  SECTIONS,
  saveSettings,
  themeId,
  themeOptions,
  withMissing,
} from "./SettingsDialog";

detachAfterAll();

beforeAll(async () => {
  // The mock service keeps the settings and answers with them.
  await transport.connect(apply);
  await new Promise((resolve) => setTimeout(resolve, 0));
});

afterEach(async () => {
  cleanup();
  await transport.setSettings(DEFAULT_SETTINGS);
  await new Promise((resolve) => setTimeout(resolve, 0));
  useHive.setState(initialState, true);
});

function open() {
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  act(() => apply({ type: "settings", settings: DEFAULT_SETTINGS }));
  // The mock service's themes folder (30.5): the built-ins, Dusk and Broken.
  act(() => apply(mockThemes().themes()));
  act(() => apply(mockThemes().theme(DEFAULT_SETTINGS.appearance)));
  fireEvent.keyDown(document.body, { key: ",", ctrlKey: !isMac(), metaKey: isMac() });
  return screen.getByRole("dialog", { name: "Settings" }) as HTMLDialogElement;
}

// Within the dialog: the title bar's bell is also named "Notifications".
const section = (name: string) =>
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name }));
const input = (label: string) => screen.getByLabelText(label) as HTMLInputElement;
/** Opens the new account form (22.6). */
const newAccount = () => fireEvent.click(screen.getByRole("button", { name: "New account" }));
const search = (value: string) =>
  fireEvent.change(screen.getByRole("searchbox", { name: "Search settings" }), {
    target: { value },
  });
const settings = () => useHive.getState().settings;
/** The Claude accounts' rows, not the GitHub accounts' (24.13). */
const claudeRows = () =>
  screen.getByRole("region", { name: "Claude accounts" }).querySelectorAll(".account-row");
const labels = () =>
  [...document.querySelectorAll(".settings-body .setting")].map((f) =>
    ["label", ".field-help"].map((part) => f.querySelector(part)?.textContent).join(""),
  );
/** Each setting's key in the settings file, under its name (36.1). */
const keys = () => [...document.querySelectorAll(".setting-key")].map((k) => k.textContent);
/** A setting of a few fixed options (36.1): each a button, the one chosen pressed. */
const segments = (name: string) => within(screen.getByRole("group", { name }));
const choose = (name: string, option: string) =>
  fireEvent.click(segments(name).getByRole("button", { name: option }));
const chosen = (name: string) =>
  segments(name)
    .getAllByRole("button", { pressed: true })
    .map((b) => b.textContent);

test("Search settings has the app's clear button, which brings the section back", () => {
  open();
  expectClearButton("Search settings");
  expect(input("Font size").value).toBe("");
});

test("Ctrl+, opens it on the terminal section, focused on the search; Esc and Close close it", () => {
  const dialog = open();
  expect(dialog.open).toBe(true);
  expect(document.activeElement).toBe(screen.getByRole("searchbox"));
  expect([...dialog.querySelectorAll(".settings-section")].map((b) => b.textContent)).toEqual([
    ...SECTIONS,
  ]);
  expect(screen.getByRole("button", { name: "Terminal" }).getAttribute("aria-current")).toBe(
    "page",
  );
  expect(input("Font size").value).toBe("");
  expect(dialog.querySelector("button kbd")).toBeNull();
  fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  const reopen = () => fireEvent.keyDown(document.body, { key: ",", ctrlKey: true });
  reopen();
  act(() => (screen.getByRole("dialog") as HTMLDialogElement).close());
  expect(useHive.getState().modal).toBeNull();
});

test("a checkbox saves the whole settings at once", async () => {
  open();
  const set = spyOn(transport, "setSettings");
  fireEvent.click(screen.getByLabelText("Copy on select"));
  const expected = structuredClone(DEFAULT_SETTINGS);
  expected.terminal.copy_on_select = true;
  expect(set).toHaveBeenLastCalledWith(expected);
  await waitFor(() => expect(settings().terminal.copy_on_select).toBe(true));
  expect(input("Copy on select").checked).toBe(true);
  fireEvent.click(screen.getByLabelText("Blinking cursor"));
  await waitFor(() => expect(settings().terminal.cursor_blink).toBe(true));
  section("Agents");
  fireEvent.click(screen.getByLabelText("Confirm closing Hive with agents running"));
  await waitFor(() => expect(settings().agents.confirm_close).toBe(false));
  set.mockRestore();
});

/** Long enough for a pause in the typing to have saved. */
const pause = () => act(() => new Promise((resolve) => setTimeout(resolve, SAVE_DELAY_MS + 50)));
const type = (label: string, value: string) =>
  fireEvent.change(input(label), { target: { value } });
const closeButton = () =>
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }));
const settingsClosed = () => expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();

const WAYS: [string, () => void][] = [
  ["Close", closeButton],
  // The browser closes a modal dialog on Esc.
  ["Esc", () => act(() => (screen.getByRole("dialog") as HTMLDialogElement).close())],
  ["another dialog", () => act(() => openModal("add-project"))],
];
for (const [way, leave] of WAYS) {
  test(`a value typed just before ${way} is saved, once (37.21)`, async () => {
    open();
    const set = spyOn(transport, "setSettings");
    type("Font size", "14");
    type("Font family", "Menlo");
    expect(set).not.toHaveBeenCalled();
    leave();
    settingsClosed();
    await waitFor(() => expect(settings().terminal.font_family).toBe("Menlo"));
    expect(settings().terminal.font_size).toBe(14);
    await pause();
    // One save each: nothing is sent again.
    expect(set).toHaveBeenCalledTimes(2);
    set.mockRestore();
  });
}

test("a value typed just before another section is shown is saved too (37.21)", async () => {
  open();
  type("Font size", "15");
  section("Appearance");
  await waitFor(() => expect(settings().terminal.font_size).toBe(15));
});

test("a number that is none is not saved by closing, nor one typed back to what it was (37.21)", async () => {
  open();
  const set = spyOn(transport, "setSettings");
  for (const text of ["12.5", ""]) {
    type("Scrollback lines", text);
    closeButton();
    settingsClosed();
    fireEvent.keyDown(document.body, { key: ",", ctrlKey: true });
  }
  const before = input("Scrollback lines").value;
  type("Scrollback lines", "2000");
  type("Scrollback lines", before);
  closeButton();
  await pause();
  expect(set).not.toHaveBeenCalled();
  set.mockRestore();
});

test("closing while a save waits for its answer does not send it again (37.21)", async () => {
  open();
  const set = spyOn(transport, "setSettings").mockImplementation(async () => {});
  type("Font size", "14");
  await pause();
  expect(set).toHaveBeenCalledTimes(1);
  // Another setting's answer meanwhile: the field's own is still on its way.
  const late = structuredClone(DEFAULT_SETTINGS);
  late.terminal.font_size = 20;
  act(() => apply({ type: "settings", settings: late }));
  await pause();
  closeButton();
  settingsClosed();
  await pause();
  expect(set).toHaveBeenCalledTimes(1);
  set.mockRestore();
});

test("closing the window saves what was just typed, whether it asks first or not (37.21)", async () => {
  open();
  const set = spyOn(transport, "setSettings");
  type("Font size", "16");
  expect(confirmClose()).toBe(false);
  expect(set).toHaveBeenCalledTimes(1);
  expect(set.mock.lastCall?.[0].terminal.font_size).toBe(16);
  // The window was kept open after all: closing Settings sends nothing more.
  closeButton();
  await pause();
  expect(set).toHaveBeenCalledTimes(1);
  // Nothing typed, nothing sent.
  confirmClose();
  expect(set).toHaveBeenCalledTimes(1);
  set.mockRestore();
});

test("closing the window waits for no answer: every field typed, and what waited its turn, is sent (37.21)", async () => {
  open();
  const set = spyOn(transport, "setSettings").mockImplementation(async () => {});
  const last = () => set.mock.lastCall?.[0].terminal;
  // A save on its way, a second one waiting for its answer, and two fields just typed in.
  fireEvent.click(screen.getByLabelText("Copy on select"));
  fireEvent.click(screen.getByLabelText("Blinking cursor"));
  type("Font size", "16");
  type("Font family", "Menlo");
  expect(set).toHaveBeenCalledTimes(1);
  expect(confirmClose()).toBe(false);
  expect(last()).toMatchObject({
    copy_on_select: true,
    cursor_blink: true,
    font_size: 16,
    font_family: "Menlo",
  });
  const sent = set.mock.calls.length;
  confirmClose();
  expect(set).toHaveBeenCalledTimes(sent);
  act(() => apply({ type: "settings", settings: set.mock.lastCall?.[0] ?? DEFAULT_SETTINGS }));

  // An account being made is not undone by settings that do not have it: what waits is not sent.
  const request = mock(async () => {});
  requestSettings(request);
  saveSettings((s) => {
    s.terminal.font_size = 20;
  });
  confirmClose();
  expect(request).toHaveBeenCalledTimes(1);
  expect(set).toHaveBeenCalledTimes(sent);
  act(() => apply({ type: "settings", settings: DEFAULT_SETTINGS }));
  expect(last()?.font_size).toBe(20);
  set.mockRestore();
});

test("the old value typed again before the new one's answer is saved by closing (37.21)", async () => {
  open();
  const before = input("Scrollback lines").value;
  const set = spyOn(transport, "setSettings").mockImplementation(async () => {});
  const last = () => set.mock.lastCall?.[0] ?? DEFAULT_SETTINGS;
  type("Scrollback lines", "2000");
  await pause();
  expect(last().terminal.scrollback).toBe(2000);
  type("Scrollback lines", before);
  closeButton();
  act(() => apply({ type: "settings", settings: last() }));
  expect(String(last().terminal.scrollback)).toBe(before);
  expect(set).toHaveBeenCalledTimes(2);
  set.mockRestore();
});

test("a script typed just before a removal or another project is its own project's, sent once (37.21)", async () => {
  open();
  const [shop, api] = MOCK_REPOS;
  const run = [{ name: "dev", command: "bun dev" }];
  const scripts = { setup: null, archive: null, run };
  const projects = { [shop.id]: { ...DEFAULT_SETTINGS.projects[shop.id], scripts } };
  act(() => {
    apply({ type: "projects", projects: [shop, api] });
    apply({ type: "settings", settings: { ...DEFAULT_SETTINGS, projects } });
  });
  section("Projects");
  const set = spyOn(transport, "setSettings");
  // The row goes, and what was typed in it with it.
  type("Command of dev", "bun run dev");
  fireEvent.click(screen.getByTitle("Remove dev"));
  await pause();
  expect(set).toHaveBeenCalledTimes(1);
  expect(settings().projects[shop.id]?.scripts?.run).toEqual([]);

  type("Setup script", "bun install");
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Project" }));
  fireEvent.click(screen.getByRole("option", { name: api.name }));
  await waitFor(() => expect(settings().projects[shop.id]?.scripts?.setup).toBe("bun install"));
  expect(settings().projects[api.id]).toBeUndefined();
  set.mockRestore();
});

test("the Dock bounce setting is offered on macOS only, on by default", async () => {
  open();
  const bounce = "Bounce the Dock icon when an agent needs an action";
  section("Notifications");
  expect(screen.queryByLabelText(bounce)).toBeNull();
  asMac();
  section("Agents");
  section("Notifications");
  expect(input(bounce).checked).toBe(true);
  fireEvent.click(screen.getByLabelText(bounce));
  await waitFor(() => expect(settings().notifications.bounce).toBe(false));
  expect(input(bounce).checked).toBe(false);
});

test("the menu bar icon setting is offered on macOS only, on by default", async () => {
  open();
  const menuBar = "Show agents in the menu bar";
  section("Notifications");
  expect(screen.queryByLabelText(menuBar)).toBeNull();
  asMac();
  section("Agents");
  section("Notifications");
  expect(input(menuBar).checked).toBe(true);
  fireEvent.click(screen.getByLabelText(menuBar));
  await waitFor(() => expect(settings().notifications.menu_bar).toBe(false));
  expect(input(menuBar).checked).toBe(false);
});

test("numbers and texts are saved once typing pauses; non-numbers are not sent", async () => {
  open();
  const set = spyOn(transport, "setSettings");
  fireEvent.change(input("Font size"), { target: { value: "1" } });
  fireEvent.change(input("Font size"), { target: { value: "16" } });
  expect(set).not.toHaveBeenCalled();
  await waitFor(() => expect(settings().terminal.font_size).toBe(16));
  expect(set).toHaveBeenCalledTimes(1);
  fireEvent.change(input("Scrollback lines"), { target: { value: "" } });
  fireEvent.change(input("Scrollback lines"), { target: { value: "2.5" } });
  await new Promise((resolve) => setTimeout(resolve, 500));
  expect(set).toHaveBeenCalledTimes(1);
  fireEvent.change(input("Scrollback lines"), { target: { value: "9000" } });
  await waitFor(() => expect(settings().terminal.scrollback).toBe(9000));
  fireEvent.change(input("Font family"), { target: { value: "Fira Code" } });
  await waitFor(() => expect(settings().terminal.font_family).toBe("Fira Code"));
  section("Notifications");
  fireEvent.change(input("Alert volume"), { target: { value: "0" } });
  await waitFor(() => expect(settings().notifications.volume).toBe(0));
  fireEvent.change(input("Long commands (seconds)"), { target: { value: "30" } });
  await waitFor(() => expect(settings().notifications.command_secs).toBe(30));
  fireEvent.change(input("While you were away (minutes)"), { target: { value: "0" } });
  await waitFor(() => expect(settings().notifications.away_minutes).toBe(0));
  section("Agents");
  fireEvent.change(input("Silence before waiting for you (seconds)"), { target: { value: "9" } });
  await waitFor(() => expect(settings().agents.silence_secs).toBe(9));
  fireEvent.click(
    screen.getByRole("button", { name: "Increase Silence before waiting for you (seconds)" }),
  );
  await waitFor(() => expect(settings().agents.silence_secs).toBe(10));
  const long = input("Same command before it looks stuck (minutes)");
  fireEvent.change(long, { target: { value: "45" } });
  await waitFor(() => expect(settings().agents.long_command_mins).toBe(45));
  set.mockRestore();
});

test("an empty default base is null: the project's current branch", async () => {
  open();
  section("Worktrees");
  const base = input("Default base branch");
  expect(base.placeholder).toBe("Current branch");
  fireEvent.change(base, { target: { value: "dev" } });
  await waitFor(() => expect(settings().worktrees.default_base).toBe("dev"));
  fireEvent.change(base, { target: { value: " " } });
  await waitFor(() => expect(settings().worktrees.default_base).toBeNull());
  expect(base.value).toBe("");
});

test("selects save the cursor style and the theme", async () => {
  open();
  expect(chosen("Cursor style")).toEqual(["Block"]);
  choose("Cursor style", "Bar");
  await waitFor(() => expect(settings().terminal.cursor_style).toBe("bar"));
  expect(chosen("Cursor style")).toEqual(["Bar"]);
  section("Appearance");
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Theme" }));
  fireEvent.click(screen.getByRole("option", { name: "One Light" }));
  await waitFor(() => expect(settings().appearance.theme).toBe("one-light"));
  // The service then sends the theme to show.
  await waitFor(() => expect(shownTheme(useHive.getState())?.id).toBe("one-light"));
});

test("the terminal's font is the theme's until set; emptied, the theme's again (Q4)", async () => {
  open();
  const family = input("Font family");
  expect(family.value).toBe("");
  expect(family.placeholder).toBe('"Hive Mono", "Symbols Nerd Font", "Twemoji", monospace');
  fireEvent.change(family, { target: { value: "Menlo" } });
  await waitFor(() => expect(settings().terminal.font_family).toBe("Menlo"));
  fireEvent.change(family, { target: { value: " " } });
  await waitFor(() => expect(settings().terminal.font_family).toBeNull());
  const size = input("Font size");
  fireEvent.change(size, { target: { value: "15" } });
  await waitFor(() => expect(settings().terminal.font_size).toBe(15));
  fireEvent.change(size, { target: { value: "" } });
  await waitFor(() => expect(settings().terminal.font_size).toBeNull());
  // Not a number: nothing saved.
  fireEvent.change(size, { target: { value: "1.5" } });
  await new Promise((resolve) => setTimeout(resolve, 450));
  expect(settings().terminal.font_size).toBeNull();
});

test("the Theme select: System, the built-ins, your themes, then each plugin's (§8, 31.2c)", () => {
  expect(themeOptions(mockThemes().themes().type === "themes" ? listed() : [])).toEqual([
    { value: "system", label: "System" },
    {
      group: "Built-in",
      options: [
        { value: "one-dark", label: "One Dark" },
        { value: "one-light", label: "One Light" },
        { value: "hive-dark", label: "Hive Dark" },
        { value: "hive-light", label: "Hive Light" },
      ],
    },
    {
      group: "Your themes",
      options: [
        { value: "broken", label: "Broken (dark, 1 problem)" },
        { value: "dusk", label: "Dusk (dark)" },
      ],
    },
    {
      group: "Dusk Pack (dusk-pack)",
      options: [{ value: "dusk-pack.dawn", label: "Dawn (light)" }],
    },
  ]);
  const two = listed().map((t) => (t.id === "broken" ? { ...t, problems: 2 } : t));
  expect(themeOptions(two).at(-2)).toMatchObject({
    options: [{ label: "Broken (dark, 2 problems)" }, { label: "Dusk (dark)" }],
  });
  // No file: no group for them.
  expect(themeOptions(listed().filter((t) => t.builtin))).toHaveLength(2);
  open();
  section("Appearance");
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Theme" }));
  const list = screen.getByRole("listbox", { name: "Theme" });
  const groups = within(list)
    .getAllByRole("group")
    .map((g) => g.textContent);
  expect(groups).toEqual([
    "Built-inOne DarkOne LightHive DarkHive Light",
    "Your themesBroken (dark, 1 problem)Dusk (dark)",
    "Dusk Pack (dusk-pack)Dawn (light)",
  ]);
  expect(screen.getByRole("option", { name: "System" })).toBeTruthy();
});

/** The mock folder's themes, as `themes` lists them. */
function listed() {
  const message = mockThemes().themes();
  return message.type === "themes" ? message.themes : [];
}

test("a setting naming a theme not listed shows it as missing, in each select", () => {
  expect(withMissing([{ value: "a", label: "A" }], "a", [])).toEqual([{ value: "a", label: "A" }]);
  expect(withMissing([{ group: "G", options: [{ value: "a", label: "A" }] }], "b", [])).toEqual([
    { group: "G", options: [{ value: "a", label: "A" }] },
    { value: "b", label: "b (missing)" },
  ]);
  open();
  section("Appearance");
  // Before `themes` comes, and with no theme shown, Create says it waits for one.
  act(() => useHive.setState({ themes: { themes: [], problems: [] }, theme: null }));
  const select = (name: string) => screen.getByRole("combobox", { name });
  expect(select("Theme").textContent).toContain("hive-dark (missing)");
  fireEvent.click(screen.getByRole("button", { name: "New theme…" }));
  fireEvent.change(input("New theme's name"), { target: { value: "Dawn" } });
  const create = screen.getByRole("button", { name: "Create" }) as HTMLButtonElement;
  expect(create.disabled).toBe(true);
  expect(screen.getByText("The theme shown has not come from the service yet.")).toBeTruthy();
  // System naming a dark theme whose file is gone.
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.appearance = { ...settings.appearance, theme: "system", dark_theme: "gone" };
  act(() => apply({ type: "settings", settings }));
  act(() => apply(mockThemes().themes()));
  expect(select("Theme").textContent).toContain("System");
  expect(select("Dark theme").textContent).toContain("gone (missing)");
  expect(select("Light theme").textContent).toContain("Hive Light");
  // A hand-edited slot naming a theme of the other appearance is that theme, not missing.
  const other = structuredClone(settings);
  other.appearance.light_theme = "dusk";
  act(() => apply({ type: "settings", settings: other }));
  expect(select("Light theme").textContent).toContain("Dusk (dark)");
  expect(select("Light theme").textContent).not.toContain("missing");
});

test("System shows a Dark theme and a Light theme select, each of its appearance's themes", async () => {
  open();
  section("Appearance");
  expect(screen.queryByRole("combobox", { name: "Dark theme" })).toBeNull();
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Theme" }));
  fireEvent.click(screen.getByRole("option", { name: "System" }));
  await waitFor(() => expect(settings().appearance.theme).toBe("system"));
  const options = (name: string) => {
    fireEvent.mouseDown(screen.getByRole("combobox", { name }));
    const shown = screen.getAllByRole("option").map((o) => o.textContent);
    fireEvent.keyDown(screen.getByRole("combobox", { name }), { key: "Escape" });
    return shown;
  };
  expect(options("Dark theme")).toEqual([
    "One Dark",
    "Hive Dark",
    "Broken (dark, 1 problem)",
    "Dusk (dark)",
  ]);
  expect(options("Light theme")).toEqual(["One Light", "Hive Light", "Dawn (light)"]);
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Dark theme" }));
  fireEvent.click(screen.getByRole("option", { name: "Dusk (dark)" }));
  await waitFor(() => expect(settings().appearance.dark_theme).toBe("dusk"));
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Light theme" }));
  fireEvent.click(screen.getByRole("option", { name: "One Light" }));
  await waitFor(() => expect(settings().appearance.light_theme).toBe("one-light"));
  expect(settings().appearance.theme).toBe("system");
});

test("under a theme that is not Hive's own pair, one line says so; never a refusal (33.20, Q8)", () => {
  open();
  section("Appearance");
  const hint = /^Hive's own colors .* come with Hive Dark and Hive Light/;
  const shown = (theme: string) => {
    act(() => apply(mockThemes().theme({ ...DEFAULT_SETTINGS.appearance, theme })));
  };
  shown("hive-dark");
  expect(screen.queryByText(hint)).toBeNull();
  shown("one-light");
  expect(screen.getByText(hint).className).toBe("field-help");
  shown("hive-light");
  expect(screen.queryByText(hint)).toBeNull();
  // A theme of yours on One Dark gets it too, after its own hints.
  shown("dusk");
  const help = [...document.querySelectorAll(".field-help")].map((p) => p.textContent);
  const own = help.indexOf("dusk.json: colors.bgg is not a theme key");
  const identity = help.findIndex((t) => hint.test(t ?? ""));
  expect({ own: own >= 0, after: identity > own }).toEqual({ own: true, after: true });
});

test("the theme shown's problems, hints and contrast warnings show as text under the select", () => {
  open();
  section("Appearance");
  const dusk = { ...DEFAULT_SETTINGS.appearance, theme: "dusk" };
  act(() => apply(mockThemes().theme(dusk)));
  expect(screen.getByText("dusk.json: colors.bgg is not a theme key").className).toBe("field-help");
  const warnings = screen.getByText("3 contrast warnings");
  expect(warnings.tagName).toBe("SUMMARY");
  expect(screen.getByText("colors.text-3 on colors.panel: 1.59:1, needs 3:1")).toBeTruthy();
  // A translucent colour cannot be judged; one warning says so in the singular.
  const one = structuredClone(mockThemes().theme(dusk));
  if (one.type === "theme" && one.dark) {
    one.dark.warnings = [
      { text: "colors.text", background: "colors.hover", ratio: null, needs: 4.5 },
    ];
    one.dark.hints = [];
  }
  act(() => apply(one));
  expect(screen.getByText("1 contrast warning")).toBeTruthy();
  expect(screen.getByText("colors.text on colors.hover: translucent, needs 4.5:1")).toBeTruthy();
  // A theme that can't be used: its problem in red; the folder's own problems too.
  act(() => apply(mockThemes().theme({ ...dusk, theme: "broken" })));
  act(() => apply({ type: "themes", themes: listed(), problems: ["Solarized.json: bad name"] }));
  const problem = screen.getByText(/^Broken can't be used/);
  expect(problem.className).toBe("field-error");
  expect(screen.getByText("Solarized.json: bad name").className).toBe("field-error");
  expect(screen.queryByText(/contrast warning/)).toBeNull();
});

test("New theme… writes one extending the theme shown; Edit theme opens a file of yours", async () => {
  open();
  section("Appearance");
  const create = spyOn(transport, "createTheme");
  const openTheme = spyOn(transport, "openTheme");
  const folder = spyOn(transport, "openThemesFolder");
  // A built-in is not edited, only extended.
  expect(screen.queryByRole("button", { name: "Edit theme" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "New theme…" }));
  const name = input("New theme's name");
  const createButton = () => screen.getByRole("button", { name: "Create" }) as HTMLButtonElement;
  expect(createButton().disabled).toBe(true);
  // A name without a letter or digit from a to z says why Create is off.
  fireEvent.change(name, { target: { value: "Ü — ü!" } });
  expect(createButton().disabled).toBe(true);
  const why = "A theme's name needs a letter from a to z or a digit.";
  expect(screen.getByText(why).id).toBe(createButton().getAttribute("aria-describedby") ?? "");
  fireEvent.change(name, { target: { value: "  My Dusk!  " } });
  expect(screen.queryByText(why)).toBeNull();
  expect(createButton().getAttribute("aria-describedby")).toBeNull();
  fireEvent.click(createButton());
  // On a new install's Hive Dark (33.20).
  expect(create).toHaveBeenLastCalledWith("my-dusk", "My Dusk!", "hive-dark");
  expect(screen.queryByRole("textbox", { name: "New theme's name" })).toBeNull();
  // Its file is asked for and listed; the app shows nothing for the mock's path.
  await waitFor(() =>
    expect(listed().length).toBeLessThan(useHive.getState().themes.themes.length),
  );
  // Cancel and an empty name write nothing.
  fireEvent.click(screen.getByRole("button", { name: "New theme…" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("textbox", { name: "New theme's name" })).toBeNull();
  // A theme that can't be used is extended as its built-in.
  act(() => apply(mockThemes().theme({ ...DEFAULT_SETTINGS.appearance, theme: "broken" })));
  fireEvent.click(screen.getByRole("button", { name: "New theme…" }));
  fireEvent.change(input("New theme's name"), { target: { value: "Fixed" } });
  fireEvent.submit(input("New theme's name"));
  expect(create).toHaveBeenLastCalledWith("fixed", "Fixed", "one-dark");
  fireEvent.click(screen.getByRole("button", { name: "Edit theme" }));
  expect(openTheme).toHaveBeenLastCalledWith("broken");
  // A plugin's theme has no file of yours to edit (31.2c), only to extend.
  const plugin = { ...DEFAULT_SETTINGS.appearance, theme: "dusk-pack.dawn" };
  act(() => apply(mockThemes().theme(plugin)));
  expect(screen.queryByRole("button", { name: "Edit theme" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Open themes folder" }));
  expect(folder).toHaveBeenCalledTimes(1);
  for (const spy of [create, openTheme, folder]) spy.mockRestore();
});

test("a new theme's id is its name's letters and digits, lower case, joined by -", () => {
  expect(themeId("My Dusk")).toBe("my-dusk");
  expect(themeId("  Ünïcode — 2 ")).toBe("n-code-2");
  expect(themeId("!!!")).toBe("");
  expect(themeId(`${"a".repeat(63)} b`)).toBe("a".repeat(63));
  expect(themeId("a".repeat(70))).toHaveLength(64);
});

test("the diff colors are saved, Standard by default (28.6)", async () => {
  open();
  section("Appearance");
  expect(chosen("Diff colors")).toEqual(["Standard"]);
  choose("Diff colors", "Color-blind");
  await waitFor(() => expect(settings().appearance.diff_colors).toBe("color-blind"));
  // The theme is left alone.
  expect(settings().appearance.theme).toBe("hive-dark");
  choose("Diff colors", "Standard");
  await waitFor(() => expect(settings().appearance.diff_colors).toBe("standard"));
});

test("the service setting shows only where WSL or Windows is offered, and asks before switching (12.5.4)", () => {
  open();
  const service = () => screen.queryByRole("combobox", { name: "Service" });
  expect(service()).toBeNull();
  search("service");
  expect(screen.getByText("No setting matches.")).toBeTruthy();
  search("");
  act(() => apply({ type: "app_mode", mode: "wsl", wsl: true }));
  expect(service()?.textContent).toContain("WSL");
  const setMode = spyOn(transport, "setMode").mockResolvedValue();
  const pick = () => {
    fireEvent.mouseDown(service() as HTMLElement);
    fireEvent.click(screen.getByRole("option", { name: "Windows" }));
    return screen.getByRole("dialog", { name: "Run Hive on Windows?" });
  };
  fireEvent.click(within(pick()).getByText("Cancel"));
  expect(setMode).not.toHaveBeenCalled();
  expect(useHive.getState().modal).toBe("settings");
  fireEvent.click(within(pick()).getByText("Switch"));
  expect(setMode).toHaveBeenCalledWith("native");
  expect(useHive.getState().modal).toBe("settings");
  act(() => apply({ type: "app_mode", mode: "native", wsl: true }));
  expect(service()?.textContent).toContain("Windows");
  // Without WSL there is nothing to choose.
  act(() => apply({ type: "app_mode", mode: "native", wsl: false }));
  expect(service()).toBeNull();
  setMode.mockRestore();
});

test("the shell is a setting only when the service runs natively on Windows", async () => {
  open();
  expect(screen.queryByRole("group", { name: "Shell" })).toBeNull();
  search("shell");
  expect(screen.getByText("No setting matches.")).toBeTruthy();
  search("");
  act(() => apply({ type: "app_mode", mode: "native", wsl: false }));
  choose("Shell", "Git Bash");
  await waitFor(() => expect(settings().terminal.shell).toBe("git_bash"));
  // Back on WSL: gone again.
  act(() => apply({ type: "app_mode", mode: "wsl", wsl: true }));
  expect(screen.queryByRole("group", { name: "Shell" })).toBeNull();
});

test("keeping the Mac awake is a setting on a Mac only, which says the lid still sleeps it (17.17)", async () => {
  const label = "Keep the Mac awake while agents work";
  open();
  section("Agents");
  expect(screen.queryByLabelText(label)).toBeNull();
  cleanup();
  useHive.setState(initialState, true);
  const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15";
  Object.defineProperty(navigator, "userAgent", { value: mac, configurable: true });
  try {
    render(<App />);
    act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
    act(() => apply({ type: "settings", settings: DEFAULT_SETTINGS }));
    fireEvent.keyDown(document.body, { key: ",", metaKey: true });
    section("Agents");
    expect(input(label).checked).toBe(true);
    expect(labels().join()).toContain("closing the lid on battery still sleeps the Mac");
    fireEvent.click(input(label));
    await waitFor(() => expect(settings().agents.keep_awake).toBe(false));
  } finally {
    Reflect.deleteProperty(navigator, "userAgent");
  }
  expect(navigator.userAgent).not.toContain("Mac");
});

test("the archive script's help names the shell it runs in", () => {
  open();
  section("Projects");
  act(() => apply({ type: "projects", projects: [MOCK_REPOS[0]] }));
  const help = () => input("Archive script").closest(".field")?.textContent;
  expect(help()).toContain("Run by the service with sh -c in the worktree");
  act(() => apply({ type: "app_mode", mode: "native", wsl: false }));
  act(() =>
    apply({
      type: "settings",
      settings: { ...DEFAULT_SETTINGS, terminal: { ...DEFAULT_SETTINGS.terminal, shell: "cmd" } },
    }),
  );
  expect(help()).toContain("Run by the service in Command Prompt (the Shell setting;");
});

test("the projects' hint names PORT and what Vite needs for it (23.3)", () => {
  open();
  section("Projects");
  act(() => apply({ type: "projects", projects: [MOCK_REPOS[0]] }));
  const help = screen.getByRole("combobox", { name: "Project" }).closest(".field")?.textContent;
  expect(help).toContain("They also have that port as $PORT (unless your shell already sets one)");
  expect(help).toContain("Vite needs server.port: Number(process.env.PORT) in its config.");
});

test("the projects section edits each project's scripts", async () => {
  open();
  section("Projects");
  expect(screen.getByText("Add a project to give it scripts.")).toBeDefined();
  const [shop, api] = MOCK_REPOS;
  act(() => apply({ type: "projects", projects: [shop, api] }));
  expect(screen.getByRole("combobox", { name: "Project" }).textContent).toBe(shop.name);
  const scripts = () => settings().projects[shop.id]?.scripts;

  fireEvent.change(input("Setup script"), { target: { value: "bun install" } });
  await waitFor(() => expect(scripts()?.setup).toBe("bun install"));
  fireEvent.change(input("Archive script"), { target: { value: "make clean" } });
  await waitFor(() => expect(scripts()?.archive).toBe("make clean"));
  fireEvent.change(input("Setup script"), { target: { value: " " } });
  await waitFor(() => expect(scripts()?.setup).toBeNull());

  const add = screen.getByRole("button", { name: "Add" }) as HTMLButtonElement;
  expect(add.disabled).toBe(true);
  fireEvent.change(input("New run script name"), { target: { value: " dev " } });
  fireEvent.change(input("New run script command"), { target: { value: "bun dev" } });
  fireEvent.click(add);
  await waitFor(() => expect(scripts()?.run).toEqual([{ name: "dev", command: "bun dev" }]));
  expect(input("New run script name").value).toBe("");
  fireEvent.change(input("Command of dev"), { target: { value: "bun run dev" } });
  await waitFor(() => expect(scripts()?.run[0].command).toBe("bun run dev"));
  fireEvent.change(input("Name"), { target: { value: "serve " } });
  await waitFor(() => expect(scripts()?.run[0].name).toBe("serve"));
  fireEvent.click(screen.getByTitle("Remove serve"));
  await waitFor(() => expect(scripts()?.run).toEqual([]));
  expect(scripts()?.archive).toBe("make clean");

  // Another project has its own.
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Project" }));
  fireEvent.click(screen.getByRole("option", { name: api.name }));
  expect(input("Archive script").value).toBe("");
});

// 28.18: the Project select lists the projects grouped by space, the current space's first.
const NO_ENV = { git_name: null, git_email: null, gh_account: null, claude_account: null };
const space = (id: string, name: string, projects: string[]) => ({
  id,
  name,
  projects,
  env: NO_ENV,
});

test("the projects are grouped by space, the current one's first, a shared project in each", () => {
  const [shop, api, dotfiles] = MOCK_REPOS;
  const [work, backend, frontend] = MOCK_GROUP;
  const all = [shop, api, dotfiles, work, backend, frontend];
  const projects = Object.fromEntries(all.map((p) => [p.id, p]));
  const options = (...ps: typeof all) => ps.map((p) => ({ value: p.id, label: p.name }));
  // Until the spaces arrive: one flat list, in the service's order.
  expect(projectChoices({ projects, spaces: null, currentSpace: null })).toEqual(options(...all));
  expect(projectChoices({ projects: null, spaces: null, currentSpace: null })).toEqual([]);
  const spaces = [
    space("default", "Default", [shop.id, dotfiles.id]),
    space("job", "Job", [work.id, shop.id]),
    space("empty", "Empty", []),
  ];
  // The current space first; a group's repositories with it; an empty space has no group; a
  // project in no space last.
  expect(projectChoices({ projects, spaces, currentSpace: "job" })).toEqual([
    { group: "Job", options: options(shop, work, backend, frontend) },
    { group: "Default", options: options(shop, dotfiles) },
    { group: "No space", options: options(api) },
  ]);
  expect(projectChoices({ projects, spaces, currentSpace: "default" })[0]).toEqual({
    group: "Default",
    options: options(shop, dotfiles),
  });
});

test("Settings → Projects shows the groups; a shared project is the same pick in each", () => {
  open();
  const [shop, api, dotfiles] = MOCK_REPOS;
  act(() => apply({ type: "projects", projects: [shop, api, dotfiles] }));
  act(() =>
    apply({
      type: "spaces",
      spaces: [
        space("default", "Default", [api.id, shop.id]),
        space("job", "Job", [dotfiles.id, shop.id]),
      ],
      current: "job",
    }),
  );
  section("Projects");
  const select = screen.getByRole("combobox", { name: "Project" });
  // The current space's first project is the one shown.
  expect(select.textContent).toBe(shop.name);
  fireEvent.mouseDown(select);
  const groups = screen.getAllByRole("group");
  expect(groups.map((g) => g.firstElementChild?.textContent)).toEqual(["Job", "Default"]);
  expect(
    groups.map((g) =>
      within(g)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ),
  ).toEqual([
    [shop.name, dotfiles.name],
    [shop.name, api.name],
  ]);
  fireEvent.click(within(groups[1]).getByRole("option", { name: api.name }));
  expect(select.textContent).toBe(api.name);
  // The shared project picked in the other group is the same project, selected in both.
  fireEvent.mouseDown(select);
  fireEvent.click(within(screen.getAllByRole("group")[1]).getByRole("option", { name: shop.name }));
  expect(select.textContent).toBe(shop.name);
  fireEvent.mouseDown(select);
  expect(
    screen.getAllByRole("option", { name: shop.name }).map((o) => o.getAttribute("aria-selected")),
  ).toEqual(["true", "true"]);
});

test("a new account's folder example is a home folder of the platform (18.25)", () => {
  open();
  section("Accounts");
  newAccount();
  fireEvent.click(input("Use an existing folder"));
  expect(input("New account folder").placeholder).toBe("/home/you/.claude-work");
  asMac();
  section("Agents");
  section("Accounts");
  newAccount();
  fireEvent.click(input("Use an existing folder"));
  expect(input("New account folder").placeholder).toBe("/Users/you/.claude-work");
});

test("the GitHub accounts part lists each gh config folder's accounts, adds and removes one (24.13)", async () => {
  open();
  section("Accounts");
  const part = () => screen.getByRole("region", { name: "GitHub accounts" });
  const rows = () =>
    [...part().querySelectorAll(".account-row")].map((r) =>
      [...r.children].map((c) => c.textContent),
    );
  // gh's own config first, never removed.
  await waitFor(() =>
    expect(rows()).toEqual([["mock-personal, mock-work", "~/.config/gh", "", "", ""]]),
  );
  expect(within(part()).queryByTitle(/^Remove/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add a gh config folder" }));
  const folder = () => input("New gh config folder");
  expect(folder().placeholder).toBe("/home/you/.config/gh-work");
  const add = () => screen.getByRole("button", { name: "Add" }) as HTMLButtonElement;
  // Browsed from home, hidden folders included (22.2).
  await waitFor(() => expect(folder().value).toBe("/home/user/"));
  await waitFor(() => screen.getByRole("button", { name: ".config" }));
  fireEvent.click(screen.getByRole("button", { name: ".config" }));
  await waitFor(() => screen.getByRole("button", { name: "gh-work" }));
  fireEvent.click(screen.getByRole("button", { name: "gh-work" }));
  expect(folder().value).toBe("/home/user/.config/gh-work/");
  fireEvent.click(add());
  const dir = "/home/user/.config/gh-work";
  await waitFor(() => expect(settings().gh.config_dirs).toEqual([dir]));
  // Its accounts are listed.
  await waitFor(() => expect(rows()[1]).toEqual(["mock-gh-work", dir, "", "", ""]));
  expect(screen.queryByRole("form", { name: "Add a gh config folder" })).toBeNull();
  // Cancel adds nothing.
  fireEvent.click(screen.getByRole("button", { name: "Add a gh config folder" }));
  expect(add().disabled).toBe(false);
  fireEvent.change(folder(), { target: { value: " " } });
  expect(add().disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByLabelText("New gh config folder")).toBeNull();

  // A folder a space's account is in is not removed: the service says why.
  const account = { host: "github.com", login: "mock-gh-work", config_dir: dir };
  const env = { git_name: null, git_email: null, gh_account: account, claude_account: null };
  await transport.updateSpace("default", "Default", env);
  fireEvent.click(screen.getByTitle(`Remove ${dir}`));
  await waitFor(() =>
    expect(screen.getByRole("alert").textContent).toBe(
      `The GitHub account of the space Default is in ${dir}: choose another one for it first`,
    ),
  );
  expect(settings().gh.config_dirs).toEqual([dir]);
  await transport.updateSpace("default", "Default", { ...env, gh_account: null });
  fireEvent.click(screen.getByTitle(`Remove ${dir}`));
  await waitFor(() => expect(settings().gh.config_dirs).toEqual([]));
  expect(rows()).toHaveLength(1);

  // A folder gh lists no account in says so; its example is a home folder of macOS there.
  act(() =>
    apply({
      type: "gh_accounts",
      gh_config_dir: null,
      accounts: [],
      problem: "gh is not installed",
    }),
  );
  const badge = within(part()).getByText("Not logged in");
  expect(badge.getAttribute("title")).toBe("gh is not installed");
  expect(rows()[0]?.[0]).toBe("No account");
  asMac();
  section("Agents");
  section("Accounts");
  fireEvent.click(screen.getByRole("button", { name: "Add a gh config folder" }));
  expect(folder().placeholder).toBe("/Users/you/.config/gh-work");
});

test("sharing sessions between accounts is off by default and turns on (21.10)", async () => {
  open();
  section("Accounts");
  const share = input("Share sessions between accounts");
  expect(share.checked).toBe(false);
  expect(screen.getByTitle(/rewind checkpoints from before the move are lost/)).toBeDefined();
  fireEvent.click(share);
  await waitFor(() => expect(settings().claude.share_sessions).toBe(true));
});

test("the accounts section adds, renames, logs in to and removes Claude accounts (12.2)", async () => {
  open();
  section("Accounts");
  const accounts = () => settings().claude.accounts;
  expect(screen.getByTitle("~/.claude").textContent).toBe("~/.claude");
  // No worktree to open a terminal in: "Log in…" waits for one.
  const logIns = () => screen.getAllByRole("button", { name: "Log in…" }) as HTMLButtonElement[];
  expect(logIns()[0]?.disabled).toBe(true);
  // The form opens from "New account" (22.6), its name field focused; Cancel closes it,
  // adding nothing.
  expect(screen.queryByLabelText("New account name")).toBeNull();
  newAccount();
  expect(screen.queryByRole("button", { name: "New account" })).toBeNull();
  expect(document.activeElement).toBe(input("New account name"));
  fireEvent.change(input("New account name"), { target: { value: "Dropped" } });
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByLabelText("New account name")).toBeNull();
  expect(accounts()).toEqual([]);
  newAccount();
  const add = screen.getByRole("button", { name: "Add" }) as HTMLButtonElement;
  expect(input("New account name").value).toBe("");
  expect(add.disabled).toBe(true);
  fireEvent.click(input("Use an existing folder"));
  fireEvent.change(input("New account name"), { target: { value: " Work " } });
  expect(add.disabled).toBe(true);
  // A clicked folder ends with `/`: the service keeps it without (22.2).
  fireEvent.change(input("New account folder"), { target: { value: " /w/ " } });
  fireEvent.click(add);
  await waitFor(() => expect(accounts()).toEqual([{ name: "Work", config_dir: "/w" }]));
  // Added, the form closes and the button is back.
  expect(screen.queryByLabelText("New account name")).toBeNull();
  expect(screen.getByRole("button", { name: "New account" })).toBeDefined();
  // One row per account in the same columns: name, folder (the whole path as its tooltip),
  // status, "Log in…", remove; the default row's remove slot is empty.
  const rows = [...claudeRows()].map((row) =>
    [...row.children].map((cell) => cell.getAttribute("aria-label") ?? cell.textContent),
  );
  expect(rows).toEqual([
    ["Name of the default account", "~/.claude", "", "Log in…", ""],
    // The mock: an added account never logged in.
    ["Name of /w", "/w", "Not logged in", "Log in…", ""],
  ]);
  const cells = claudeRows()[1]?.children;
  expect(cells?.[1]?.getAttribute("title")).toBe("/w");
  expect(cells?.[4]?.getAttribute("title")).toBe("Remove Work");
  expect(claudeRows()[0]?.children[4]?.tagName).toBe("SPAN");
  fireEvent.change(input("Name of /w"), { target: { value: "Job " } });
  await waitFor(() => expect(accounts()[0]?.name).toBe("Job"));

  // With a worktree selected, "Log in…" runs claude there as the account and closes the settings.
  const [shop] = MOCK_REPOS;
  act(() => {
    apply({ type: "projects", projects: [shop] });
    useHive.setState({ selection: shop.id });
  });
  const opened = spyOn(transport, "openTerminal").mockResolvedValue(9);
  const typed = spyOn(transport, "writeTerminal").mockResolvedValue();
  expect(logIns()[1]?.title).toBe("A terminal running claude as Job: type /login there");
  fireEvent.click(logIns()[1] as HTMLButtonElement);
  await waitFor(() => expect(typed).toHaveBeenCalledWith(9, "claude\r"));
  expect(opened.mock.calls[0]?.[0]).toBe(shop.path);
  expect(opened.mock.calls[0]?.[4]).toEqual({ config_dir: "/w" });
  expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
  opened.mockRestore();
  typed.mockRestore();

  // Removed, its folder stays on disk.
  fireEvent.keyDown(document.body, { key: ",", ctrlKey: !isMac(), metaKey: isMac() });
  section("Accounts");
  fireEvent.click(screen.getByTitle("Remove Job"));
  await waitFor(() => expect(accounts()).toEqual([]));
});

test("the new account's folder is browsed from home, hidden folders included (22.2)", async () => {
  open();
  section("Accounts");
  newAccount();
  // Hive makes the folder unless an existing one is chosen (22.3).
  expect(screen.queryByLabelText("New account folder")).toBeNull();
  fireEvent.click(input("Use an existing folder"));
  const folder = () => input("New account folder");
  const folders = () =>
    [...screen.getByRole("list", { name: "Folders" }).querySelectorAll("li")].map(
      (li) => li.textContent,
    );
  await waitFor(() => expect(folder().value).toBe("/home/user/"));
  await waitFor(() => expect(folders()).toContain(".claude-work"));
  expect(screen.queryByText(/A Claude config folder/)).toBeNull();
  // A click enters a folder; the service says it is a Claude config folder.
  fireEvent.click(screen.getByRole("button", { name: ".claude-work" }));
  expect(folder().value).toBe(`${MOCK_CLAUDE_DIR}/`);
  await waitFor(() =>
    expect(screen.getByText(/A Claude config folder/).getAttribute("role")).toBe("status"),
  );
  // ↑ goes up, and a typed path still works.
  fireEvent.click(screen.getByTitle("Up a level"));
  expect(folder().value).toBe("/home/user/");
  fireEvent.change(folder(), { target: { value: "/home/user/.config/gh-work" } });
  fireEvent.change(input("New account name"), { target: { value: "Work" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() =>
    expect(settings().claude.accounts).toEqual([
      { name: "Work", config_dir: "/home/user/.config/gh-work" },
    ]),
  );
});

test("a new account named only gets a folder Hive makes, then is offered its log in (22.3)", async () => {
  open();
  section("Accounts");
  const accounts = () => settings().claude.accounts;
  newAccount();
  expect(screen.getByText(/Hive makes its folder/)).toBeDefined();
  const created = spyOn(transport, "createAccount");
  fireEvent.change(input("New account name"), { target: { value: " Work 2 " } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  const config_dir = `${MOCK_ACCOUNTS_DIR}/work-2`;
  await waitFor(() =>
    expect(accounts()).toEqual([{ name: "Work 2", config_dir, hive_folder: true }]),
  );
  expect(created).toHaveBeenCalledWith("Work 2");
  created.mockRestore();
  expect(screen.queryByLabelText("New account name")).toBeNull();
  expect(screen.getByTitle(config_dir)).toBeDefined();
  const offer = screen.getByText(/Work 2 is made: log in to it/);
  expect(offer.getAttribute("role")).toBe("status");
  // Only said: its row has the "Log in…" (22.6).
  expect(within(offer).queryByRole("button")).toBeNull();
  expect(screen.getAllByRole("button", { name: "Log in…" })).toHaveLength(2);
  // A taken name is refused: nothing made, nothing offered for it, the reason shown.
  newAccount();
  fireEvent.change(input("New account name"), { target: { value: "Default" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => expect(settings().claude.accounts).toHaveLength(1));
  await waitFor(() =>
    expect(useHive.getState().settingsError).toBe("Another account is named Default"),
  );
  expect(screen.queryByText(/is made: log in to it/)).toBeNull();
});

test("removing an account Hive made asks whether to delete its folder too (22.3)", async () => {
  open();
  section("Accounts");
  const accounts = () => settings().claude.accounts;
  for (const value of ["Work", "Kept"]) {
    newAccount();
    fireEvent.change(input("New account name"), { target: { value } });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => expect(screen.queryByTitle(`Remove ${value}`)).not.toBeNull());
  }
  const removed = spyOn(transport, "removeAccount");
  // It asks first, saying to log out: cancelled, nothing changes.
  fireEvent.click(screen.getByTitle("Remove Work"));
  const ask = () => screen.getByRole("group", { name: "Remove Work" });
  expect(within(ask()).getByText(/\/logout/)).toBeDefined();
  expect(within(ask()).getByText(/Keychain/)).toBeDefined();
  fireEvent.click(within(ask()).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("group", { name: "Remove Work" })).toBeNull();
  expect(removed).not.toHaveBeenCalled();
  // Removed with its folder.
  fireEvent.click(screen.getByTitle("Remove Work"));
  fireEvent.click(within(ask()).getByLabelText("Also delete its folder"));
  fireEvent.click(within(ask()).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(accounts().map((a) => a.name)).toEqual(["Kept"]));
  expect(removed).toHaveBeenCalledWith(`${MOCK_ACCOUNTS_DIR}/work`, true);
  // Removed, its folder kept: the box starts unticked each time.
  fireEvent.click(screen.getByTitle("Remove Kept"));
  const keep = screen.getByRole("group", { name: "Remove Kept" });
  expect((within(keep).getByLabelText("Also delete its folder") as HTMLInputElement).checked).toBe(
    false,
  );
  fireEvent.click(within(keep).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(accounts()).toEqual([]));
  expect(removed).toHaveBeenLastCalledWith(`${MOCK_ACCOUNTS_DIR}/kept`, false);
  removed.mockRestore();
});

test("a save queued behind an account request builds on its answer (22.3)", async () => {
  open();
  section("Accounts");
  const sent = spyOn(transport, "setSettings");
  newAccount();
  fireEvent.change(input("New account name"), { target: { value: "Work" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  // Sent while the account is being made: it waits, and keeps the new account.
  fireEvent.click(input("Share sessions between accounts"));
  await waitFor(() => expect(sent).toHaveBeenCalledTimes(1));
  const saved = sent.mock.calls[0]?.[0];
  expect(saved?.claude.share_sessions).toBe(true);
  expect(saved?.claude.accounts.map((a) => a.name)).toEqual(["Work"]);
  sent.mockRestore();
  await waitFor(() => expect(useHive.getState().settingsPending).toBe(false));
});

test("the default account is renamed in place, and emptied it is Default again (21.4)", async () => {
  open();
  section("Accounts");
  const name = () => input("Name of the default account");
  // Not renamed: an empty field showing "Default" as its placeholder (22.4).
  expect(name().value).toBe("");
  expect(name().placeholder).toBe("Default");
  fireEvent.change(name(), { target: { value: " Personal " } });
  await waitFor(() => expect(settings().claude.default_name).toBe("Personal"));
  expect(name().value).toBe("Personal");
  const [shop] = MOCK_REPOS;
  act(() => {
    apply({ type: "projects", projects: [shop] });
    useHive.setState({ selection: shop.id });
  });
  const logIn = screen.getAllByRole("button", { name: "Log in…" })[0] as HTMLButtonElement;
  expect(logIn.title).toBe("A terminal running claude as Personal: type /login there");
  // The service reads an empty name as "Default", shown as the empty field.
  fireEvent.change(name(), { target: { value: " " } });
  await waitFor(() => expect(settings().claude.default_name).toBe("Default"));
  expect(name().value).toBe("");
  expect(logIn.title).toBe("A terminal running claude as Default: type /login there");
});

test("an emptied default account name stays empty while a new one is typed (22.4)", async () => {
  const claude = {
    accounts: [{ name: "Work", config_dir: "/w" }],
    default_name: "Personal",
    share_sessions: false,
    share_instructions: true,
  };
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude });
  open();
  const env = {
    git_name: null,
    git_email: null,
    gh_account: null,
    claude_account: null,
  };
  act(() => {
    apply({ type: "settings", settings: { ...DEFAULT_SETTINGS, claude } });
    apply({ type: "spaces", spaces: [{ id: "d", name: "D", projects: [], env }], current: "d" });
  });
  section("Accounts");
  const name = () => input("Name of the default account");
  // The status bar's name of the space's account (22.5).
  const select = () => document.querySelector(".space-account") as HTMLElement;
  expect(name().value).toBe("Personal");
  // Emptied and saved: the mock settles it to "Default", the field keeps its empty text.
  name().focus();
  fireEvent.change(name(), { target: { value: "" } });
  await waitFor(() => expect(settings().claude.default_name).toBe("Default"));
  expect(name().value).toBe("");
  expect(name().placeholder).toBe("Default");
  expect(select().textContent).toBe("Default");
  // Typed key by key, each pause saved and settled: no key is lost.
  for (const text of ["W", "Wo", "Wor"]) {
    fireEvent.change(name(), { target: { value: text } });
    await waitFor(() => expect(settings().claude.default_name).toBe(text));
    expect(name().value).toBe(text);
  }
  // A late answer (an earlier save's) while typing does not overwrite the draft.
  fireEvent.change(name(), { target: { value: "Work2" } });
  const late = { ...DEFAULT_SETTINGS, claude: { ...claude, default_name: "Wo" } };
  act(() => apply({ type: "settings", settings: late }));
  expect(name().value).toBe("Work2");
  // Unfocused, the field follows the service again; "Default" shows as the empty field.
  name().blur();
  await waitFor(() => expect(settings().claude.default_name).toBe("Work2"));
  act(() =>
    apply({
      type: "settings",
      settings: { ...DEFAULT_SETTINGS, claude: { ...claude, default_name: "Default" } },
    }),
  );
  expect(name().value).toBe("");
  // Typing "Default" itself saves nothing new.
  const set = spyOn(transport, "setSettings");
  fireEvent.change(name(), { target: { value: "Default" } });
  await new Promise((resolve) => setTimeout(resolve, 450));
  expect(set).not.toHaveBeenCalled();
  set.mockRestore();
});

test("the accounts section marks an account that never logged in (21.6)", async () => {
  const ask = spyOn(transport, "listClaudeLogins");
  const claude = {
    accounts: [{ name: "Work", config_dir: "/w" }],
    default_name: "Default",
    share_sessions: false,
    share_instructions: true,
  };
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude });
  open();
  act(() => apply({ type: "settings", settings: { ...DEFAULT_SETTINGS, claude } }));
  const asked = ask.mock.calls.length;
  section("Accounts");
  // Asked again as the section opens: a `/login` may have finished in a Hive terminal.
  expect(ask.mock.calls.length).toBe(asked + 1);
  // The mock: the default account logged in, Work not.
  const marks = () => [...claudeRows()].map((row) => row.textContent);
  await waitFor(() => expect(marks()[1]).toContain("Not logged in"));
  expect(marks()[0]).not.toContain("Not logged in");
  // A badge in its own column, right before the row's "Log in…" (22.6).
  const mark = screen.getByText("Not logged in");
  expect(mark.className).toBe("tab-badge warn");
  expect(mark.parentElement?.nextElementSibling?.textContent).toBe("Log in…");
  ask.mockRestore();
});

test("a run script keeps its fields and the focus while renamed; a late edit finds its row", async () => {
  open();
  section("Projects");
  const [shop] = MOCK_REPOS;
  act(() => apply({ type: "projects", projects: [shop] }));
  const run = () => settings().projects[shop.id]?.scripts.run;
  const add = (name: string, command: string) => {
    fireEvent.change(input("New run script name"), { target: { value: name } });
    fireEvent.change(input("New run script command"), { target: { value: command } });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
  };
  add("dev", "bun dev");
  add("test", "bun test");
  await waitFor(() => expect(run()?.map((r) => r.name)).toEqual(["dev", "test"]));

  // Renaming saves once typing pauses: the same field stays, focused.
  const [name] = screen.getAllByLabelText("Name") as HTMLInputElement[];
  name.focus();
  fireEvent.change(name, { target: { value: "serve" } });
  await waitFor(() => expect(run()?.[0]?.name).toBe("serve"));
  expect(document.activeElement).toBe(name);
  expect(name.isConnected).toBe(true);

  // A command typed in the second row, then the first removed before it is saved: the edit
  // still lands on its own row.
  fireEvent.change(input("Command of test"), { target: { value: "bun test --watch" } });
  fireEvent.click(screen.getByTitle("Remove serve"));
  await waitFor(() => expect(run()).toEqual([{ name: "test", command: "bun test --watch" }]));

  // A list stored from elsewhere shows as it is.
  const stored = structuredClone(settings());
  stored.projects[shop.id] = {
    scripts: { setup: null, run: [{ name: "lint", command: "x" }], archive: null },
  };
  act(() => apply({ type: "settings", settings: stored }));
  expect(input("Command of lint").value).toBe("x");
});

test("a save made before the last one is answered builds on it: both land", async () => {
  open();
  const set = spyOn(transport, "setSettings");
  fireEvent.click(screen.getByLabelText("Copy on select"));
  fireEvent.click(screen.getByLabelText("Blinking cursor"));
  // The second waits for the answer to the first.
  expect(set).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(set).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(useHive.getState().settingsPending).toBe(false));
  expect(settings().terminal.copy_on_select).toBe(true);
  expect(settings().terminal.cursor_blink).toBe(true);
  set.mockRestore();
});

test("the service's refusal shows inline, and the typed text stays", async () => {
  open();
  fireEvent.change(input("Font size"), { target: { value: "99" } });
  act(() =>
    apply({ type: "settings_failed", message: "terminal.font_size must be between 8 and 32" }),
  );
  expect(screen.getByRole("alert").textContent).toBe("terminal.font_size must be between 8 and 32");
  expect(input("Font size").value).toBe("99");
});

test("the search lists every matching field across sections", () => {
  open();
  search("cursor");
  expect(labels()).toEqual(["Cursor style", "Blinking cursor"]);
  expect(screen.getByRole("button", { name: "Terminal" }).getAttribute("aria-current")).toBeNull();
  expect(keys()).toEqual(["terminal.cursor_style", "terminal.cursor_blink"]);
  search("BRANCH");
  expect(labels()).toEqual(["Default base branchEmpty: the project's current branch."]);
  search("nothing like it");
  expect(screen.getByText("No setting matches.")).toBeTruthy();
  // Picking a section clears the search.
  section("Agents");
  expect(screen.getByRole<HTMLInputElement>("searchbox").value).toBe("");
  // The four agents' settings.
  expect(labels()).toHaveLength(4);
});

test("a wrong alert rule is told in the Agents section, not in the keymap's (37.9)", () => {
  open();
  const wrong = structuredClone(DEFAULT_SETTINGS);
  wrong.agents.alert_rules = [{ name: "", when: "stuck" }];
  const problems = ["keymap: Hive has no command", "agents.alert_rules[0]: needs a `name`"];
  act(() => apply({ type: "settings", settings: wrong, problems }));
  section("Keyboard");
  const warnings = () =>
    [...document.querySelectorAll(".settings-body .field-warning")].map((w) => w.textContent);
  expect(warnings()).toEqual(["keymap: Hive has no command"]);
  section("Agents");
  expect(warnings()).toEqual(["Skipped: needs a `name`"]);
  expect(screen.getByRole("group", { name: "Alert rules" })).toBeTruthy();
});

const fixedRows = () =>
  [...document.querySelectorAll(".settings-keys tr")].map((r) => r.textContent);
const keyRow = (label: string) =>
  [...document.querySelectorAll<HTMLElement>(".keymap-row")].find(
    (r) => r.querySelector(".keymap-label")?.textContent === label,
  ) as HTMLElement;
const chips = (label: string) =>
  [...keyRow(label).querySelectorAll(".keymap-chord kbd")].map((k) => k.textContent);
const keymap = () => settings().keymap as Record<string, unknown>;
/** The note under a row: a refusal, a conflict or a terminal key. */
const note = () => document.querySelector(".keymap [role=status]");
/** Records `keys` as a new chord of the command `label`. */
function record(label: string, keys: Partial<KeyboardEvent>) {
  fireEvent.click(screen.getByRole("button", { name: `Add a shortcut to ${label}` }));
  const field = screen.getByRole("textbox", { name: `New shortcut for ${label}` });
  expect(document.activeElement).toBe(field);
  return fireEvent.keyDown(field, keys);
}

test("Keyboard lists every command with its chords, then the fixed keys", () => {
  open();
  section("Keyboard");
  const rows = document.querySelectorAll(".keymap-row");
  expect(rows).toHaveLength(COMMANDS.length);
  expect(chips("Command palette")).toEqual(["Ctrl+Shift+P"]);
  expect(chips("Go to the next pending agent")).toEqual(["F8"]);
  expect(chips("Go back to where you were before visiting agents")).toEqual(["Ctrl+Shift+R"]);
  expect(chips("Keyboard shortcuts")).toEqual(["Ctrl+Shift+/"]);
  // macOS' own commands exist here too, with no default.
  expect(chips("Close the tab")).toEqual([]);
  expect(keyRow("Close the tab").textContent).toContain("No shortcut");
  expect(fixedRows()).toContain("Copy in the terminalCtrl+Shift+C");
  expect(fixedRows()).toContain("Paste in the terminalCtrl+Shift+V");
  expect(fixedRows()).not.toContain("Clear the terminal⌘K");
  // Nothing changed: no reset.
  expect(screen.queryByRole("button", { name: "Reset all" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Reset Command palette" })).toBeNull();
});

test("on macOS the chords are named with ⌘, with the terminal's own fixed keys", () => {
  asMac();
  open();
  section("Keyboard");
  expect(chips("Command palette")).toEqual(["⇧⌘P"]);
  expect(chips("Go to the next pending agent")).toEqual(["⇧⌘J", "F8"]);
  expect(chips("Go back to where you were before visiting agents")).toEqual(["⇧⌘R"]);
  expect(chips("New worktree")).toEqual(["⌘N", "⇧⌘N"]);
  expect(chips("Show the previous tab")).toEqual(["⌃⇧Tab", "⇧⌘["]);
  expect(chips("Make the terminal font smaller")).toEqual(["⌘-"]);
  expect(chips("New terminal in this worktree")).toEqual(["⌘T"]);
  expect(chips("Close the tab")).toEqual(["⌘W"]);
  expect(chips("Show tab 9")).toEqual(["⌘9"]);
  expect(chips("Show the next tab")).toEqual(["⌃Tab", "⇧⌘]"]);
  expect(chips("Keyboard shortcuts")).toEqual(["⌘/"]);
  expect(document.querySelectorAll(".keymap-row")).toHaveLength(COMMANDS.length);
  expect(fixedRows()).toEqual([
    "Copy in the terminal⌘C",
    "Paste in the terminal⌘V",
    "Clear the terminal⌘K",
    "Jump to the previous prompt⌘↑",
    "Jump to the next prompt⌘↓",
    "Go to the start of the line⌘←",
    "Go to the end of the line⌘→",
    "Delete to the start of the line⌘⌫",
    "Scroll a page upfn↑",
    "Scroll a page downfn↓",
    "Scroll to the topfn←",
    "Scroll to the bottomfn→",
    "Move in the tree, lists and menus↑ ↓",
    "Collapse or expand in the tree← →",
    "Select or run↩",
    "Close a dialog, a menu or a searchesc",
    "Move a focused agent in its list⌥↑ ⌥↓",
    "Save the file in the editor⌘S",
  ]);
});

test("the search filters the commands by label, id or chord", () => {
  open();
  section("Keyboard");
  const filter = (value: string) =>
    fireEvent.change(screen.getByRole("searchbox", { name: "Search shortcuts" }), {
      target: { value },
    });
  const shown = () =>
    [...document.querySelectorAll(".keymap-label")].map((l) => l.textContent as string);
  filter("ctrl shift p");
  expect(shown()).toEqual(["Command palette"]);
  filter("toggle-panel");
  expect(shown()).toEqual(["Show or hide the side panel's view"]);
  filter("COMMENT");
  expect(shown()).toEqual(["Comment on the selected lines"]);
  filter("nothing like it");
  expect(shown()).toEqual([]);
  expect(screen.getByText("No command matches.")).toBeTruthy();
});

test("the settings' search finds the Keyboard section by its name, or the commands it names", () => {
  open();
  search("shortcut");
  expect(document.querySelectorAll(".keymap-row")).toHaveLength(COMMANDS.length);
  // Only the commands: no search of its own, no fixed keys.
  expect(screen.queryByRole("searchbox", { name: "Search shortcuts" })).toBeNull();
  expect(fixedRows()).toEqual([]);
  search("keyboard");
  expect(screen.queryByText("No setting matches.")).toBeNull();
  // A command by its label or its chord: only those.
  const shown = () =>
    [...document.querySelectorAll(".keymap-label")].map((l) => l.textContent as string);
  search("palette");
  expect(shown()).toEqual(["Command palette"]);
  search("ctrl shift o");
  expect(shown()).toEqual(["Add project"]);
  // A field and no command: the field alone.
  search("cursor");
  expect(shown()).toEqual([]);
  expect(labels()).toEqual(["Cursor style", "Blinking cursor"]);
});

test("a recorded chord is added, saved as a change, and its terminal key named", async () => {
  open();
  section("Keyboard");
  // A lone modifier is no chord yet.
  record("Command palette", { key: "Control", code: "ControlLeft", ctrlKey: true });
  expect(screen.getByRole("textbox", { name: "New shortcut for Command palette" })).toBeTruthy();
  // Ctrl+Alt+K (on Windows, where a Ctrl+Alt character would be AltGr's).
  const field = screen.getByRole("textbox", { name: "New shortcut for Command palette" });
  expect(fireEvent.keyDown(field, { key: "k", code: "KeyK", ctrlKey: true, altKey: true })).toBe(
    false,
  );
  await waitFor(() => expect(keymap().palette).toEqual(["Ctrl+Shift+P", "Ctrl+Alt+K"]));
  expect(chips("Command palette")).toEqual(["Ctrl+Shift+P", "Ctrl+Alt+K"]);
  expect(note()?.textContent).toBe("Ctrl+Alt+K no longer reaches the terminal");
  expect(screen.getByRole("button", { name: "Reset all" })).toBeTruthy();
  // The same chord again changes nothing.
  record("Command palette", { key: "k", code: "KeyK", ctrlKey: true, altKey: true });
  expect(note()).toBeNull();
  // Reset brings the default back, and drops the entry.
  fireEvent.click(screen.getByRole("button", { name: "Reset Command palette" }));
  await waitFor(() => expect(keymap()).toEqual({}));
  expect(chips("Command palette")).toEqual(["Ctrl+Shift+P"]);
});

test("a plugin in use's commands are listed with no shortcut, and bound as <plugin>.<id> (31.2d)", async () => {
  const restart = { id: "restart", label: "Restart container" };
  const plugins = [
    pluginInfo("docker", "Docker", [restart]),
    pluginInfo("off", "Off", [restart], { enabled: false }),
  ];
  open();
  act(() => apply({ type: "plugins", plugins }));
  section("Keyboard");
  // After the app's commands, none of the plugin switched off.
  const rows = [...document.querySelectorAll(".keymap-label")].map((l) => l.textContent);
  expect(rows).toHaveLength(COMMANDS.length + 1);
  expect(rows.at(-1)).toBe("Docker: Restart container");
  expect(chips("Docker: Restart container")).toEqual([]);
  expect(keyRow("Docker: Restart container").textContent).toContain("No shortcut");
  record("Docker: Restart container", { key: "r", code: "KeyR", ctrlKey: true, altKey: true });
  await waitFor(() => expect(keymap()).toEqual({ "docker.restart": "Ctrl+Alt+R" }));
  expect(chips("Docker: Restart container")).toEqual(["Ctrl+Alt+R"]);
  // Found by its id too; Reset gives back no shortcut.
  fireEvent.change(screen.getByRole("searchbox", { name: "Search shortcuts" }), {
    target: { value: "docker.restart" },
  });
  expect([...document.querySelectorAll(".keymap-label")].map((l) => l.textContent)).toEqual([
    "Docker: Restart container",
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Reset Docker: Restart container" }));
  await waitFor(() => expect(keymap()).toEqual({}));
});

test("the settings' search finds a plugin's command (31.2d)", () => {
  open();
  act(() =>
    apply({
      type: "plugins",
      plugins: [pluginInfo("docker", "Docker", [{ id: "ps", label: "List containers" }])],
    }),
  );
  search("list containers");
  expect([...document.querySelectorAll(".keymap-label")].map((l) => l.textContent)).toEqual([
    "Docker: List containers",
  ]);
});

test("a function key needs no modifier and says nothing of the terminal", async () => {
  open();
  section("Keyboard");
  record("Close the tab", { key: "F4", code: "F4" });
  await waitFor(() => expect(keymap()["close-tab"]).toBe("F4"));
  expect(note()).toBeNull();
});

test("a chord with no modifier or a fixed key is refused, and Esc or a click away cancels", () => {
  open();
  section("Keyboard");
  record("Comment on the selected lines", { key: "m", code: "KeyM" });
  expect(note()?.textContent).toBe("M would take the key from the terminal: add Ctrl or Alt");
  record("Comment on the selected lines", {
    key: "C",
    code: "KeyC",
    ctrlKey: true,
    shiftKey: true,
  });
  expect(note()?.textContent).toBe("Ctrl+Shift+C is the terminal's Copy and stays fixed");
  // Esc ends the recording, not the dialog.
  const dialog = screen.getByRole("dialog", { name: "Settings" }) as HTMLDialogElement;
  record("Comment on the selected lines", { key: "Escape", code: "Escape" });
  expect(screen.queryByRole("textbox", { name: /^New shortcut/ })).toBeNull();
  expect(dialog.open).toBe(true);
  fireEvent.click(
    screen.getByRole("button", { name: "Add a shortcut to Comment on the selected lines" }),
  );
  fireEvent.blur(screen.getByRole("textbox", { name: /^New shortcut/ }));
  expect(screen.queryByRole("textbox", { name: /^New shortcut/ })).toBeNull();
  expect(keymap()).toEqual({});
});

test("an AltGr character (Windows) is not recorded as Ctrl+Alt+key", async () => {
  open();
  section("Keyboard");
  record("Command palette", { key: "@", code: "KeyQ", ctrlKey: true, altKey: true });
  expect(note()?.textContent).toBe("@ is a character AltGr types, not a shortcut");
  expect(keymap()).toEqual({});
  // Ctrl+Alt+Q itself is.
  record("Command palette", { key: "q", code: "KeyQ", ctrlKey: true, altKey: true });
  await waitFor(() => expect(keymap().palette).toEqual(["Ctrl+Shift+P", "Ctrl+Alt+Q"]));
});

test("a chord another command has asks: keep both, or take it", async () => {
  open();
  section("Keyboard");
  const keys = { key: "M", code: "KeyM", ctrlKey: true, shiftKey: true };
  record("Command palette", keys);
  // Kept with a default, the user's chord runs (D1).
  expect(note()?.textContent).toContain(
    "Ctrl+Shift+M is also the shortcut of Comment on the selected lines; with both, Command palette runs",
  );
  expect(keymap()).toEqual({});
  fireEvent.click(screen.getByRole("button", { name: "Keep both" }));
  await waitFor(() => expect(keymap().palette).toEqual(["Ctrl+Shift+P", "Ctrl+Shift+M"]));
  // Both rows say so; the user's chord runs.
  expect(keyRow("Command palette").querySelector(".field-warning")?.textContent).toBe(
    "Ctrl+Shift+M is also the shortcut of Comment on the selected lines; this one runs",
  );
  expect(keyRow("Comment on the selected lines").querySelector(".field-warning")?.textContent).toBe(
    "Ctrl+Shift+M runs Command palette",
  );
  fireEvent.click(screen.getByRole("button", { name: "Reset Command palette" }));
  await waitFor(() => expect(keymap()).toEqual({}));
  record("Command palette", keys);
  fireEvent.click(screen.getByRole("button", { name: "Take it" }));
  await waitFor(() =>
    expect(keymap()).toEqual({ palette: ["Ctrl+Shift+P", "Ctrl+Shift+M"], comment: [] }),
  );
  expect(keyRow("Comment on the selected lines").textContent).toContain("No shortcut");
  expect(document.querySelector(".keymap .field-warning")).toBeNull();
  // Two of the user's on one chord: the command first in the table runs, and the note says so.
  record("Comment on the selected lines", { key: "p", code: "KeyP", ctrlKey: true, altKey: true });
  await waitFor(() => expect(keymap().comment).toBe("Ctrl+Alt+P"));
  record("Command palette", { key: "p", code: "KeyP", ctrlKey: true, altKey: true });
  expect(note()?.textContent).toContain("; with both, Command palette runs");
  record("Show the next tab", { key: "p", code: "KeyP", ctrlKey: true, altKey: true });
  expect(note()?.textContent).toContain(
    "is also the shortcut of Comment on the selected lines; with both, Comment on the selected lines runs",
  );
});

test("a chord is removed with its ×, and Reset all asks first", async () => {
  open();
  section("Keyboard");
  fireEvent.click(screen.getByRole("button", { name: "Remove Ctrl+Shift+P from Command palette" }));
  await waitFor(() => expect(keymap()).toEqual({ palette: [] }));
  expect(keyRow("Command palette").textContent).toContain("No shortcut");
  fireEvent.click(screen.getByRole("button", { name: "Reset all" }));
  // Hive's own question (8.20), never `confirm`.
  expect(useHive.getState().question).toMatchObject({
    title: "Reset every shortcut?",
    action: "Reset all",
  });
  act(() => useHive.getState().question?.run());
  await waitFor(() => expect(keymap()).toEqual({}));
});

test("the service's problems show at the top with the settings file", () => {
  open();
  section("Keyboard");
  expect(screen.queryByRole("region", { name: "Problems in the settings file" })).toBeNull();
  const problem = 'keymap: Hive has no command "palete"';
  // The same line twice (two hand-typed copies): both shown.
  act(() => apply({ type: "settings", settings: DEFAULT_SETTINGS, problems: [problem, problem] }));
  const problems = screen.getByRole("region", { name: "Problems in the settings file" });
  expect(problems.textContent).toContain(problem);
  expect(problems.querySelectorAll(".field-warning")).toHaveLength(2);
  const open_ = spyOn(transport, "openSettingsFile");
  fireEvent.click(within(problems).getByRole("button", { name: "Open settings file" }));
  expect(open_).toHaveBeenCalled();
  open_.mockRestore();
});

test("Option as Meta is a macOS setting, off by default, per Option key", async () => {
  open();
  expect(screen.queryByRole("group", { name: "Option as Meta" })).toBeNull();
  cleanup();
  asMac();
  open();
  expect(chosen("Option as Meta")).toEqual(["Off"]);
  choose("Option as Meta", "Left Option");
  await waitFor(() => expect(settings().terminal.option_as_meta).toBe("left"));
  expect(chosen("Option as Meta")).toEqual(["Left Option"]);
});

test("Screen reader is off by default and turns on", async () => {
  open();
  expect(input("Screen reader").checked).toBe(false);
  fireEvent.click(input("Screen reader"));
  await waitFor(() => expect(settings().terminal.screen_reader).toBe(true));
  expect(input("Screen reader").checked).toBe(true);
});

test("about shows both versions, the service's diagnostics and terminals without hooks", async () => {
  open();
  const ask = spyOn(transport, "getDiagnostics");
  act(() => {
    apply({ type: "terminal_opened", channel: 3, worktree: null, account: "Default" });
    apply({ type: "unhooked_agent", channel: 3 });
    apply({ type: "terminal_opened", channel: 4, worktree: null, account: "Default" });
    apply({ type: "unhooked_agent", channel: 4 });
    apply({ type: "terminal_exited", channel: 4, code: 0 });
  });
  section("About");
  expect(ask).toHaveBeenCalledTimes(1);
  const about = () => document.querySelector(".settings-about")?.textContent;
  expect(about()).toContain(`Hive app${version}`);
  expect(about()).toContain("Hive service0.1.0");
  expect(about()).toContain("Terminals without hooks3");
  await waitFor(() => expect(about()).toContain(`Settings file${MOCK_DIAGNOSTICS.settings_file}`));
  expect(about()).toContain(`claude wrapper${MOCK_DIAGNOSTICS.wrapper}`);
  expect(about()).toContain(`claude it runs${MOCK_DIAGNOSTICS.claude}`);
  expect(about()).not.toContain("git");
  const diagnostics = { settings_file: "/s", wrapper: "/w", claude: null, git_error: null };
  act(() => apply({ type: "diagnostics", ...diagnostics }));
  expect(about()).toContain("claude it runsnot found on PATH");
  act(() => apply({ type: "diagnostics", ...diagnostics, git_error: "No tools." }));
  expect(about()).toContain("gitNo tools.");
  act(() => apply({ type: "terminal_exited", channel: 3, code: 0 }));
  expect(about()).toContain("Terminals without hooksnone");
  ask.mockRestore();
});

test("before the answers, about says so", () => {
  open();
  const ask = spyOn(transport, "getDiagnostics").mockResolvedValue();
  act(() => useHive.setState({ connection: { status: "connecting" } }));
  section("About");
  const about = document.querySelector(".settings-about")?.textContent;
  expect(about).toContain("Hive servicenot connected");
  expect(about).toContain("Settings file…");
  expect(about).toContain("claude it runs…");
  ask.mockRestore();
});

test("Accounts lists what the shared folder holds and opens it (21.9)", async () => {
  const ask = spyOn(transport, "getShared");
  const openIt = spyOn(transport, "openShared").mockResolvedValue();
  open();
  section("Accounts");
  expect(ask).toHaveBeenCalledTimes(1);
  const folder = () => document.querySelector(".shared-row .folder-cell") as HTMLElement;
  expect(folder().textContent).toBe("…");
  await waitFor(() => expect(folder().title).toBe(MOCK_SHARED.folder));
  expect(folder().textContent).toBe(MOCK_SHARED.folder);
  // What it holds on one line, an empty kind left out (22.6).
  const held = () => document.querySelector(".shared-held")?.textContent;
  expect(held()).toBe("Skills: /hive-shared:review · Agents: hive-shared:tester · MCP servers: db");
  expect(document.querySelector(".field-error")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Open folder" }));
  expect(openIt).toHaveBeenCalledTimes(1);
  act(() => apply({ type: "shared", ...MOCK_SHARED, error: ".mcp.json: not a file" }));
  expect(document.querySelector(".field-error")?.textContent).toBe(".mcp.json: not a file");
  // Empty, "none" is said once.
  const empty = { skills: [], agents: [], commands: [], mcp_servers: [], error: null };
  act(() => apply({ type: "shared", ...MOCK_SHARED, ...empty }));
  expect(held()).toBe("Skills, commands, agents and MCP servers: none");
  ask.mockRestore();
  openIt.mockRestore();
});

test("an account that does not read ~/.claude/CLAUDE.md says so on its row, with a button (33.22)", async () => {
  const ask = spyOn(transport, "getShared");
  const add = spyOn(transport, "importInstructions").mockResolvedValue();
  open();
  const names = ["Plain", "Own", "Linked", "Odd", "Done"];
  const accounts = names.map((name) => ({ name, config_dir: `/${name.toLowerCase()}` }));
  await act(() =>
    transport.setSettings({
      ...DEFAULT_SETTINGS,
      claude: { ...DEFAULT_SETTINGS.claude, accounts },
    }),
  );
  section("Accounts");
  await waitFor(() => expect(claudeRows()).toHaveLength(6));
  const instruction = (dir: string, state: AccountInstructions["state"], error = null) => ({
    config_dir: dir,
    state,
    error,
  });
  const instructions: AccountInstructions[] = [
    instruction("/plain", "missing"),
    instruction("/own", "without"),
    instruction("/linked", "link"),
    { ...instruction("/odd", "unreadable"), error: "not a regular file" },
    instruction("/done", "imported"),
  ];
  act(() => apply({ type: "shared", ...MOCK_SHARED, instructions }));
  const notes = () => [...document.querySelectorAll(".account-note")].map((n) => n.textContent);
  expect(notes()).toEqual([
    "Does not read ~/.claude/CLAUDE.md: it has no CLAUDE.md.Add import",
    "Does not read ~/.claude/CLAUDE.md: its CLAUDE.md does not import it.Add import",
    "Its CLAUDE.md is a link: add @~/.claude/CLAUDE.md to the file it leads to.",
    "Does not read ~/.claude/CLAUDE.md:not a regular file",
  ]);
  // Each under its own row, in the accounts' grid.
  const group = screen.getByRole("region", { name: "Claude accounts" });
  expect(group.querySelectorAll(".accounts > .account-note")).toHaveLength(4);
  // The button: only where Hive may add it; the service answers with the state.
  expect(screen.queryByRole("button", { name: "Add import to Linked" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add import to Odd" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add import to Plain" }));
  fireEvent.click(screen.getByRole("button", { name: "Add import to Own" }));
  expect(add.mock.calls).toEqual([["/plain"], ["/own"]]);
  const failed = { ...instruction("/own", "without"), error: "Cannot write /own/CLAUDE.md: full" };
  act(() => apply({ type: "shared", ...MOCK_SHARED, instructions: [failed] }));
  expect(notes()).toEqual([
    "Does not read ~/.claude/CLAUDE.md: its CLAUDE.md does not import it.Add importCannot write /own/CLAUDE.md: full",
  ]);
  expect(document.querySelector(".account-note .field-error")?.textContent).toContain("full");
  // The switch, in the Shared group: on by default; off is saved, and the state asked again.
  const shared = within(screen.getByRole("region", { name: "Shared" }));
  const toggle = shared.getByLabelText(
    "Use ~/.claude/CLAUDE.md in every account",
  ) as HTMLInputElement;
  expect(toggle.checked).toBe(true);
  expect(shared.getByText(/~\/\.claude\/rules cannot be imported/)).toBeDefined();
  const sessions = screen.getByRole("region", { name: "Sessions" });
  expect(sessions.textContent).not.toContain("CLAUDE.md");
  const asked = ask.mock.calls.length;
  fireEvent.click(toggle);
  await waitFor(() => expect(settings().claude.share_instructions).toBe(false));
  await waitFor(() => expect(ask.mock.calls.length).toBeGreaterThan(asked));
  ask.mockRestore();
  add.mockRestore();
});

test("the instructions' switch is found by the search (33.22)", () => {
  open();
  search("CLAUDE.md");
  expect(input("Use ~/.claude/CLAUDE.md in every account").checked).toBe(true);
});

test("Open settings file asks the service, whose answer opens it", async () => {
  open();
  const ask = spyOn(transport, "openSettingsFile");
  fireEvent.click(screen.getByRole("button", { name: "Open settings file" }));
  expect(ask).toHaveBeenCalledTimes(1);
  ask.mockRestore();
});

test("Terminal lists macOS's permissions on a Mac, with their panes, and reads them on focus (25.5)", async () => {
  asMac();
  let screen_recording: "granted" | "denied" = "denied";
  const check = spyOn(transport, "checkTerminalPermissions").mockImplementation(async () => {
    apply({ type: "terminal_permissions", screen_recording, accessibility: "granted" });
  });
  const openPane = spyOn(transport, "openPrivacySettings").mockResolvedValue();
  try {
    open();
    section("Terminal");
    const group = await screen.findByRole("region", { name: "macOS permissions" });
    expect(group.textContent).toContain("Claude Code's Computer Use");
    expect(group.textContent).toContain("After granting Screen Recording, restart Hive");
    const row = (label: string) =>
      within(group).getByRole("button", { name: `Open System Settings for ${label}` })
        .parentElement as HTMLElement;
    expect(row("Screen Recording").textContent).toContain("Not granted");
    expect(row("Accessibility").textContent).toContain("Granted");
    expect(row("Accessibility").textContent).not.toContain("Not granted");
    fireEvent.click(
      within(group).getByRole("button", { name: "Open System Settings for Screen Recording" }),
    );
    expect(openPane).toHaveBeenLastCalledWith("screen_recording");
    fireEvent.click(
      within(group).getByRole("button", { name: "Open System Settings for Accessibility" }),
    );
    expect(openPane).toHaveBeenLastCalledWith("accessibility");
    // Back from System Settings: the window's focus reads them again.
    const before = check.mock.calls.length;
    screen_recording = "granted";
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => expect(row("Screen Recording").textContent).not.toContain("Not granted"));
    expect(check).toHaveBeenCalledTimes(before + 1);
    // Another section reads nothing and listens no more.
    section("Agents");
    expect(screen.queryByRole("region", { name: "macOS permissions" })).toBeNull();
    window.dispatchEvent(new Event("focus"));
    expect(check).toHaveBeenCalledTimes(before + 1);
  } finally {
    check.mockRestore();
    openPane.mockRestore();
  }
});

test("macOS's permissions show nothing where the app cannot read them (25.5)", async () => {
  asMac();
  const check = spyOn(transport, "checkTerminalPermissions").mockImplementation(async () => {
    apply({ type: "terminal_permissions", screen_recording: "unknown", accessibility: "unknown" });
  });
  try {
    open();
    section("Terminal");
    await waitFor(() => expect(check).toHaveBeenCalled());
    expect(screen.queryByRole("region", { name: "macOS permissions" })).toBeNull();
  } finally {
    check.mockRestore();
  }
});

test("Off a Mac the Terminal section never reads macOS's permissions (25.5)", async () => {
  Object.defineProperty(navigator, "userAgent", { value: "Windows", configurable: true });
  const check = spyOn(transport, "checkTerminalPermissions").mockImplementation(async () => {
    apply({ type: "terminal_permissions", screen_recording: "denied", accessibility: "denied" });
  });
  try {
    open();
    section("Terminal");
    expect(screen.queryByRole("region", { name: "macOS permissions" })).toBeNull();
    expect(check).not.toHaveBeenCalled();
  } finally {
    check.mockRestore();
  }
});

test("Notifications says when the OS keeps Hive from notifying, with a link to its settings", async () => {
  let permission: "granted" | "denied" = "denied";
  const check = spyOn(transport, "checkNotifications").mockImplementation(async () => {
    apply({ type: "notification_permission", permission });
  });
  const openPane = spyOn(transport, "openNotificationSettings").mockResolvedValue();
  try {
    open();
    expect(check).not.toHaveBeenCalled();
    section("Notifications");
    const note = await screen.findByRole("note");
    expect(note.textContent).toBe(
      "Notifications from Hive are turned off in System Settings: alerts show only in the inbox. Open System Settings",
    );
    fireEvent.click(within(note).getByRole("button", { name: "Open System Settings" }));
    expect(openPane).toHaveBeenCalledTimes(1);
    // Back from System Settings: the window's focus asks again.
    permission = "granted";
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => expect(screen.queryByRole("note")).toBeNull());
    expect(check).toHaveBeenCalledTimes(2);
    expect(input("Alert volume").value).toBe("100");
    // Another section asks nothing and listens no more.
    section("Agents");
    window.dispatchEvent(new Event("focus"));
    expect(check).toHaveBeenCalledTimes(2);
  } finally {
    check.mockRestore();
    openPane.mockRestore();
  }
});

test("Hosts (26.18): the remote hosts and their keep time, none where the app offers WSL", async () => {
  open();
  section("Hosts");
  expect(screen.getByRole("region", { name: "Remote hosts" })).toBeTruthy();
  const keep = input("Keep remote terminals (minutes)");
  expect(keep.value).toBe("1440");
  fireEvent.change(keep, { target: { value: "60" } });
  await waitFor(() => expect(settings().remote.keep_minutes).toBe(60));
  cleanup();
  act(() => apply({ type: "app_mode", mode: "wsl", wsl: true }));
  open();
  expect(within(screen.getByRole("dialog")).queryByRole("button", { name: "Hosts" })).toBeNull();
  search("Keep remote");
  expect(screen.getByText("No setting matches.")).toBeTruthy();
});

test("in a remote space nothing opens a path of this Mac's: no settings file or shared folder", () => {
  open();
  act(() => useHive.setState({ host: "gpu-box" }));
  section("Accounts");
  expect(screen.queryByRole("button", { name: "Open settings file" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Open folder" })).toBeNull();
  // Nor a theme's file or folder (30.5): themes are this Mac's.
  act(() => apply(mockThemes().theme({ ...DEFAULT_SETTINGS.appearance, theme: "dusk" })));
  section("Appearance");
  for (const name of ["New theme…", "Edit theme", "Open themes folder"]) {
    expect(screen.queryByRole("button", { name })).toBeNull();
  }
});

test("Code intelligence (30.2a): the servers found, a language off, a project revoked, the limits", async () => {
  open();
  const [shop] = MOCK_REPOS;
  act(() => apply({ type: "projects", projects: [shop] }));
  section("Code intelligence");
  expect(screen.getByText("Looking for servers…")).toBeTruthy();
  await waitFor(() => expect(screen.getByText("pyright 1.1.400")).toBeTruthy());
  expect(screen.getByText(/in each project's node_modules only/)).toBeTruthy();
  // A language with two servers has one checkbox.
  expect(screen.getAllByRole("checkbox", { name: "TypeScript" })).toHaveLength(1);
  expect(document.querySelectorAll(".code-server")).toHaveLength(4);
  expect(screen.getByText("No project asked yet.")).toBeTruthy();
  const rust = screen.getByRole("checkbox", { name: "Rust" }) as HTMLInputElement;
  expect(rust.checked).toBe(true);
  fireEvent.click(rust);
  await waitFor(() => expect(settings().code.off).toEqual(["rust"]));
  fireEvent.click(screen.getByRole("checkbox", { name: "Rust" }));
  await waitFor(() => expect(settings().code.off).toEqual([]));
  // Diagnostics off for one language (30.4b), on again.
  expect(screen.getAllByRole("checkbox", { name: "TypeScript diagnostics" })).toHaveLength(1);
  const quiet = screen.getByRole("checkbox", { name: "Python diagnostics" }) as HTMLInputElement;
  expect(quiet.checked).toBe(true);
  fireEvent.click(quiet);
  await waitFor(() => expect(settings().code.diagnostics_off).toEqual(["python"]));
  expect(settings().code.off).toEqual([]);
  fireEvent.click(screen.getByRole("checkbox", { name: "Python diagnostics" }));
  await waitFor(() => expect(settings().code.diagnostics_off).toEqual([]));

  await transport.trustProject(shop.id, true);
  await waitFor(() => expect(screen.getByText("Allowed")).toBeTruthy());
  expect(document.querySelector(".code-project-name")?.textContent).toBe(shop.name);
  fireEvent.click(screen.getByRole("button", { name: `Revoke ${shop.name}` }));
  await waitFor(() => expect(settings().projects[shop.id]?.code).toBe(false));
  expect(settings().projects[shop.id]?.scripts).toEqual({ setup: null, run: [], archive: null });
  fireEvent.click(screen.getByRole("button", { name: `Allow ${shop.name}` }));
  await waitFor(() => expect(settings().projects[shop.id]?.code).toBe(true));
  // A project no longer followed is named by its path.
  act(() => apply({ type: "projects", projects: [] }));
  expect(document.querySelector(".code-project-name")?.textContent).toBe(shop.id);

  const most = input("Servers at once");
  expect(most.value).toBe("4");
  fireEvent.change(most, { target: { value: "2" } });
  await waitFor(() => expect(settings().code.max_servers).toBe(2));
  fireEvent.change(input("Memory per server (MiB)"), { target: { value: "2048" } });
  await waitFor(() => expect(settings().code.memory_mib).toBe(2048));
  fireEvent.change(input("Idle minutes"), { target: { value: "5" } });
  await waitFor(() => expect(settings().code.idle_minutes).toBe(5));
});

// 31.2e: Settings → Appearance lists the layout changes in effect and who made each.
test("Appearance lists the layout changes, who made each, and the file's problems", () => {
  open();
  section("Appearance");
  const part = () => screen.getByRole("region", { name: "Layout" });
  expect(part().textContent).toContain("No changes: every part is in its place.");
  expect(within(part()).queryByRole("list")).toBeNull();
  const tidy = mockLayout(true);
  if (tidy.type !== "layout") throw new Error("not a layout");
  const problem = "layout[0].hide: titlebar.brand is not an element that can be hidden or moved";
  // A plugin named as the user's own label still shows as a plugin, with its id.
  const posing = { ...MOCK_TIDY, id: "poser", name: "Settings file" };
  act(() => {
    apply({ type: "plugins", plugins: [MOCK_TIDY, posing] });
    apply({
      ...tidy,
      changes: [
        ...tidy.changes,
        { id: "panel.files", by: "", to: null, order: 0 },
        { id: "panel.pulls", by: "poser", to: null, order: 0 },
        { id: "dock.n", by: "dock", to: "statusbar.right", order: 0 },
      ],
      problems: [problem, problem],
    });
  });
  const rows = within(part())
    .getAllByRole("listitem")
    .map((row) => [...row.children].map((c) => c.textContent));
  expect(rows).toEqual([
    ["Notifications bell (titlebar.pending)", "Hidden", "Tidy bar (tidy-bar)"],
    ["Version (statusbar.version)", "Moved to the status bar, left: 1 of 2", "Tidy bar (tidy-bar)"],
    ["Files view (panel.files)", "Hidden", "Settings file"],
    ["PRs view (panel.pulls)", "Hidden", "Settings file (poser)"],
    // A plugin the list does not have goes by its id; so does its element.
    ["dock.n", "Moved to the status bar, right: 0 of 3", "dock"],
  ]);
  // A hand edit applies only once the service restarts (#47).
  expect(part().textContent).toContain("A hand edit of the file applies when the service restarts");
  // The same line twice (two hand-typed copies): both shown.
  expect(part().querySelectorAll(".field-warning")).toHaveLength(2);
  const opened = spyOn(transport, "openSettingsFile");
  fireEvent.click(within(part()).getByRole("button", { name: "Open settings file" }));
  expect(opened).toHaveBeenCalled();
  opened.mockRestore();
  // In a remote space the file is not opened from here.
  act(() => useHive.setState({ host: "gpu" }));
  expect(within(part()).queryByRole("button", { name: "Open settings file" })).toBeNull();
});
