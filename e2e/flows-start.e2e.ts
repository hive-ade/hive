import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 38.15: the first flows walked by the keyboard alone, against the fake service: a project
// added, a worktree put away, the service and a host lost and back. The focus and what is shown
// are never lost on the way.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page, name: string) => tree(page).getByRole("button", { name, exact: true });
const files = (page: Page) => page.getByRole("region", { name: "Files" });
/** Opens a terminal in worktree `name` from the picker: only a Mac has a key for a terminal here. */
async function openTerminal(page: Page, name: string) {
  await page.keyboard.press(`${mod}+Shift+T`);
  const picker = page.getByRole("dialog", { name: "Open a terminal in worktree" });
  await expect(picker.getByRole("textbox").or(picker.getByRole("combobox"))).toBeFocused();
  await page.keyboard.type(name);
  await expect(picker.getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
}

test("a first project is found with the arrows, or its path pasted, and shown once added", async ({
  page,
}) => {
  await page.goto("/?mock=empty");
  await expect(page.getByText("No project open")).toBeVisible();
  await page.keyboard.press(`${mod}+Shift+O`);
  const dialog = page.getByRole("dialog", { name: "Add project" });
  const field = dialog.getByLabel("Folder", { exact: true });
  await expect(field).toHaveValue("/home/user/");
  const folder = (name: string) => dialog.getByRole("button", { name, exact: true });
  await expect(folder("projects")).toBeVisible();
  for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowDown");
  await expect(folder("projects")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(field).toHaveValue("/home/user/projects/");
  await expect(field).toBeFocused();
  // One separator too many erases nothing; a whole path pasted after the folder takes its place.
  await page.keyboard.type("/");
  await expect(field).toHaveValue("/home/user/projects//");
  await page.keyboard.press("Backspace");
  await page.evaluate(() => document.execCommand("insertText", false, "/home/user/projects/shop/"));
  await expect(field).toHaveValue("/home/user/projects/shop/");
  await expect(dialog.getByRole("button", { name: "Add project" })).toBeEnabled();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(row(page, "shop")).toHaveAttribute("aria-current", "true");
  await expect(page.getByText("No terminal in main")).toBeVisible();
  await expect(files(page).getByRole("treeitem").first()).toBeVisible();
});

test("From issue is typed at once, and the focus stays in the tree when a worktree goes", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "fix-login").focus();
  await page.keyboard.press(`${mod}+Shift+N`);
  const dialog = page.getByRole("dialog", { name: "New worktree" });
  await dialog.getByRole("button", { name: "From issue" }).click();
  await expect(dialog.getByLabel("Issue number")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(row(page, "fix-login")).toBeFocused();

  await page.keyboard.press("Enter");
  await expect(row(page, "fix-login")).toBeFocused();
  // As the menu key and VoiceOver open it: WebKit's click takes the focus from the row (38.16).
  await row(page, "fix-login").dispatchEvent("contextmenu", { clientX: 80, clientY: 90 });
  await page.getByRole("menuitem", { name: "Archive…" }).focus();
  await page.keyboard.press("Enter");
  const archive = page.getByRole("dialog", { name: "Archive worktree" });
  const action = archive.getByRole("button", { name: "Archive", exact: true });
  await expect(action).toBeEnabled();
  await action.focus();
  await page.keyboard.press("Enter");
  await expect(archive).toHaveCount(0);
  await expect(row(page, "fix-login")).toHaveCount(0);
  await expect(row(page, "shop")).toBeFocused();
  await expect(page.locator(".toast")).toHaveText(
    "Archived fix-login. “Archived worktrees…” in the project's menu brings it back.",
  );
});

test("after Reconnect one goes on typing in the terminal", async ({ page }) => {
  await page.goto("/");
  await row(page, "fix-login").click();
  await openTerminal(page, "fix-login");
  const input = page.locator(".terminal-pane:visible textarea");
  await page.evaluate(async () => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    onMessage({ type: "disconnected", reason: "the service closed the connection", bundled: true });
  });
  await expect(page.getByRole("button", { name: "Reconnect" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  await expect(input).toBeFocused();
});

test("a host lost and back lists the files of the worktree picked meanwhile", async ({ page }) => {
  await page.goto("/?mock=remote");
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  await row(page, "train-run").click();
  await expect(files(page).getByRole("treeitem").first()).toBeVisible();
  await openTerminal(page, "train-run");
  await page.keyboard.type("drop-link");
  await page.keyboard.press("Enter");
  await expect(page.locator(".hosts-item")).toHaveText("1 host down");
  await row(page, "main").click();
  await expect(files(page).getByRole("treeitem")).toHaveCount(0);
  await tree(page).getByRole("button", { name: "Reconnect" }).click();
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await expect(files(page).getByRole("treeitem").first()).toBeVisible();
});

/** A message of the service, as the page takes it; what the fake one is asked is not answered. */
const say = (page: Page, message: object) =>
  page.evaluate(async (m) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    onMessage(m);
  }, message);
const mute = (page: Page, method: string) =>
  page.evaluate(async (name) => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    transport[name] = () => Promise.resolve();
  }, method);

// Only a browser takes the focus from a button that becomes disabled.
test("while git works the button keeps the focus, and a refusal puts it where one goes on", async ({
  page,
}) => {
  await page.goto("/");
  const SHOP = "/home/user/projects/shop";
  await mute(page, "createWorktree");
  await mute(page, "removeWorktree");
  await row(page, "fix-login").focus();
  await page.keyboard.press(`${mod}+Shift+N`);
  const make = page.getByRole("dialog", { name: "New worktree" });
  await make.getByLabel("Worktree name").fill("slow");
  const create = make.getByRole("button", { name: "Create worktree" });
  await expect(create).toBeEnabled();
  await create.focus();
  await page.keyboard.press("Enter");
  await expect(make.getByRole("button", { name: "Creating…" })).toBeFocused();
  await say(page, { type: "create_worktree_failed", project: SHOP, name: "slow", message: "no" });
  await expect(make.getByLabel("Worktree name")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(make).toHaveCount(0);

  await row(page, "fix-login").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Delete…" }).click();
  const gone = page.getByRole("dialog", { name: "Delete worktree" });
  const path = `${SHOP}/.claude/worktrees/fix-login`;
  for (const name of ["Delete", "Delete anyway"]) {
    await gone.getByRole("button", { name, exact: true }).focus();
    await page.keyboard.press("Enter");
    await expect(gone.getByRole("button", { name: "Deleting…" })).toBeFocused();
    await say(page, { type: "remove_worktree_failed", path, message: "in use" });
    await expect(gone.getByRole("button", { name: "Cancel" })).toBeFocused();
  }
});

test("a host's link lost while it makes a worktree ends the wait, and says so", async ({
  page,
}) => {
  await page.goto("/?mock=remote");
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  await row(page, "train-run").click();
  await mute(page, "createWorktree");
  await page.keyboard.press(`${mod}+Shift+N`);
  const make = page.getByRole("dialog", { name: "New worktree" });
  await make.getByLabel("Worktree name").fill("slow");
  await make.getByRole("button", { name: "Create worktree" }).click();
  await expect(make.getByRole("button", { name: "Creating…" })).toBeVisible();
  const link = { type: "host_link", host: "gpu-box" };
  await say(page, { ...link, state: "reconnecting", reason: "gone", retry_secs: 30 });
  await expect(make.getByRole("alert")).toHaveText(
    "The connection was lost meanwhile: if it was created, it is in the sidebar",
  );
  await expect(make.getByRole("button", { name: "Create worktree" })).toBeEnabled();
});
