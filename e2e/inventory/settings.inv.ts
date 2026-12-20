import { mod } from "../host";
import {
  body,
  field,
  go,
  keyFocus,
  settingsState as kitState,
  openSelect,
  openSettings,
  type Reach,
  scroll,
  top,
} from "./settings-kit";
import { expect, type Locator, type Page } from "./shots";

// The design inventory's Settings half of 33.7: the dialog, its navigation and search, every
// section whole and each control in its states, on the mock transport. The macOS layout (the
// host's); `settings-linux.inv.ts` has what differs off a Mac.

/** A state of Settings (`settings-kit.ts`). */
const settingsState = (
  title: string,
  url: string,
  reach: Reach,
  options: { remote?: boolean } = {},
) => kitState(title, url, reach, options);

/** Opens Settings (⌘, on a Mac, Ctrl+, elsewhere: the host's) on `section`. */
const settings = (page: Page, section?: string) => openSettings(page, `${mod}+Comma`, section);

/** Sets fields of the app's store, as a message of the service would (through the dev server). */
const setStore = (page: Page, patch: Record<string, unknown>) =>
  page.evaluate(async (patch) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState(patch);
  }, patch);

/** Sets fields of the store's `plugins`, keeping the rest of it. */
const setPlugins = (page: Page, patch: Record<string, unknown>) =>
  page.evaluate(async (patch) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState((s: { plugins: object }) => ({ plugins: { ...s.plugins, ...patch } }));
  }, patch);

/** Saves the settings with `patch` laid over them, section by section, as the dialog saves. */
const save = (page: Page, patch: Record<string, Record<string, unknown>>) =>
  page.evaluate(async (patch) => {
    const url = "/src/shell/SettingsDialog.tsx";
    const { saveSettings } = await import(/* @vite-ignore */ url);
    saveSettings((s: Record<string, Record<string, unknown>>) => {
      for (const [section, values] of Object.entries(patch))
        s[section] = { ...s[section], ...values };
    });
  }, patch);

// ── The dialog ───────────────────────────────────────────────────────────────────────────────

settingsState("the dialog in the window, its header and footer", "/", async (page, snap, shot) => {
  const dialog = await settings(page);
  await snap("dialog-window");
  const close = dialog.getByTitle("Close (Esc)");
  await close.hover();
  await shot("dialog-close-hover", dialog.locator("header"));
  await keyFocus(page, close);
  await snap("dialog-close-focus", dialog.locator("header"));
  const footer = dialog.locator("footer");
  await dialog.getByRole("button", { name: "Open settings file" }).hover();
  await shot("dialog-footer-hover", footer);
  await keyFocus(page, dialog.getByRole("button", { name: "Close", exact: true }));
  await snap("dialog-footer-focus", footer);
});

settingsState("the dialog at the smallest windows", "/", async (page, snap) => {
  const dialog = await settings(page);
  await page.setViewportSize({ width: 800, height: 500 });
  await snap("dialog-800x500");
  await page.setViewportSize({ width: 640, height: 500 });
  await snap("dialog-640x500");
  await go(dialog, "Code intelligence");
  await snap("code-640x500", dialog, 0);
});

settingsState("the service's refusal at the top of a section", "/", async (page, snap) => {
  const dialog = await settings(page, "Accounts");
  // An account named as the default one: the mock service refuses it, as the real one.
  await dialog.getByRole("button", { name: "New account" }).click();
  await dialog.getByLabel("New account name").fill("Default");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Another account is named Default");
  await snap("dialog-refusal", body(dialog), 0);
});

settingsState(
  "the dialog in a remote space",
  "/?mock=remote",
  async (page, snap) => {
    await page.getByRole("combobox", { name: "Space" }).click();
    await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
    await expect(page.getByRole("combobox", { name: "Space" })).toContainText("gpu-box");
    const dialog = await settings(page, "Appearance");
    await expect(dialog.getByRole("button", { name: "Open settings file" })).toHaveCount(0);
    // No "Open settings file", no theme actions: this Mac's files are not the remote space's.
    await snap("dialog-remote-space", dialog);
  },
  { remote: true },
);

// ── The navigation and the search ────────────────────────────────────────────────────────────

settingsState("the navigation: selected, hover, focus", "/", async (page, snap, shot) => {
  const dialog = await settings(page);
  const nav = dialog.locator(".settings-nav");
  // As opened: the search field has the focus, the last section is selected.
  await snap("nav", nav);
  await nav.getByRole("button", { name: "Agents" }).hover();
  await shot("nav-section-hover", nav);
  await nav.getByRole("button", { name: "Terminal" }).hover();
  await shot("nav-selected-hover", nav);
  await keyFocus(page, nav.getByRole("button", { name: "Agents" }));
  await snap("nav-section-focus", nav);
});

settingsState("the search: fields, commands, both, none", "/", async (page, snap, shot) => {
  const dialog = await settings(page);
  const search = dialog.getByRole("searchbox", { name: "Search settings" });
  await search.fill("font");
  await expect(dialog.getByLabel("Font size", { exact: true })).toBeVisible();
  // With text: the clear button, and no section selected.
  await snap("search-fields", dialog);
  await dialog.getByRole("button", { name: "Clear search" }).hover();
  await shot("search-clear-hover", dialog.locator(".settings-nav .files-search-field"), 12);
  await search.fill("palette");
  await expect(dialog.locator(".keymap-row")).toHaveCount(1);
  await snap("search-commands", body(dialog), 0);
  await search.fill("terminal");
  await expect(dialog.locator(".keymap-row").first()).toBeVisible();
  await snap("search-fields-and-commands", body(dialog), 0);
  await search.fill("keyboard");
  await expect(dialog.locator(".keymap-row").nth(20)).toBeVisible();
  await snap("search-keyboard", body(dialog), 0);
  await search.fill("zzzz");
  await expect(dialog.getByText("No setting matches.")).toBeVisible();
  await snap("search-none", body(dialog), 0);
});

// ── Terminal ─────────────────────────────────────────────────────────────────────────────────

settingsState("Terminal, whole", "/", async (page, snap) => {
  const dialog = await settings(page, "Terminal");
  await expect(dialog.getByRole("region", { name: "macOS permissions" })).toBeVisible();
  await snap("terminal", body(dialog), 0);
  await scroll(dialog);
  await snap("terminal-end", body(dialog), 0);
});

settingsState("Terminal: the text field", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Terminal");
  const input = dialog.getByLabel("Font family");
  const box = field(dialog, input);
  await dialog.getByRole("searchbox", { name: "Search settings" }).blur();
  // Empty: the theme's font as the placeholder.
  await snap("terminal-text-field-empty", box);
  await input.hover();
  await shot("terminal-text-field-hover", box);
  await input.focus();
  await snap("terminal-text-field-focus", box);
  await input.fill('"JetBrains Mono", "Symbols Nerd Font", monospace');
  await input.blur();
  await snap("terminal-text-field-filled", box);
});

settingsState("Terminal: the number field and its stepper", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Terminal");
  const input = dialog.getByLabel("Font size", { exact: true });
  const box = field(dialog, input);
  await dialog.getByRole("searchbox", { name: "Search settings" }).blur();
  await snap("terminal-number-empty", box);
  await input.fill("14");
  await input.blur();
  await snap("terminal-number-filled", box);
  await dialog.getByRole("button", { name: "Increase Font size" }).hover();
  await shot("terminal-number-stepper-hover", box);
  await input.focus();
  await snap("terminal-number-focus", box);
  // At a limit the stepper's button that would pass it is off.
  await input.fill("8");
  await expect(dialog.getByRole("button", { name: "Decrease Font size" })).toBeDisabled();
  await input.blur();
  await snap("terminal-number-min", box);
  await input.fill("32");
  await expect(dialog.getByRole("button", { name: "Increase Font size" })).toBeDisabled();
  await input.blur();
  await snap("terminal-number-max", box);
  // Past the limit: the mock service keeps it (the real one refuses it at the top).
  await input.fill("99");
  await input.blur();
  await snap("terminal-number-out-of-range", box);
});

settingsState("Terminal: the select", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Terminal");
  const trigger = dialog.getByRole("combobox", { name: "Cursor style" });
  const box = field(dialog, trigger);
  await dialog.getByRole("searchbox", { name: "Search settings" }).blur();
  await snap("terminal-select", box);
  await trigger.hover();
  await shot("terminal-select-hover", box);
  await keyFocus(page, trigger);
  await snap("terminal-select-focus", box);
  const list = await openSelect(page, dialog, "Cursor style");
  // Open: the current option active and ticked.
  await snap("terminal-select-open", list, 48);
  await list.getByRole("option", { name: "Underline" }).hover();
  await shot("terminal-select-option-hover", list, 48);
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  const meta = await openSelect(page, dialog, "Option as Meta");
  await snap("terminal-option-as-meta-open", meta, 48);
});

settingsState("Terminal: the checkbox", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Terminal");
  const check = dialog.getByRole("checkbox", { name: "Blinking cursor" });
  const box = field(dialog, check);
  await dialog.getByRole("searchbox", { name: "Search settings" }).blur();
  await snap("terminal-checkbox-off", box);
  await check.hover();
  await shot("terminal-checkbox-hover", box);
  await keyFocus(page, check);
  await snap("terminal-checkbox-focus", box);
  await check.check();
  await check.blur();
  await snap("terminal-checkbox-on", box);
  // One with a help line under it.
  await snap(
    "terminal-checkbox-help",
    field(dialog, dialog.getByRole("checkbox", { name: "Screen reader" })),
  );
});

settingsState("Terminal: macOS permissions granted", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Terminal");
  const group = dialog.getByRole("region", { name: "macOS permissions" });
  await scroll(dialog);
  await expect(group.getByText("Granted")).toHaveCount(2);
  await snap("terminal-permissions-granted", group);
  await group.getByRole("button", { name: "Open System Settings for Accessibility" }).hover();
  await shot("terminal-permissions-link-hover", group);
});

settingsState("Terminal: macOS permissions not granted", "/?mock=denied", async (page, snap) => {
  const dialog = await settings(page, "Terminal");
  const group = dialog.getByRole("region", { name: "macOS permissions" });
  await scroll(dialog);
  await expect(group.getByText("Not granted")).toHaveCount(1);
  await snap("terminal-permissions-denied", group);
});

// ── Appearance ───────────────────────────────────────────────────────────────────────────────

settingsState("Appearance, whole, and its selects", "/", async (page, snap) => {
  const dialog = await settings(page, "Appearance");
  await expect(dialog.getByRole("region", { name: "Layout" })).toBeVisible();
  await snap("appearance", body(dialog), 0);
  // System, the built-ins, the user's themes, each plugin's.
  const themes = await openSelect(page, dialog, "Theme");
  await snap("appearance-theme-open", themes, 48);
  await page.keyboard.press("Escape");
  const colors = await openSelect(page, dialog, "Diff colors");
  await snap("appearance-diff-colors-open", colors, 48);
  await colors.getByRole("option", { name: "Color-blind (blue and orange)" }).click();
  await expect(dialog.getByRole("combobox", { name: "Diff colors" })).toHaveText(
    "Color-blind (blue and orange)",
  );
  await snap(
    "appearance-diff-colors-color-blind",
    field(dialog, dialog.getByRole("combobox", { name: "Diff colors" })),
  );
});

settingsState("Appearance: System and its two themes", "/", async (page, snap, _shot) => {
  const dialog = await settings(page, "Appearance");
  // The page's appearance is the system's: the one of the theme this run is in.
  const dark = await page.evaluate(() => document.documentElement.dataset.appearance === "dark");
  await page.emulateMedia({ colorScheme: dark ? "dark" : "light" });
  const themes = await openSelect(page, dialog, "Theme");
  await themes.getByRole("option", { name: "System" }).click();
  await expect(dialog.getByRole("combobox", { name: "Dark theme" })).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-appearance", dark ? "dark" : "light");
  await snap(
    "appearance-theme-system",
    field(dialog, dialog.getByRole("combobox", { name: "Theme", exact: true })),
  );
  const slot = await openSelect(page, dialog, "Dark theme");
  await snap("appearance-theme-system-dark-open", slot, 48);
});

settingsState("Appearance: a theme of yours, its hints and warnings", "/", async (page, snap) => {
  const dialog = await settings(page, "Appearance");
  const themes = await openSelect(page, dialog, "Theme");
  await themes.getByRole("option", { name: "Dusk (dark)" }).click();
  // Dusk is shown in both runs: the theme picked is the state.
  await expect(dialog.getByRole("button", { name: "Edit theme" })).toBeVisible();
  await expect(dialog.getByText("3 contrast warnings")).toBeVisible();
  await snap("appearance-theme-yours", body(dialog), 0);
  await dialog.getByText("3 contrast warnings").click();
  await expect(dialog.getByText("colors.text-3 on colors.panel: 1.59:1, needs 3:1")).toBeVisible();
  await snap(
    "appearance-theme-warnings-open",
    field(dialog, dialog.getByRole("combobox", { name: "Theme" })),
  );
});

settingsState("Appearance: a theme that can't be used", "/", async (page, snap) => {
  const dialog = await settings(page, "Appearance");
  const themes = await openSelect(page, dialog, "Theme");
  await themes.getByRole("option", { name: "Broken (dark, 1 problem)" }).click();
  // One Dark is shown in both runs: the fallback of a dark theme that can't be used.
  await expect(dialog.locator(".field-error")).toContainText("Broken can't be used");
  await snap(
    "appearance-theme-unusable",
    field(dialog, dialog.getByRole("combobox", { name: "Theme" })),
  );
  // Its toast, once, over the window.
  await snap("appearance-theme-unusable-toast", page.getByRole("status", { name: "Messages" }), 12);
});

settingsState("Appearance: a new theme's name", "/", async (page, snap) => {
  const dialog = await settings(page, "Appearance");
  await dialog.getByRole("button", { name: "New theme…" }).click();
  const form = dialog.locator("form.theme-new");
  const name = dialog.getByLabel("New theme's name");
  await expect(name).toBeVisible();
  await snap("appearance-theme-new", field(dialog, name));
  // A name with no letter or digit gives no id: Create stays off and says why.
  await name.fill("!!!");
  await expect(form.locator(".field-help")).toBeVisible();
  await snap("appearance-theme-new-invalid", field(dialog, name));
  await name.fill("Night shift");
  await expect(form.getByRole("button", { name: "Create" })).toBeEnabled();
  await snap("appearance-theme-new-typed", field(dialog, name));
});

settingsState("Appearance: a theme the list does not have", "/", async (page, snap) => {
  const dialog = await settings(page, "Appearance");
  // A setting that names a theme whose file is gone: the store's settings, as the service sends.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState((s: { settings: { appearance: object } }) => ({
      settings: { ...s.settings, appearance: { ...s.settings.appearance, theme: "solarized" } },
    }));
  });
  const trigger = dialog.getByRole("combobox", { name: "Theme" });
  await expect(trigger).toHaveText("solarized (missing)");
  await snap("appearance-theme-missing", field(dialog, trigger));
});

settingsState(
  "Appearance: the layout's changes, by a plugin",
  "/?layout=tidy",
  async (page, snap) => {
    const dialog = await settings(page, "Appearance");
    const layout = dialog.getByRole("region", { name: "Layout" });
    await expect(layout.getByRole("list", { name: "Layout changes" })).toBeVisible();
    await snap("appearance-layout-changes", layout);
    // The settings file's own problems, as the service words them.
    await page.evaluate(async () => {
      const url = "/src/store.ts";
      const { useHive } = await import(/* @vite-ignore */ url);
      useHive.setState((s: { layout: object }) => ({
        layout: {
          ...s.layout,
          problems: [
            'layout.hide: "statusbar.clock" is not a part of the window',
            'layout.move: "titlebar.pending" cannot go to "panel.rail"',
          ],
        },
      }));
    });
    await expect(layout.locator(".field-warning")).toHaveCount(2);
    await snap("appearance-layout-problems", layout);
  },
);

// ── Notifications, Agents, Worktrees ─────────────────────────────────────────────────────────

settingsState("Notifications, whole, and the volume", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Notifications");
  const volume = dialog.getByLabel("Alert volume");
  await expect(volume).toBeVisible();
  await snap("notifications", body(dialog), 0);
  const box = field(dialog, volume);
  await volume.hover();
  await shot("notifications-volume-hover", box);
  await keyFocus(page, volume);
  await snap("notifications-volume-focus", box);
  await volume.fill("0");
  await volume.blur();
  await snap("notifications-volume-min", box);
  await volume.fill("100");
  await volume.blur();
  await snap("notifications-volume-max", box);
});

settingsState(
  "Notifications turned off in System Settings",
  "/?mock=denied",
  async (page, snap, shot) => {
    const dialog = await settings(page, "Notifications");
    const note = dialog.getByRole("note");
    await expect(note).toContainText("turned off in System Settings");
    await snap("notifications-denied", body(dialog), 0);
    await note.getByRole("button", { name: "Open System Settings" }).hover();
    await shot("notifications-denied-link-hover", note);
  },
);

settingsState("Agents and Worktrees, whole", "/", async (page, snap) => {
  const dialog = await settings(page, "Agents");
  await expect(
    dialog.getByLabel("Silence before waiting for you (seconds)", { exact: true }),
  ).toBeVisible();
  await snap("agents", body(dialog), 0);
  await go(dialog, "Worktrees");
  const base = dialog.getByLabel("Default base branch");
  await expect(base).toBeVisible();
  await snap("worktrees", body(dialog), 0);
  await base.fill("develop");
  await base.blur();
  await snap("worktrees-filled", field(dialog, base));
});

// ── Accounts ─────────────────────────────────────────────────────────────────────────────────

settingsState("Accounts, whole", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Accounts");
  await expect(dialog.getByText("Skills: /hive-shared:review")).toBeVisible();
  await expect(dialog.getByText("mock-personal, mock-work")).toBeVisible();
  // No worktree selected: "Log in…" is off.
  await snap("accounts", body(dialog), 0);
  const sessions = dialog.getByRole("region", { name: "Sessions" });
  await sessions.getByRole("checkbox").check();
  await sessions.getByRole("checkbox").blur();
  await snap("accounts-sessions-on", sessions);
  await dialog.getByRole("button", { name: "Open folder" }).hover();
  await shot("accounts-shared-hover", dialog.getByRole("region", { name: "Shared" }));
});

settingsState("Accounts: a new account, by name or by folder", "/", async (page, snap) => {
  const dialog = await settings(page, "Accounts");
  const group = dialog.getByRole("region", { name: "Claude accounts" });
  await dialog.getByRole("button", { name: "New account" }).click();
  const form = dialog.getByRole("form", { name: "New account" });
  await expect(dialog.getByLabel("New account name")).toBeFocused();
  // Empty: Add is off.
  await snap("accounts-new", form);
  await dialog.getByLabel("New account name").fill("Work");
  await dialog.getByLabel("New account name").blur();
  await snap("accounts-new-named", form);
  await dialog.getByLabel("Use an existing folder").check();
  const folder = dialog.getByLabel("New account folder");
  await expect(folder).toHaveValue("/home/user/");
  const folders = dialog.getByRole("list", { name: "Folders" });
  await expect(folders.getByRole("button", { name: ".claude-work" })).toBeVisible();
  await folder.blur();
  // The folder field: the home folder's folders, hidden ones too.
  await snap("accounts-new-folder", form);
  await folders.getByRole("button", { name: ".claude-work" }).click();
  await expect(dialog.getByText("A Claude config folder")).toBeVisible();
  await snap("accounts-new-folder-claude", form);
  await folder.fill("/nowhere/at/all/");
  await expect(folders.locator(".folder-empty")).toBeVisible();
  await folder.blur();
  await snap("accounts-new-folder-empty", form);
  await expect(group).toBeVisible();
});

settingsState("Accounts: the list, a made account, removing one", "/", async (page, snap, shot) => {
  // A worktree selected: "Log in…" is on.
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const dialog = await settings(page, "Accounts");
  const group = dialog.getByRole("region", { name: "Claude accounts" });
  const long = "/home/user/clients/ai3-visus-consulting/claude-accounts/.claude-work-long";
  await dialog.getByRole("button", { name: "New account" }).click();
  await dialog.getByLabel("New account name").fill("Work");
  await dialog.getByLabel("Use an existing folder").check();
  await dialog.getByLabel("New account folder").fill(long);
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await dialog.getByRole("button", { name: "New account" }).click();
  await dialog.getByLabel("Use an existing folder").uncheck();
  await dialog.getByLabel("New account name").fill("Personal");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await expect(group.getByText("Not logged in")).toHaveCount(2);
  await expect(group.getByRole("status")).toHaveText("Personal is made: log in to it.");
  // Two accounts besides the default: a long folder cut at its start, "Not logged in", and
  // the account Hive just made.
  await snap("accounts-list", group);
  await group.getByRole("button", { name: "Log in…" }).nth(1).hover();
  await shot(
    "accounts-list-log-in-hover",
    group.getByRole("button", { name: "Log in…" }).nth(1),
    40,
  );
  await group.getByTitle("Remove Work").hover();
  await shot("accounts-list-remove-hover", group.getByTitle("Remove Work"), 40);
  // The default account renamed.
  const name = dialog.getByLabel("Name of the default account");
  await name.fill("Main");
  await snap("accounts-default-renamed", group.locator(".account-row").first());
  // Removing an account whose folder Hive made asks about the folder.
  await group.getByTitle("Remove Personal").click();
  const asking = dialog.getByRole("group", { name: "Remove Personal" });
  await expect(asking).toBeVisible();
  await snap("accounts-remove", asking);
  await asking.getByRole("checkbox", { name: "Also delete its folder" }).check();
  await asking.getByRole("button", { name: "Remove" }).hover();
  await shot("accounts-remove-delete-folder", asking);
  await page.setViewportSize({ width: 640, height: 600 });
  await snap("accounts-640x600", dialog, 0);
});

settingsState("Accounts: GitHub accounts and gh config folders", "/", async (page, snap) => {
  const dialog = await settings(page, "Accounts");
  const group = dialog.getByRole("region", { name: "GitHub accounts" });
  await expect(group.getByText("mock-personal, mock-work")).toBeVisible();
  await snap("accounts-gh", group);
  await group.getByRole("button", { name: "Add a gh config folder" }).click();
  const folder = dialog.getByLabel("New gh config folder");
  await expect(folder).toHaveValue("/home/user/");
  await folder.blur();
  await snap("accounts-gh-add", group);
  await folder.fill("/home/user/.config/gh-work");
  await group.getByRole("button", { name: "Add", exact: true }).click();
  await expect(group.getByText("mock-gh-work")).toBeVisible();
  await snap("accounts-gh-folders", group);
  // A folder with no login, and one whose token is no longer good, as the service says them.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const dir = "/home/user/.config/gh-work";
    useHive.setState((s: { ghAccounts: Record<string, { accounts: object[] }> }) => ({
      ghAccounts: {
        ...s.ghAccounts,
        "": { ...s.ghAccounts[""], problem: "mock-work: the token in keyring is invalid" },
        [dir]: { gh_config_dir: dir, accounts: [], problem: "gh: not logged in to any host" },
      },
    }));
  });
  await expect(group.getByText("Incomplete")).toBeVisible();
  await expect(group.getByText("Not logged in")).toBeVisible();
  await snap("accounts-gh-problems", group);
});

settingsState("Accounts: the shared folder with an error, and empty", "/", async (page, snap) => {
  const dialog = await settings(page, "Accounts");
  const group = dialog.getByRole("region", { name: "Shared" });
  await expect(group.getByText("Skills: /hive-shared:review")).toBeVisible();
  await snap("accounts-shared", group);
  const shared = {
    folder: "/home/mock/.hive/shared",
    plugin: "hive-shared",
    skills: [],
    agents: [],
    commands: [],
    mcp_servers: [],
  };
  await setStore(page, { shared: { ...shared, error: null } });
  await expect(group.getByText("Skills, commands, agents and MCP servers: none")).toBeVisible();
  await snap("accounts-shared-none", group);
  const error = "/home/mock/.hive/shared/.mcp.json: expected a JSON object at line 3";
  await setStore(page, { shared: { ...shared, error } });
  await expect(group.locator(".field-error")).toBeVisible();
  await snap("accounts-shared-error", group);
  await setStore(page, { shared: null });
  await expect(group.locator(".folder-cell")).toHaveText("…");
  await snap("accounts-shared-loading", group);
});

// ── Hosts ────────────────────────────────────────────────────────────────────────────────────

settingsState("Hosts: none yet, and one added before its link", "/", async (page, snap) => {
  const dialog = await settings(page, "Hosts");
  const alias = dialog.getByLabel("Host alias");
  await expect(alias).toBeVisible();
  await snap("hosts-none", body(dialog), 0);
  await alias.fill("build-box");
  await alias.blur();
  await snap("hosts-add-typed", dialog.locator("form.host-add").first());
  await dialog.getByRole("button", { name: "Add host" }).click();
  // The plain mock links to no host: the row stays as before its first link.
  await expect(dialog.locator(".host-row")).toContainText("not linked yet");
  await snap("hosts-not-linked", dialog.getByRole("region", { name: "Remote hosts" }));
});

settingsState(
  "Hosts: one host, and joining someone's Hive",
  "/?mock=remote",
  async (page, snap, shot) => {
    const dialog = await settings(page, "Hosts");
    const group = dialog.getByRole("region", { name: "Remote hosts" });
    await expect(group.locator(".host-row")).toContainText("connected");
    await snap("hosts-one", group);
    await group.getByRole("button", { name: "Test" }).hover();
    await shot("hosts-row-test-hover", group.locator(".host-row"));
    await group.getByRole("button", { name: "Remove gpu-box" }).hover();
    await shot("hosts-row-remove-hover", group.locator(".host-row"));
    const join = dialog.locator("form.host-join");
    const fill = async (owner: string) => {
      await dialog.getByLabel("Your alias of their host").fill("gpu-box");
      await dialog.getByLabel("Their login name").fill(owner);
    };
    await fill("alice");
    await dialog.getByLabel("Their login name").blur();
    await snap("hosts-join-typed", join);
    await join.getByRole("button", { name: "Join", exact: true }).click();
    await expect(group.locator(".host-row", { hasText: "alice@gpu-box" })).toContainText(
      "connected",
    );
    await fill("carol");
    await join.getByRole("button", { name: "Join", exact: true }).click();
    const carol = group.locator(".host-row", { hasText: "carol@gpu-box" });
    await expect(carol).toContainText("refused you");
    // Her Hive refuses this user: the row says so, with Reconnect.
    await snap("hosts-joined", group.locator(".hosts"));
  },
  { remote: true },
);

settingsState(
  "Hosts: ten hosts in every link state",
  "/?mock=remote&hosts=10",
  async (page, snap, shot) => {
    await expect(page.locator(".hosts-item")).toHaveText("4 of 10 hosts down");
    const dialog = await settings(page, "Hosts");
    const group = dialog.getByRole("region", { name: "Remote hosts" });
    const list = group.locator(".hosts");
    await expect(list.locator(".host-row")).toHaveCount(10);
    // Connected, reconnecting, of another version (restart) and refused (reconnect).
    await snap("hosts-ten", body(dialog), 0);
    await snap("hosts-row-reconnecting", list.locator(".host-row", { hasText: "build-03" }));
    await snap("hosts-row-version", list.locator(".host-row", { hasText: "build-05" }));
    await snap("hosts-row-refused", list.locator(".host-row", { hasText: "build-08" }));
    await dialog.getByRole("button", { name: "Restart the remote service on build-05" }).hover();
    await shot("hosts-row-action-hover", list.locator(".host-row", { hasText: "build-05" }));
    const keep = dialog.getByLabel("Keep remote terminals (minutes)", { exact: true });
    await snap("hosts-keep-minutes", field(dialog, keep));
  },
  { remote: true },
);

settingsState(
  "Hosts: fifty hosts, the filter",
  "/?mock=remote&hosts=50",
  async (page, snap) => {
    await expect(page.locator(".hosts-item")).toHaveText("15 of 50 hosts down");
    const dialog = await settings(page, "Hosts");
    const group = dialog.getByRole("region", { name: "Remote hosts" });
    const filter = dialog.getByRole("searchbox", { name: "Filter hosts" });
    await expect(filter).toBeVisible();
    // Many hosts: the list scrolls in its own box under a filter.
    await snap("hosts-many", group.locator(".hosts"), 48);
    await filter.fill("build-1");
    await expect(group.locator(".host-row")).toHaveCount(10);
    await snap("hosts-filter-matches", group.locator(".hosts"), 48);
    await filter.fill("nothing-like-this");
    await expect(group.getByText("No host matches.")).toBeVisible();
    await snap("hosts-filter-none", group.locator(".hosts"), 48);
  },
  { remote: true },
);

// ── Sharing ──────────────────────────────────────────────────────────────────────────────────

settingsState("Sharing: no remote host yet", "/", async (page, snap) => {
  const dialog = await settings(page, "Sharing");
  await expect(dialog.getByText("Add a remote host in Hosts first")).toBeVisible();
  await snap("sharing-no-host", body(dialog), 0);
});

settingsState(
  "Sharing: a host's form, a refusal, saved",
  "/?mock=remote",
  async (page, snap, shot) => {
    const dialog = await settings(page, "Sharing");
    const form = dialog.locator("form.sharing");
    await expect(form.getByText(/your login name/)).toContainText("dev");
    const save = form.getByRole("button", { name: "Save" });
    // As it comes: off, nobody listed, nothing to save.
    await snap("sharing-form", body(dialog), 0);
    await form.getByRole("checkbox", { name: "Share this Hive" }).check();
    await form.getByRole("button", { name: "Add person" }).click();
    await form.getByLabel("Login name 1").blur();
    // A new row, empty: its placeholders.
    await snap("sharing-person-empty", form.locator(".sharing-person"));
    await form.getByLabel("Login name 1").fill("bob");
    await form.getByLabel("Display name 1").fill("Bob Stone");
    await form.getByLabel("Git name 1").fill("Bob Stone");
    await form.getByLabel("Git e-mail 1").fill("bob@example.com");
    await form.getByLabel("Git e-mail 1").blur();
    await snap("sharing-person-filled", form.locator(".sharing-person"));
    await form.getByRole("button", { name: "Remove bob" }).hover();
    await shot("sharing-person-remove-hover", form.locator(".sharing-person"));
    // On with no group: the service refuses, and the draft stays.
    await save.click();
    await expect(form.getByRole("alert")).toHaveText("Pick the Unix group your teammates are in");
    await snap("sharing-refused", form.getByRole("alert"), 56);
    const groups = await openSelect(page, form, "Unix group");
    await snap("sharing-group-open", groups, 48);
    await groups.getByRole("option", { name: "team" }).click();
    await form.getByRole("checkbox", { name: "Default" }).check();
    const roles = await openSelect(page, form, "Role 1");
    await snap("sharing-role-open", roles, 48);
    await roles.getByRole("option", { name: "Collaborator" }).click();
    await form.getByRole("button", { name: "Add person" }).click();
    await form.getByLabel("Login name 2").fill("carol");
    await form.getByLabel("Login name 2").blur();
    await scroll(dialog);
    // Changed: Save is on.
    await snap("sharing-changed", body(dialog), 0);
    await save.click();
    await expect(save).toBeDisabled();
    await expect(form.getByRole("alert")).toHaveCount(0);
    await snap("sharing-saved", form.locator(".sharing-actions"), 56);
    await page.setViewportSize({ width: 640, height: 600 });
    await snap("sharing-640x600", dialog, 0);
  },
  { remote: true },
);

settingsState(
  "Sharing: several hosts, one not connected, one that cannot be shared",
  "/?mock=remote&hosts=3",
  async (page, snap) => {
    await expect(page.locator(".hosts-item")).toHaveText("1 of 3 hosts down");
    const dialog = await settings(page, "Sharing");
    const group = dialog.getByRole("region", { name: "Sharing" });
    await expect(dialog.locator("form.sharing")).toBeVisible();
    const hosts = await openSelect(page, dialog, "Host");
    await snap("sharing-host-open", hosts, 48);
    await hosts.getByRole("option", { name: "build-03" }).click();
    await expect(group.getByText("build-03 is not connected.")).toBeVisible();
    await snap("sharing-not-connected", group);
    // What the service of a host that cannot be shared answers, and one still asked.
    await page.evaluate(async () => {
      const url = "/src/store.ts";
      const { useHive } = await import(/* @vite-ignore */ url);
      useHive.setState((s: { sharing: Record<string, object>; links: object }) => ({
        links: { ...s.links, "build-03": { state: "connected" } },
        sharing: { ...s.sharing, "build-03": undefined },
      }));
    });
    await expect(group.getByText("Asking build-03…")).toBeVisible();
    await snap("sharing-asking", group);
  },
  { remote: true },
);

settingsState(
  "Sharing: unavailable, and not shared after an error",
  "/?mock=remote",
  async (page, snap) => {
    const dialog = await settings(page, "Sharing");
    const group = dialog.getByRole("region", { name: "Sharing" });
    await expect(dialog.locator("form.sharing")).toBeVisible();
    const patch = (values: Record<string, unknown>) =>
      page.evaluate(async (values) => {
        const url = "/src/store.ts";
        const { useHive } = await import(/* @vite-ignore */ url);
        useHive.setState((s: { sharing: Record<string, object> }) => ({
          sharing: { ...s.sharing, "gpu-box": { ...s.sharing["gpu-box"], ...values } },
        }));
      }, values);
    // The host's service could not share as saved: its own words.
    await patch({ error: 'the group "team" is gone from this host' });
    await expect(group.getByRole("alert")).toContainText("Not shared:");
    await snap("sharing-not-shared", group);
    await patch({ error: null, unavailable: "Only the Hive of a remote Linux host can be shared" });
    await expect(
      group.getByText("Only the Hive of a remote Linux host can be shared."),
    ).toBeVisible();
    await snap("sharing-unavailable", group);
  },
  { remote: true },
);

// ── Projects ─────────────────────────────────────────────────────────────────────────────────

settingsState("Projects: a project's scripts", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Projects");
  const setup = dialog.getByLabel("Setup script");
  await expect(setup).toBeVisible();
  await snap("projects", body(dialog), 0);
  await scroll(dialog);
  await snap("projects-end", body(dialog), 0);
  // The multi-line field: empty with its placeholder, focused, filled.
  await setup.focus();
  await snap("projects-textarea-focus", field(dialog, setup));
  await setup.fill(
    "bun install --frozen-lockfile\ncp ../.env.local .env.local\nbun run db:migrate",
  );
  await setup.blur();
  await snap("projects-textarea-filled", field(dialog, setup));
  // Run scripts: the row to add one (Add off until both are typed), then two rows.
  const runs = field(dialog, dialog.getByLabel("New run script name"));
  await snap("projects-run-empty", runs);
  const add = async (name: string, command: string) => {
    await dialog.getByLabel("New run script name").fill(name);
    await dialog.getByLabel("New run script command").fill(command);
  };
  await add("dev", "bun run dev --port $HIVE_PORT");
  await dialog.getByLabel("New run script command").blur();
  await snap("projects-run-typed", runs);
  await runs.getByRole("button", { name: "Add" }).click();
  await add("storybook", "bun run storybook --port $((HIVE_PORT + 1)) --no-open --quiet");
  await runs.getByRole("button", { name: "Add" }).click();
  await expect(runs.getByLabel("Name", { exact: true })).toHaveCount(2);
  await dialog.getByLabel("New run script name").blur();
  await snap("projects-run-rows", runs);
  await runs.getByTitle("Remove dev").hover();
  await shot("projects-run-remove-hover", runs);
  const projects = await openSelect(page, dialog, "Project");
  // One space: its projects under its name.
  await snap("projects-select-open", projects, 48);
});

settingsState("Projects: the Project select with two spaces", "/", async (page, snap) => {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "New space…" }).click();
  const space = page.getByRole("dialog", { name: "New space" });
  await space.getByLabel("Name", { exact: true }).fill("Work");
  await space.getByLabel("Name", { exact: true }).press("Enter");
  await expect(space).toHaveCount(0);
  await page.keyboard.press(`${mod}+Shift+O`);
  const add = page.getByRole("dialog", { name: "Add project" });
  await add.getByLabel("Folder", { exact: true }).fill("/home/user/dotfiles");
  await expect(add.getByRole("button", { name: /^Add project/ })).toBeEnabled();
  await add.getByLabel("Folder", { exact: true }).press("Enter");
  await expect(add).toHaveCount(0);
  const dialog = await settings(page, "Projects");
  await expect(dialog.getByRole("combobox", { name: "Project" })).toHaveText("dotfiles");
  const projects = await openSelect(page, dialog, "Project");
  // A group per space, the current one first.
  await snap("projects-select-spaces", projects, 48);
});

settingsState("Projects: no project yet", "/?mock=empty", async (page, snap) => {
  const dialog = await settings(page, "Projects");
  await expect(dialog.getByText("Add a project to give it scripts.")).toBeVisible();
  await snap("projects-none", body(dialog), 0);
});

// ── Code intelligence ────────────────────────────────────────────────────────────────────────

settingsState("Code intelligence, whole", "/", async (page, snap) => {
  const dialog = await settings(page, "Code intelligence");
  const servers = dialog.getByRole("region", { name: "Language servers" });
  await expect(servers.getByRole("checkbox", { name: "TypeScript", exact: true })).toBeVisible();
  await snap("code", body(dialog), 0);
  await scroll(dialog);
  await snap("code-end", body(dialog), 0);
  // A language off, and another's diagnostics off.
  await servers.getByRole("checkbox", { name: "Rust", exact: true }).uncheck();
  await servers.getByRole("checkbox", { name: "Python diagnostics" }).uncheck();
  await servers.getByRole("checkbox", { name: "Python diagnostics" }).blur();
  await snap("code-servers-off", servers);
  // The list before the service's answer.
  await setStore(page, { codeServers: null });
  await expect(servers.getByText("Looking for servers…")).toBeVisible();
  await snap("code-servers-looking", servers);
});

settingsState("Code intelligence: the projects asked", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Code intelligence");
  const projects = dialog.getByRole("region", { name: "Projects" });
  await expect(projects.getByText("No project asked yet.")).toBeVisible();
  await snap("code-projects-none", projects);
  // The answers the editor's question saves (30.2a), through the dialog's own save: one project
  // allowed, one not.
  await page.evaluate(async () => {
    const [store, dialog] = ["/src/store.ts", "/src/shell/SettingsDialog.tsx"];
    const { useHive, scriptsOf } = await import(/* @vite-ignore */ store);
    const { saveSettings } = await import(/* @vite-ignore */ dialog);
    const ids = Object.keys(useHive.getState().projects ?? {});
    saveSettings((s: { projects: Record<string, object> }) => {
      ids.forEach((id, i) => {
        s.projects[id] = { ...s.projects[id], scripts: scriptsOf(s, id), code: i === 0 };
      });
    });
  });
  await expect(projects.getByText("Not allowed")).toBeVisible();
  await snap("code-projects-asked", projects);
  await projects.getByRole("button", { name: /^Revoke / }).hover();
  await shot("code-projects-revoke-hover", projects);
});

// ── Plugins ──────────────────────────────────────────────────────────────────────────────────

settingsState("Plugins, whole, and a plugin's parts", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Plugins");
  const docker = dialog.getByRole("listitem", { name: "Docker" });
  await expect(docker).toBeVisible();
  await snap("plugins", body(dialog), 0);
  await scroll(dialog);
  await snap("plugins-end", body(dialog), 0);
  // One copied in by hand: it can't be used, its switch is off for good.
  await snap("plugins-plugin-unusable", dialog.getByRole("listitem", { name: "broken" }));
  // One with code: its permissions (one granted, one not) and its log.
  await snap("plugins-plugin", docker);
  await docker.getByRole("button", { name: "Remove…" }).hover();
  await shot("plugins-plugin-remove-hover", docker.getByRole("button", { name: "Remove…" }), 40);
  await docker.getByText("Log", { exact: true }).click();
  await expect(docker.getByText("[warn] docker compose ps took 2.1 s")).toBeVisible();
  await snap("plugins-plugin-log", docker);
  await docker.getByText("Log", { exact: true }).click();
  await expect(docker.getByText("[warn] docker compose ps took 2.1 s")).toBeHidden();
  await docker.getByRole("checkbox", { name: "On", exact: true }).uncheck();
  await expect(docker.getByRole("checkbox", { name: "On", exact: true })).not.toBeChecked();
  await docker.getByRole("checkbox", { name: "On", exact: true }).blur();
  await snap("plugins-plugin-off", docker);
  // A data-only plugin: no permissions, no log.
  await snap("plugins-plugin-data", dialog.getByRole("listitem", { name: "Dusk" }));
});

settingsState("Plugins: installing from a folder or from Git", "/", async (page, snap) => {
  const dialog = await settings(page, "Plugins");
  const group = dialog.getByRole("region", { name: "Plugins" });
  await group.getByRole("button", { name: "Install from folder…" }).click();
  const folder = dialog.getByLabel("Plugin folder");
  await expect(folder).toBeVisible();
  const form = dialog.locator("form.plugin-form");
  await expect(
    form.getByRole("list", { name: "Folders" }).getByRole("button").first(),
  ).toBeVisible();
  await folder.blur();
  await snap("plugins-install-folder", form);
  await folder.fill("/home/mock/plugins/prisma");
  await folder.blur();
  await snap("plugins-install-folder-typed", form);
  await form.getByRole("button", { name: "Check…" }).click();
  const install = page.getByRole("dialog", { name: "Install prisma?" });
  await expect(install.getByText("It asks for no permission.")).toBeVisible();
  // The install dialog the answer opens (the dialogs' area has its states).
  await snap("plugins-install-dialog", install, 24);
  await install.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeVisible();
  await group.getByRole("button", { name: "Install from Git…" }).click();
  const url = dialog.getByLabel("Git URL");
  await expect(url).toBeVisible();
  await url.blur();
  await snap("plugins-install-git", form);
  await url.fill("http://example.com/plugin");
  await dialog.getByLabel("Tag").fill("v2.0.0");
  await dialog.getByLabel("Tag").blur();
  await snap("plugins-install-git-typed", form);
  await form.getByRole("button", { name: "Fetch…" }).click();
  // A URL the service refuses: its reason, under the buttons.
  await expect(group.getByRole("alert")).toHaveText(
    "http://example.com/plugin: only https:// Git URLs are installed",
  );
  await snap("plugins-refused", group.getByRole("alert"), 56);
});

settingsState("Plugins: updates, and removing every plugin", "/", async (page, snap) => {
  const dialog = await settings(page, "Plugins");
  const group = dialog.getByRole("region", { name: "Plugins" });
  const docker = dialog.getByRole("listitem", { name: "Docker" });
  await group.getByRole("button", { name: "Check for updates" }).click();
  const update = docker.getByRole("button", { name: "Update to v1.1.0…" });
  await expect(update).toBeVisible();
  // A newer tag: the plugin's row offers it.
  await snap("plugins-update-offered", docker);
  await update.click();
  const asking = page.getByRole("dialog", { name: "Update Docker?" });
  await expect(asking.getByText("It now also asks to:")).toBeVisible();
  await snap("plugins-update-dialog", asking, 24);
  await asking.getByRole("button", { name: "Update" }).click();
  await expect(docker.getByText("1.1.0", { exact: true })).toBeVisible();
  await group.getByRole("button", { name: "Check for updates" }).click();
  await expect(group.getByText("Every plugin installed from Git is up to date.")).toBeVisible();
  await snap("plugins-up-to-date", group.locator(".plugin-updates"), 56);
  await snap("plugins-plugin-updated", docker);
  // Remove asks first; with every plugin gone the list is a line.
  await docker.getByRole("button", { name: "Remove…" }).click();
  const confirm = page.getByRole("dialog", { name: "Remove plugin?" });
  await expect(confirm).toBeVisible();
  await snap("plugins-remove-dialog", confirm, 24);
  await confirm.getByRole("button", { name: "Remove" }).click();
  for (const name of ["broken", "Dusk"]) {
    await dialog
      .getByRole("listitem", { name, exact: true })
      .getByRole("button", { name: "Remove…" })
      .click();
    await confirm.getByRole("button", { name: "Remove" }).click();
    await expect(dialog.getByRole("listitem", { name, exact: true })).toHaveCount(0);
  }
  await expect(group.getByText("No plugins installed.")).toBeVisible();
  await snap("plugins-none", body(dialog), 0);
});

settingsState("Plugins: what the service says while it works or fails", "/", async (page, snap) => {
  const dialog = await settings(page, "Plugins");
  const group = dialog.getByRole("region", { name: "Plugins" });
  const docker = dialog.getByRole("listitem", { name: "Docker" });
  await expect(docker).toBeVisible();
  const head = (name: string, part: Locator) => snap(name, part, 56);
  // The store's plugins, as the service's messages set them: the mock answers at once.
  await setPlugins(page, { waiting: "updates" });
  await expect(group.getByRole("button", { name: "Checking…" })).toBeDisabled();
  await head("plugins-checking", group.locator(".plugin-actions"));
  await setPlugins(page, { waiting: "install" });
  await expect(group.getByText("Fetching and checking the plugin…")).toBeVisible();
  await head("plugins-fetching", group.getByRole("status"));
  await setPlugins(page, {
    waiting: null,
    updates: [],
    updateProblems: ["Docker: could not reach https://github.com/hive-ade/example-docker"],
    problems: [
      { plugin: "", message: "~/.hive/plugins/notes.txt is not a plugin's folder" },
      { plugin: "broken", message: "hive-plugin.json: there is none" },
    ],
  });
  await expect(group.getByRole("list", { name: "Problems of the plugins folder" })).toBeVisible();
  await head(
    "plugins-problems",
    group.getByRole("list", { name: "Problems of the plugins folder" }),
  );
  // An install whose dialog was left for Settings: it waits.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const s = useHive.getState();
    const review = {
      review: 7,
      id: "prisma",
      name: "prisma",
      version: "1.0.0",
      description: "",
      source: { kind: "folder", path: "/home/mock/plugins/prisma" },
      adds: "1 grammar, 1 theme",
      asks: [],
      problems: [],
      update: null,
    };
    useHive.setState({
      plugins: { ...s.plugins, updates: null, updateProblems: [], reviews: [review] },
    });
  });
  await expect(group.getByRole("button", { name: "Review it" })).toBeVisible();
  await head("plugins-review-waiting", group.locator(".plugin-waiting"));
  // A plugin Hive turned off for its crashes, loaded from a folder in development, with one
  // permission granted in part.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const s = useHive.getState();
    type Plugin = { id: string; asks: { permission: string; granted: string }[] };
    const plugins = s.plugins.plugins.map((p: Plugin) =>
      p.id !== "docker"
        ? p
        : {
            ...p,
            source: { kind: "dev", path: "/home/mock/code/hive-docker" },
            stopped: "it crashed 3 times in a minute",
            asks: p.asks.map((a, i) => (i === 0 ? { ...a, granted: "part" } : a)),
          },
    );
    const stop = {
      key: "docker compose",
      plugin: "docker",
      message: "Its grammar for compose.yaml took too long on a line and was stopped",
    };
    useHive.setState({ plugins: { ...s.plugins, reviews: [], plugins }, grammarStops: [stop] });
  });
  await expect(docker.getByRole("button", { name: "Turn on again" })).toBeVisible();
  await snap("plugins-plugin-stopped", docker);
});

// ── Keyboard ─────────────────────────────────────────────────────────────────────────────────

const keymapRow = (dialog: Locator, label: string) =>
  dialog
    .locator(".keymap-row")
    .filter({ has: dialog.page().locator(".keymap-label", { hasText: label }) });

settingsState("Keyboard, whole, and its search", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Keyboard");
  const search = dialog.getByRole("searchbox", { name: "Search shortcuts" });
  await expect(search).toBeVisible();
  await snap("keyboard", body(dialog), 0);
  // The plugins' commands after Hive's, none with a default; then the keys that stay fixed.
  await scroll(dialog, keymapRow(dialog, "Docker").first());
  await snap("keyboard-plugin-commands", body(dialog), 0);
  await scroll(dialog);
  await snap("keyboard-fixed-keys", body(dialog), 0);
  await top(dialog);
  await search.focus();
  await snap("keyboard-search-focus", dialog.locator(".settings-body .files-search-field"), 12);
  await search.fill("terminal");
  await expect(keymapRow(dialog, "Split terminal")).toBeVisible();
  await snap("keyboard-search-matches", body(dialog), 0);
  // By a chord, as it is shown.
  await search.fill("⇧⌘P");
  await expect(dialog.locator(".keymap-row")).toHaveCount(1);
  await snap("keyboard-search-chord", dialog.locator("ul.keymap"), 56);
  await search.fill("zzzz");
  await expect(dialog.getByText("No command matches.")).toBeVisible();
  await snap("keyboard-search-none", dialog.getByText("No command matches."), 56);
  await search.fill("");
  const row = keymapRow(dialog, "Command palette");
  await search.blur();
  await snap("keyboard-row", row);
  await row.getByRole("button", { name: /^Remove / }).hover();
  await shot("keyboard-row-remove-hover", row);
  await row.getByRole("button", { name: "Add a shortcut to Command palette" }).hover();
  await shot("keyboard-row-add-hover", row);
  await keyFocus(page, row.getByRole("button", { name: /^Remove / }));
  await snap("keyboard-row-remove-focus", row);
  await keyFocus(page, row.getByRole("button", { name: "Add a shortcut to Command palette" }));
  await snap("keyboard-row-add-focus", row);
  // Two shortcuts by default.
  await snap("keyboard-row-two-chords", keymapRow(dialog, "New worktree"));
});

settingsState("Keyboard: recording, a conflict, resets", "/", async (page, snap, shot) => {
  const dialog = await settings(page, "Keyboard");
  const row = keymapRow(dialog, "Command palette");
  const add = row.getByRole("button", { name: "Add a shortcut to Command palette" });
  await add.click();
  await expect(
    row.getByRole("textbox", { name: "New shortcut for Command palette" }),
  ).toBeFocused();
  await snap("keyboard-recording", row);
  // A key that is no shortcut: the reason under the row.
  await page.keyboard.press("a");
  await expect(row.getByRole("status")).toBeVisible();
  await snap("keyboard-refused", row);
  await add.click();
  await page.keyboard.press(`${mod}+Shift+K`);
  await expect(row.locator("kbd")).toHaveCount(2);
  // Changed from the default: the dot by its name, and Reset.
  await snap("keyboard-changed", row);
  await row.getByRole("button", { name: "Reset Command palette" }).hover();
  await shot("keyboard-reset-hover", row);
  // A chord with Ctrl that the terminal no longer gets.
  await add.click();
  await page.keyboard.press("Control+G");
  await expect(row.getByRole("status")).toContainText("no longer reaches the terminal");
  await snap("keyboard-reaches-terminal", row);
  // A chord another command has: take it, or keep both.
  await add.click();
  await page.keyboard.press(`${mod}+Shift+M`);
  await expect(row.getByRole("status")).toContainText("is also the shortcut of");
  await snap("keyboard-conflict", row);
  await row.getByRole("button", { name: "Take it" }).hover();
  await shot("keyboard-conflict-link-hover", row);
  await row.getByRole("button", { name: "Keep both" }).click();
  const other = keymapRow(dialog, "Comment on the selected lines");
  await expect(other.locator(".field-warning")).toBeVisible();
  await snap("keyboard-conflict-kept", row);
  await snap("keyboard-conflict-other", other);
  // Every chord removed.
  const pending = keymapRow(dialog, "Open settings");
  await pending.getByRole("button", { name: /^Remove / }).click();
  await expect(pending.getByText("No shortcut")).toBeVisible();
  await snap("keyboard-no-shortcut", pending);
  // With a change: "Reset all", which asks first.
  const reset = dialog.getByRole("button", { name: "Reset all" });
  await snap("keyboard-reset-all", reset, 56);
  await reset.click();
  const confirm = page.getByRole("dialog", { name: "Reset every shortcut?" });
  await expect(confirm).toBeVisible();
  await snap("keyboard-reset-all-dialog", confirm, 24);
});

settingsState("Keyboard: problems in the settings file", "/", async (page, snap) => {
  const dialog = await settings(page, "Keyboard");
  // A hand edit of the file's keymap, as the dialog's own save sends it: the service's problems.
  await save(page, { keymap: { frobnicate: "Ctrl+Q", palette: "Hyper+P" } });
  const problems = dialog.getByRole("region", { name: "Problems in the settings file" });
  await expect(problems.locator(".field-warning")).toHaveCount(2);
  await snap("keyboard-problems", problems, 24);
});

// ── About ────────────────────────────────────────────────────────────────────────────────────

settingsState("About", "/", async (page, snap) => {
  const dialog = await settings(page, "About");
  await expect(dialog.getByText("/home/mock/.hive/settings.json")).toBeVisible();
  await snap("about", body(dialog), 0);
  // A git that cannot be used, no claude on PATH, and terminals without hooks, as the service
  // says them.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState((s: { diagnostics: object }) => ({
      diagnostics: {
        ...s.diagnostics,
        claude: null,
        git_error: "git 2.17.1 is too old: Hive needs 2.31 or newer",
      },
    }));
  });
  await expect(dialog.getByText("not found on PATH")).toBeVisible();
  await snap("about-problems", body(dialog), 0);
  await setStore(page, { diagnostics: null });
  await expect(dialog.getByText("…").first()).toBeVisible();
  await snap("about-loading", body(dialog), 0);
});
