import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 38.15: the first flows walked by the keyboard alone, against the fake service: a project
// added, a worktree put away, the service and a host lost and back. The focus and what is shown
// are never lost on the way.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page, name: string) => tree(page).getByRole("button", { name, exact: true });
const files = (page: Page) => page.getByRole("region", { name: "Files" });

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
  // A whole path typed after the folder takes its place.
  await page.keyboard.type("/home/user/projects/shop/");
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
  await page.keyboard.press(`${mod}+N`);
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
  await page.keyboard.press(`${mod}+T`);
  const input = page.locator(".terminal-pane:visible textarea");
  await expect(input).toBeFocused();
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
  await page.keyboard.press(`${mod}+T`);
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
  await page.keyboard.type("drop-link");
  await page.keyboard.press("Enter");
  await expect(page.locator(".hosts-item")).toHaveText("1 host down");
  await row(page, "main").click();
  await expect(files(page).getByRole("treeitem")).toHaveCount(0);
  await tree(page).getByRole("button", { name: "Reconnect" }).click();
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await expect(files(page).getByRole("treeitem").first()).toBeVisible();
});
