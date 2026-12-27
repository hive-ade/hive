import { expect, type Locator, type Page, state, test } from "./shots";

// The design inventory's dialogs, palette and menus off a Mac (33.7): only what differs from
// `dialogs.inv.ts` when the page is not macOS' (Ctrl in the key chips, "Show in Explorer", a
// delete that says nothing goes to a trash, a service that runs in WSL).

test.use({
  userAgent:
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
});

const AREA = "dialogs";
const AROUND = 28;
const HANGS = 40;

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const park = (page: Page) => page.mouse.move(720, 890);

async function menuOf(page: Page, row: Locator, name: string | RegExp) {
  await row.click({ button: "right" });
  const menu = page.getByRole("menu", { name });
  await expect(menu).toBeVisible();
  await park(page);
  return menu;
}

state(AREA, "off a Mac: the palette's keys", "/", async (page, shot) => {
  await expect(tree(page)).toBeVisible();
  await page.keyboard.press("Control+Shift+P");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog.getByRole("combobox")).toBeFocused();
  await park(page);
  await shot("linux-palette-empty", dialog, AROUND);
});

state(AREA, "off a Mac: the menus and a delete", "/", async (page, shot) => {
  const row = tree(page).getByRole("button", { name: /^fix-login/ });
  let menu = await menuOf(
    page,
    tree(page).getByRole("button", { name: "shop", exact: true }),
    "Project",
  );
  await shot("linux-menu-project", menu, HANGS);
  await page.keyboard.press("Escape");
  menu = await menuOf(page, row, /^Worktree/);
  await shot("linux-menu-worktree", menu, HANGS);
  await page.keyboard.press("Escape");

  await row.click();
  const file = page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name: "package.json" });
  menu = await menuOf(page, file, "package.json");
  await shot("linux-menu-file", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Delete…" }).click();
  const dialog = page.getByRole("dialog", { name: "Delete file?" });
  await expect(dialog).toHaveAttribute("data-placed");
  await park(page);
  await shot("linux-confirm-delete-file", dialog, AROUND);
  await page.keyboard.press("Escape");

  // The terminal's own menu: its copy and paste keys, and no key for Clear.
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const pane = page.locator(".terminal-pane:not([hidden]) .xterm");
  await expect(pane).toBeVisible();
  const box = await pane.boundingBox();
  if (!box) throw new Error("no terminal is shown");
  await page.mouse.click(box.x + 200, box.y + 120, { button: "right" });
  menu = page.getByRole("menu", { name: "Terminal" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("linux-menu-terminal-pane", menu, HANGS);
});

state(
  AREA,
  "off a Mac: the connection lost",
  "/?mock=disconnected",
  async (page, shot) => {
    const block = page.getByRole("alertdialog");
    await expect(block).toContainText("Lost the connection");
    await park(page);
    await shot("linux-connection-disconnected", block, AROUND);
  },
  { connected: false },
);

state(
  AREA,
  "off a Mac: another version",
  "/?mock=mismatch",
  async (page, shot) => {
    const block = page.getByRole("alertdialog");
    await expect(block).toContainText("versions differ");
    await park(page);
    await shot("linux-connection-mismatch", block, AROUND);
  },
  { connected: false },
);
