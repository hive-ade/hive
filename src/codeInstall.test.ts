import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { installLanguage, installServer, megabytes } from "./codeInstall";
import type { ServiceMessage, StoredServer } from "./protocol";
import { apply } from "./reduce";
import { type FileTab, initialState, useHive } from "./store";
import { transport } from "./transport";

afterEach(() => {
  mock.restore();
  useHive.setState(initialState, true);
});

const rust: StoredServer = {
  plugin: "rust",
  name: "rust-analyzer",
  offered: { version: "2026-12-21", bytes: 14_628_291 },
  installed: null,
  update: false,
  download: null,
  failed: null,
  left: 0,
  withdrawn: null,
};
const download = { received: 1, size: 14_628_291 };
const installed = { version: "2026-12-21", bytes: 9 };
const tell = (change: Partial<StoredServer>) =>
  apply({ type: "stored_server", server: { ...rust, ...change } });
const texts = () => useHive.getState().notices.map((n) => [n.kind, n.text]);

/** The file `a.rs` is in view, its line saying `help`'s plugin. */
function inView(plugin = "rust") {
  const status: ServiceMessage = {
    type: "code_status",
    worktree: "/r",
    project: "/r",
    path: "a.rs",
    language: "rust",
    state: "installing",
    message: "Installing Rust",
    progress: null,
    help: { kind: "server", plugin, size: 1, report: false },
  };
  apply(status);
  const file = { worktree: "/r", path: "a.rs", mode: "file" } as unknown as FileTab;
  useHive.setState({ openFile: file, openFiles: [file], fileShown: true });
}

test("sizes are in megabytes, as the service counts them", () => {
  expect(megabytes(14_628_291)).toBe("14.6 MB");
  expect(megabytes(0)).toBe("0.0 MB");
});

test("an install that ended out of view shows one toast, however it ended", () => {
  // Told of one installed before: nothing ended.
  tell({ installed });
  expect(texts()).toEqual([]);
  tell({ download });
  tell({ download: { ...download, received: 2 } });
  expect(useHive.getState().installing).toEqual(["rust"]);
  tell({ installed });
  tell({ installed });
  expect(useHive.getState().installing).toEqual([]);
  expect(texts()).toEqual([["info", "Installed rust-analyzer 2026-12-21"]]);
  tell({ download });
  tell({ failed: { kind: "network", message: "No connection." } });
  expect(texts().at(-1)).toEqual(["error", "rust-analyzer was not installed. No connection."]);
  // Cancelled, or an update that was: the user's own doing.
  tell({ download });
  tell({});
  tell({ installed, update: true, download });
  tell({ installed, update: true });
  expect(texts()).toHaveLength(2);
});

test("downloads on their way when the app connects are known, another's end is not theirs", () => {
  apply({
    type: "stored_servers",
    servers: [
      { ...rust, download },
      { ...rust, plugin: "go" },
    ],
  });
  expect(useHive.getState().installing).toEqual(["rust"]);
  apply({ type: "stored_server", server: { ...rust, plugin: "go", installed } });
  expect(texts()).toEqual([]);
  tell({ installed });
  expect(texts()).toHaveLength(1);
});

test("a file in view whose line tells of the install has no toast", () => {
  inView();
  tell({ download });
  tell({ installed });
  expect(texts()).toEqual([]);
  // The line of another plugin's server, or a remote host's file, is not it.
  inView("other");
  tell({ download });
  tell({ installed });
  expect(texts()).toHaveLength(1);
  inView();
  useHive.setState({ host: "devbox" });
  tell({ download });
  // This Mac's, kept whichever host is shown.
  expect(useHive.getState().installing).toEqual(["rust"]);
  apply({ type: "code_languages", available: [], projects: [] });
  expect(useHive.getState().codeLanguages).toEqual({ available: [], projects: [] });
  tell({ installed });
  expect(texts()).toHaveLength(2);
});

test("a refused install is said where it was asked for, and only then", () => {
  const refused = () => apply({ type: "plugin_failed", message: "Rust is still being removed" });
  spyOn(transport, "installServer").mockImplementation(async () => {});
  // Asked for in Settings, which shows it.
  refused();
  expect(texts()).toEqual([]);
  expect(useHive.getState().plugins.error).toBe("Rust is still being removed");
  installServer("rust");
  refused();
  expect(texts()).toEqual([["error", "Rust is still being removed"]]);
  // Said once; and one that started was not refused, whatever another plugin's does.
  refused();
  expect(texts()).toHaveLength(1);
  installServer("rust");
  apply({ type: "stored_server", server: { ...rust, plugin: "go", installed } });
  expect(useHive.getState().installAsked).toBe("rust");
  tell({ download });
  refused();
  expect(texts()).toHaveLength(1);
});

test("the service gone, its downloads are too", () => {
  tell({ download });
  useHive.setState({ installAsked: "rust" });
  apply({ type: "disconnected", reason: "gone", bundled: false });
  expect(useHive.getState()).toMatchObject({ installing: [], installAsked: null });
  // Connected again, one installed meanwhile did not end here.
  tell({ installed });
  expect(texts()).toEqual([]);
});

test("the palette's install says it started, unless the file's line does", () => {
  const install = spyOn(transport, "installServer").mockImplementation(async () => {});
  installLanguage({ plugin: "rust", name: "Rust", size: 14_628_291 });
  expect(texts()).toEqual([["info", "Installing Rust, 14.6 MB"]]);
  inView();
  installLanguage({ plugin: "rust", name: "Rust", size: 14_628_291 });
  expect(texts()).toHaveLength(1);
  expect(install.mock.calls).toEqual([["rust"], ["rust"]]);
});
