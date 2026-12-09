import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { PluginInfo } from "../protocol";
import { apply } from "../reduce";
import { initialState, NO_PLUGINS, useHive } from "../store";
import { transport } from "../transport";
import { addsText, PluginsSettings, permissionLines, sourceText } from "./PluginsSettings";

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
  commands: [],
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

test("words for sources, contributions and permissions", () => {
  expect(sourceText(docker)).toBe("From https://x.com/docker at v1.0.0");
  expect(sourceText(handmade)).toMatch(/by hand/);
  expect(sourceText({ ...docker, source: { kind: "folder", path: "/p" } })).toBe("From /p");
  expect(sourceText({ ...docker, source: { kind: "dev", path: "/d" } })).toBe("Loaded from /d");
  expect(addsText(counts)).toBe("nothing");
  expect(addsText({ ...counts, themes: 2, grammars: 1, layout: 1, code: true })).toBe(
    "1 grammar, 2 themes, 1 layout change, code",
  );
  expect(addsText({ ...counts, servers: 1, commands: 2, views: 1, status: 3, settings: 1 })).toBe(
    "1 language server, 2 commands, 1 view, 3 status items, 1 setting",
  );
  const all = {
    files: true,
    network: ["a.com", "b.com"],
    process: ["x"],
    agents: true,
    notify: true,
  };
  expect(permissionLines(all).map((l) => l.kind)).toEqual([
    "files",
    "network",
    "process",
    "agents",
    "notify",
  ]);
  expect(permissionLines(all)[1]?.text).toBe("Connect to a.com and b.com");
  expect(permissionLines(none)).toEqual([]);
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
  // One copied by hand: its problem, no switch to turn on.
  const hand = screen.getByRole("listitem", { name: "handmade" });
  expect(within(hand).getByText("can't be used")).toBeDefined();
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
  fireEvent.click(screen.getByRole("button", { name: "Install from folder…" }));
  const check = screen.getByRole("button", { name: "Check…" }) as HTMLButtonElement;
  expect(check.disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Plugin folder"), { target: { value: " /src/dusk " } });
  fireEvent.click(screen.getByRole("button", { name: "Check…" }));
  expect(install).toHaveBeenCalledWith({ kind: "folder", path: "/src/dusk" });
  expect(screen.getByRole("status").textContent).toBe("Fetching and checking the plugin…");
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
        review: {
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
  fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
  expect(check).toHaveBeenCalled();
  const checking = screen.getByRole("button", { name: "Checking…" }) as HTMLButtonElement;
  expect(checking.disabled).toBe(true);
  act(() => apply({ type: "plugin_updates", updates: [], problems: [] }));
  expect(screen.getByText("Every plugin installed from Git is up to date.")).toBeDefined();
  const update = { id: "docker", url: "https://x.com/docker", ref: "v1.1.0" };
  act(() => apply({ type: "plugin_updates", updates: [update], problems: ["gone: no answer"] }));
  expect(screen.getByText("gone: no answer")).toBeDefined();
  expect(screen.queryByText(/up to date/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Update to v1.1.0…" }));
  expect(install).toHaveBeenCalledWith({ kind: "git", url: "https://x.com/docker", ref: "v1.1.0" });
  check.mockRejectedValueOnce(new Error("down"));
  fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
  await act(async () => {});
  expect(useHive.getState().plugins.waiting).toBeNull();
});
