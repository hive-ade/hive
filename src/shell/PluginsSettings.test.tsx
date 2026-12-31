import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { PluginInfo } from "../protocol";
import { apply } from "../reduce";
import { initialState, NO_PLUGINS, useHive } from "../store";
import { transport } from "../transport";
import { PluginsSettings, sourceText } from "./PluginsSettings";

// 31.2i: Settings → Plugins lists what the service sends and sends the user's choices back.

const none = { files: false, network: [], process: [], agents: false, notify: false };
const counts = {
  grammars: 0,
  themes: 0,
  servers: 0,
  commands: 0,
  views: 0,
  status: 0,
  layout: 0,
  settings: 0,
  code: false,
};

const docker: PluginInfo = {
  id: "docker",
  name: "Docker",
  version: "1.0.0",
  description: "Containers.",
  source: { kind: "git", url: "https://x.com/docker", ref: "v1.0.0", commit: "abc" },
  enabled: true,
  usable: true,
  permissions: { ...none, process: ["docker"], notify: true },
  granted: { ...none, process: ["docker"] },
  contributes: { ...counts, commands: 1, code: true },
  adds: "1 command, code",
  asks: [
    { permission: "process", text: "Run docker", granted: "whole" },
    { permission: "notify", text: "Show notifications", granted: "nothing" },
  ],
  commands: [],
  stopped: null,
  withdrawn: null,
  listed: false,
  views: [],
  status: [],
};

const handmade: PluginInfo = {
  ...docker,
  id: "handmade",
  name: "handmade",
  version: "",
  description: "",
  source: null,
  enabled: false,
  usable: false,
  permissions: none,
  granted: none,
  contributes: counts,
  adds: "nothing",
  asks: [],
};

const spies: ReturnType<typeof spyOn>[] = [];
const spy = (name: keyof typeof transport) => {
  const s = spyOn(transport, name).mockResolvedValue(undefined as never);
  spies.push(s);
  return s;
};

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  for (const s of spies.splice(0)) s.mockRestore();
  useHive.setState(initialState, true);
});

const show = (plugins: PluginInfo[], problems = NO_PLUGINS.problems) =>
  act(() => {
    apply({ type: "plugins", plugins });
    apply({ type: "plugin_problems", problems });
  });

test("where a plugin comes from, in words", () => {
  expect(sourceText(docker)).toBe("From https://x.com/docker at v1.0.0");
  expect(sourceText(handmade)).toBe(
    "Copied into ~/.hive/plugins by hand, so Hive does not run it: install it from its folder, or remove it",
  );
  expect(sourceText({ ...docker, source: { kind: "folder", path: "/p" } })).toBe("From /p");
  expect(sourceText({ ...docker, source: { kind: "dev", path: "/d" } })).toBe("Loaded from /d");
});

test("each plugin with its switch, permissions, problems and log", () => {
  const enable = spy("enablePlugin");
  const grant = spy("grantPlugin");
  render(<PluginsSettings />);
  expect(screen.getByText("No plugins installed.")).toBeDefined();
  show(
    [docker, handmade],
    [
      { plugin: "", message: "~/.hive/plugins/Bad: a plugin's folder is named by its id" },
      { plugin: "handmade", message: "hive-plugin.json: there is none" },
    ],
  );
  const row = screen.getByRole("listitem", { name: "Docker" });
  expect(within(row).getByText("1.0.0")).toBeDefined();
  expect(
    within(row).getByText(/From https:\/\/x.com\/docker at v1.0.0 · Adds 1 command, code/),
  ).toBeDefined();
  fireEvent.click(within(row).getByRole("checkbox", { name: "On" }));
  expect(enable).toHaveBeenCalledWith("docker", false);
  const run = within(row).getByRole("checkbox", { name: "Run docker" }) as HTMLInputElement;
  const notify = within(row).getByRole("checkbox", {
    name: "Show notifications",
  }) as HTMLInputElement;
  expect([run.checked, notify.checked]).toEqual([true, false]);
  fireEvent.click(run);
  expect(grant).toHaveBeenCalledWith("docker", "process", false);
  fireEvent.click(notify);
  expect(grant).toHaveBeenCalledWith("docker", "notify", true);
  expect(within(row).getByText("No log yet: the plugin's code has not run.")).toBeDefined();
  // Its log is asked for each time it opens, and shown as the service sent it.
  const getLog = spy("getPluginLog");
  const log = within(row).getByText("Log").closest("details") as HTMLDetailsElement;
  log.open = true;
  fireEvent(log, new Event("toggle"));
  expect(getLog).toHaveBeenCalledWith("docker");
  act(() => apply({ type: "plugin_log", id: "docker", text: "[info] one\n" }));
  expect(within(row).getByText("[info] one")).toBeDefined();
  // Closed, it asks nothing.
  const asked = getLog.mock.calls.length;
  log.open = false;
  fireEvent(log, new Event("toggle"));
  expect(getLog.mock.calls.length).toBe(asked);
  // One copied by hand: its problem, no switch to turn on.
  const hand = screen.getByRole("listitem", { name: "handmade" });
  expect(within(hand).getByText("cannot be used")).toBeDefined();
  expect(within(hand).getByText("hive-plugin.json: there is none")).toBeDefined();
  expect((within(hand).getByRole("checkbox", { name: "On" }) as HTMLInputElement).disabled).toBe(
    true,
  );
  expect(within(hand).queryByText("Log")).toBeNull();
  const folder = screen.getByRole("list", { name: "Problems of the plugins folder" });
  expect(within(folder).getByText(/a plugin's folder is named by its id/)).toBeDefined();
  // A dev plugin says so.
  show([{ ...docker, source: { kind: "dev", path: "/d" } }]);
  expect(screen.getByText("dev")).toBeDefined();
  // A grammar of it the app stopped (31.2b) is among its problems.
  const stop = {
    key: "k",
    plugin: "docker",
    file: "grammars/a.json",
    message: "A highlighting stopped: too slow on line 3",
  };
  act(() => useHive.setState({ grammarStops: [stop] }));
  const listed = screen.getByRole("list", { name: "Problems of Docker" });
  expect(within(listed).getByText(stop.message)).toBeDefined();
});

test("a plugin Hive turned off for its crashes says why, and may be turned on again", () => {
  const enable = spy("enablePlugin");
  render(<PluginsSettings />);
  const why = "it crashed 3 times in 10 minutes, last: it ended (exit status: 3)";
  show([{ ...docker, stopped: why }]);
  const row = screen.getByRole("listitem", { name: "Docker" });
  expect(within(row).getByText("turned off")).toBeDefined();
  const problems = within(row).getByRole("list", { name: "Problems of Docker" });
  expect(within(problems).getByText(`Hive turned its code off: ${why}`)).toBeDefined();
  fireEvent.click(within(row).getByRole("button", { name: "Turn on again" }));
  expect(enable).toHaveBeenCalledWith("docker", true);
  // One Hive did not install has no button: it can't be turned on.
  show([{ ...handmade, stopped: why }]);
  const hand = screen.getByRole("listitem", { name: "handmade" });
  expect(within(hand).queryByRole("button", { name: "Turn on again" })).toBeNull();
  // Running again: neither.
  show([docker]);
  expect(screen.queryByText("turned off")).toBeNull();
  expect(screen.queryByRole("list", { name: "Problems of Docker" })).toBeNull();
});

test("a plugin withdrawn from Hive's list says why, and can only be removed (39.12f)", () => {
  render(<PluginsSettings />);
  const why = "Withdrawn from Hive's list on 2026-12-30: it sent files away";
  show([{ ...docker, source: { kind: "list" }, withdrawn: why, stopped: "it crashed" }]);
  const row = screen.getByRole("listitem", { name: "Docker" });
  expect(within(row).getByText("withdrawn")).toBeDefined();
  expect(within(row).getByText(/From Hive's list/)).toBeDefined();
  const problems = within(row).getByRole("list", { name: "Problems of Docker" });
  expect(within(problems).getByText(why)).toBeDefined();
  expect(within(row).getByRole<HTMLInputElement>("checkbox", { name: /^On/ }).disabled).toBe(true);
  expect(within(row).queryByRole("button", { name: "Turn on again" })).toBeNull();
  expect(within(row).getByRole("button", { name: /^Remove/ })).toBeDefined();
});

test("a kind partly granted is neither on nor off; a click grants all of it", () => {
  const grant = spy("grantPlugin");
  render(<PluginsSettings />);
  const asks = [
    {
      permission: "network" as const,
      text: "Connect to a.com and b.com",
      granted: "part" as const,
    },
  ];
  show([{ ...docker, asks }]);
  const row = screen.getByRole("listitem", { name: "Docker" });
  const box = within(row).getByRole("checkbox", { name: /Connect to a.com and b.com/ });
  expect((box as HTMLInputElement).checked).toBe(false);
  expect((box as HTMLInputElement).indeterminate).toBe(true);
  expect(within(row).getByText("(partly granted)")).toBeDefined();
  fireEvent.click(box);
  expect(grant).toHaveBeenCalledWith("docker", "network", true);
});

test("Remove asks first, then goes back to Settings", () => {
  const remove = spy("removePlugin");
  render(<PluginsSettings />);
  show([docker, { ...docker, id: "dev", name: "Dev", source: { kind: "dev", path: "/d" } }]);
  const row = screen.getByRole("listitem", { name: "Docker" });
  fireEvent.click(within(row).getByRole("button", { name: "Remove…" }));
  const question = useHive.getState().question;
  expect(useHive.getState().modal).toBe("confirm");
  expect(question?.text).toMatch(/Its folder in ~\/.hive\/plugins and its data are deleted/);
  expect(question?.back).toBe("settings");
  question?.run();
  expect(remove).toHaveBeenCalledWith("docker");
  const dev = screen.getByRole("listitem", { name: "Dev" });
  fireEvent.click(within(dev).getByRole("button", { name: "Remove…" }));
  expect(useHive.getState().question?.text).toMatch(/Its folder stays where it is/);
});

test("install from a folder or a Git URL, waiting for the review", async () => {
  const install = spy("installPlugin");
  spy("listDirs");
  render(<PluginsSettings />);
  // The regions are there before their words, so they are read out as they come (38.16).
  const said = screen.getAllByRole("status");
  expect(said.map((region) => region.childNodes.length)).toEqual([0, 0]);
  fireEvent.click(screen.getByRole("button", { name: "Install from folder…" }));
  const check = screen.getByRole("button", { name: "Check…" }) as HTMLButtonElement;
  expect(check.disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Plugin folder"), { target: { value: " /src/dusk " } });
  fireEvent.click(screen.getByRole("button", { name: "Check…" }));
  expect(install).toHaveBeenCalledWith({ kind: "folder", path: "/src/dusk" });
  expect(said.map((region) => region.textContent)).toEqual([
    "Fetching and checking the plugin…",
    "",
  ]);
  act(() => apply({ type: "plugin_failed", message: "dusk: no" }));
  expect(screen.getByRole("alert").textContent).toBe("dusk: no");
  fireEvent.click(screen.getByRole("button", { name: "Install from Git…" }));
  fireEvent.change(screen.getByLabelText("Git URL"), { target: { value: "https://x.com/d" } });
  fireEvent.click(screen.getByRole("button", { name: "Fetch…" }));
  expect(install).toHaveBeenLastCalledWith({ kind: "git", url: "https://x.com/d", ref: null });
  fireEvent.click(screen.getByRole("button", { name: "Install from Git…" }));
  fireEvent.change(screen.getByLabelText("Git URL"), { target: { value: "https://x.com/d" } });
  fireEvent.change(screen.getByLabelText("Tag"), { target: { value: "v1.0.0" } });
  fireEvent.click(screen.getByRole("button", { name: "Fetch…" }));
  expect(install).toHaveBeenLastCalledWith({ kind: "git", url: "https://x.com/d", ref: "v1.0.0" });
  // Cancelled forms send nothing.
  for (const open of ["Install from folder…", "Install from Git…"]) {
    fireEvent.click(screen.getByRole("button", { name: open }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  }
  expect(install).toHaveBeenCalledTimes(3);
  // A command that failed ends the wait.
  install.mockRejectedValueOnce(new Error("down"));
  fireEvent.click(screen.getByRole("button", { name: "Install from Git…" }));
  fireEvent.change(screen.getByLabelText("Git URL"), { target: { value: "https://x.com/d" } });
  fireEvent.click(screen.getByRole("button", { name: "Fetch…" }));
  await act(async () => {});
  expect(useHive.getState().plugins.waiting).toBeNull();
});

test("a review waiting behind another dialog is offered", () => {
  render(<PluginsSettings />);
  act(() =>
    useHive.setState({
      modal: "settings",
      plugins: {
        ...NO_PLUGINS,
        reviews: [
          {
            review: 1,
            id: "d",
            name: "D",
            version: "1.0.0",
            description: "",
            source: { kind: "dev", path: "/d" },
            adds: "nothing",
            asks: [],
            problems: [],
            update: null,
          },
        ],
      },
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Review it" }));
  expect(useHive.getState().modal).toBe("plugin-install");
});

test("check for updates, and update to the tag found", async () => {
  const check = spy("checkPluginUpdates");
  const install = spy("installPlugin");
  render(<PluginsSettings />);
  show([docker]);
  const said = screen.getAllByRole("status")[1];
  fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
  expect(check).toHaveBeenCalled();
  const checking = screen.getByRole("button", { name: "Checking…" }) as HTMLButtonElement;
  expect(checking.disabled).toBe(true);
  act(() => apply({ type: "plugin_updates", updates: [], problems: [] }));
  expect(said?.textContent).toBe("Every plugin installed from Git is up to date.");
  const update = { id: "docker", url: "https://x.com/docker", ref: "v1.1.0" };
  act(() => apply({ type: "plugin_updates", updates: [update], problems: ["gone: no answer"] }));
  expect(said?.textContent).toBe("gone: no answer");
  fireEvent.click(screen.getByRole("button", { name: "Update to v1.1.0…" }));
  expect(install).toHaveBeenCalledWith({ kind: "git", url: "https://x.com/docker", ref: "v1.1.0" });
  check.mockRejectedValueOnce(new Error("down"));
  fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
  await act(async () => {});
  expect(useHive.getState().plugins.waiting).toBeNull();
});
