import { expect, jest, test } from "bun:test";
import { pluginInfo } from "../../test/plugins";
import type {
  AccountInstructions,
  AgentMark,
  AgentState,
  AlertRule,
  ChangedFile,
  Dirs,
  Project,
  ReviewComment,
  ServiceMessage,
  Settings,
  Space,
  SpaceEnv,
  TableEdit,
} from "../protocol";
import { DEFAULT_SETTINGS } from "../store";
import {
  agentStatus,
  createMockTransport,
  ECHO_MARK,
  INPUT_CAP,
  LOAD_STAGGER_MS,
  LOAD_START_MS,
  MOCK_ACCOUNTS_DIR,
  MOCK_BLAME,
  MOCK_BRANCHES,
  MOCK_CACHES,
  MOCK_CHANGES,
  MOCK_CLAUDE_DIR,
  MOCK_COMMITS,
  MOCK_CONFLICTS,
  MOCK_DIAGNOSTICS,
  MOCK_FILES,
  MOCK_FOLDER,
  MOCK_FOLDER_FILES,
  MOCK_GRAMMARS,
  MOCK_GROUP,
  MOCK_IGNORED,
  MOCK_INPUT,
  MOCK_ISSUES,
  MOCK_NAME_RULE,
  MOCK_NOISE,
  MOCK_OWN_WORKTREE,
  MOCK_REPO_SCRIPTS,
  MOCK_REPOS,
  MOCK_SCRIPT_PROBLEMS,
  MOCK_SESSIONS,
  MOCK_SHARED,
  MOCK_STATES,
  MOCK_SVG,
  MOCK_TEXTS,
  MOCK_TIDY,
  MOCK_TURNS,
  type MockOptions,
  mockDirs,
  mockLayout,
  mockSessionFiles,
  mockUninstall,
  mockVersion,
  sharedHere,
} from "./mock";
import { MOCK_LIST } from "./mockList";
import { MOCK_EXAMPLE, mockPlugins } from "./mockPlugins";
import { MOCK_SERVERS } from "./mockServers";
import { MOCK_SHARED_TERMINALS, mockSharedOutput } from "./mockShared";
import { HIVE_DARK, mockThemes, ONE_DARK } from "./mockThemes";
import { MOCK_HISTORY } from "./mockTurns";
import { DOWNLOAD_STEP_MS } from "./mockUpdate";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const tick = () => wait(0);

async function connected() {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  return { transport, messages };
}

async function opened() {
  const { transport, messages } = await connected();
  let output = "";
  const decoder = new TextDecoder();
  const id = await transport.openTerminal("/w", 80, 24, (b) => {
    output += decoder.decode(b);
  });
  await tick();
  return { transport, messages, id, output: () => output };
}

test("welcomes the UI asynchronously", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  expect(messages).toEqual([]);
  await tick();
  expect(messages).toEqual([
    { type: "welcome", version: "mock", distro: "Ubuntu" },
    { type: "settings", settings: DEFAULT_SETTINGS, problems: [] },
    // The service's themes after the settings (30.5c): the mock's folder, One Dark shown.
    mockThemes().themes(),
    mockThemes().theme(DEFAULT_SETTINGS.appearance),
    // Then the plugins' grammars (31.2b).
    { type: "plugin_grammars", grammars: MOCK_GRAMMARS },
    // Then the layout (31.2e): every element in its own slot.
    mockLayout(false),
    // Its plugins after the themes (31.2i).
    ...mockPlugins().messages(),
    { type: "element_picker", ready: true },
    { type: "spaces", spaces: [space("default", "Default", [SHOP, API])], current: "default" },
    { type: "projects", projects: MOCK_REPOS.slice(0, 2) },
    {
      type: "session_usage",
      usage: { used_percentage: 42, resets_at: expect.any(Number) },
      week: { used_percentage: 41, resets_at: expect.any(Number) },
    },
  ]);
});

test("?mock=choose asks where the service runs and starts it once chosen (12.5.4)", async () => {
  const transport = createMockTransport("choose");
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  expect(messages).toEqual([{ type: "app_mode", mode: null, wsl: true }]);
  await transport.setMode("native");
  await tick();
  expect(messages.slice(1, 3)).toEqual([
    { type: "app_mode", mode: "native", wsl: true },
    { type: "welcome", version: "mock", distro: null },
  ]);
  // A reload keeps the mode; back to WSL, its distribution shows again.
  messages.length = 0;
  await transport.connect((m) => messages.push(m));
  await transport.setMode("wsl");
  await tick();
  expect(messages.map((m) => m.type).slice(0, 2)).toEqual(["app_mode", "welcome"]);
  expect(messages).toContainEqual({ type: "app_mode", mode: "wsl", wsl: true });
  expect(messages).toContainEqual({ type: "welcome", version: "mock", distro: "Ubuntu" });
});

test("keeps the settings it is given in memory", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal.font_size = 20;
  await transport.setSettings(settings);
  await transport.getSettings();
  await tick();
  // `get_settings` is answered with the themes, the grammars and the layout too, for a
  // reloaded UI.
  expect(messages.slice(-6)).toEqual([
    { type: "settings", settings, problems: [] },
    { type: "settings", settings, problems: [] },
    mockThemes().themes(),
    mockThemes().theme(settings.appearance),
    { type: "plugin_grammars", grammars: MOCK_GRAMMARS },
    mockLayout(false),
  ]);
});

test("?layout=tidy has a plugin hide the notifications bell and move the version (31.2e)", async () => {
  const transport = createMockTransport(null, null, { tidy: true });
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  expect(messages.slice(4, 7)).toEqual([
    { type: "plugins", plugins: [MOCK_TIDY] },
    { type: "plugin_grammars", grammars: MOCK_GRAMMARS },
    mockLayout(true),
  ]);
  const tidy = mockLayout(true);
  if (tidy.type !== "layout") throw new Error("not a layout");
  expect(tidy.slots["titlebar.right"]).toEqual(["titlebar.presence", "titlebar.update"]);
  expect(tidy.slots["statusbar.left"]).toEqual(["statusbar.version", "statusbar.connection"]);
  expect(tidy.slots["statusbar.right"]).not.toContain("statusbar.version");
  expect(tidy.changes.map((c) => c.by)).toEqual(["tidy-bar", "tidy-bar"]);
  // With plugins of its own too: theirs, then "Tidy bar".
  const others = [pluginInfo("docker", "DOCKER", [])];
  const both = createMockTransport(null, null, { tidy: true, plugins: others });
  const sent: ServiceMessage[] = [];
  await both.connect((m) => sent.push(m));
  await tick();
  expect(sent).toContainEqual({ type: "plugins", plugins: [...others, MOCK_TIDY] });
});

test("?views=on lays out docker's views, which it renders and acts on (31.2h)", async () => {
  const transport = createMockTransport(null, null, { views: true });
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  const layout = messages.find((m) => m.type === "layout") as ServiceMessage;
  expect(layout).toEqual(mockLayout(false, true));
  if (layout?.type !== "layout") throw new Error("not a layout");
  expect(layout.slots["panel.rail"]?.at(-1)).toBe("docker.containers");
  expect(layout.slots["statusbar.right"]?.at(-1)).toBe("docker.running");
  messages.length = 0;
  const running = { plugin: "docker", view: "running", host: null, worktree: "/w" };
  await transport.showPluginViews([running]);
  await tick();
  expect(messages).toMatchObject([{ type: "plugin_view", content: { item: { text: "2 up" } } }]);
  await transport.pluginAction("docker", "containers", "start:worker", null, "/w");
  await tick();
  expect(messages.at(-1)).toMatchObject({ content: { item: { text: "3 up" } } });
  await transport.pluginAction("docker", "containers", "stop:web", null, "/w");
  await transport.runPluginCommand("docker", "restart", null, "/w");
  await tick();
  expect(messages.at(-1)).toMatchObject({ content: { item: { text: "3 up" } } });
  // Switched off, its views say so.
  await transport.enablePlugin("docker", false);
  await transport.showPluginViews([{ ...running, view: "containers" }]);
  await tick();
  expect(messages.at(-1)).toMatchObject({ content: { kind: "error" } });
});

test("its plugins' commands are bound and answered as the service's are (31.2d)", async () => {
  const restart = [{ id: "restart", label: "Restart" }];
  const plugins = [
    pluginInfo("docker", "DOCKER", restart),
    pluginInfo("off", "OFF", restart, { enabled: false }),
  ];
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.keymap = { "docker.restart": "Ctrl+Alt+R", "off.restart": "Ctrl+Alt+O" };
  const transport = createMockTransport(null, null, { plugins, settings });
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  // Sent after the themes; the disabled plugin's command is unknown.
  expect(messages).toContainEqual({ type: "plugins", plugins });
  expect(messages).toContainEqual({
    type: "settings",
    settings,
    problems: ['keymap: Hive has no command "off.restart"'],
  });
  messages.length = 0;
  await transport.runPluginCommand("docker", "restart", null, "/r");
  await transport.runPluginCommand("off", "restart", null, null);
  await transport.runPluginCommand("docker", "gone", "gpu", null);
  await tick();
  expect(messages).toEqual([
    {
      type: "plugin_command_failed",
      plugin: "docker",
      command: "restart",
      message: "DOCKER: Restart: the plugin is not running",
    },
    {
      type: "plugin_command_failed",
      plugin: "off",
      command: "restart",
      message: 'No plugin in use has the command "off.restart"',
    },
    {
      type: "plugin_command_failed",
      plugin: "docker",
      command: "gone",
      message: 'No plugin in use has the command "docker.gone"',
    },
  ]);
});

test("its themes folder answers as the service's does (30.5c)", async () => {
  const { transport, messages } = await connected();
  const after = async (send: () => Promise<void>) => {
    messages.length = 0;
    await send();
    await tick();
    return messages.slice();
  };
  const target = (path: string, windows_path: string | null, error: string | null) => ({
    type: "editor_target" as const,
    worktree: "",
    path,
    reveal: false,
    windows_path,
    error,
  });
  expect(await after(() => transport.listThemes())).toEqual([mockThemes().themes()]);
  // A theme key changed to a theme shows it; one changed to no theme is refused.
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.appearance.theme = "dusk";
  const shown = await after(() => transport.setSettings(settings));
  expect(shown.at(-1)).toEqual(mockThemes().theme(settings.appearance));
  expect(shown.at(-1)).toMatchObject({ shown: "dark", dark: { id: "dusk", name: "Dusk" } });
  const nowhere = { ...settings, appearance: { ...settings.appearance, light_theme: "dawn" } };
  expect(await after(() => transport.setSettings(nowhere))).toEqual([
    { type: "settings_failed", message: "No theme dawn in ~/.hive/themes" },
  ]);
  // Another setting sends no theme.
  const quiet = { ...settings, agents: { ...settings.agents, silence_secs: 9 } };
  expect((await after(() => transport.setSettings(quiet))).map((m) => m.type)).toEqual([
    "settings",
  ]);
  // A new theme is listed, then its file opens; an existing one is refused.
  const created = await after(() => transport.createTheme("dawn", "Dawn", "one-light"));
  expect(created[0]).toMatchObject({ type: "themes" });
  const listed = created[0]?.type === "themes" ? created[0].themes.at(-1) : undefined;
  expect(listed).toEqual({
    id: "dawn",
    name: "Dawn",
    appearance: "light",
    builtin: false,
    plugin: null,
    problems: 0,
  });
  expect(created[1]).toEqual(target("themes/dawn.json", "/home/mock/.hive/themes/dawn.json", null));
  expect(await after(() => transport.createTheme("dawn", "Dawn", "one-dark"))).toEqual([
    target("themes/dawn.json", null, "dawn.json already exists"),
  ]);
  const dawn = { ...settings, appearance: { ...settings.appearance, theme: "dawn" } };
  expect((await after(() => transport.setSettings(dawn))).at(-1)).toMatchObject({
    shown: "light",
    light: { id: "dawn", name: "Dawn", appearance: "light", vars: { "--bg": "#f0f0ee" } },
  });
  expect(await after(() => transport.openTheme("dusk"))).toEqual([
    target("themes/dusk.json", "/home/mock/.hive/themes/dusk.json", null),
  ]);
  expect(await after(() => transport.openTheme("one-dark"))).toEqual([
    target(
      "themes/one-dark.json",
      null,
      "one-dark is a built-in theme: make a new theme that extends it",
    ),
  ]);
  expect(await after(() => transport.openTheme("gone"))).toEqual([
    target("themes/gone.json", null, "No theme gone in ~/.hive/themes"),
  ]);
  expect(await after(() => transport.openThemesFolder())).toEqual([
    target("themes", "/home/mock/.hive/themes", null),
  ]);
});

test("System resolves both slots, and an unknown id shows its slot's built-in", () => {
  const folder = mockThemes();
  const appearance = { ...DEFAULT_SETTINGS.appearance, theme: "system", dark_theme: "dusk" };
  expect(folder.theme(appearance)).toMatchObject({
    type: "theme",
    shown: "system",
    dark: { id: "dusk" },
    light: { id: "hive-light" },
  });
  const gone = { ...appearance, theme: "gone" };
  expect(folder.theme(gone)).toMatchObject({ shown: "dark", dark: { id: "one-dark" } });
  const lightGone = { ...appearance, light_theme: "gone" };
  expect(folder.theme(lightGone)).toMatchObject({ light: { id: "one-light" } });
});

test("typing theme-edit stands in for an edit of dusk.json: its new theme is sent", async () => {
  const { transport, messages, id } = await opened();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.appearance.theme = "dusk";
  await transport.setSettings(settings);
  await tick();
  const before = messages.at(-1);
  await transport.writeTerminal(id, "theme-edit\r");
  await tick();
  const after = messages.at(-1);
  expect(after).toMatchObject({ type: "theme", shown: "dark", dark: { id: "dusk" } });
  const accent = (m: typeof after) => (m?.type === "theme" ? m.dark?.vars["--accent"] : null);
  expect(accent(before)).toBe("#e5c07b");
  expect(accent(after)).toBe("#c678dd");
});

test("names the keymap's problems as the service does, keeping the entries (28.7)", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  const keymap = { palette: "Hyper+P", palete: "Ctrl+J", comment: 3, settings: ["Ctrl+Alt+S"] };
  await transport.setSettings({ ...DEFAULT_SETTINGS, keymap });
  await tick();
  expect(messages.at(-1)).toEqual({
    type: "settings",
    settings: { ...DEFAULT_SETTINGS, keymap },
    problems: [
      'keymap.palette: "Hyper+P" is not a shortcut: "Hyper" is not a modifier',
      'keymap: Hive has no command "palete"',
      'keymap.comment: a shortcut is a text like "Ctrl+Alt+M" or a list of them',
    ],
  });
});

test("makes an account's folder by its name and deletes only its own (22.3)", async () => {
  const { transport, messages } = await connected();
  const last = () => messages.at(-1);
  const failed = (message: string) => ({ type: "settings_failed" as const, message });
  const accounts = () => {
    const m = last();
    return m?.type === "settings" ? m.settings.claude.accounts : null;
  };
  const work = { name: "Work", config_dir: `${MOCK_ACCOUNTS_DIR}/work`, hive_folder: true };
  await transport.createAccount("Work");
  await tick();
  expect(accounts()).toEqual([work]);
  for (const [name, message] of [
    ["Work", "Another account is named Work"],
    ["Default", "Another account is named Default"],
    ["work!", `${work.config_dir} exists already: give the account another name`],
    ["../..", '"../.." cannot name a folder: give the account a letter or a digit'],
  ]) {
    await transport.createAccount(name as string);
    await tick();
    expect(last()).toEqual(failed(message as string));
  }
  // An account of a folder the user chose is removed, never its folder.
  const mine = { name: "Mine", config_dir: "/home/user/.claude-mine" };
  const claude = { ...DEFAULT_SETTINGS.claude, accounts: [work, mine] };
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude });
  await transport.removeAccount(mine.config_dir, true);
  await tick();
  expect(last()).toEqual(failed(`Hive did not make ${mine.config_dir}: it is never deleted`));
  await transport.removeAccount("/nope", false);
  await tick();
  expect(last()).toEqual(failed("No Claude account has the folder /nope"));
  // One a space uses is refused (22.5).
  await transport.updateSpace("default", "Default", { ...NO_ENV, claude_account: work.config_dir });
  await transport.removeAccount(work.config_dir, true);
  await tick();
  const used = "Work is the Claude account of the space Default: choose another one for it first";
  expect(last()).toEqual(failed(used));
  await transport.updateSpace("default", "Default", NO_ENV);
  await transport.removeAccount(work.config_dir, true);
  await tick();
  expect(accounts()).toEqual([mine]);
});

test("each account's CLAUDE.md imports the user's, as the service makes it (33.22)", async () => {
  const { transport, messages } = await connected();
  const shared = async () => {
    await tick();
    const m = messages.at(-1);
    return m?.type === "shared" ? { instructions: m.instructions, error: m.error } : null;
  };
  const state = (config_dir: string, state: AccountInstructions["state"]) => ({
    config_dir,
    state,
    error: null,
  });
  const work = `${MOCK_ACCOUNTS_DIR}/work`;
  const mine = "/home/user/.claude-mine";
  await transport.createAccount("Work");
  await tick();
  const made = messages.at(-1);
  const accounts = made?.type === "settings" ? made.settings.claude.accounts : [];
  const claude = {
    ...DEFAULT_SETTINGS.claude,
    accounts: [...accounts, { name: "Mine", config_dir: mine }],
  };
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude });
  // Hive made Work's with the import; the folder the user chose has its own without it.
  await transport.getShared();
  expect(await shared()).toEqual({
    instructions: [state(work, "imported"), state(mine, "without")],
    error: null,
  });
  // Off: a folder Hive makes then gets none.
  const off = { ...claude, share_instructions: false };
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude: off });
  await transport.createAccount("Home");
  const home = `${MOCK_ACCOUNTS_DIR}/home`;
  await transport.getShared();
  expect((await shared())?.instructions).toEqual([
    state(work, "imported"),
    state(mine, "without"),
    state(home, "missing"),
  ]);
  // The button, whatever the switch: only an account's.
  await transport.importInstructions(mine);
  expect((await shared())?.instructions?.[1]).toEqual(state(mine, "imported"));
  // Turned on again: every folder Hive made gets it.
  const all = [...claude.accounts, { name: "Home", config_dir: home, hive_folder: true }];
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude: { ...claude, accounts: all } });
  await transport.getShared();
  expect((await shared())?.instructions?.[2]).toEqual(state(home, "imported"));
  await transport.importInstructions("/nope");
  const refused = await shared();
  expect(refused?.error).toBeNull();
  expect(refused?.instructions?.at(-1)).toEqual({
    config_dir: "/nope",
    state: "unreadable",
    error: "No Claude account has the folder /nope",
  });
});

test("terminals get their project's space's Claude account, or the one asked for", async () => {
  const { transport, messages } = await connected();
  const work = { name: "Work", config_dir: "/w/.claude" };
  const settings = {
    ...DEFAULT_SETTINGS,
    claude: { ...DEFAULT_SETTINGS.claude, accounts: [work] },
  };
  await transport.setSettings(settings);
  // A space's account must be an account (22.5); the usage shown follows the current space's.
  const env = (claude_account: string | null) => ({ ...NO_ENV, claude_account });
  await transport.updateSpace("default", "Default", env("/nope"));
  await tick();
  expect(messages.at(-1)).toEqual({
    type: "space_failed",
    message: "No Claude account has the folder /nope",
  });
  await transport.updateSpace("default", "Default", env("/w/.claude"));
  await tick();
  expect(messages.at(-1)).toEqual({ type: "session_usage", usage: null, week: null });
  const outputs: string[] = [];
  const decoder = new TextDecoder();
  const open = async (cwd: string, account?: { config_dir: string | null }) => {
    const index = outputs.push("") - 1;
    const onData = (b: Uint8Array) => {
      outputs[index] += decoder.decode(b);
    };
    const id = await transport.openTerminal(cwd, 80, 24, onData, account);
    await transport.writeTerminal(id, "echo $CLAUDE_CONFIG_DIR\r");
  };
  await open(SHOP);
  await open(SHOP, { config_dir: null });
  await open("/w");
  await tick();
  expect(outputs[0]).toContain("echo $CLAUDE_CONFIG_DIR\r\n/w/.claude");
  expect(outputs[1]).not.toContain("/w/.claude");
  expect(outputs[2]).not.toContain("/w/.claude");
  // An account a space uses is not removed, naming the space.
  const removed = {
    ...settings,
    claude: { accounts: [], default_name: "", share_sessions: false, share_instructions: true },
  };
  await transport.setSettings(removed);
  await tick();
  expect(messages.at(-1)).toEqual({
    type: "settings_failed",
    message: "Work is the Claude account of the space Default: choose another one for it first",
  });
  // Used by none, it is; an empty default name is "Default".
  await transport.updateSpace("default", "Default", env(null));
  await tick();
  expect(messages.at(-1)?.type === "session_usage" && messages.at(-1)).toMatchObject({
    usage: { used_percentage: 42 },
  });
  await transport.setSettings(removed);
  await tick();
  const last = messages.at(-1);
  expect(last?.type === "settings" && last.settings.claude).toEqual({
    accounts: [],
    default_name: "Default",
    share_sessions: false,
    share_instructions: true,
  });
});

test("answers the settings file's path and the diagnostics", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  await transport.openSettingsFile();
  await transport.getDiagnostics();
  await tick();
  const windows_path = "\\\\wsl.localhost\\Ubuntu\\home\\mock\\.config\\hive\\settings.json";
  expect(messages.slice(-2)).toEqual([
    { type: "editor_target", worktree: "", path: "", reveal: false, windows_path, error: null },
    { type: "diagnostics", ...MOCK_DIAGNOSTICS },
  ]);
  await transport.getShared();
  await transport.openShared();
  await tick();
  const shared = "\\\\wsl.localhost\\Ubuntu\\home\\mock\\.local\\share\\hive\\shared";
  expect(messages.slice(-2)).toEqual([
    { type: "shared", ...MOCK_SHARED },
    {
      type: "editor_target",
      worktree: "",
      path: "shared",
      reveal: false,
      windows_path: shared,
      error: null,
    },
  ]);
});

test("lists what uninstalling would remove, and removes nothing (23.5)", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  await transport.listUninstall(false, true);
  await transport.listUninstall(true, false);
  await transport.uninstall(false, false);
  await tick();
  const [all, kept, done] = messages.slice(-3);
  const paths = (m: ServiceMessage | undefined) =>
    m?.type === "uninstall_list" ? m.items.map((i) => `${i.kind} ${i.path}`) : [];
  expect(all).toMatchObject({ type: "uninstall_list", keep_data: false, accounts: true });
  expect(paths(all)).toContain(`account ${MOCK_ACCOUNTS_DIR}/work`);
  expect(paths(all)).toContain("data /home/mock/.hive/settings.json");
  expect(paths(all).at(-1)).toBe("app /Applications/Hive.app");
  expect(paths(kept).every((p) => !p.startsWith("data") && !p.startsWith("account"))).toBe(true);
  expect(paths(kept)).toContain("program /home/mock/.hive/bin");
  expect(mockUninstall(false, false).items.some((i) => i.kind === "account")).toBe(false);
  expect(mockUninstall(false, false).account_folders).toEqual([`${MOCK_ACCOUNTS_DIR}/work`]);
  expect(done).toEqual({ type: "uninstalled", failed: [] });
});

test("a scenario fails the connection instead", async () => {
  for (const [scenario, types] of [
    ["mismatch", ["version_mismatch"]],
    ["disconnected", ["disconnected"]],
    [
      "",
      [
        "welcome",
        "settings",
        "themes",
        "theme",
        "plugin_grammars",
        "layout",
        "plugins",
        "plugin_problems",
        "element_picker",
        "spaces",
        "projects",
        "session_usage",
      ],
    ],
    [
      "states",
      [
        "welcome",
        "settings",
        "themes",
        "theme",
        "plugin_grammars",
        "layout",
        "plugins",
        "plugin_problems",
        "element_picker",
        "spaces",
        "projects",
        ...MOCK_STATES.flatMap(([, state]) => [
          ...["agent_detected", "agent_state", "agent_usage"],
          ...(MOCK_CACHES[state] ? ["agent_cache"] : []),
        ]),
        "subagent_worktrees",
        "session_usage",
      ],
    ],
  ] as const) {
    const messages: ServiceMessage[] = [];
    await createMockTransport(scenario).connect((m) => messages.push(m));
    await tick();
    expect(messages.map((m): string => m.type)).toEqual([...types]);
  }
});

test("conflicts: shop's worktrees would conflict, each side telling of the other", async () => {
  const messages: ServiceMessage[] = [];
  await createMockTransport("conflicts").connect((m) => messages.push(m));
  await tick();
  expect(messages.filter((m) => m.type === "conflicts")).toEqual([MOCK_CONFLICTS]);
  const shop = MOCK_REPOS[0];
  expect(MOCK_CONFLICTS.project).toBe(shop?.id as string);
  const paths = shop?.worktrees.map((w) => w.path);
  expect(MOCK_CONFLICTS.worktrees.map((w) => w.path)).toEqual(paths?.slice(1) as string[]);
  expect(MOCK_CONFLICTS.worktrees[0]?.with.map((w) => w.worktree)).toEqual([
    paths?.[0],
    paths?.[2],
  ] as string[]);
});

test("states: shop also lists the worktree a subagent owns", async () => {
  const messages: ServiceMessage[] = [];
  await createMockTransport("states").connect((m) => messages.push(m));
  await tick();
  const listed = messages.find((m) => m.type === "projects");
  const shop = listed?.type === "projects" ? listed.projects[0] : undefined;
  expect(shop?.worktrees.map((w) => w.id).at(-1)).toBe(MOCK_OWN_WORKTREE);
  const owners = MOCK_STATES.flatMap(([, , subs]) => subs).filter((s) => s.worktree);
  expect(owners.map((s) => [s.id, s.worktree])).toEqual([["a3", MOCK_OWN_WORKTREE]]);
  // No agent runs there, so it shows under its subagent only.
  const owned = { type: "subagent_worktrees", worktrees: [MOCK_OWN_WORKTREE] };
  expect(messages.at(-2)).toEqual(owned as ServiceMessage);
  // Other scenarios keep the fake repositories as they are.
  expect(MOCK_REPOS[0].worktrees.map((w) => w.id)).not.toContain(MOCK_OWN_WORKTREE);
});

test("noise: feat-checkout changes files of every class, the other worktrees as ever (37.14)", async () => {
  const listed = async (scenario: string) => {
    const messages: ServiceMessage[] = [];
    const transport = createMockTransport(scenario);
    await transport.connect((m) => messages.push(m));
    const [, fixLogin, checkout] = MOCK_REPOS[0].worktrees;
    for (const w of [checkout, fixLogin]) await transport.listChanges(w?.path ?? "", "head");
    await tick();
    return messages.flatMap((m) => (m.type === "changes" ? [m.files.map((f) => f.class)] : []));
  };
  const [noisy, other] = await listed("noise");
  expect(noisy).toEqual(MOCK_NOISE.map((f) => f.class));
  expect(new Set(noisy)).toEqual(new Set(["generated", "docs", undefined, "renamed", "tests"]));
  const [usual, same] = await listed("");
  expect(usual).toEqual([undefined, undefined]);
  expect(other).toEqual(same as NonNullable<typeof same>);
});

test("projects are added from the fake repositories only", async () => {
  const transport = createMockTransport("empty");
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  expect(messages.at(-2)).toEqual({ type: "projects", projects: [] });
  const welcomed = messages.length;

  const [shop] = MOCK_REPOS;
  await transport.addProject(shop.path);
  await transport.addProject(shop.path);
  await transport.addProject("/nope");
  await transport.listProjects();
  await tick();
  const spaces: ServiceMessage = {
    type: "spaces",
    spaces: [space("default", "Default", [SHOP])],
    current: "default",
  };
  expect(messages.slice(welcomed)).toEqual([
    spaces,
    { type: "project_added", project: shop },
    spaces,
    { type: "project_added", project: shop },
    {
      type: "add_project_failed",
      path: "/nope",
      error: "not_found",
      message: "cannot open /nope: No such file or directory (os error 2)",
    },
    spaces,
    { type: "projects", projects: [shop] },
  ]);
  expect(shop.worktrees.map((w) => [w.name, w.branch, w.main, w.claude])).toEqual([
    ["main", "main", true, false],
    ["fix-login", "worktree-fix-login", false, true],
    ["feat-checkout", "worktree-feat-checkout", false, true],
  ]);
});

// The mock shell's OSC 133 marks (17.25): its prompt, a command's start and end.
const A = "\x1b]133;A\x07";
const C = "\x1b]133;C\x07";
const D = (exit: number) => `\x1b]133;D;${exit}\x07`;

test("the mock shell marks its prompts and commands; false fails", async () => {
  const { transport, id, output } = await opened();
  await transport.writeTerminal(id, "false\r");
  expect(output()).toBe(`${A}mock$ false\r\n${C}false\r\n${D(1)}${A}mock$ `);
});

test("each write to a terminal is recorded by its id, as sent (29.7)", async () => {
  const { transport, id } = await opened();
  MOCK_INPUT.delete(id);
  await transport.writeTerminal(id, "a");
  await transport.writeTerminal(id, "ã\r");
  await transport.writeTerminal(9999, "nowhere");
  expect(MOCK_INPUT.get(id)).toEqual(["a", "ã\r"]);
  expect(MOCK_INPUT.has(9999)).toBe(false);
});

test("a program that reads nothing (`sleep`) holds 4 MiB typed, then refuses more (Q17)", async () => {
  const { transport, messages, id, output } = await opened();
  await transport.writeTerminal(id, "sleep\r");
  const before = output();
  MOCK_INPUT.delete(id);
  // Up to the cap it is taken, unread and not echoed; "é" is two bytes.
  await transport.writeTerminal(id, "x".repeat(INPUT_CAP - 3));
  await transport.writeTerminal(id, "é");
  await transport.writeTerminal(id, "y");
  await tick();
  expect(messages.filter((m) => m.type === "error")).toEqual([]);
  expect(MOCK_INPUT.get(id)?.length).toBe(3);
  expect(output()).toBe(before);
  // Past it: refused, the app told on the terminal's channel.
  await transport.writeTerminal(id, "z");
  await tick();
  expect(messages.filter((m) => m.type === "error")).toEqual([
    {
      type: "error",
      channel: id,
      message:
        "Not sent to the terminal: its program has not read the 4 MiB of input already waiting for it",
    },
  ]);
  expect(MOCK_INPUT.get(id)?.length).toBe(3);
});

test("more than 4 MiB written at once is refused whole, even to a shell that reads (32.8p)", async () => {
  const { transport, messages, id, output } = await opened();
  const before = output();
  MOCK_INPUT.delete(id);
  await transport.writeTerminal(id, "x".repeat(INPUT_CAP + 1));
  await tick();
  expect(messages.filter((m) => m.type === "error")).toEqual([
    {
      type: "error",
      channel: id,
      message: "Not sent to the terminal: more than 4 MiB at once, more than its input holds",
    },
  ]);
  expect(MOCK_INPUT.has(id)).toBe(false);
  expect(output()).toBe(before);
});

test("`copy-files` stands in for files copied in Finder, as the app side reads them (18.3)", async () => {
  const { transport, id } = await opened();
  expect(await transport.pastedFiles()).toBe("");
  await transport.writeTerminal(id, "copy-files /tmp/My\\ Shot.png /tmp/b \r");
  expect(await transport.pastedFiles()).toBe("/tmp/My\\ Shot.png /tmp/b ");
  await transport.writeTerminal(id, "copy-files\r");
  expect(await transport.pastedFiles()).toBe("");
});

test("typed stand-ins send a terminal's progress, long command and notification", async () => {
  const { transport, messages, id } = await opened();
  const typed = ["progress normal 40", "progress indeterminate", "long-command 2 75"];
  for (const line of [...typed, "osc-notify make;done", "osc-notify bare"]) {
    await transport.writeTerminal(id, `${line}\r`);
  }
  await tick();
  expect(messages.slice(-5)).toEqual([
    { type: "terminal_progress", channel: id, state: "normal", value: 40 },
    { type: "terminal_progress", channel: id, state: "indeterminate", value: 0 },
    { type: "command_finished", channel: id, exit: 2, secs: 75 },
    { type: "terminal_notification", channel: id, title: "make", body: "done", notify: true },
    { type: "terminal_notification", channel: id, title: "bare", body: "", notify: true },
  ]);
});

test("an agent is kept pending, reminded of and left alone again, as the service does (36.9)", async () => {
  const { transport, messages, id } = await opened();
  await transport.writeTerminal(id, "claude\r");
  await tick();
  const agent = `mock-session-${id}`;
  const last = () => {
    const m = messages.at(-1);
    return (
      m?.type === "agent_state" && [m.state, m.pending, m.kept, m.remind_at, m.alert, m.notify]
    );
  };
  const mark = async (mark: AgentMark) => {
    await transport.markAgent(agent, mark, null);
    await tick();
  };
  const [state] = last() || [];
  await mark({ kind: "keep" });
  expect(last()).toEqual([state, true, true, undefined, null, false]);
  const later = Date.now() + 60_000;
  await mark({ kind: "remind", at_ms: later });
  expect(last()).toEqual([state, false, undefined, later, null, false]);
  await mark({ kind: "clear" });
  expect(last()).toEqual([
    state,
    agentStatus(state as AgentState).pending,
    undefined,
    undefined,
    null,
    false,
  ]);
  // One that comes alerts; one replaced meanwhile never comes.
  await mark({ kind: "remind", at_ms: Date.now() + 30 });
  await mark({ kind: "remind", at_ms: Date.now() + 60 });
  const before = messages.length;
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(last()).toEqual([state, true, undefined, undefined, "waiting", true]);
  expect(messages.length).toBe(before + 1);
  await transport.markAgent("gone", { kind: "keep" }, null);
  await tick();
  expect(messages.at(-1)).toEqual({ type: "error", message: "That agent is no longer running" });
});

test("what the open terminals use names each one's worktree and its agent, by its title once it has one (37.7)", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport();
  await transport.connect((m) => messages.push(m));
  await transport.listProjects();
  await tick();
  const repo = MOCK_REPOS[0]?.path ?? "";
  const plain = await transport.openTerminal("/tmp", 80, 24, () => {});
  const id = await transport.openTerminal(repo, 80, 24, () => {});
  await transport.writeTerminal(id, "claude\r");
  await tick();
  /** Each terminal of a new sample: where it is and its agent. */
  const measured = async () => {
    await transport.watchResources(null);
    await tick();
    await transport.unwatchResources(null);
    const last = messages.filter((m) => m.type === "resources").at(-1);
    return last?.terminals.map((t) => [t.id, t.cwd, t.worktree, t.agent]);
  };
  const agent = `mock-session-${id}`;
  expect(await measured()).toEqual([
    [id, repo, repo, { id: agent, title: null }],
    [plain, "/tmp", null, null],
  ]);
  await transport.writeTerminal(id, "title fix the login\r");
  await tick();
  expect((await measured())?.[0]?.[3]).toEqual({ id: agent, title: "fix the login" });
});

test("agents stopped by one reason are one group, the first alone alerting (36.11)", async () => {
  const { transport, messages } = await connected();
  const stop = async (reason: string) => {
    const id = await transport.openTerminal("/tmp", 80, 24, () => {});
    await transport.writeTerminal(id, `claude\rstate error ${reason}\r`);
    await tick();
    const m = messages.flatMap((m) => (m.type === "agent_state" ? [m] : [])).at(-1);
    return [m?.stop, m?.notify, m?.quiet, m?.asks];
  };
  const limit = { reason: "rate_limit", group: 1, account: "Work" } as const;
  expect(await stop("rate_limit")).toEqual([limit, true, undefined, undefined]);
  expect(await stop("rate_limit")).toEqual([limit, false, true, undefined]);
  const server = { reason: "server_error", group: 2, account: "Work" } as const;
  expect(await stop("server_error")).toEqual([server, true, undefined, undefined]);
});

test("a silenced space's agents alert quietly, but one asking for an action (36.15)", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport();
  await transport.connect((m) => messages.push(m));
  await transport.listProjects();
  await tick();
  const id = await transport.openTerminal(MOCK_REPOS[0]?.path ?? "", 80, 24, () => {});
  await tick();
  await transport.writeTerminal(id, "claude\r");
  await tick();
  /** The alert, `notify` and `quiet` of the agent's state once `lines` moved it there. */
  const after = async (...lines: string[]) => {
    for (const line of lines) await transport.writeTerminal(id, `${line}\r`);
    await tick();
    const m = messages.filter((m) => m.type === "agent_state").at(-1);
    return [m?.alert, m?.notify, m?.quiet];
  };
  const silences = () => messages.flatMap((m) => (m.type === "silences" ? [m.spaces] : []));
  const finishes = () => after("work", "state waiting_you");
  const fails = () => after("work", "state error");
  const alerts = [await finishes(), await fails()];
  expect(alerts).toEqual([
    ["finished", true, undefined],
    ["action", true, undefined],
  ]);
  const on = { until_ms: null, except_actions: true };
  await transport.silenceSpace("default", on);
  await tick();
  expect(silences()).toEqual([{ default: on }]);
  expect(await finishes()).toEqual(["finished", false, true]);
  expect(await fails()).toEqual(["action", true, undefined]);
  await transport.silenceSpace("default", { ...on, except_actions: false });
  expect(await fails()).toEqual(["action", false, true]);
  // A reminder the user set comes all the same.
  const agent = `mock-session-${id}`;
  await transport.markAgent(agent, { kind: "remind", at_ms: Date.now() }, null);
  await wait(30);
  expect(await after()).toEqual(["waiting", true, undefined]);
  await transport.silenceSpace("default", null);
  await tick();
  expect(silences().at(-1)).toEqual({});
  expect([await finishes(), await fails()]).toEqual(alerts);
  // One with a time ends by itself; one replaced meanwhile does not end the new one.
  await transport.silenceSpace("default", { until_ms: Date.now() + 50, except_actions: true });
  await transport.silenceSpace("default", { until_ms: Date.now() + 2000, except_actions: true });
  await wait(500);
  expect(Object.keys(silences().at(-1) ?? {})).toEqual(["default"]);
  await wait(2000);
  expect(silences().at(-1)).toEqual({});
  await transport.silenceSpace("gone", null);
  await tick();
  expect(messages.at(-1)).toEqual({
    type: "space_failed",
    message: "That space is no longer there",
  });
});

test("a typed stand-in makes an agent look stuck until its next state (37.6)", async () => {
  const { transport, messages, id } = await opened();
  // Not an agent's terminal yet: nothing.
  await transport.writeTerminal(id, "stuck long 40\r");
  await transport.writeTerminal(id, "claude\r");
  const said = async (line: string) => {
    await transport.writeTerminal(id, `${line}\r`);
    await tick();
    const states = messages.flatMap((m) => (m.type === "agent_state" ? [m] : []));
    return states.at(-1);
  };
  const again = { kind: "repeating", tool: "Bash", times: 5, secs: 180 } as const;
  expect(await said("stuck repeating 5")).toMatchObject({ stuck: again, alert: null });
  const long = (await said("stuck long 40"))?.stuck;
  if (long?.kind !== "long") throw new Error("not long");
  expect(Math.round((Date.now() - long.since_ms) / 60_000)).toBe(40);
  for (const line of ["stuck", "stuck long", "stuck odd 3", "hello"]) {
    expect((await said(line))?.stuck).toBeUndefined();
  }
});

test("a typed stand-in has an agent meet an alert rule, told as the rule asks (37.9)", async () => {
  const { transport, messages, id } = await opened();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.agents.alert_rules = [{ name: "My rule", when: "stuck", tone: true, notify: true }];
  await transport.setSettings(settings);
  // Not an agent's terminal yet: nothing.
  await transport.writeTerminal(id, "rule My rule\r");
  await transport.writeTerminal(id, "claude\r");
  await transport.writeTerminal(id, "rule My rule\r");
  await transport.writeTerminal(id, "rule Other\r");
  await tick();
  const alerts = messages.flatMap((m) =>
    m.type === "rule_alert" ? [[m.channel, m.rule, m.tone, m.notify]] : [],
  );
  expect(alerts).toEqual([
    [id, "My rule", true, true],
    [id, "Other", false, false],
  ]);
});

test("a wrong alert rule is refused, and one already there is told with the settings (37.9)", async () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  const bad = { name: "Bad", when: "file" } as unknown as AlertRule;
  settings.agents.alert_rules = [bad];
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport(null, null, { settings });
  await transport.connect((m) => messages.push(m));
  await tick();
  const problems = ["agents.alert_rules[0]: needs a `pattern`"];
  expect(messages).toContainEqual({ type: "settings", settings, problems });
  const next = structuredClone(settings);
  next.agents.alert_rules.push({ name: "bad", when: "command", text: "" });
  await transport.setSettings(next);
  await tick();
  const message = "The alert rule needs a `text`";
  expect(messages.at(-1)).toEqual({ type: "settings_failed", message });
});

test("typed stand-ins start and end an agent's background commands (28.8)", async () => {
  const { transport, messages, id } = await opened();
  // Not an agent's terminal yet: nothing.
  await transport.writeTerminal(id, "bg-start b0 sleep 1\r");
  await transport.writeTerminal(id, "claude\r");
  await tick();
  const agent = `mock-session-${id}`;
  const states = () =>
    messages.flatMap((m) => (m.type === "agent_state" && m.id === agent ? [m] : []));
  expect(states().every((m) => m.background === undefined)).toBe(true);
  for (const line of ["bg-start b1 npm run dev", "bg-start b2 make", "bg-start b3 x", "bg-start"]) {
    await transport.writeTerminal(id, `${line}\r`);
  }
  await tick();
  const listed = () =>
    states()
      .at(-1)
      ?.background?.map((c) => [c.id, c.command, c.ended?.alert]);
  expect(listed()).toEqual([
    ["b1", "npm run dev", undefined],
    ["b2", "make", undefined],
    ["b3", "x", undefined],
  ]);
  jest.useFakeTimers();
  try {
    for (const line of [
      "bg-end b1 completed 0",
      "bg-end b2 completed 3",
      "bg-end b3",
      "bg-end b9",
    ]) {
      await transport.writeTerminal(id, `${line}\r`);
    }
    // A typed line sets the agent working: the list stays on that state too.
    await transport.writeTerminal(id, "hello\r");
    jest.advanceTimersByTime(0);
    expect(listed()).toEqual([
      ["b1", "npm run dev", "quiet"],
      ["b2", "make", "failed"],
      ["b3", "x", "quiet"],
    ]);
    const ended = messages.flatMap((m) =>
      m.type === "background_finished" ? [[m.id, m.status, m.exit, m.alert, m.notify]] : [],
    );
    expect(ended).toEqual([
      ["b1", "completed", 0, "quiet", false],
      ["b2", "completed", 3, "failed", true],
      ["b3", "unknown", null, "quiet", false],
    ]);
    // Ended ones leave after 10 s. The state they send then is a zero timer set inside that
    // timer, which bun runs 1 ms later.
    jest.advanceTimersByTime(10_000);
    jest.advanceTimersByTime(1);
    expect(states().at(-1)?.background).toBeUndefined();
  } finally {
    jest.useRealTimers();
  }
});

test("a terminal prints a prompt, echoes input and repeats the line", async () => {
  const { transport, messages, id, output } = await opened();
  expect(id).toBe(1);
  expect(messages.at(-1)).toEqual({
    type: "terminal_opened",
    channel: 1,
    worktree: null,
    account: "Default",
  });
  expect(output()).toBe(`${A}mock$ `);
  await transport.writeTerminal(id, "hi\r\r");
  expect(output()).toBe(`${A}mock$ hi\r\n${C}hi\r\n${D(0)}${A}mock$ \r\n${A}mock$ `);
  await transport.resizeTerminal(id, 100, 30);
  expect(await transport.openTerminal("/", 1, 1, () => {})).toBe(2);
  // A renamed default account is named as configured (21.4/21.7).
  const claude = { ...DEFAULT_SETTINGS.claude, default_name: "Personal" };
  await transport.setSettings({ ...DEFAULT_SETTINGS, claude });
  await transport.openTerminal("/", 1, 1, () => {});
  await tick();
  expect(messages.at(-1)).toMatchObject({ type: "terminal_opened", account: "Personal" });
});

test("exit ends the terminal with code 0 and close with no code", async () => {
  const { transport, messages, id, output } = await opened();
  await transport.writeTerminal(id, "exit\rignored");
  await tick();
  expect(messages.at(-1)).toEqual({ type: "terminal_exited", channel: id, code: 0 });
  expect(output()).toBe(`${A}mock$ exit`);

  const second = await transport.openTerminal("/", 1, 1, () => {});
  await transport.closeTerminal(second);
  await transport.closeTerminal(second);
  await transport.writeTerminal(second, "x");
  await tick();
  expect(messages.filter((m) => m.type === "terminal_exited")).toEqual([
    { type: "terminal_exited", channel: id, code: 0 },
    { type: "terminal_exited", channel: second, code: null },
  ]);
});

test("a held terminal comes back with its agent, or ends: its time over, ten newer, its worktree removed", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport("normal", undefined, { hold: 40 });
  await transport.connect((m) => messages.push(m));
  const [shop] = MOCK_REPOS;
  const W = shop.worktrees[1].path;
  const open = (cwd = "/w") => transport.openTerminal(cwd, 80, 24, () => {});
  const told = async (id: number) => {
    await tick();
    const of = messages
      .splice(0)
      .filter((m) => m.type === "agent_state" || ("channel" in m && m.channel === id));
    return of.map((m) =>
      m.type === "terminal_held" ? m.held : m.type === "agent_state" ? m.state : m.type,
    );
  };
  const agent = await open(W);
  await transport.writeTerminal(agent, "claude\r");
  await transport.writeTerminal(agent, "hi\r");
  await tick();
  messages.length = 0;
  await transport.holdTerminal(agent);
  expect((await told(agent)).sort()).toEqual(["agent_removed", true]);
  await transport.undoClose(agent);
  const back = await told(agent);
  expect(back).toEqual(["agent_detected", "working"]);
  // One without an agent says nothing; one not held, or not open, neither.
  const plain = await open();
  await told(plain);
  await transport.holdTerminal(plain);
  await transport.undoClose(plain);
  await transport.undoClose(plain);
  await transport.undoClose(999);
  expect(await told(plain)).toEqual([true]);
  await transport.holdTerminal(999);
  expect(await told(999)).toEqual([false]);
  // Taken back, its time is no more.
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(await told(plain)).toEqual([]);
  await transport.holdTerminal(plain);
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(await told(plain)).toEqual([true, false, "terminal_exited"]);
  // A new connection has none of the one before: they are over, and nothing is said of them.
  const lost = await open();
  await transport.holdTerminal(lost);
  await transport.connect((m) => messages.push(m));
  await transport.holdTerminal(lost);
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(await told(lost)).toEqual(["terminal_opened", true, false]);
  // The oldest ends once ten newer ones are held.
  const many = [];
  for (let i = 0; i < 11; i++) many.push(await open());
  for (const id of many.slice(0, 10)) await transport.holdTerminal(id);
  expect(await told(many[0] as number)).toEqual(["terminal_opened", true]);
  await transport.holdTerminal(many[10] as number);
  expect(await told(many[0] as number)).toEqual([false, "terminal_exited"]);
  // One held in a worktree ends before it goes.
  await transport.closeTerminal(agent);
  const inside = await open(W);
  await transport.holdTerminal(inside);
  await transport.removeWorktree(W, false);
  expect(await told(inside)).toEqual(["terminal_opened", true, false, "terminal_exited"]);
});

test("a worktree is archived and comes back in its project, its session no longer running (38.13)", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport("normal");
  await transport.connect((m) => messages.push(m));
  const [shop] = MOCK_REPOS;
  const login = shop.worktrees[1] as Project["worktrees"][number];
  await tick();
  const answer = async <T extends ServiceMessage["type"]>(type: T, request: Promise<void>) => {
    messages.length = 0;
    await request;
    await tick();
    const found = messages.find((m) => m.type === type);
    if (!found) throw new Error(`no ${type} in ${messages.map((m) => m.type)}`);
    return found as Extract<ServiceMessage, { type: T }>;
  };
  const names = (project: Project) => project.worktrees.map((w) => w.name);
  const main = await answer("archive_plan", transport.planArchive(shop.path));
  expect(main.error).toBe(`${shop.path} is the project's main worktree`);
  const plan = await answer("archive_plan", transport.planArchive(login.path));
  expect(plan).toMatchObject({ branch: login.branch, error: null });
  const gone = await answer(
    "worktree_removed",
    transport.archiveWorktree(login.path, plan.token, []),
  );
  expect(names(gone.project)).not.toContain(login.name);
  const kept = messages.flatMap((m) => (m.type === "archives" ? m.archives : []))[0];
  expect(kept).toMatchObject({ name: login.name, project: shop.id });
  const back = await answer("archive_restore_plan", transport.planArchiveRestore(kept?.id ?? 0));
  expect(back).toMatchObject({ path: login.path, branch: login.branch });
  expect(back.resume).not.toBeNull();
  const made = await answer(
    "worktree_created",
    transport.restoreArchive(back.id, back.path, back.branch),
  );
  expect([names(made.project).at(-1), made.path]).toEqual([login.name, login.path]);
  // What ran there ended with it: its session goes on with no fork.
  const resume = { id: back.resume as string, fork: false, typed: true, cwd: back.path };
  messages.length = 0;
  const id = await transport.resumeSession(resume, 80, 24, () => {});
  await tick();
  expect(messages.map((m) => m.type)).not.toContain("resume_session_failed");
  expect(MOCK_INPUT.get(id)?.at(-1)).toBe(`claude --resume ${back.resume}`);
  // A review is brought back or discarded instead.
  await answer("worktree_created", transport.createReview(back.path));
  const of = messages.flatMap((m) => (m.type === "worktree_created" ? [m.path] : []))[0] ?? "";
  const refused = await answer("archive_plan", transport.planArchive(of));
  expect(refused.error).toStartWith("This is a review");
});

test("a worktree renamed, or a project removed, ends the terminals held in it: closed, they are not in use", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport("normal", undefined, { hold: 60_000 });
  await transport.connect((m) => messages.push(m));
  const [shop] = MOCK_REPOS;
  const [main, login] = shop.worktrees;
  const renames = () => transport.renameWorktree(login.path, "renamed");
  const removes = () => transport.removeProject(shop.id);
  for (const [cwd, go] of [
    [login.path, renames],
    [main.path, removes],
  ] as const) {
    const id = await transport.openTerminal(cwd, 80, 24, () => {});
    await transport.holdTerminal(id);
    await tick();
    messages.length = 0;
    await go();
    await tick();
    expect(messages.map((m) => m.type)).toContain("terminal_exited");
    expect(messages.filter((m) => m.type.endsWith("_failed"))).toEqual([]);
  }
});

test("a refused rename or removal keeps the held terminal, and its Undo", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport("normal", undefined, { hold: 60_000 });
  await transport.connect((m) => messages.push(m));
  const [shop] = MOCK_REPOS;
  const [, login, checkout] = shop.worktrees;
  const group = MOCK_GROUP[0]?.id ?? "";
  await transport.addProject(group);
  await tick();
  const grouped = MOCK_GROUP.find((p) => p.parent) as Project;
  const asked: [string, () => Promise<void>][] = [
    [login.path, () => transport.renameWorktree(login.path, checkout.name)],
    [login.path, () => transport.renameWorktree(login.path, "Not a name")],
    [grouped.worktrees[0]?.path ?? "", () => transport.removeProject(grouped.id)],
  ];
  for (const [cwd, ask] of asked) {
    const id = await transport.openTerminal(cwd, 80, 24, () => {});
    await transport.holdTerminal(id);
    await tick();
    messages.length = 0;
    await ask();
    await tick();
    expect(messages.map((m) => m.type)).toEqual([expect.stringMatching(/_failed$/)]);
    messages.length = 0;
    await transport.undoClose(id);
    await transport.closeTerminal(id);
    await tick();
    // Undone, then closed for good: it was still there.
    expect(messages.map((m) => m.type)).toContain("terminal_exited");
  }
  // The group goes with its repositories, and what was held in one ends first.
  const id = await transport.openTerminal(asked[2]?.[0] ?? "", 80, 24, () => {});
  await transport.holdTerminal(id);
  await tick();
  messages.length = 0;
  await transport.removeProject(group);
  await tick();
  const types = messages.map((m) => m.type);
  expect(types).toContain("terminal_exited");
  expect(types).not.toContain("remove_project_failed");
});

test("claude detects an idle agent where the terminal is; lines set it working; exit removes it first", async () => {
  const { transport, messages } = await connected();
  const [shop] = MOCK_REPOS;
  const id = await transport.openTerminal(shop.path, 80, 24, () => {});
  await transport.writeTerminal(id, "cd .claude/worktrees/fix-login\rclaude\r\r");
  await transport.writeTerminal(id, "cd /tmp\rclaude\r");
  await tick();
  const fixLogin = `${shop.path}/.claude/worktrees/fix-login`;
  const agent = { type: "agent_detected", channel: id, id: "mock-session-1" } as const;
  // Its terminal is placed in the deepest worktree holding its folder.
  const inside = await transport.openTerminal(`${fixLogin}/src`, 80, 24, () => {});
  await tick();
  const placed = {
    type: "terminal_opened",
    channel: inside,
    worktree: fixLogin,
    account: "Default",
  };
  expect(messages).toContainEqual(placed as ServiceMessage);
  const state = (state: AgentState, activity: string | null = null): ServiceMessage => ({
    type: "agent_state",
    id: agent.id,
    ...agentStatus(state, activity, expect.any(Number)),
    subagents: [],
  });
  expect(messages.filter((m) => m.type.startsWith("agent"))).toEqual([
    { ...agent, project: shop.id, worktree: fixLogin, cwd: fixLogin },
    state("idle"),
    // The empty line sent nothing; `cd /tmp` and the second `claude` are prompts.
    state("working", "cd /tmp"),
    state("working", "claude"),
    { ...agent, project: null, worktree: null, cwd: "/tmp" },
    state("idle"),
  ]);
  // `state <state>` moves it there after the line set it working; an unknown state does not.
  // Entering a state that waits for the user alerts; working → waiting for you finished.
  await transport.writeTerminal(id, "state error\rstate bogus\rstate waiting_you\r");
  await tick();
  const alerts = messages.slice(-5).map((m) => m.type === "agent_state" && [m.state, m.alert]);
  expect(alerts).toEqual([
    ["working", null],
    ["error", "action"],
    ["working", null],
    ["working", null],
    ["waiting_you", "finished"],
  ]);
  // The rest of the line is what it asks (36.10).
  await transport.writeTerminal(id, "state waiting_permission make all\rstate waiting_you\r");
  await tick();
  const asked = messages.slice(-4).map((m) => m.type === "agent_state" && [m.state, m.asks]);
  expect(asked).toEqual([
    ["working", undefined],
    ["waiting_permission", "make all"],
    ["working", undefined],
    ["waiting_you", undefined],
  ]);
  await transport.writeTerminal(id, "exit\r");
  await tick();
  expect(messages.slice(-2)).toEqual([
    { type: "agent_removed", channel: id, id: "mock-session-1" },
    { type: "terminal_exited", channel: id, code: 0 },
  ]);
});

test("/clear in an agent ends its session, clears the screen and starts a new session (20.3)", async () => {
  const { transport, messages } = await connected();
  const printed: string[] = [];
  const decoder = new TextDecoder();
  const id = await transport.openTerminal("/w", 80, 24, (b) => printed.push(decoder.decode(b)));
  // Without an agent it is a line like any other.
  await transport.writeTerminal(id, "/clear\rclaude\r/clear\r");
  await tick();
  const sessions = messages.flatMap((m) =>
    m.type === "agent_detected" || m.type === "agent_removed" ? [[m.type, m.id]] : [],
  );
  expect(sessions).toEqual([
    ["agent_detected", "mock-session-1"],
    ["agent_removed", "mock-session-1"],
    ["agent_detected", "mock-session-1-clear"],
  ]);
  expect(printed.filter((p) => p === "\x1b[2J\x1b[3J\x1b[H")).toHaveLength(1);
});

test("title names a running agent's session; without an agent it is a line like any other", async () => {
  const { transport, messages } = await connected();
  const id = await transport.openTerminal("/w", 80, 24, () => {});
  await transport.writeTerminal(id, "title early\rclaude\rtitle fix the login\r");
  await tick();
  expect(messages.filter((m) => m.type === "agent_title")).toEqual([
    { type: "agent_title", channel: id, id: "mock-session-1", title: "fix the login" },
  ]);
});

test("hive badge sets and clears the terminal's badge", async () => {
  const { transport, messages } = await connected();
  const id = await transport.openTerminal("/w", 80, 24, () => {});
  await tick();
  messages.length = 0;
  await transport.writeTerminal(id, "hive badge  db tests \rhive badge --clear\r");
  await tick();
  expect(messages).toEqual([
    { type: "badge", channel: id, text: "db tests" },
    { type: "badge", channel: id, text: "" },
  ]);
});

test("worktree-remove drops that Claude worktree and sends the new list", async () => {
  const { transport, messages } = await connected();
  const [shop, api] = MOCK_REPOS;
  const id = await transport.openTerminal(shop.path, 80, 24, () => {});
  await tick();
  messages.length = 0;
  // "main" is no Claude worktree, so it stays.
  await transport.writeTerminal(id, "worktree-remove fix-login\rworktree-remove main\r");
  await tick();
  const names = (m: ServiceMessage) =>
    m.type === "projects" ? m.projects.map((p) => p.worktrees.map((w) => w.name)) : [];
  expect(messages.map(names)).toEqual([
    [
      ["main", "feat-checkout"],
      ["main", "refactor-auth"],
    ],
    [
      ["main", "feat-checkout"],
      ["main", "refactor-auth"],
    ],
  ]);
  // The shared fake repositories are left alone.
  expect(shop.worktrees.map((w) => w.name)).toEqual(["main", "fix-login", "feat-checkout"]);
  expect(api.worktrees).toHaveLength(2);
});

test("agent states carry the service's urgency and pending flag", () => {
  const calm = ["ended", "idle", "working", "with_subagents"] as const;
  const pending = [
    "waiting_you",
    "error",
    "waiting_answer",
    "waiting_plan",
    "waiting_permission",
  ] as const;
  const doing = {
    activity: null,
    since_ms: 0,
    interrupted: false,
    alert: null,
    notify: false,
  };
  expect([...calm, ...pending].map((s) => agentStatus(s))).toEqual([
    { state: "ended", urgency: 0, pending: false, ...doing },
    { state: "idle", urgency: 1, pending: false, ...doing },
    { state: "working", urgency: 2, pending: false, ...doing },
    { state: "with_subagents", urgency: 3, pending: false, ...doing },
    { state: "waiting_you", urgency: 4, pending: true, ...doing },
    { state: "error", urgency: 5, pending: true, ...doing },
    { state: "waiting_answer", urgency: 6, pending: true, ...doing },
    { state: "waiting_plan", urgency: 7, pending: true, ...doing },
    { state: "waiting_permission", urgency: 8, pending: true, ...doing },
  ]);
  expect(agentStatus("working", "Run tests", 7)).toMatchObject({
    activity: "Run tests",
    since_ms: 7,
  });
});

test("a project added since lists its main branch", async () => {
  const { transport, messages } = await connected();
  await transport.createProject("/home/user", "blog", true);
  await tick();
  messages.length = 0;
  await transport.listBranches("/home/user/blog");
  await tick();
  const branches = { local: ["main"], remote: [], current: "main", error: null };
  expect(messages).toEqual([{ type: "branches", project: "/home/user/blog", ...branches }]);
});

test("branches, name checks and new worktrees for the dialog", async () => {
  const { transport, messages } = await connected();
  const [shop, , dotfiles] = MOCK_REPOS;
  const before = structuredClone(shop);
  messages.length = 0;
  await transport.listBranches(shop.id);
  await transport.listBranches(dotfiles.id);
  await transport.validateWorktreeName(shop.id, "");
  await transport.validateWorktreeName(shop.id, "fix-login");
  await transport.createWorktree(shop.id, "fix-cart", "main");
  await transport.createWorktree(shop.id, "fix-cart", null);
  await tick();
  const path = `${shop.path}/.claude/worktrees/fix-cart`;
  const created = messages[4] as Extract<ServiceMessage, { type: "worktree_created" }>;
  expect(messages).toEqual([
    { type: "branches", project: shop.id, ...MOCK_BRANCHES[shop.id], current: "main", error: null },
    {
      type: "branches",
      project: dotfiles.id,
      local: [],
      remote: [],
      current: null,
      error: `${dotfiles.id} is not a followed project`,
    },
    {
      type: "worktree_name_validated",
      project: shop.id,
      name: "",
      folder: ".claude/worktrees/<name>/",
      branch: "worktree-<name>",
      error: `invalid worktree name "": use lowercase letters, digits, '.', '_' and '-', starting with a letter or digit`,
    },
    {
      type: "worktree_name_validated",
      project: shop.id,
      name: "fix-login",
      folder: ".claude/worktrees/fix-login/",
      branch: "worktree-fix-login",
      error: `worktree "fix-login" already exists at ${shop.path}/.claude/worktrees/fix-login`,
    },
    created,
    {
      type: "create_worktree_failed",
      project: shop.id,
      name: "fix-cart",
      message: `worktree "fix-cart" already exists at ${path}`,
    },
  ]);
  expect(created.path).toBe(path);
  expect(created.notes).toEqual([]);
  expect(created.project.worktrees.at(-1)?.path).toBe(path);
  // The shared fake repositories are never changed.
  expect(shop).toEqual(before);
  await transport.listProjects();
  await tick();
  expect(messages.at(-1)).toEqual({ type: "projects", projects: [created.project, MOCK_REPOS[1]] });
  // Adding a project again answers its current worktrees.
  await transport.addProject(shop.path);
  await tick();
  expect(messages.at(-1)).toEqual({ type: "project_added", project: created.project });
});

test("?mock=load replays a recording into each terminal and marks every echo", async () => {
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async () =>
    new Response('{"version":2}\n[0,"o","one "]\n[0.05,"o","two"]')) as unknown as typeof fetch;
  try {
    const transport = createMockTransport("load", "/rec.cast");
    await transport.connect(() => {});
    const out = ["", ""];
    const decoder = new TextDecoder();
    const a = await transport.openTerminal("/w", 80, 24, (bytes) => {
      out[0] += decoder.decode(bytes);
    });
    const b = await transport.openTerminal("/w", 80, 24, (bytes) => {
      out[1] += decoder.decode(bytes);
    });
    await transport.writeTerminal(a, "x");
    expect(out[0]).toBe(`x${ECHO_MARK}`);
    // The second terminal starts later; closed before its second event, it stops there.
    await wait(LOAD_START_MS + b * LOAD_STAGGER_MS + 20);
    await transport.closeTerminal(b);
    await wait(100);
    expect(out).toEqual([`x${ECHO_MARK}${A}mock$ one two`, `${A}mock$ one `]);
  } finally {
    globalThis.fetch = realFetch;
  }
});

test("a watched worktree lists its files and again after a touch in its terminal", async () => {
  const { transport, messages } = await connected();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  const fix = (shop.worktrees[1] as { path: string }).path;
  const filesOf = () => messages.filter((m) => m.type === "files" || m.type === "error");
  await transport.watchWorktree("/nowhere", "head");
  await transport.watchWorktree(shop.path, "head");
  await tick();
  const [refused, main] = filesOf();
  const message = "/nowhere is not a worktree of a followed project";
  expect(refused).toEqual({ type: "error", message });
  expect(main).toMatchObject({ type: "files", path: shop.path, truncated: false });
  // The main worktree has enough files to scroll.
  expect(main?.type === "files" && main.files.length).toBe(MOCK_FILES.length + 400);
  await transport.watchWorktree(fix, "head");
  await tick();
  const listing = (files: string[], ignored = MOCK_IGNORED) => ({
    type: "files" as const,
    path: fix,
    files,
    ignored,
    truncated: false,
  });
  expect(filesOf()[2]).toEqual(listing(MOCK_FILES));

  const id = await transport.openTerminal(fix, 80, 24, () => {});
  await transport.writeTerminal(id, "touch a.txt\r");
  await tick();
  const touched = ["a.txt", ...MOCK_FILES].sort();
  expect(filesOf()[3]).toEqual(listing(touched));
  // An open ignored folder lists one level, a folder inside it once it is listed too; another
  // worktree's folders change nothing.
  await transport.expandIgnored(shop.path, ["node_modules"]);
  await transport.expandIgnored(fix, ["node_modules/react"]);
  await transport.expandIgnored(fix, ["node_modules", "node_modules/react", "src"]);
  await tick();
  const levels = [
    ".env",
    "node_modules/",
    "node_modules/.package-lock.json",
    "node_modules/react/",
    "node_modules/react/index.js",
    "node_modules/react/package.json",
  ];
  expect(filesOf().slice(4)).toEqual([listing(touched), listing(touched, levels)]);
  // A new watch starts with none open.
  await transport.watchWorktree(fix, "head");
  await tick();
  expect(filesOf()[6]).toEqual(listing(touched));
  // Unwatched, or outside a worktree, a touch sends nothing.
  await transport.unwatchWorktree();
  await transport.writeTerminal(id, "touch b.txt\r");
  await transport.writeTerminal(id, "cd src\r");
  await transport.writeTerminal(id, "touch c.txt\r");
  // A worktree touched before it is watched keeps the file.
  const other = await transport.openTerminal(shop.path, 80, 24, () => {});
  await transport.writeTerminal(other, "touch d.txt\r");
  await tick();
  expect(filesOf()).toHaveLength(7);
  await transport.watchWorktree(fix, "head");
  await transport.watchWorktree(shop.path, "head");
  await tick();
  const [again, main2] = filesOf().slice(7);
  expect(again?.type === "files" && again.files).toEqual(["b.txt", ...touched].sort());
  expect(main2?.type === "files" && main2.files.includes("d.txt")).toBe(true);
});

test("a worktree's scripts: the settings' first, shop's repository's, a port each (23.4)", async () => {
  const { transport, messages } = await connected();
  const [shop, api] = MOCK_REPOS;
  const login = shop.worktrees[1].path;
  messages.length = 0;
  await transport.listScripts(login);
  await transport.listScripts(api.path);
  await transport.listScripts(login);
  await transport.listScripts("/nowhere");
  await tick();
  const shopScripts = {
    type: "scripts" as const,
    path: login,
    scripts: MOCK_REPO_SCRIPTS,
    problems: MOCK_SCRIPT_PROBLEMS,
    port: 20_000 as number | null,
  };
  const apiScripts = {
    type: "scripts" as const,
    path: api.path,
    scripts: [],
    problems: [],
    port: 20_010,
  };
  const refused = {
    type: "error" as const,
    message: "/nowhere is not a worktree of a followed project",
  };
  expect(messages).toEqual([shopScripts, apiScripts, shopScripts, refused]);
  // The settings change: the scripts the app last asked for (a worktree) follow; one replaces
  // the repository's of the same name.
  await transport.listScripts(login);
  await tick();
  const settings = structuredClone(DEFAULT_SETTINGS);
  const run = [{ name: "dev", command: "pnpm dev --port $PORT" }];
  settings.projects[shop.id] = { scripts: { setup: null, run, archive: null } };
  messages.length = 0;
  await transport.setSettings(settings);
  await tick();
  const mine = { name: "dev", command: "pnpm dev --port $PORT", source: "settings" as const };
  const rest = MOCK_REPO_SCRIPTS.filter((s) => s.name !== "dev");
  expect(messages.find((m) => m.type === "scripts")).toEqual({
    ...shopScripts,
    scripts: [mine, ...rest],
  });
  // Asked for no worktree: nothing more.
  await transport.listScripts("/nowhere");
  await tick();
  messages.length = 0;
  await transport.setSettings(settings);
  await tick();
  expect(messages.some((m) => m.type === "scripts")).toBe(false);
});

test("changes since an agent's turn or a commit, the commits, and a file at a turn (27.2)", async () => {
  const { transport, messages } = await connected();
  const refactor = MOCK_REPOS[1].worktrees[1].path;
  const files = MOCK_CHANGES[refactor];
  const turn = { turn: { session: MOCK_TURNS[0].session } };
  const commit = { commit: { id: MOCK_COMMITS[2].id } };
  messages.length = 0;
  await transport.listChanges(refactor, turn);
  await transport.listChanges(refactor, commit);
  await transport.listChanges(refactor, { turn: { session: "gone" } });
  await transport.listChanges(refactor, { commit: { id: "f".repeat(40) } });
  await tick();
  const answer = (m: ServiceMessage) =>
    m.type === "changes" && [m.base, m.base_error, m.files.map((f) => f.path), m.added];
  expect(messages.map(answer)).toEqual([
    [turn, null, ["src/middleware/auth.ts"], 21],
    [commit, null, files.map((f) => f.path), 24],
    [
      "head",
      "No snapshot of this agent's last turn in this worktree",
      files.map((f) => f.path),
      24,
    ],
    ["head", "This commit is not in the repository", files.map((f) => f.path), 24],
  ]);
  messages.length = 0;
  await transport.listCommits(refactor);
  await transport.listCommits("/nope");
  await tick();
  expect(messages).toEqual([
    { type: "commits", path: refactor, commits: MOCK_COMMITS, truncated: false, error: null },
    {
      type: "commits",
      path: "/nope",
      commits: [],
      truncated: false,
      error: "/nope is not a worktree of a followed project",
    },
  ]);
  expect(MOCK_COMMITS.map((c) => [c.id.length, c.on_branch])).toEqual([
    [40, true],
    [40, true],
    [40, false],
    [40, false],
  ]);
  // At a turn, a file the agent did not change is as it was; one it changed has its base.
  messages.length = 0;
  await transport.openFile(refactor, "package.json", turn);
  await transport.openFile(refactor, "src/middleware/auth.ts", turn);
  await transport.openFile(refactor, "package.json", "head");
  await tick();
  const sides = (m: ServiceMessage) => m.type === "file" && m.content === m.base;
  expect(messages.map(sides)).toEqual([true, false, false]);
});

test("an earlier turn's changes, and a restore refused while an agent works there (37.13)", async () => {
  const { transport, messages } = await connected();
  const refactor = MOCK_REPOS[1].worktrees[1].path;
  const last = async (request: () => Promise<unknown>) => {
    messages.length = 0;
    await request();
    await tick();
    return messages.at(-1);
  };
  const { session, n } = MOCK_HISTORY[2];
  const base = { past_turn: { session, n } };
  expect(await last(() => transport.listChanges(refactor, base))).toMatchObject({
    base,
    base_error: null,
    files: [{ path: "src/middleware/auth.ts" }],
  });
  const gone = { past_turn: { session, n: 99 } };
  expect(await last(() => transport.listChanges(refactor, gone))).toMatchObject({
    base: "head",
    base_error: "This turn's snapshot is no longer kept",
  });
  const from = { turn: { session, n } };
  const plan = (path: string) => last(() => transport.planRestore(path, from, null));
  expect(await plan("/nope")).toMatchObject({
    error: "/nope is not a worktree of a followed project",
  });
  expect(await plan(refactor)).toMatchObject({ error: null, files: [{ change: "write" }] });
  const terminal = await transport.openTerminal(refactor, 80, 24, () => {});
  await transport.writeTerminal(terminal, "claude\rstate working\r");
  expect(await plan(refactor)).toMatchObject({
    error: "An agent works in this worktree: wait until its turn ends",
    files: [],
  });
});

test("changes of a followed worktree with their totals, or why not", async () => {
  const { transport, messages } = await connected();
  const [shop, api, dotfiles] = MOCK_REPOS;
  const refactor = api.worktrees[1].path;
  messages.length = 0;
  await transport.listChanges(refactor, "branch");
  await transport.listChanges(shop.path, "branch");
  await transport.listChanges(dotfiles.path, "head");
  await transport.listChanges(refactor, "head");
  await tick();
  const refactored = {
    type: "changes",
    path: refactor,
    base: "branch",
    branch: "main",
    base_error: null,
    files: MOCK_CHANGES[refactor],
    added: 24,
    removed: 49,
    error: null,
    turns: MOCK_TURNS,
  } as const;
  expect(messages).toEqual([
    refactored,
    // The main worktree has no branch to compare with.
    {
      type: "changes",
      path: shop.path,
      base: "head",
      branch: null,
      base_error: "No branch to compare with: this is the main worktree, or it is detached",
      files: [],
      added: 0,
      removed: 0,
      error: null,
      turns: MOCK_TURNS,
    },
    {
      type: "changes",
      path: dotfiles.path,
      base: "head",
      branch: null,
      base_error: null,
      files: [],
      added: 0,
      removed: 0,
      error: `${dotfiles.path} is not a worktree of a followed project`,
      turns: [],
    },
    { ...refactored, base: "head" },
  ]);
});

test("files marked seen stay seen until written again, per base (27.1)", async () => {
  const { transport, messages } = await connected();
  const refactor = (MOCK_REPOS[1] as Project).worktrees[1]?.path as string;
  const seen = () => {
    const last = messages.filter((m) => m.type === "changes").at(-1);
    return last?.type === "changes" ? last.files.map((f) => [f.path, f.seen]) : [];
  };
  await transport.markSeen(refactor, "branch", ["package.json", "assets/logo.png", "nope"], true);
  await tick();
  expect(seen().filter(([, mark]) => mark)).toEqual([
    ["assets/logo.png", "seen"],
    ["package.json", "seen"],
  ]);
  // Another base has its own marks.
  await transport.listChanges(refactor, "head");
  await tick();
  expect(seen().filter(([, mark]) => mark)).toEqual([]);
  // Written since: changed since seen; unmarked: none.
  const id = await transport.openTerminal(refactor, 80, 24, () => {});
  await transport.writeTerminal(id, "write package.json edited\r");
  await transport.markSeen(refactor, "branch", ["assets/logo.png"], false);
  await tick();
  expect(seen().filter(([, mark]) => mark)).toEqual([["package.json", "changed"]]);
});

test("a file written since it was seen is offered its text of then (37.12)", async () => {
  const { transport, messages } = await connected();
  const refactor = (MOCK_REPOS[1] as Project).worktrees[1]?.path as string;
  const last = <T extends string>(type: T) => messages.filter((m) => m.type === type).at(-1);
  await transport.openFile(refactor, "package.json", "branch", true);
  await transport.markSeen(refactor, "branch", ["package.json"], true);
  await tick();
  // Never seen: its base, said not to be what was asked.
  expect(last("file")).toMatchObject({ since_seen: false });
  const before = last("file") as { content: string };
  const id = await transport.openTerminal(refactor, 80, 24, () => {});
  await transport.writeTerminal(id, "write package.json edited\r");
  await transport.listChanges(refactor, "branch");
  await transport.openFile(refactor, "package.json", "branch", true);
  await tick();
  const { files } = last("changes") as { files: { path: string }[] };
  expect(files.find((f) => f.path === "package.json")).toMatchObject({
    seen: "changed",
    since_seen: true,
  });
  expect(last("file")).toMatchObject({ base: before.content, since_seen: true });
  await transport.openFile(refactor, "package.json", "branch");
  await tick();
  expect(last("file")).not.toHaveProperty("since_seen");
});

test("a file is marked only as it was shown (37.12)", async () => {
  const { transport, messages } = await connected();
  const refactor = MOCK_REPOS[1].worktrees[1].path;
  const last = (type: string) => messages.filter((m) => m.type === type).at(-1);
  const seen = () => {
    const { files } = last("changes") as unknown as { files: ChangedFile[] };
    return files.find((f) => f.path === "package.json")?.seen;
  };
  const mark = async (seen: boolean, shown: string) => {
    await transport.markSeen(refactor, "branch", ["package.json"], seen, shown);
    await tick();
  };
  await transport.openFile(refactor, "package.json", "branch");
  await tick();
  const { version } = last("file") as unknown as { version: string };
  await mark(true, "older");
  expect(last("changes")).toMatchObject({ not_marked: "package.json" });
  expect(seen()).toBeUndefined();
  await mark(true, version);
  expect(last("changes")).not.toHaveProperty("not_marked");
  expect(seen()).toBe("seen");
  await mark(false, "older");
  expect(seen()).toBeUndefined();
});

test("a teammate's count of seen files comes with a listing that has changes (29.17)", async () => {
  const { transport, messages } = await connected();
  const checkout = MOCK_REPOS[0].worktrees[2].path;
  await transport.listChanges(checkout, "head");
  await tick();
  const last = messages.filter((m) => m.type === "changes").at(-1);
  expect(last).toMatchObject({ path: checkout, seen_by: [{ name: "bob", count: 1 }] });
  await transport.listChanges(MOCK_REPOS[0].path, "head");
  await tick();
  expect(messages.filter((m) => m.type === "changes").at(-1)).not.toHaveProperty("seen_by");
});

test("review comments are kept, follow their text and go outdated without it (27.3)", async () => {
  const { transport, messages } = await connected();
  const refactor = (MOCK_REPOS[1] as Project).worktrees[1]?.path as string;
  const last = () => {
    const m = messages.filter((m) => m.type === "comments" || m.type === "error").at(-1);
    return m?.type === "comments" ? m.comments : m;
  };
  const comments = () => last() as ReviewComment[];
  await transport.listComments("/nope");
  await tick();
  expect(last()).toEqual({
    type: "error",
    message: "Cannot change the comment: /nope is not a worktree of a followed project",
  });
  await transport.addComment("/nope", "README.md", 1, 1, "x");
  await tick();
  expect(last()).toMatchObject({ type: "error" });
  await transport.addComment(refactor, "README.md", 1, 99, "x");
  await tick();
  expect(last()).toMatchObject({
    message: expect.stringMatching(/^Cannot add the comment: README.md has no line 99/),
  });
  await transport.addComment(refactor, "README.md", 1, 1, "intro?");
  await tick();
  const [added] = comments();
  expect(added).toMatchObject({ id: 1, from: 1, to: 1, body: "intro?", outdated: false });
  // The user is the owner (29.17): theirs to edit and delete.
  expect(added).toMatchObject({ author: "you", can_edit: true, can_delete: true });
  await transport.editComment(refactor, 1, "  intro, really?  ");
  await tick();
  expect(comments()[0]?.body).toBe("intro, really?");
  await transport.editComment(refactor, 1, "  ");
  await tick();
  expect(last()).toEqual({
    type: "error",
    message: "Cannot edit the comment: a comment needs some text",
  });
  // Written without its line: outdated; with it again: placed.
  const id = await transport.openTerminal(refactor, 80, 24, () => {});
  await transport.watchWorktree(refactor, "branch");
  await transport.writeTerminal(id, "write README.md changed\r");
  await tick();
  expect(comments()[0]?.outdated).toBe(true);
  await transport.writeTerminal(id, `write README.md ${added?.code[0]}\r`);
  await transport.listComments(refactor);
  await tick();
  expect(comments()[0]).toMatchObject({ from: 1, outdated: false });
  await transport.resolveComment(refactor, 1, true);
  await tick();
  expect(comments()[0]?.resolved).toBe(true);
  await transport.deleteComment(refactor, 1);
  await tick();
  expect(last()).toEqual([]);
});

test("files of a followed worktree as their status says, or why not", async () => {
  const { transport, messages } = await connected();
  const [shop, api, dotfiles] = MOCK_REPOS;
  const refactor = api.worktrees[1].path;
  const fixLogin = shop.worktrees[1].path;
  messages.length = 0;
  const asked: [string, string][] = [
    [fixLogin, "src/auth/session.ts"],
    [refactor, "src/legacy/jwt.ts"],
    [refactor, "src/auth/token.ts"],
    [api.path, "test/routes/orders.test.ts"],
    [shop.path, "README.md"],
    [refactor, "assets/logo.png"],
    [dotfiles.path, "a"],
  ];
  for (const [worktree, path] of asked) await transport.openFile(worktree, path, "head");
  await tick();
  const texts = messages.map((m) =>
    m.type === "file" ? [m.path, m.content, m.base, m.binary, m.error, m.version] : m,
  );
  const [session, sessionBase] = MOCK_TEXTS["src/auth/session.ts"];
  const sample = (path: string, n = 1) => `// ${path}\nexport const value = ${n};\n`;
  expect(session).toContain("REMEMBER_ME_TTL // 30 days");
  expect(texts).toEqual([
    ["src/auth/session.ts", session, sessionBase, false, null, mockVersion(session)],
    ["src/legacy/jwt.ts", null, sample("src/legacy/jwt.ts"), false, null, null],
    [
      "src/auth/token.ts",
      sample("src/auth/token.ts", 2),
      sample("src/auth/token.ts"),
      false,
      null,
      mockVersion(sample("src/auth/token.ts", 2)),
    ],
    [
      "test/routes/orders.test.ts",
      sample("test/routes/orders.test.ts", 2),
      null,
      false,
      null,
      mockVersion(sample("test/routes/orders.test.ts", 2)),
    ],
    [
      "README.md",
      sample("README.md"),
      sample("README.md"),
      false,
      null,
      mockVersion(sample("README.md")),
    ],
    ["assets/logo.png", null, null, true, null, null],
    ["a", null, null, false, `${dotfiles.path} is not a worktree of a followed project`, null],
  ]);
  // An image and a PDF have their media, from `data:` URLs; a text file none.
  const media = messages.map((m) => (m.type === "file" ? (m.media ?? null) : m));
  expect(media.filter(Boolean)).toEqual([
    expect.objectContaining({ mime: "image/png", url: expect.stringMatching(/^data:image\/png;/) }),
  ]);
  messages.length = 0;
  await transport.openFile(refactor, "docs/guide.pdf", "head");
  await tick();
  const [pdf] = messages;
  expect(pdf?.type === "file" && pdf.media).toMatchObject({
    mime: "application/pdf",
    url: expect.stringMatching(/^data:application\/pdf;base64,JVBERi0x/),
  });
  // An HTML page keeps its text and has its media, at its scheme URL.
  messages.length = 0;
  await transport.openFile(refactor, "site/a b.html", "head");
  await tick();
  const [page] = messages;
  expect(page?.type === "file" && [page.binary, !!page.content, page.media]).toEqual([
    false,
    true,
    {
      mime: "text/html; charset=utf-8",
      token: "mock",
      version: "1-0",
      url: "http://hive-file.localhost/mock/site/a%20b.html?v=1-0",
    },
  ]);
  // An SVG (38.22) has both a text and an image, as long as its text starts one.
  messages.length = 0;
  await transport.openFile(refactor, "art/icon.svg", "head");
  await transport.saveFile(refactor, "art/icon.svg", "none", mockVersion(MOCK_SVG));
  await transport.openFile(refactor, "art/icon.svg", "head");
  await tick();
  const svgs = messages.flatMap((m) =>
    m.type === "file" ? [[m.binary, m.content, m.media ?? null]] : [],
  );
  const url = `data:image/svg+xml,${encodeURIComponent(MOCK_SVG)}`;
  expect(svgs).toEqual([
    [false, MOCK_SVG, { mime: "image/svg+xml", token: "mock", version: "1-0", url }],
    [false, "none", null],
  ]);
});

test("a table file's rows, split on its delimiter, or why not", async () => {
  const { transport, messages } = await connected();
  const [shop, api, dotfiles] = MOCK_REPOS;
  messages.length = 0;
  await transport.openTable(shop.path, "data/orders.csv");
  await transport.openTable(shop.path, "a.tsv");
  await transport.openTable(api.worktrees[1].path, "src/legacy/jwt.ts");
  await transport.openTable(dotfiles.path, "a.csv");
  await tick();
  const [orders, tsv, gone, outside] = messages.map((m) => (m.type === "table" ? m : null));
  const sheet = orders?.sheets[0];
  expect([sheet?.rows.length, sheet?.total, sheet?.partial]).toEqual([42, 42, false]);
  expect(sheet?.rows[0]).toEqual(["id", "customer", "total", "status"]);
  expect(sheet?.rows[1]).toEqual(["1001", "Customer 1", "0.00", "paid"]);
  expect(sheet?.rows[41]).toEqual(["1041", "Late"]);
  expect(tsv?.sheets[0]?.rows).toEqual([["// a.tsv"], ["export const value = 1;"]]);
  expect([gone?.sheets, gone?.error]).toEqual([[], "src/legacy/jwt.ts does not exist"]);
  const error = `${dotfiles.path} is not a worktree of a followed project`;
  expect([outside?.sheets, outside?.error]).toEqual([[], error]);
});

test("a table edit answers the new text and its rows, quoting only what needs it", async () => {
  const { transport, messages } = await connected();
  const [shop] = MOCK_REPOS;
  const asked = async (path: string, content: string, edit: TableEdit | null) => {
    messages.length = 0;
    await transport.editTable(shop.path, path, content, edit);
    await tick();
    const [answer] = messages;
    if (answer?.type !== "table_edited") throw new Error("no answer");
    return [answer.content, answer.sheet?.rows];
  };
  const text = "a,b\n1,2\n";
  expect(await asked("a.csv", text, null)).toEqual([
    text,
    [
      ["a", "b"],
      ["1", "2"],
    ],
  ]);
  const set = { op: "set_cell", row: 1, column: 1, value: 'x,"y' } as const;
  expect(await asked("a.csv", text, set)).toEqual([
    'a,b\n1,"x,""y"\n',
    [
      ["a", "b"],
      ["1", 'x,"y'],
    ],
  ]);
  expect((await asked("a.csv", text, { ...set, value: "l1\nl2" }))[0]).toBe('a,b\n1,"l1\nl2"\n');
  // Past a short row, it grows; other rows stay.
  expect((await asked("a.csv", "a,b\n1\n", { ...set, value: "x" }))[0]).toBe("a,b\n1,x\n");
  expect((await asked("a.tsv", "a\tb\n", { ...set, row: 0, value: "x,y" }))[0]).toBe("a\tx,y\n");
  expect((await asked("a.csv", "a,b", { ...set, row: 0, value: "x" }))[0]).toBe("a,x");
  expect((await asked("a.csv", text, { op: "insert_row", at: 1 }))[0]).toBe("a,b\n,\n1,2\n");
  expect((await asked("a.csv", text, { op: "remove_row", at: 0 }))[0]).toBe("1,2\n");
  expect((await asked("a.csv", text, { op: "insert_column", at: 1 }))[0]).toBe("a,,b\n1,,2\n");
  expect((await asked("a.csv", text, { op: "remove_column", at: 0 }))[0]).toBe("b\n2\n");
  // An empty file starts its first row, as the service does.
  expect((await asked("a.csv", "", { op: "insert_row", at: 0 }))[0]).toBe('""\n');
  expect((await asked("a.csv", '""\n', null))[1]).toEqual([[""]]);
});

test("a save checks the version as the service does; write stands in for an agent", async () => {
  const { transport, messages } = await connected();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  const readme = "// README.md\nexport const value = 1;\n";
  messages.length = 0;
  await transport.saveFile(shop.path, "README.md", "mine\n", mockVersion(readme));
  await transport.saveFile(shop.path, "README.md", "late\n", mockVersion(readme));
  await transport.saveFile("/nowhere", "a", "x", null);
  await transport.openFile(shop.path, "README.md", "head");
  await tick();
  const at = { worktree: shop.path, path: "README.md" };
  expect(messages.slice(0, 3)).toEqual([
    { type: "file_saved", ...at, version: mockVersion("mine\n") },
    { type: "save_failed", ...at, error: "conflict", message: "README.md changed on disk" },
    {
      type: "save_failed",
      worktree: "/nowhere",
      path: "a",
      error: "invalid_path",
      message: "/nowhere is not a worktree of a followed project",
    },
  ]);
  expect(messages[3]).toMatchObject({ type: "file", content: "mine\n" });

  // `write` in a watched worktree's terminal changes the text and sends the changes again.
  await transport.watchWorktree(shop.path, "head");
  const id = await transport.openTerminal(shop.path, 80, 24, () => {});
  await tick();
  messages.length = 0;
  await transport.writeTerminal(id, "write README.md agent was here\r");
  await transport.openFile(shop.path, "README.md", "head");
  await tick();
  expect(messages.map((m) => m.type)).toEqual(["files", "changes", "file"]);
  expect(messages[2]).toMatchObject({ content: "agent was here\n" });
  await transport.unwatchWorktree();
  await transport.writeTerminal(id, "write README.md again\r");
  // The view changes nothing in the mock.
  await transport.setView(id, true, true, {
    worktree: null,
    tab: null,
    line: null,
    following: null,
  });
  await tick();
  expect(messages).toHaveLength(3);
});

test("files are created and renamed as the service does, never over another", async () => {
  const { transport, messages } = await connected();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  const w = shop.path;
  await transport.watchWorktree(w, "head");
  await tick();
  messages.length = 0;
  await transport.createFile(w, "src", "new.ts");
  await tick();
  expect(messages.map((m) => m.type)).toEqual(["file_created", "files", "changes"]);
  expect(messages[0]).toEqual({ type: "file_created", worktree: w, path: "src/new.ts" });
  expect((messages[1] as { files: string[] }).files).toContain("src/new.ts");
  await transport.unwatchWorktree();
  messages.length = 0;
  await transport.createFile(w, "", "top.ts");
  await transport.renameFile(w, "src/new.ts", "renamed.ts");
  await transport.openFile(w, "src/renamed.ts", "head");
  const failures: [string, string | null, string][] = [
    ["/nowhere", null, "x"],
    [w, null, ""],
    [w, null, "a/b"],
    [w, null, "README.md"],
    [w, "gone.ts", "x"],
  ];
  for (const [worktree, from, name] of failures) {
    if (from) await transport.renameFile(worktree, from, name);
    else await transport.createFile(worktree, "", name);
  }
  await tick();
  const failed = (worktree: string, message: string) => ({
    type: "file_op_failed",
    worktree,
    message,
  });
  expect(messages).toEqual([
    { type: "file_created", worktree: w, path: "top.ts" },
    { type: "file_renamed", worktree: w, path: "src/new.ts", to: "src/renamed.ts" },
    expect.objectContaining({ type: "file", path: "src/renamed.ts", content: "" }),
    failed("/nowhere", "/nowhere is not a worktree of a followed project"),
    failed(w, "not a valid file name"),
    failed(w, "not a valid file name"),
    failed(w, "README.md already exists"),
    failed(w, "gone.ts does not exist"),
  ]);
});

test("files are moved and folders created as the service does, never over another", async () => {
  const { transport, messages } = await connected();
  const w = (MOCK_REPOS[0] as (typeof MOCK_REPOS)[number]).path;
  await transport.watchWorktree(w, "head");
  await tick();
  messages.length = 0;
  await transport.createFolder(w, "", "empty");
  await transport.createFolder(w, "empty", "inner");
  await transport.moveFile(w, "README.md", "empty");
  await tick();
  const renamed = (path: string, to: string) =>
    ({ type: "file_renamed", worktree: w, path, to }) as const;
  expect(messages.filter((m) => m.type !== "files" && m.type !== "changes")).toEqual([
    { type: "folder_created", worktree: w, path: "empty" },
    { type: "folder_created", worktree: w, path: "empty/inner" },
    renamed("README.md", "empty/README.md"),
  ]);
  messages.length = 0;
  await transport.moveFile(w, "empty/README.md", "");
  // Its own folder: nothing moves.
  await transport.moveFile(w, "README.md", "");
  await transport.createFolder(w, "", "empty");
  await transport.createFolder(w, "", "src");
  await transport.moveFile(w, "gone.ts", "empty");
  await tick();
  const failed = (message: string) => ({ type: "file_op_failed", worktree: w, message }) as const;
  expect(messages.filter((m) => m.type !== "files" && m.type !== "changes")).toEqual([
    renamed("empty/README.md", "README.md"),
    renamed("README.md", "README.md"),
    failed("empty already exists"),
    failed("src already exists"),
    failed("gone.ts does not exist"),
  ]);

  // A folder moves with its files and folders, never into itself.
  messages.length = 0;
  await transport.moveFile(w, "src/auth", "empty/inner");
  await transport.renameFile(w, "empty", "full");
  await transport.moveFile(w, "full", "full/inner");
  await transport.openFile(w, "full/inner/auth/login.ts", "head");
  await tick();
  const files = messages.filter((m) => m.type === "files").at(-1) as { files: string[] };
  expect(files.files.filter((p) => p.includes("auth/"))).toEqual([
    "full/inner/auth/login.ts",
    "full/inner/auth/session.ts",
  ]);
  expect(messages.filter((m) => m.type !== "files" && m.type !== "changes")).toEqual([
    renamed("src/auth", "empty/inner/auth"),
    renamed("empty", "full"),
    failed("a folder cannot go into itself"),
    expect.objectContaining({
      type: "file",
      content: "// src/auth/login.ts\nexport const value = 1;\n",
    }),
  ]);
  messages.length = 0;
  await transport.createFolder(w, "", "empty");
  await tick();
  expect(messages[0]).toEqual({ type: "folder_created", worktree: w, path: "empty" });
});

test("files and folders are deleted as the service does, with what they hold", async () => {
  const { transport, messages } = await connected();
  const w = (MOCK_REPOS[0] as (typeof MOCK_REPOS)[number]).path;
  await transport.watchWorktree(w, "head");
  await tick();
  await transport.createFolder(w, "", "empty");
  await transport.createFolder(w, "src/auth", "inner");
  await tick();
  messages.length = 0;
  await transport.deleteFile(w, "src/auth");
  await transport.deleteFile(w, "README.md");
  await transport.deleteFile(w, "empty");
  await transport.deleteFile(w, "empty");
  await transport.deleteFile(w, "src/auth/login.ts");
  await transport.deleteFile("/nowhere", "a");
  await tick();
  const deleted = (path: string) => ({ type: "file_deleted", worktree: w, path }) as const;
  const failed = (worktree: string, message: string) =>
    ({ type: "file_op_failed", worktree, message }) as const;
  expect(messages.filter((m) => m.type !== "files" && m.type !== "changes")).toEqual([
    deleted("src/auth"),
    deleted("README.md"),
    deleted("empty"),
    failed(w, "empty does not exist"),
    failed(w, "src/auth/login.ts does not exist"),
    failed("/nowhere", "/nowhere is not a worktree of a followed project"),
  ]);
  const files = messages.filter((m) => m.type === "files").at(-1) as { files: string[] };
  expect(files.files.filter((p) => p.startsWith("src/auth") || p === "README.md")).toEqual([]);
  expect(files.files).toContain("src/App.tsx");
});

test("a file's Windows path for an external editor, or why not", async () => {
  const { transport, messages } = await connected();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  messages.length = 0;
  await transport.openInEditor(shop.path, "src/App.tsx", false);
  await transport.openInEditor("/nowhere", "a", true);
  await tick();
  expect(messages).toEqual([
    {
      type: "editor_target",
      worktree: shop.path,
      path: "src/App.tsx",
      reveal: false,
      windows_path: "\\\\wsl.localhost\\Ubuntu\\home\\user\\projects\\shop\\src\\App.tsx",
      error: null,
    },
    {
      type: "editor_target",
      worktree: "/nowhere",
      path: "a",
      reveal: true,
      windows_path: null,
      error: "/nowhere is not a worktree of a followed project",
    },
  ]);
});

test("the worktree menu: delete and rename as the service refuses or does them", async () => {
  const { transport, messages } = await connected();
  const [shop] = MOCK_REPOS;
  const wt = (name: string) => `${shop.path}/.claude/worktrees/${name}`;
  const answers = async (request: () => Promise<void>) => {
    messages.length = 0;
    await request();
    await tick();
    return messages.map((m) => ("message" in m ? m.message : m.type));
  };
  expect(await answers(() => transport.removeWorktree(shop.path, true))).toEqual([
    `${shop.path} is the project's main worktree`,
  ]);
  expect(await answers(() => transport.renameWorktree("/nope", "x"))).toEqual([
    "/nope is not a worktree of a followed project",
  ]);
  // fix-login has changes in the fake service: only forced.
  const [dirty] = await answers(() => transport.removeWorktree(wt("fix-login"), false));
  expect(dirty).toContain("use --force to delete it");
  const id = await transport.openTerminal(`${wt("feat-checkout")}/src`, 80, 24, () => {});
  await tick();
  const busy = `in use by fish (${id}): close its terminals first`;
  expect(await answers(() => transport.renameWorktree(wt("feat-checkout"), "x"))).toEqual([busy]);
  expect(await answers(() => transport.removeWorktree(wt("feat-checkout"), false))).toEqual([busy]);
  await transport.closeTerminal(id);
  await tick();
  expect(await answers(() => transport.renameWorktree(wt("feat-checkout"), "fix-login"))).toEqual([
    `worktree "fix-login" already exists at ${wt("fix-login")}`,
  ]);
  expect(await answers(() => transport.renameWorktree(wt("feat-checkout"), "cart"))).toEqual([
    "worktree_renamed",
  ]);
  expect(messages[0]).toMatchObject({ from: wt("feat-checkout"), path: wt("cart") });
  expect(await answers(() => transport.removeWorktree(wt("fix-login"), true))).toEqual([
    "worktree_removed",
  ]);
  const names = (messages[0] as { project: { worktrees: { name: string }[] } }).project.worktrees;
  expect(names.map((w) => w.name)).toEqual(["main", "cart"]);
  // The shared fake repositories are left alone.
  expect(shop.worktrees.map((w) => w.name)).toEqual(["main", "fix-login", "feat-checkout"]);
});

test("an empty path locates the worktree's folder for the Explorer", async () => {
  const { transport, messages } = await connected();
  const [shop] = MOCK_REPOS;
  messages.length = 0;
  await transport.openInEditor(shop.path, "", false);
  await tick();
  expect(messages).toEqual([
    {
      type: "editor_target",
      worktree: shop.path,
      path: "",
      reveal: false,
      windows_path: "\\\\wsl.localhost\\Ubuntu\\home\\user\\projects\\shop\\",
      error: null,
    },
  ]);
});

test("a contents search finds the fake texts' lines in any case, or says why not", async () => {
  const { transport, messages } = await connected();
  const [shop] = MOCK_REPOS;
  messages.length = 0;
  await transport.searchFiles(shop.path, "EXPORT const");
  await transport.searchFiles("/nowhere", "x");
  await tick();
  const [found, refused] = messages as Extract<ServiceMessage, { type: "search_results" }>[];
  expect(found.error).toBeNull();
  expect(found.matches.length).toBeGreaterThan(10);
  expect(found.matches[0]).toEqual({
    path: ".gitignore",
    line: 2,
    text: "export const value = 1;",
  });
  expect(refused).toEqual({
    type: "search_results",
    worktree: "/nowhere",
    query: "x",
    matches: [],
    truncated: false,
    error: "/nowhere is not a worktree of a followed project",
  });
});

test("sessions: listed, located, and deleted unless running", async () => {
  const { transport, messages } = await connected();
  const [first] = MOCK_SESSIONS;
  const answers = async (request: () => Promise<unknown>) => {
    messages.length = 0;
    await request();
    await tick();
    return messages;
  };
  expect(await answers(() => transport.listSessions())).toEqual([
    { type: "sessions", sessions: MOCK_SESSIONS, error: null, truncated: false },
  ]);
  expect(await answers(() => transport.locateSession(first.id, "folder"))).toEqual([
    {
      type: "session_located",
      id: first.id,
      target: "folder",
      windows_path:
        "\\\\wsl.localhost\\Ubuntu\\home\\user\\projects\\shop\\.claude\\worktrees\\fix-login",
      error: null,
    },
  ]);
  const [log] = (await answers(() => transport.locateSession(first.id, "log"))) as {
    windows_path: string;
  }[];
  expect(log.windows_path).toEndWith(`\\${first.id}.jsonl`);
  expect(await answers(() => transport.locateSession("nope", "log"))).toEqual([
    {
      type: "session_located",
      id: "nope",
      target: "log",
      windows_path: null,
      error: "no session nope in the followed projects",
    },
  ]);
  // `claude` in a terminal runs as a session of the fake service.
  const id = await transport.openTerminal("/home/user/projects/shop", 80, 24, () => {});
  await transport.writeTerminal(id, "claude\r");
  await tick();
  const agent = `mock-session-${id}`;
  // Moved into another account's folder (21.10), never while it runs; listed again unasked.
  const [moved, relisted] = (await answers(() => transport.moveSession(first.id, "/w"))) as [
    ServiceMessage,
    { sessions: { id: string; config_dir: string | null }[] },
  ];
  expect(moved).toEqual({ type: "session_moved", id: first.id, config_dir: "/w" });
  expect(relisted.sessions.find((s) => s.id === first.id)?.config_dir).toBe("/w");
  expect(await answers(() => transport.moveSession(agent, null))).toEqual([
    { type: "move_session_failed", id: agent, message: "the session is running: end it first" },
  ]);
  expect(await answers(() => transport.moveSession("nope", null))).toEqual([
    {
      type: "move_session_failed",
      id: "nope",
      message: "no session nope",
    },
  ]);
  expect(await answers(() => transport.deleteSession(agent))).toEqual([
    {
      type: "delete_session_failed",
      id: agent,
      message: "the session is running: end it first",
    },
  ]);
  // The list without it comes unasked, as the service sends it when a log goes (D19.4).
  const [deleted, listed] = (await answers(() => transport.deleteSession(first.id))) as [
    ServiceMessage,
    { sessions: unknown[] },
  ];
  expect(deleted).toEqual({ type: "session_deleted", id: first.id });
  expect(listed.sessions).toHaveLength(MOCK_SESSIONS.length - 1);
  // The shared fake list is left alone.
  expect(MOCK_SESSIONS[0]).toBe(first);
});

test("sessions: resumed as the service resumes them (32.8q)", async () => {
  const resumedOn = async (options: MockOptions = {}) => {
    // Each fake service numbers its terminals from 1.
    MOCK_INPUT.clear();
    const transport = createMockTransport(null, null, options);
    const messages: ServiceMessage[] = [];
    await transport.connect((m) => messages.push(m));
    await tick();
    // Sessions shared, the space's account the work one.
    const claude = {
      accounts: [{ name: "Work", config_dir: "/w" }],
      default_name: "Default",
      share_sessions: true,
      share_instructions: true,
    };
    await transport.setSettings({ ...DEFAULT_SETTINGS, claude });
    const env = { git_name: null, git_email: null, gh_account: null, claude_account: "/w" };
    await transport.updateSpace("default", "Default", env);
    await tick();
    const resume = async (id: string, fork = false, account?: { config_dir: string | null }) => {
      messages.length = 0;
      const ask = { id, fork, cwd: "/x", ...(account ? { account } : {}) };
      const channel = await transport.resumeSession(ask, 80, 24, () => {});
      await tick();
      await tick();
      return { channel, answers: messages, typed: MOCK_INPUT.get(channel) };
    };
    return resume;
  };
  const [running, checkout] = MOCK_SESSIONS;
  const resume = await resumedOn();
  // Shared: as its space's account, its log moved there (listed again), its command typed.
  const shared = await resume(checkout.id);
  expect(shared.typed).toEqual([`claude --resume ${checkout.id}\r`]);
  const listed = shared.answers.flatMap((m) => (m.type === "sessions" ? m.sessions : []));
  expect(listed.find((s) => s.id === checkout.id)?.config_dir).toBe("/w");
  expect(shared.answers.find((m) => m.type === "terminal_opened")).toMatchObject({
    channel: shared.channel,
    account: "Work",
  });
  // "Continue in" names the account; a fork starts a new session.
  const named = await resume(checkout.id, true, { config_dir: null });
  expect(named.typed).toEqual([`claude --resume ${checkout.id} --fork-session\r`]);
  const opened = named.answers.find((m) => m.type === "terminal_opened");
  expect(opened).toMatchObject({ account: "Default" });
  // Running outside Hive: refused unless forked, which stays its own account.
  const refused = await resume(running.id);
  expect(refused.answers).toEqual([
    {
      type: "resume_session_failed",
      channel: refused.channel,
      id: running.id,
      message: "Cannot resume the session: it is running; fork it instead",
    },
  ]);
  expect(refused.typed).toBeUndefined();
  const fork = await resume(running.id, true);
  expect(fork.typed).toEqual([`claude --resume ${running.id} --fork-session\r`]);
  const unknown = await resume("nope");
  expect(unknown.answers).toEqual([
    {
      type: "resume_session_failed",
      channel: unknown.channel,
      id: "nope",
      message: "Cannot resume the session: no session nope",
    },
  ]);
  // A remote app's session keeps its account (26.18).
  const remote = await resumedOn({ remote: true });
  const own = await remote(checkout.id);
  expect(own.typed).toEqual([`claude --resume ${checkout.id}\r`]);
  const ownOpened = own.answers.find((m) => m.type === "terminal_opened");
  expect(ownOpened).toMatchObject({ account: "Default" });
});

test("?mock=update offers 9.9.9 and waits for its agents; otherwise none is offered", async () => {
  const { transport, messages } = await connected();
  await transport.checkUpdate();
  await tick();
  expect(messages.some((m) => m.type === "update_downloading")).toBe(false);
  expect(messages.some((m) => m.type === "update_checked")).toBe(false);
  // Asked from the menu: up to date.
  await transport.checkUpdate(true);
  await tick();
  expect(messages.at(-1)).toEqual({ type: "update_checked", error: null });

  const restart = jest.fn();
  const update = createMockTransport("update", null, { restart });
  const offered: ServiceMessage[] = [];
  await update.connect((m) => offered.push(m));
  await tick();
  expect(offered[0]).toMatchObject({ type: "welcome", version: "mock" });
  jest.useFakeTimers();
  try {
    await update.checkUpdate();
    jest.advanceTimersByTime(3 * DOWNLOAD_STEP_MS + 1);
    expect(offered.at(-1)).toEqual({ type: "update_ready", version: "9.9.9" });
    // An agent at work holds "Update when they finish"; its turn done, the countdown starts.
    const id = await update.openTerminal("/home/user/projects/shop", 80, 24, () => {});
    jest.advanceTimersByTime(0);
    await update.writeTerminal(id, "claude\r");
    jest.advanceTimersByTime(0);
    await update.writeTerminal(id, "fix it\r");
    jest.advanceTimersByTime(0);
    await update.installUpdate(true);
    jest.advanceTimersByTime(0);
    const waits = () => offered.filter((m) => m.type === "update_waiting");
    expect(waits().at(-1)).toEqual({
      type: "update_waiting",
      version: "9.9.9",
      agents: 1,
      unsaved: 0,
      seconds: null,
    });
    await update.writeTerminal(id, "state waiting_you\r");
    jest.advanceTimersByTime(0);
    // The countdown is sent by a zero timer set inside the one above, which bun runs 1 ms later.
    jest.advanceTimersByTime(1);
    expect(waits().at(-1)).toMatchObject({ agents: 0, seconds: 10 });
    // A file with unsaved edits holds it (33.18).
    await update.unsavedEdits(1);
    jest.advanceTimersByTime(0);
    expect(waits().at(-1)).toMatchObject({ agents: 0, unsaved: 1, seconds: null });
    await update.cancelUpdate();
    jest.advanceTimersByTime(0);
    expect(offered.at(-1)).toEqual({ type: "update_ready", version: "9.9.9" });
    await update.installUpdate();
  } finally {
    jest.useRealTimers();
  }
  expect(restart).toHaveBeenCalledTimes(1);
});

test("?mock=denied says notifications are off; the browser plays its own tone", async () => {
  const { transport, messages } = await connected();
  await transport.checkNotifications();
  await transport.openNotificationSettings();
  await tick();
  expect(messages.at(-1)).toEqual({ type: "notification_permission", permission: "granted" });
  expect(transport.playTone(50)).rejects.toThrow("mock: no app to play the tone");

  const denied = createMockTransport("denied");
  const said: ServiceMessage[] = [];
  await denied.connect((m) => said.push(m));
  await denied.checkNotifications();
  await tick();
  expect(said.at(-1)).toEqual({ type: "notification_permission", permission: "denied" });
  await denied.checkTerminalPermissions();
  await denied.openPrivacySettings("screen_recording");
  await tick();
  expect(said.at(-1)).toEqual({
    type: "terminal_permissions",
    screen_recording: "denied",
    accessibility: "granted",
  });
  await transport.checkTerminalPermissions();
  await tick();
  expect(messages.at(-1)).toEqual({
    type: "terminal_permissions",
    screen_recording: "granted",
    accessibility: "granted",
  });
});

test("folders are browsed on both sides of the fake machine", async () => {
  const { transport, messages } = await connected();
  messages.length = 0;
  await transport.listDirs("", false, false);
  await tick();
  expect(messages).toEqual([
    {
      type: "dirs",
      path: "/home/user/",
      windows: false,
      linux_path: "/home/user/",
      parent: "/home/",
      dirs: [
        { name: "dotfiles", git: true },
        { name: "Downloads", git: false },
        { name: "projects", git: false },
        // A group's folder (14.1).
        { name: "work", git: false },
      ],
      error: null,
      warning: null,
      claude: false,
    },
  ]);
  const windows = mockDirs("", true);
  expect(windows.path).toBe("C:\\Users\\user\\");
  expect(windows.linux_path).toBe("/mnt/c/Users/user/");
  expect(windows.dirs.map((d) => d.name)).toEqual(["Documents", "source"]);
  const site = mockDirs("C:/Users\\user\\source\\si", true);
  expect([site.linux_path, site.parent, site.dirs]).toEqual([
    "/mnt/c/Users/user/source/si",
    "C:/Users\\user\\",
    [{ name: "site", git: true }],
  ]);
  expect(mockDirs("/", false).parent).toBeNull();
  expect(mockDirs("/home/user/dotfiles/", false).dirs).toEqual([]);
  expect(mockDirs("x", true).error).toBe("type a full path");
  expect(mockDirs("/nowhere/x", false)).toEqual({
    path: "/nowhere/x",
    windows: false,
    linux_path: null,
    parent: null,
    dirs: [],
    error: "cannot open /nowhere/: No such file or directory (os error 2)",
    warning: null,
    claude: false,
  });
  // The service on Windows itself: Windows paths as they are, the drives for a bare name.
  const native = mockDirs("", false, true);
  expect([native.path, native.windows, native.linux_path]).toEqual([
    "C:\\Users\\user\\",
    false,
    "C:\\Users\\user\\",
  ]);
  expect(native.dirs.map((d) => d.name)).toEqual(["Documents", "source"]);
  expect(mockDirs("c", false, true)).toEqual({
    path: "c",
    windows: false,
    linux_path: null,
    parent: null,
    dirs: [{ name: "C:", git: false }],
    error: null,
    warning: null,
    claude: false,
  });
  expect(mockDirs("C:\\", false, true).parent).toBeNull();
});

test("hidden folders are listed when asked or for a dotted name; a Claude folder is told", () => {
  const names = (dirs: Dirs) => dirs.dirs.map((d) => d.name);
  expect(names(mockDirs("/home/user/", false))).not.toContain(".claude-work");
  expect(names(mockDirs("/home/user/", false, false, true))).toEqual([
    ".claude-work",
    ".config",
    "dotfiles",
    "Downloads",
    "projects",
    "work",
  ]);
  expect(names(mockDirs("/home/user/.c", false))).toContain(".config");
  expect(mockDirs("/home/user/", false).claude).toBe(false);
  expect(mockDirs(MOCK_CLAUDE_DIR, false).claude).toBe(true);
  expect(mockDirs(`${MOCK_CLAUDE_DIR}/`, false).claude).toBe(true);
});

const SHOP = "/home/user/projects/shop";
const API = "/home/user/projects/api";
const NO_ENV: SpaceEnv = {
  git_name: null,
  git_email: null,
  gh_account: null,
  claude_account: null,
};
function space(id: string, name: string, projects: string[], env = NO_ENV): Space {
  return { id, name, projects, env };
}

test("gh's accounts are listed, and the active one switched", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  messages.length = 0;
  await transport.listGhAccounts(null);
  await transport.switchGhAccount(null, { host: "github.com", login: "mock-personal" });
  // Another gh config folder (24.13) has an account of its own, named after it.
  await transport.listGhAccounts("/home/user/.config/gh-ci");
  await transport.switchGhAccount("/home/user/.config/gh-ci", {
    host: "github.com",
    login: "mock-gh-ci",
  });
  await tick();
  const login = (login: string, active: boolean) => ({
    host: "github.com",
    login,
    active,
    logged_in: true,
  });
  expect(messages).toEqual([
    {
      type: "gh_accounts",
      gh_config_dir: null,
      accounts: [login("mock-personal", false), login("mock-work", true)],
      problem: null,
    },
    {
      type: "gh_accounts",
      gh_config_dir: null,
      accounts: [login("mock-personal", true), login("mock-work", false)],
      problem: null,
    },
    ...[0, 1].map(() => ({
      type: "gh_accounts" as const,
      gh_config_dir: "/home/user/.config/gh-ci",
      accounts: [login("mock-gh-ci", true)],
      problem: null,
    })),
  ]);
});

test("a space's GitHub account must be in gh's own config or a settings' folder (24.13)", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  const dir = "/home/user/.config/gh-work";
  const gh_account = { host: "github.com", login: "mock-gh-work", config_dir: dir };
  await transport.updateSpace("default", "Default", { ...NO_ENV, gh_account });
  await tick();
  expect(messages.at(-1)).toEqual({
    type: "space_failed",
    message: `${dir} is not a gh config folder of Settings → Accounts: add it there first`,
  });
  await transport.setSettings({ ...DEFAULT_SETTINGS, gh: { config_dirs: [dir] } });
  await transport.updateSpace("default", "Default", { ...NO_ENV, gh_account });
  await tick();
  expect(messages.at(-1)?.type).toBe("spaces");
});

test("the default account has logged in, and an account added in the mock has not", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  messages.length = 0;
  await transport.listClaudeLogins();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.claude.accounts.push({ name: "Work", config_dir: "/w" });
  await transport.setSettings(settings);
  await transport.listClaudeLogins();
  await tick();
  const logins = messages.filter((m) => m.type === "claude_logins");
  const main = { config_dir: null, name: "Default", logged_in: true };
  expect(logins).toEqual([
    { type: "claude_logins", logins: [main], claude: true },
    {
      type: "claude_logins",
      logins: [main, { config_dir: "/w", name: "Work", logged_in: false }],
      claude: true,
    },
  ]);
});

test("a fake service without claude says so (27.11)", async () => {
  const transport = createMockTransport(null, null, { claude: false });
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  await transport.listClaudeLogins();
  await tick();
  expect(messages.find((m) => m.type === "claude_logins")).toMatchObject({ claude: false });
});

test("a logged-in account's identity is its login and noreply email", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  messages.length = 0;
  const work = { host: "github.com", login: "mock-work" };
  const gone = { host: "github.com", login: "gone" };
  await transport.getGhIdentity(null, work);
  await transport.getGhIdentity(null, gone);
  await tick();
  expect(messages).toEqual([
    {
      type: "gh_identity",
      account: work,
      name: "mock-work",
      email: "1002+mock-work@users.noreply.github.com",
    },
    {
      type: "gh_identity_failed",
      account: gone,
      message:
        "Could not get the identity of gone on github.com: gh gave no usable token for gone on github.com",
    },
  ]);
});

test("spaces are kept as the service keeps them", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  messages.length = 0;
  const env = { ...NO_ENV, git_name: "Me" };
  const def = space("default", "Default", [SHOP, API]);
  await transport.createSpace(" ", NO_ENV);
  await transport.createSpace(" Work ", env);
  await transport.listSessions();
  // A project of another space cannot join this one.
  await transport.addProject(SHOP);
  await transport.updateSpace("space-1", "Job", NO_ENV);
  await transport.updateSpace("space-1", "", NO_ENV);
  await transport.updateSpace("nope", "x", NO_ENV);
  await transport.selectSpace("nope");
  await transport.selectSpace("default");
  await transport.deleteSpace("default");
  await transport.deleteSpace("nope");
  await transport.deleteSpace("space-1");
  await transport.deleteSpace("default");
  await tick();
  const failed = (message: string) => ({ type: "space_failed", message }) as ServiceMessage;
  expect(messages).toEqual([
    failed("Enter a name for the space"),
    { type: "spaces", spaces: [def, space("space-1", "Work", [], env)], current: "space-1" },
    { type: "sessions", sessions: [], error: null, truncated: false },
    {
      type: "add_project_failed",
      path: SHOP,
      error: "in_other_space",
      message: `${SHOP} is already in the space Default`,
    },
    { type: "spaces", spaces: [def, space("space-1", "Job", [])], current: "space-1" },
    failed("Enter a name for the space"),
    failed('no space "nope"'),
    failed('no space "nope"'),
    { type: "spaces", spaces: [def, space("space-1", "Job", [])], current: "default" },
    failed("Default has projects: only an empty space can be deleted"),
    failed('no space "nope"'),
    { type: "spaces", spaces: [def], current: "default" },
    failed("Default has projects: only an empty space can be deleted"),
  ]);
});

test("deleting the current space makes the first one current, never the last one", async () => {
  const transport = createMockTransport("empty");
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await transport.createSpace("Work", NO_ENV);
  await transport.deleteSpace("space-1");
  await transport.deleteSpace("default");
  await tick();
  expect(messages.slice(-2)).toEqual([
    { type: "spaces", spaces: [space("default", "Default", [])], current: "default" },
    { type: "space_failed", message: "the last space cannot be deleted" },
  ]);
});

test("a folder of repositories is added as a group, and removed with them", async () => {
  const { transport, messages } = await connected();
  const [group, backend, frontend] = MOCK_GROUP as [Project, Project, Project];
  messages.length = 0;
  await transport.addProject(group.path);
  await transport.addProject(group.path);
  await tick();
  const added = { ...space("default", "Default", [SHOP, API, group.id]), groups: [group.id] };
  const listed = [...MOCK_REPOS.slice(0, 2), ...MOCK_GROUP];
  const answer: ServiceMessage[] = [
    { type: "spaces", spaces: [added], current: "default" },
    { type: "projects", projects: listed },
    { type: "project_added", project: group },
  ];
  // Again: nothing changes.
  expect(messages).toEqual([...answer, ...answer]);
  // From another space it is refused.
  await transport.createSpace("Work", NO_ENV);
  await tick();
  messages.length = 0;
  await transport.addProject(group.path);
  await tick();
  const message = `${group.path} is already in the space Default`;
  expect(messages).toEqual([
    { type: "add_project_failed", path: group.path, error: "in_other_space", message },
  ]);
  // Its repository leaves only with it; it leaves with its repositories.
  messages.length = 0;
  await transport.removeProject(backend.id);
  await transport.removeProject(group.id);
  await tick();
  const refused = `${backend.id} is in the group ${group.id}: remove the group to stop following it`;
  expect(messages.map((m) => ("id" in m ? [m.type, m.id] : m.type))).toEqual([
    ["remove_project_failed", backend.id],
    "spaces",
    ["project_removed", backend.id],
    ["project_removed", frontend.id],
    ["project_removed", group.id],
  ]);
  expect(messages[0]).toMatchObject({ message: refused });
});

test("a plain folder is a folder project: files without changes, until git init", async () => {
  const { transport, messages } = await connected();
  const folder = MOCK_FOLDER.path;
  messages.length = 0;
  await transport.addProject("/home/user");
  await tick();
  expect(messages).toEqual([
    {
      type: "add_project_failed",
      path: "/home/user",
      error: "protected_folder",
      message: "/home/user is the home folder: Hive does not follow it; choose a folder in it",
    },
  ]);
  messages.length = 0;
  await transport.addProject(folder);
  await tick();
  const added = { ...space("default", "Default", [SHOP, API, folder]), groups: [folder] };
  expect(messages).toEqual([
    { type: "spaces", spaces: [added], current: "default" },
    { type: "projects", projects: [...MOCK_REPOS.slice(0, 2), MOCK_FOLDER] },
    { type: "project_added", project: MOCK_FOLDER },
  ]);
  // Its files, with no changes; a file of it has no base.
  messages.length = 0;
  await transport.watchWorktree(folder, "head");
  await transport.openFile(folder, "todo.md", "head");
  await tick();
  expect(messages.map((m) => m.type)).toEqual(["files", "file"]);
  expect(messages[0]).toMatchObject({ files: MOCK_FOLDER_FILES });
  expect(messages[1]).toMatchObject({ path: "todo.md", base: null, error: null });
  // A repository's file keeps its base.
  messages.length = 0;
  await transport.openFile(SHOP, "README.md", "head");
  await tick();
  expect(messages[0]).toMatchObject({ base: expect.any(String) });
  // `git init` makes it a project, out of the groups; again it is refused.
  messages.length = 0;
  await transport.initGit(folder);
  await transport.initGit(folder);
  await tick();
  const [listed, refused] = messages as [ServiceMessage, ServiceMessage];
  expect(listed.type === "projects" && listed.projects.at(-1)).toMatchObject({
    id: folder,
    name: "notes",
  });
  expect(listed.type === "projects" && listed.projects.at(-1)?.folder).toBeUndefined();
  expect(refused).toEqual({ type: "error", message: `${folder} is not a folder project` });
  messages.length = 0;
  await transport.selectSpace("default");
  await tick();
  expect(messages[0]).toMatchObject({ spaces: [{ groups: [] }] });
});

test("a new folder and a new project are made as the service makes them (23.2)", async () => {
  const { transport, messages } = await connected();
  await tick();
  messages.length = 0;
  await transport.createDir("/home/user/", "games");
  await transport.createDir("/home/user", "games");
  await transport.createDir("/nowhere", "x");
  await transport.createDir("/home/user", "a/b");
  await transport.createDir("/home/user", "");
  // On Windows a path on drive D:, not a name.
  await transport.createDir("/home/user", "D:x");
  await tick();
  const one =
    'A name is one folder: no leading dot, no control characters, none of / \\ : * ? " < > |';
  expect(MOCK_NAME_RULE).toBe(one);
  expect(messages).toEqual([
    { type: "dir_created", parent: "/home/user/", name: "games" },
    {
      type: "create_dir_failed",
      parent: "/home/user",
      name: "games",
      message: "/home/user/games already exists",
    },
    {
      type: "create_dir_failed",
      parent: "/nowhere",
      name: "x",
      message: "cannot open /nowhere: No such file or directory (os error 2)",
    },
    { type: "create_dir_failed", parent: "/home/user", name: "a/b", message: one },
    { type: "create_dir_failed", parent: "/home/user", name: "", message: "Type a name" },
    { type: "create_dir_failed", parent: "/home/user", name: "D:x", message: one },
  ]);
  // Listed in its folder.
  messages.length = 0;
  await transport.listDirs("/home/user/", false, false);
  await tick();
  expect(messages[0]).toMatchObject({
    dirs: expect.arrayContaining([{ name: "games", git: false }]),
  });
  // A project with git, then a folder project (the list before it); refusals change nothing.
  messages.length = 0;
  await transport.createProject("/home/user/games", "chess", true);
  await tick();
  const chess = "/home/user/games/chess";
  expect(messages.map((m) => m.type)).toEqual(["spaces", "project_created"]);
  expect(messages[1]).toMatchObject({ path: chess, project: { id: chess, name: "chess" } });
  messages.length = 0;
  await transport.createProject("/home/user/games/", "go", false);
  await tick();
  const go = "/home/user/games/go";
  expect(messages.map((m) => m.type)).toEqual(["spaces", "projects", "project_created"]);
  expect(messages[2]).toMatchObject({ path: go, project: { id: go, folder: true } });
  expect(messages[0]).toMatchObject({ spaces: [{ groups: [go] }] });
  messages.length = 0;
  await transport.createProject("/home/user/games", "go", true);
  await transport.createProject("/gone", "x", true);
  await transport.createProject("/home/user/.claude-work", "x", true);
  await tick();
  expect(messages.map((m) => m.type === "add_project_failed" && m.error)).toEqual([
    "name_taken",
    "not_found",
    "protected_folder",
  ]);
});

test("a project is removed with its settings, never while a terminal works in it", async () => {
  const { transport, messages } = await connected();
  const scripts = { setup: "make", run: [], archive: null };
  const projects = { [SHOP]: { scripts } } as Settings["projects"];
  await transport.setSettings({ ...DEFAULT_SETTINGS, projects });
  const id = await transport.openTerminal(SHOP, 80, 24, () => {});
  await tick();
  messages.length = 0;
  await transport.removeProject("/nope");
  await transport.removeProject(SHOP);
  await tick();
  await transport.closeTerminal(id);
  await tick();
  expect(messages.pop()).toMatchObject({ type: "terminal_exited" });
  await transport.removeProject(SHOP);
  await transport.removeProject(API);
  await transport.listProjects();
  await tick();
  expect(messages).toEqual([
    {
      type: "remove_project_failed",
      id: "/nope",
      message: "/nope is not a followed project",
    },
    {
      type: "remove_project_failed",
      id: SHOP,
      message: `in use by fish (${id}): close its terminals first`,
    },
    { type: "spaces", spaces: [space("default", "Default", [API])], current: "default" },
    { type: "settings", settings: DEFAULT_SETTINGS, problems: [] },
    { type: "project_removed", id: SHOP },
    { type: "spaces", spaces: [space("default", "Default", [])], current: "default" },
    { type: "project_removed", id: API },
    { type: "spaces", spaces: [space("default", "Default", [])], current: "default" },
    { type: "projects", projects: [] },
  ]);
});

test("an issue's worktree is named by the service, and a failure by the issue's number", async () => {
  const { transport, messages } = await connected();
  const [shop] = MOCK_REPOS;
  messages.length = 0;
  await transport.createIssueWorktree(shop.id, 42, "main");
  await transport.createIssueWorktree(shop.id, 42, null);
  await transport.createIssueWorktree(shop.id, 7, null);
  await tick();
  const name = MOCK_ISSUES[42];
  const path = `${shop.path}/.claude/worktrees/${name}`;
  const created = messages[0] as Extract<ServiceMessage, { type: "worktree_created" }>;
  expect(created.path).toBe(path);
  expect(created.project.worktrees.at(-1)).toMatchObject({ path, name, branch: name });
  expect(messages.slice(1)).toEqual([
    {
      type: "create_worktree_failed",
      project: shop.id,
      name: "#42",
      message: `worktree "${name}" already exists at ${path}`,
    },
    {
      type: "create_worktree_failed",
      project: shop.id,
      name: "#7",
      message:
        "gh issue view failed: GraphQL: Could not resolve to an issue with the number of 7. (repository.issue)",
    },
  ]);
});

test("the fake service links to no host: Reconnect, restart and goodbye do nothing (26.18)", async () => {
  const mock = createMockTransport();
  await mock.reconnectHost("gpu-box");
  await mock.restartRemote("gpu-box");
  expect(await mock.byeHosts([["gpu-box", true]])).toBeUndefined();
});

test("who wrote a line (27.5): a session, Hive's editor, a probable session, or a commit only", async () => {
  const { transport, messages } = await connected();
  const [fix, checkout, , auth] = MOCK_SESSIONS;
  const shop = "/home/user/projects/shop";
  const fixLogin = `${shop}/.claude/worktrees/fix-login`;
  const checkoutTree = `${shop}/.claude/worktrees/feat-checkout`;
  const path = "src/auth/session.ts";
  const origin = async (worktree: string, line: number, side: "worktree" | "base", at = path) => {
    messages.length = 0;
    await transport.whoWrote(worktree, at, line, side, "head");
    await tick();
    const [answer] = messages as Extract<ServiceMessage, { type: "line_author" }>[];
    expect(answer).toMatchObject({ type: "line_author", worktree, path: at, line, side });
    return answer.origin;
  };
  // The rememberMe lines: the worktree's own session, followed live.
  const live = await origin(fixLogin, 40, "worktree");
  expect(live).toMatchObject({ kind: "session", commit: null });
  expect(live.kind === "session" && live.edit).toMatchObject({
    session: fix.id,
    title: fix.title,
    worktree: fixLogin,
    tool: "Edit",
    user_modified: true,
    start: 39,
    len: 3,
  });
  // In the main worktree its own; in one with no session, the first (fix-login's).
  const main = await origin(shop, 39, "worktree");
  expect(main.kind === "session" && main.edit.session).toBe(checkout.id);
  const other = await origin(checkoutTree, 41, "worktree");
  expect(other.kind === "session" && other.edit.session).toBe(fix.id);
  expect(await origin(fixLogin, 2, "worktree")).toMatchObject({ kind: "editor" });
  const sub = await origin(fixLogin, 1, "worktree");
  expect(sub).toMatchObject({ kind: "session", commit: MOCK_BLAME });
  expect(sub.kind === "session" && sub.edit).toMatchObject({
    session: auth.id,
    agent_type: "general-purpose",
  });
  const base = await origin(fixLogin, 39, "base");
  expect(base).toMatchObject({ kind: "session", commit: MOCK_BLAME });
  expect(base.kind === "session" && base.edit.session).toBe(checkout.id);
  expect(await origin(fixLogin, 10, "worktree")).toEqual({ kind: "unknown", commit: MOCK_BLAME });
  expect(await origin(fixLogin, 3, "worktree", "src/server.ts")).toEqual({
    kind: "unknown",
    commit: null,
  });
});

test("a session's changed files (27.5): counted in its listing, listed when asked", async () => {
  const { transport, messages } = await connected();
  const counts = MOCK_SESSIONS.map((x) => x.files_changed);
  expect(counts).toEqual([5, 0, 0, 1]);
  const [fix] = MOCK_SESSIONS;
  messages.length = 0;
  await transport.listSessionFiles(fix.id);
  await tick();
  // Their times are set when asked.
  const timeless = (files: { last_ms: number }[]) => files.map((f) => ({ ...f, last_ms: 0 }));
  const [sent] = messages as Extract<ServiceMessage, { type: "session_files" }>[];
  expect(messages).toHaveLength(1);
  expect({ ...sent, files: timeless(sent.files) }).toEqual({
    type: "session_files",
    id: fix.id,
    files: timeless(mockSessionFiles(fix.id)),
    truncated: false,
  });
  const [first, second] = mockSessionFiles(fix.id);
  expect(first).toMatchObject({
    path: "src/auth/session.ts",
    edits: 3,
    lines_now: 3,
    first_line: 39,
  });
  expect(second).toMatchObject({
    worktree: "/home/user/projects/shop",
    lines_now: 0,
    first_line: null,
  });
  expect(mockSessionFiles("nope")).toEqual([]);
});

test("the mock's shared terminals are watched with what they printed, and unwatched (29.14a)", async () => {
  const transport = createMockTransport();
  const seen: ServiceMessage[] = [];
  await transport.connect((m) => seen.push(m));
  // In the first project's worktrees, as the service lists them.
  const [shared] = sharedHere(MOCK_REPOS.slice(0, 2));
  if (!shared) throw new Error("no shared terminal");
  expect(shared.worktree).toBe(MOCK_REPOS[0]?.worktrees[0]?.path ?? null);
  expect(sharedHere([]).map((t) => t.worktree)).toEqual(
    MOCK_SHARED_TERMINALS.map((t) => t.worktree),
  );
  let printed = "";
  const id = await transport.watchTerminal(shared.id, shared.cwd, (b) => {
    printed += new TextDecoder().decode(b);
  });
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(seen).toContainEqual({
    type: "terminal_opened",
    channel: id,
    worktree: shared.worktree,
    account: shared.account,
  });
  expect(printed).toBe(mockSharedOutput(shared));
  // "shared": they are listed at connect.
  const listing = createMockTransport("shared");
  const listed: ServiceMessage[] = [];
  await listing.connect((m) => listed.push(m));
  await new Promise((resolve) => setTimeout(resolve, 10));
  const terminals = sharedHere(MOCK_REPOS.slice(0, 2));
  expect(listed).toContainEqual({ type: "terminals", terminals });
  // Who drives (29.14b): asked, alice hands it over; given back, hers again.
  const driving = () => seen.filter((m) => m.type === "driving" && m.channel === id).at(-1);
  expect(driving()).toMatchObject({ driver: shared.driver, you: false });
  await transport.askToDrive(id);
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(driving()).toMatchObject({ driver: "dev", you: true });
  await transport.takeBack(id);
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(driving()).toMatchObject({ driver: shared.driver, you: false });
  // One of its own: handed over to bob, taken back; a terminal it does not have, nothing.
  const own = await transport.openTerminal("/w", 80, 24, () => {});
  await transport.handOver(own, "bob");
  await transport.takeBack(own);
  await transport.handOver(9999, "bob");
  await transport.takeBack(9999);
  await transport.askToDrive(own);
  // The files a line names (36.19): of its worktree, by any path to them; none elsewhere.
  const root = MOCK_REPOS[0]?.path as string;
  const inShop = await transport.openTerminal(root, 80, 24, () => {});
  const texts = ["./src/auth/login.ts", `${root}/src/auth/login.ts:2:3`, "/etc/passwd"];
  await transport.findPaths(inShop, 1, texts);
  await transport.findPaths(own, 2, texts);
  await transport.findPaths(9999, 3, texts);
  await new Promise((resolve) => setTimeout(resolve, 10));
  const path = "src/auth/login.ts";
  expect(seen.filter((m) => m.type === "terminal_paths")).toMatchObject([
    {
      query: 1,
      channel: inShop,
      worktree: root,
      paths: [{ path, line: null }, { path, line: 2 }, null],
    },
    { query: 2, channel: own, worktree: null, paths: [null, null, null] },
    { query: 3, channel: 9999, worktree: null, paths: [null, null, null] },
  ]);
  await transport.closeTerminal(inShop);
  await new Promise((resolve) => setTimeout(resolve, 10));
  const owns = seen.filter((m) => m.type === "driving" && m.channel === own);
  expect(owns.map((m) => m.type === "driving" && [m.driver, m.you])).toEqual([
    ["bob", false],
    ["dev", true],
  ]);
  await transport.closeTerminal(own);
  await transport.unwatchTerminal(id);
  // Unwatched: it is gone.
  await expect(transport.attachTerminal(id, () => {})).rejects.toThrow("no such terminal");
  await expect(transport.watchTerminal(999, "/w", () => {})).rejects.toThrow(
    "terminal 999 is not open",
  );
});

test("the plugin requests are answered by its plugins (31.2i)", async () => {
  const { transport, messages } = await connected();
  const after = async (act: () => Promise<void>) => {
    messages.length = 0;
    await act();
    await tick();
    return [...messages];
  };
  const [review] = await after(() =>
    transport.installPlugin({ kind: "folder", path: "/p/prisma" }),
  );
  expect(review).toMatchObject({ type: "plugin_review", review: { id: "prisma" } });
  const number = review?.type === "plugin_review" ? review.review.review : 0;
  expect(await after(() => transport.cancelPlugin(number))).toEqual([]);
  const [listed] = await after(() => transport.confirmPlugin(number));
  expect(listed).toMatchObject({ type: "plugin_failed" });
  expect(await after(() => transport.enablePlugin("dusk", false))).toMatchObject([
    { type: "plugins" },
  ]);
  expect(await after(() => transport.grantPlugin("docker", "notify", true))).toMatchObject([
    { type: "plugins" },
  ]);
  expect(await after(() => transport.checkPluginUpdates())).toMatchObject([
    { type: "plugin_updates", updates: [{ id: "docker" }] },
  ]);
  expect(await after(() => transport.getPluginLog("docker"))).toMatchObject([
    { type: "plugin_log", id: "docker" },
  ]);
  expect(await after(() => transport.removePlugin("dusk"))).toMatchObject([
    { type: "plugins" },
    { type: "plugin_problems" },
  ]);
});

test("the servers' store answers its requests (38.21a)", async () => {
  const { transport, messages } = await connected();
  messages.length = 0;
  await transport.listStoredServers();
  await transport.installServer("rust");
  await transport.cancelServer("rust");
  await transport.removeServer("rust");
  await tick();
  expect(messages).toMatchObject([
    { type: "stored_servers", servers: MOCK_SERVERS },
    { type: "stored_server", server: { plugin: "rust", download: { received: 0 } } },
    { type: "stored_server", server: { plugin: "rust", download: null } },
    { type: "plugin_failed", message: "rust-analyzer is not installed" },
  ]);
});

test("Hive's list answers its requests (39.12f)", async () => {
  const { transport, messages } = await connected();
  messages.length = 0;
  await transport.readPluginList("opened");
  await transport.installListed("x", "");
  await transport.cancelListed("x");
  await tick();
  expect(messages).toMatchObject([
    { type: "plugin_list", list: MOCK_LIST },
    { type: "plugin_failed", message: 'No plugin "x" in Hive\'s list' },
  ]);
});

test("the example plugin installed adds its grammar, theme and layout, gone once off (31.2k)", async () => {
  const { transport, messages } = await connected();
  const after = async (act: () => Promise<void>) => {
    messages.length = 0;
    await act();
    await tick();
    return [...messages];
  };
  const [review] = await after(() =>
    transport.installPlugin({ kind: "folder", path: "/src/example-prisma-dusk" }),
  );
  const number = review?.type === "plugin_review" ? review.review.review : 0;
  const installed = await after(() => transport.confirmPlugin(number));
  expect(installed.map((m) => m.type)).toEqual([
    "plugins",
    "themes",
    "theme",
    "plugin_grammars",
    "layout",
  ]);
  const themes = installed.find((m) => m.type === "themes");
  expect(themes?.type === "themes" && themes.themes.at(-1)).toEqual(MOCK_EXAMPLE.theme.info);
  expect(installed.find((m) => m.type === "plugin_grammars")).toEqual({
    type: "plugin_grammars",
    grammars: [...MOCK_GRAMMARS, ...MOCK_EXAMPLE.grammars],
  });
  expect(installed.find((m) => m.type === "layout")).toEqual({
    type: "layout",
    ...MOCK_EXAMPLE.layout,
  });
  // Its theme can be chosen, and is shown.
  await transport.setSettings({
    ...DEFAULT_SETTINGS,
    appearance: { ...DEFAULT_SETTINGS.appearance, theme: "prisma-dusk.dusk" },
  });
  await tick();
  expect([...messages].reverse().find((m) => m.type === "theme")).toMatchObject({
    type: "theme",
    dark: { id: "prisma-dusk.dusk", fallback: false },
  });
  // A reloaded UI gets what it adds again.
  messages.length = 0;
  await transport.getSettings();
  await tick();
  expect(messages.find((m) => m.type === "plugin_grammars")).toEqual({
    type: "plugin_grammars",
    grammars: [...MOCK_GRAMMARS, ...MOCK_EXAMPLE.grammars],
  });
  // Another plugin's switch sends nothing more.
  expect((await after(() => transport.enablePlugin("dusk", false))).map((m) => m.type)).toEqual([
    "plugins",
  ]);
  // Switched off: no grammar, theme or layout of its own; its theme falls back to the built-in.
  const off = await after(() => transport.enablePlugin("prisma-dusk", false));
  const listed = off.find((m) => m.type === "themes");
  expect(listed?.type === "themes" && listed.themes.map((t) => t.id)).not.toContain(
    "prisma-dusk.dusk",
  );
  expect(off.find((m) => m.type === "theme")).toMatchObject({ dark: { id: "one-dark" } });
  expect(off.find((m) => m.type === "plugin_grammars")).toEqual({
    type: "plugin_grammars",
    grammars: MOCK_GRAMMARS,
  });
  expect(off.find((m) => m.type === "layout") as ServiceMessage).toEqual(mockLayout(false));
});

test("a theme the mock writes has the identity's hint on One's pair only, as the service's (33.20)", () => {
  const themes = mockThemes();
  const shown = (id: string) => {
    const appearance = { theme: id, dark_theme: id, light_theme: "one-light" };
    const message = themes.theme({ ...appearance, diff_colors: "standard" });
    return message.type === "theme" ? message.dark?.hints : undefined;
  };
  expect(ONE_DARK.hints.length).toBe(1);
  expect(HIVE_DARK.hints).toEqual([]);
  themes.create("dawn", "Dawn", "one-dark");
  expect(shown("dawn")).toEqual(ONE_DARK.hints);
  themes.create("ember", "Ember", "hive-dark");
  expect(shown("ember")).toEqual([]);
});

test("an agent's resume card, and notes that follow their worktree (36.12)", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport();
  await transport.connect((m) => messages.push(m));
  await tick();
  const answers = async (request: () => Promise<void>) => {
    messages.length = 0;
    await request();
    await tick();
    return [...messages];
  };
  const path = `${MOCK_REPOS[0].path}/.claude/worktrees/feat-checkout`;
  expect(await answers(() => transport.getResumeCard("s", null))).toMatchObject([
    { type: "resume_card", id: "s", files: { total: 2 } },
  ]);
  const items = [{ target: { kind: "worktree" as const, path }, text: "for the demo" }];
  expect(await answers(() => transport.setNote(items[0].target, "for the demo", null))).toEqual([
    { type: "notes", items },
  ]);
  const nowhere = { kind: "worktree" as const, path: "/nope" };
  expect(await answers(() => transport.setNote(nowhere, "x", null))).toEqual([
    {
      type: "note_failed",
      message: "Cannot save the note: /nope is not a worktree of a followed project",
    },
  ]);
  // A session listed, or running in a terminal, takes one; no other does.
  const on = (id: string) => ({ kind: "session" as const, id });
  const [listed] = MOCK_SESSIONS;
  expect(await answers(() => transport.setNote(on(listed.id), "its", null))).toEqual([
    { type: "notes", items: [...items, { target: on(listed.id), text: "its" }] },
  ]);
  await answers(() => transport.setNote(on(listed.id), "", null));
  expect(await answers(() => transport.setNote(on("gone"), "x", null))).toEqual([
    {
      type: "note_failed",
      message: "Cannot save the note: no session gone in the followed projects",
    },
  ]);
  const terminal = await transport.openTerminal("/tmp", 80, 24, () => {});
  await transport.writeTerminal(terminal, "claude\r");
  const running = on(`mock-session-${terminal}`);
  expect(await answers(() => transport.setNote(running, "now", null))).toContainEqual({
    type: "notes",
    items: [...items, { target: running, text: "now" }],
  });
  await answers(() => transport.setNote(running, "", null));
  // A page connected again gets them after its projects.
  expect(await answers(() => transport.connect((m) => messages.push(m)))).toContainEqual({
    type: "notes",
    items,
  });
  const renamed = await answers(() => transport.renameWorktree(path, "cart"));
  const to = path.replace("feat-checkout", "cart");
  expect(renamed).toContainEqual({
    type: "notes",
    items: [{ target: { kind: "worktree", path: to }, text: "for the demo" }],
  });
  expect(await answers(() => transport.removeWorktree(to, true))).toContainEqual({
    type: "notes",
    items: [],
  });
});

test("the fake app cannot tell when the mouse was pressed (38.25)", async () => {
  expect(await createMockTransport().sincePress()).toBeNull();
});

test("the fake page and the fake service answer about an element (38.14)", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  const answer = await transport.pickElement(20_000, { kind: "point", x: 40, y: 100 });
  const picked = "element" in answer ? answer.element?.picked : null;
  if (!picked) throw new Error("no element");
  await transport.showQuote(4, { kind: "element", worktree: "/w", picked, note: "" });
  await tick();
  const text = expect.stringContaining("> Selector: button#save\n");
  expect(messages.at(-1)).toEqual({ type: "quote_shown", id: 4, text });
});

test("the text to paste into an agent answers the question that asked for it (38.10)", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport();
  await transport.connect((m) => messages.push(m));
  await tick();
  messages.length = 0;
  const quote = { kind: "job_log", job: "test", workflow: "CI", run: 1, branch: "b", log: "boom" };
  await transport.quoteForAgent(7, quote as Parameters<typeof transport.quoteForAgent>[1], 1);
  await tick();
  expect(messages).toEqual([
    {
      type: "quoted",
      id: 7,
      paste: expect.stringContaining("> Job: test\n> Run: CI #1\n> Branch: b\n>\n> boom"),
      error: null,
    },
  ] as never);
});

test("Claude's prompt (38.11): opened, saved as typed, closed, given up, and ended", async () => {
  const transport = createMockTransport();
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  let out = "";
  const id = await transport.openTerminal("/tmp", 80, 24, (data) => {
    out += typeof data === "string" ? data : new TextDecoder().decode(data);
  });
  const opened = async (text: string) => {
    await transport.writeTerminal(id, `edit-prompt ${text}\r`);
    await tick();
    const last = messages.filter((m) => m.type === "prompt_opened").at(-1);
    expect(last).toMatchObject({ channel: id, content: text });
    return (last as { prompt: string }).prompt;
  };
  const one = await opened("first");
  await transport.setPrompt(one, "typed", null);
  await transport.closePrompt(one, "a\nb", null);
  await tick();
  expect(messages.at(-1)).toEqual({ type: "prompt_closed", prompt: one });
  expect(out).toContain("claude got: a\r\nb");
  const two = await opened("second");
  await transport.setPrompt(two, "typed", null);
  await transport.closePrompt(two, null, null);
  await tick();
  expect(out).toContain("claude got: second");
  const three = await opened("third");
  await transport.setPrompt(three, "kept", null);
  // Another terminal's end is not its own.
  const other = await transport.openTerminal("/tmp", 80, 24, () => {});
  await transport.closeTerminal(other);
  await transport.writeTerminal(id, "end-prompt\r");
  await tick();
  expect(messages.at(-1)).toEqual({ type: "prompt_ended", prompt: three });
  expect(out).toContain("the file has: kept");
});
