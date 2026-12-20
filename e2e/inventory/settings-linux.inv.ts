import { pickTheme } from "../theme";
import {
  body,
  field,
  go,
  openSelect,
  openSettings,
  type Reach,
  settingsState,
} from "./settings-kit";
import { expect, type Page, test } from "./shots";

// The design inventory's Settings off a Mac (33.7): what differs from `settings.inv.ts` when the
// page is not macOS' (Ctrl in the key labels, no macOS-only settings), and where the app offers
// WSL or Windows (`?mock=choose`: the Service and Shell settings, no Hosts or Sharing).

test.use({
  userAgent:
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
});

/** Opens Settings with the key of a page that is not macOS'. */
const settings = (page: Page, section?: string) => openSettings(page, "Control+Comma", section);

settingsState(
  "off a Mac: the sections without the macOS-only settings",
  "/",
  async (page, snap) => {
    const dialog = await settings(page, "Terminal");
    await expect(dialog.getByRole("checkbox", { name: "Screen reader" })).toBeVisible();
    // No "Option as Meta", no macOS permissions.
    await snap("linux-terminal", body(dialog), 0);
    await go(dialog, "Notifications");
    await expect(dialog.getByLabel("Alert volume")).toBeVisible();
    // No Dock bounce, no menu bar icon.
    await snap("linux-notifications", body(dialog), 0);
    await go(dialog, "Agents");
    await expect(dialog.getByRole("checkbox", { name: /^Confirm closing Hive/ })).toBeVisible();
    // No "Keep the Mac awake".
    await snap("linux-agents", body(dialog), 0);
  },
);

settingsState("off a Mac: the keys as Ctrl+Shift+letter", "/", async (page, snap) => {
  const dialog = await settings(page, "Keyboard");
  const search = dialog.getByRole("searchbox", { name: "Search shortcuts" });
  await expect(search).toBeVisible();
  await snap("linux-keyboard", body(dialog), 0);
  await snap("linux-keyboard-fixed-keys", dialog.getByRole("region", { name: "Fixed keys" }));
  // A recorded chord, in words.
  const row = dialog
    .locator(".keymap-row")
    .filter({ has: page.locator(".keymap-label", { hasText: "Command palette" }) });
  await row.getByRole("button", { name: "Add a shortcut to Command palette" }).click();
  await page.keyboard.press("Control+Alt+K");
  await expect(row.locator("kbd")).toHaveCount(2);
  await snap("linux-keyboard-changed", row);
});

/** `?mock=choose`: the first run's question answered with WSL, then the run's theme. */
const chosen =
  (reach: Reach): Reach =>
  async (page, snap, shot, theme) => {
    const choice = page.getByRole("alertdialog");
    await expect(choice).toContainText("Where should Hive run?");
    await choice.getByRole("button", { name: "WSL" }).click();
    await expect(choice).toBeHidden();
    await expect(page.locator(".statusbar")).toContainText("connected");
    await pickTheme(page, theme);
    await reach(page, snap, shot, theme);
  };

settingsState(
  "with WSL or Windows: the Service setting, no Hosts or Sharing",
  "/?mock=choose",
  chosen(async (page, snap) => {
    const dialog = await settings(page, "Terminal");
    const service = dialog.getByRole("combobox", { name: "Service" });
    await expect(service).toHaveText("WSL");
    // The navigation without Hosts and Sharing: only the macOS app links to remote hosts.
    await snap("linux-service-nav", dialog.locator(".settings-nav"));
    await snap("linux-service", body(dialog), 0);
    const modes = await openSelect(page, dialog, "Service");
    await snap("linux-service-open", modes, 48);
    await modes.getByRole("option", { name: "Windows" }).click();
    // Switching asks first: every terminal ends.
    const confirm = page.getByRole("dialog", { name: "Run Hive on Windows?" });
    await expect(confirm).toBeVisible();
    await snap("linux-service-dialog", confirm, 24);
  }),
  { asked: true },
);

settingsState(
  "on Windows itself: the Shell setting, the archive script's shell",
  "/?mock=choose",
  chosen(async (page, snap) => {
    const dialog = await settings(page, "Terminal");
    const modes = await openSelect(page, dialog, "Service");
    await modes.getByRole("option", { name: "Windows" }).click();
    const confirm = page.getByRole("dialog", { name: "Run Hive on Windows?" });
    await confirm.getByRole("button", { name: "Switch" }).click();
    await expect(page.getByTitle("Service connection")).toHaveText("Windowsconnected");
    const again = await settings(page, "Terminal");
    const shell = again.getByRole("combobox", { name: "Shell" });
    await expect(shell).toBeVisible();
    await snap("linux-shell", field(again, shell));
    const shells = await openSelect(page, again, "Shell");
    await snap("linux-shell-open", shells, 48);
    await page.keyboard.press("Escape");
    await go(again, "Projects");
    const archive = again.getByLabel("Archive script");
    await expect(archive).toBeVisible();
    // The archive script runs in the terminals' shell there.
    await snap("linux-projects-archive", field(again, archive));
    // A folder typed there is a Windows path.
    await go(again, "Accounts");
    await again.getByRole("button", { name: "New account" }).click();
    await again.getByLabel("Use an existing folder").check();
    const folder = again.getByLabel("New account folder");
    await expect(folder).not.toHaveValue("");
    await folder.blur();
    await snap("linux-accounts-new-folder", again.getByRole("form", { name: "New account" }));
  }),
  { asked: true },
);
