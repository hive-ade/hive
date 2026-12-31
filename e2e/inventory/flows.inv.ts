import { keyLabel, mod } from "../host";
import { pickTheme } from "../theme";
import { expect, type Locator, open, type Page, type Shot, state, type THEMES } from "./shots";

// The flows (33.8): each path a user walks end to end, a picture after every step, numbered in
// order (`<flow>-<nn>-<what>`). `docs/review/design/inventory.md` has the action between steps.

const AREA = "flows";
type Theme = (typeof THEMES)[number];

/**
 * The clock every flow runs at: the times the app shows ("3s", "resets 14:00", "2 months ago")
 * are the same in every run, so the pictures compare pixel by pixel. Timers still run.
 */
const NOW = new Date("2026-12-19T15:00:00Z");

type Rect = { x: number; y: number; width: number; height: number };
/** What a step's picture is clipped to: an element (padded), or a part of the 1440×900 window. */
type Part = Locator | Rect;
/** Keeps the next step's picture: the whole window, or `target` (several: all of them). */
type Walk = (
  what: string,
  target?: Part | Part[] | null,
  pad?: number,
  hover?: boolean,
) => Promise<void>;

// The window's parts, each from its top down to `height`: a step keeps the ones that change, so
// the folder stays small (the first step of a flow keeps the whole window).
/** The whole width: title bar, tree, tabs, terminals and side panel. */
const across = (height: number): Rect => ({ x: 0, y: 0, width: 1440, height });
/** Title bar, tree, tabs and terminals: all but the side panel. */
const leftTo = (height: number): Rect => ({ x: 0, y: 0, width: 1060, height });
/** The tab bar and the terminal or file under it. */
const centreTo = (height: number): Rect => ({ x: 264, y: 34, width: 796, height });
/** The side panel. */
const rightTo = (height: number): Rect => ({ x: 1060, y: 34, width: 380, height });
/** The terminals and the side panel. */
const workTo = (height: number): Rect => ({ x: 264, y: 34, width: 1176, height });
/** The status bar. */
const foot: Rect = { x: 0, y: 852, width: 1440, height: 48 };
/** The status bar's right end, and what shows above it. */
const corner: Rect = { x: 1000, y: 780, width: 440, height: 120 };
/** The title bar's right end, where the bell is. */
const bellEnd: Rect = { x: 1040, y: 0, width: 400, height: 60 };
/** The window's top left corner, where the space switcher is. */
const spaceEnd: Rect = { x: 0, y: 0, width: 300, height: 80 };

/** The top `height` pixels of `of` (a tall dialog whose change is at its top), padded. */
async function slice(of: Locator, height: number): Promise<Rect> {
  const box = await of.boundingBox();
  if (!box) throw new Error("the picture's element is not shown");
  return { x: box.x - 24, y: box.y - 24, width: box.width + 48, height: height + 24 };
}

/**
 * An element that covers `parts` together (elements padded by `pad`): the harness clips a
 * picture to one element, so this one, which shows nothing, stands for several.
 */
async function frame(page: Page, parts: Part[], pad: number): Promise<Locator> {
  const boxes: Rect[] = [];
  for (const part of parts) {
    if ("x" in part) {
      boxes.push(part);
      continue;
    }
    const box = await part.boundingBox();
    if (!box) throw new Error("the picture's element is not shown");
    boxes.push({
      x: box.x - pad,
      y: box.y - pad,
      width: box.width + 2 * pad,
      height: box.height + 2 * pad,
    });
  }
  const x = Math.max(0, Math.min(...boxes.map((box) => box.x)));
  const y = Math.max(0, Math.min(...boxes.map((box) => box.y)));
  const right = Math.max(...boxes.map((box) => box.x + box.width));
  const bottom = Math.max(...boxes.map((box) => box.y + box.height));
  await page.evaluate(
    (rect) => {
      const id = "inventory-frame";
      const element = document.getElementById(id) ?? document.createElement("div");
      element.id = id;
      element.style.cssText = `position:fixed;pointer-events:none;left:${rect.x}px;top:${rect.y}px;width:${rect.width}px;height:${rect.height}px`;
      document.body.append(element);
    },
    { x, y, width: right - x, height: bottom - y },
  );
  return page.locator("#inventory-frame");
}

/**
 * One flow in both themes, at the fixed clock (the page is opened again once the clock is set).
 * `walk` numbers the steps; the pointer is parked in the title bar first unless `hover` is set.
 * `hosts`: the status bar's hosts item once every host is linked (`?mock=remote`, `guest`), where
 * the bar never says "connected", which the harness waits for.
 */
function flow(
  name: string,
  title: string,
  url: string,
  body: (page: Page, walk: Walk, theme: Theme) => Promise<void>,
  options: { connected?: boolean; hosts?: string } = {},
) {
  const connected = options.hosts === undefined && (options.connected ?? true);
  state(
    AREA,
    title,
    url,
    async (page, shot: Shot, theme) => {
      await page.clock.setFixedTime(NOW);
      await open(page, url, theme, connected);
      if (options.hosts !== undefined) {
        await expect(page.locator(".hosts-item")).toHaveText(options.hosts);
        await pickTheme(page, theme.id);
      }
      // The harness' pictures end every animation, and a confirmation's ends faded out: it
      // stays whole here until its own timer takes it away (`dismiss` does, before the next step).
      await page.addStyleTag({ content: ".toast[data-kind] { animation: none !important; }" });
      let n = 0;
      const walk: Walk = async (what, target = null, pad = 24, hover = false) => {
        n += 1;
        if (!hover) await page.mouse.move(700, 17);
        // The files tree's icons load in a chunk of their own: a blank keeps each one's place.
        await expect(page.locator(".tree-icon-space")).toHaveCount(0);
        const picture = `${name}-${String(n).padStart(2, "0")}-${what}`;
        if (target === null) return shot(picture);
        const parts = Array.isArray(target) ? target : [target];
        await shot(picture, await frame(page, parts, pad), 0);
      };
      await body(page, walk, theme);
    },
    { connected },
  );
}

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const tabs = (page: Page) => page.getByRole("tablist", { name: "Open terminals and files" });
const side = (page: Page) => page.getByRole("complementary", { name: "Side panel" });
const toasts = (page: Page) => page.getByRole("status", { name: "Messages" });
/** The message shown last. */
const toast = (page: Page) => toasts(page).locator(".toast").last();
/** The menu that is open. */
const menu = (page: Page) => page.getByRole("menu").first();
/** The list a select or the space switcher has open. */
const options = (page: Page) => page.getByRole("listbox").first();
const view = (page: Page, name: string) => side(page).getByRole("tab", { name }).click();

/** Dismisses every message shown, so none lingers into a later step's picture. */
async function dismiss(page: Page) {
  const close = toasts(page).getByRole("button", { name: "Dismiss" });
  for (let left = await close.count(); left > 0; left--) await close.first().click();
  await expect(toasts(page).locator(".toast")).toHaveCount(0);
}

/** The text of terminal `id`'s buffer, read from the page's own terminal manager. */
function screen(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const buffer = terminal(id).buffer.active;
    const lines: string[] = [];
    for (let y = 0; y < buffer.length; y++) lines.push(buffer.getLine(y).translateToString(true));
    return lines.join("\n").trimEnd();
  }, id);
}

/** A terminal in the selected worktree, as the tab bar's "+" opens one; `id` is the mock's. */
async function newTerminal(page: Page, id: number) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect.poll(() => screen(page, id)).toContain("mock$");
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
}

/** Types `line` and Enter into the focused terminal `id`, and waits for its next prompt. */
async function run(page: Page, id: number, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
  await expect.poll(() => screen(page, id)).toMatch(/mock\$$/);
}

/** Opens the folders `names` of a files tree, in order. */
async function unfold(files: Locator, ...names: string[]) {
  for (const name of names) {
    await files
      .getByRole("treeitem")
      .filter({ has: files.page().getByText(name, { exact: true }) })
      .click();
  }
}

// 1. First run and onboarding.

flow(
  "first-run-choose",
  "first run on Windows with WSL: where the service runs",
  "/?mock=choose",
  async (page, walk, theme) => {
    const choice = page.getByRole("alertdialog");
    await expect(choice).toContainText("Where should Hive run?");
    await expect(choice.getByRole("button", { name: "WSL" })).toBeFocused();
    await walk("where-to-run");
    await choice.getByRole("button", { name: "Windows" }).click();
    await expect(choice).toBeHidden();
    await expect(page.getByTitle("Service connection")).toHaveText("Windowsconnected");
    await pickTheme(page, theme.id);
    await walk("connected", foot);
  },
  { connected: false },
);

flow(
  "first-run",
  "first run: no project, the first one added, the first agent started",
  "/?mock=empty",
  async (page, walk) => {
    const area = page.getByRole("region", { name: "Terminals" });
    await expect(area).toContainText("No project open");
    await walk("no-project");
    await area.getByRole("button", { name: "Add project" }).click();
    const dialog = page.getByRole("dialog", { name: "Add project" });
    const field = dialog.getByLabel("Folder", { exact: true });
    await expect(field).toHaveValue("/home/user/");
    const folders = dialog.getByRole("list", { name: "Folders" });
    await expect(folders.getByText("projects", { exact: true })).toBeVisible();
    await walk("add-project-home", dialog);
    await folders.getByText("projects", { exact: true }).click();
    await expect(field).toHaveValue("/home/user/projects/");
    await expect(folders.getByRole("button", { name: "Repository shop" })).toBeVisible();
    await walk("folder-entered", dialog);
    // The mock refuses a path that ends in a separator (the service takes it), so the
    // repository's name is typed instead of its row clicked.
    await page.keyboard.type("shop");
    await expect(field).toHaveValue("/home/user/projects/shop");
    await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
    await walk("repository-picked", dialog);
    await field.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toBeVisible();
    await walk("project-in-the-tree", leftTo(300));
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    await expect(
      page.getByRole("region", { name: "Files" }).getByRole("treeitem").first(),
    ).toBeVisible();
    await walk("worktree-selected");
    await page.getByTitle("New terminal or file").click();
    await expect(page.getByRole("menuitem", { name: "Terminal" })).toBeVisible();
    await walk("new-tab-menu", centreTo(200));
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect.poll(() => screen(page, 1)).toContain("mock$");
    await walk("terminal-open", centreTo(200));
    await run(page, 1, "claude");
    await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
    await walk("agent-detected", leftTo(320));
  },
);

flow(
  "first-run-permissions",
  "macOS keeps Hive from notifying and from Screen Recording: Settings says so",
  "/?mock=denied",
  async (page, walk) => {
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toBeVisible();
    await walk("no-sign-in-the-window");
    await page.keyboard.press(`${mod}+Comma`);
    const dialog = page.getByRole("dialog", { name: "Settings" });
    await dialog.getByRole("button", { name: "Notifications", exact: true }).click();
    await expect(dialog.getByRole("note")).toContainText("turned off in System Settings");
    await walk("notifications-off", dialog.getByRole("note"), 90);
    await dialog.getByRole("button", { name: "Terminal", exact: true }).click();
    const permissions = dialog.getByRole("heading", { name: "macOS permissions" });
    await permissions.scrollIntoViewIfNeeded();
    await expect(permissions).toBeVisible();
    await walk("screen-recording-denied", permissions, 110);
  },
);

flow(
  "first-run-translocated",
  "Hive opened where it was downloaded: move it to Applications",
  "/",
  async (page, walk) => {
    await page.evaluate(async () => {
      const url = "/src/reduce.ts";
      const { apply } = await import(/* @vite-ignore */ url);
      apply({ type: "translocated", notice: true });
    });
    const dialog = page.getByRole("dialog", { name: "Move Hive to Applications" });
    await expect(dialog).toBeVisible();
    await walk("move-to-applications", dialog);
    await dialog.getByRole("button", { name: "OK" }).click();
    await expect(dialog).toHaveCount(0);
  },
);

// 2. Add a project, and remove it.

flow(
  "add-project",
  "add a project: browse, a refusal, the project in the tree",
  "/",
  async (page, walk) => {
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toBeVisible();
    await walk("start", leftTo(300));
    await page.getByTitle(keyLabel("Add project (Ctrl+Shift+O)")).click();
    const dialog = page.getByRole("dialog", { name: "Add project" });
    const field = dialog.getByLabel("Folder", { exact: true });
    await expect(field).toHaveValue("/home/user/");
    await expect(
      dialog.getByRole("list", { name: "Folders" }).getByText("projects", { exact: true }),
    ).toBeVisible();
    await walk("dialog", dialog);
    await field.fill("/home/user/nowhere");
    await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
    await field.press("Enter");
    await expect(dialog.getByRole("alert")).toContainText("cannot open /home/user/nowhere");
    await walk("refused", dialog);
    await field.fill("/home/user/dotfiles");
    await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
    await walk("folder-typed", dialog);
    await field.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(tree(page).getByRole("button", { name: "dotfiles", exact: true })).toBeVisible();
    await walk("added", leftTo(320));
  },
);

flow(
  "new-project",
  "a new project made from Hive: a new folder, git and claude in it",
  "/",
  async (page, walk) => {
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toBeVisible();
    await page.keyboard.press(`${mod}+Shift+O`);
    const dialog = page.getByRole("dialog", { name: "Add project" });
    await dialog.getByRole("button", { name: "New project" }).click();
    const parent = dialog.getByLabel("Parent folder");
    await expect(parent).toHaveValue("/home/user/");
    await walk("new-project-tab", dialog);
    await dialog.getByRole("button", { name: "New folder" }).click();
    const folderName = dialog.getByLabel("New folder name");
    await expect(folderName).toBeFocused();
    await folderName.fill("clients");
    await walk("new-folder-named", dialog);
    await folderName.press("Enter");
    await expect(parent).toHaveValue("/home/user/clients/");
    const name = dialog.getByLabel("Name", { exact: true });
    await name.fill("acme");
    await expect(dialog.getByRole("button", { name: "Create project" })).toBeEnabled();
    await walk("named", dialog);
    await dialog.getByRole("button", { name: "Create project" }).click();
    await expect(dialog).toHaveCount(0);
    await expect(tree(page).locator(".tree-row.project", { hasText: /^acme/ })).toBeVisible();
    await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
    await expect.poll(() => screen(page, 1)).toMatch(/mock\$$/);
    await walk("created-with-claude", leftTo(340));
  },
);

flow(
  "remove-project",
  "remove a project: its menu, the question, a refusal while it has terminals",
  "/",
  async (page, walk) => {
    const api = tree(page).getByRole("button", { name: "api", exact: true });
    await expect(api).toBeVisible();
    // A terminal in the project: the first removal is refused.
    await tree(page).getByRole("button", { name: "refactor-auth" }).click();
    await newTerminal(page, 1);
    await api.click({ button: "right" });
    const remove = page.getByRole("menuitem", { name: "Remove project…" });
    await expect(remove).toBeVisible();
    await walk("project-menu", [leftTo(240), menu(page)]);
    await remove.click();
    const confirm = page.getByRole("dialog", { name: "Remove project?" });
    await expect(confirm).toBeVisible();
    await walk("asked", confirm);
    await confirm.getByRole("button", { name: "Remove" }).click();
    const refused = toasts(page).locator(".toast", { hasText: "close its terminals first" });
    await expect(refused).toBeVisible();
    await walk("refused-terminals-open", refused);
    await refused.getByRole("button", { name: "Dismiss" }).click();
    await page.getByRole("button", { name: "Close terminal refactor-auth" }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(0);
    await api.click({ button: "right" });
    await remove.click();
    await confirm.getByRole("button", { name: "Remove" }).click();
    await expect(api).toHaveCount(0);
    await walk("removed", leftTo(300));
  },
);

// 3. Create a worktree, rename it, delete it.

flow(
  "worktree",
  "a worktree created with its agent, renamed, then deleted while in use",
  "/",
  async (page, walk) => {
    const shop = tree(page).getByRole("button", { name: "shop", exact: true });
    await shop.click({ button: "right" });
    const item = page.getByRole("menuitem", { name: /^New worktree…/ });
    await expect(item).toBeVisible();
    await walk("project-menu", [leftTo(200), menu(page)]);
    await item.click();
    const dialog = page.getByRole("dialog", { name: "New worktree" });
    const name = dialog.getByLabel("Worktree name");
    await expect(name).toBeFocused();
    await expect(dialog.getByRole("option", { name: "main default" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await walk("dialog", dialog);
    await name.fill("Fix Cart");
    await expect(dialog.getByRole("alert")).toContainText('invalid worktree name "Fix Cart"');
    await walk("name-refused", dialog);
    await name.fill("fix-cart");
    await expect(dialog.getByRole("alert")).toHaveCount(0);
    const filter = dialog.getByLabel("Base branch");
    await filter.fill("release");
    await expect(dialog.locator(".branch-name")).toHaveText(["origin/release/2.4"]);
    await filter.press("ArrowDown");
    await expect(dialog.locator(".fact")).toContainText("(from origin/release/2.4)");
    await walk("named-and-based", dialog);
    await name.press("Enter");
    await expect(dialog).toHaveCount(0);
    const created = tree(page).getByRole("button", { name: "fix-cart", exact: true });
    await expect(created).toHaveAttribute("aria-current", "true");
    await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
    await expect.poll(() => screen(page, 1)).toMatch(/mock\$$/);
    await walk("created-with-claude", leftTo(340));

    // Rename: refused while its terminal stands in it, done once that is closed.
    await created.click({ button: "right" });
    const rename = page.getByRole("menuitem", { name: "Rename…" });
    await expect(rename).toBeVisible();
    await walk("worktree-menu", [leftTo(200), menu(page)]);
    await rename.click();
    const renaming = page.getByRole("dialog", { name: "Rename worktree" });
    await renaming.getByLabel("Name").fill("fix-cart-total");
    await expect(renaming.getByRole("button", { name: "Rename" })).toBeEnabled();
    await walk("rename-dialog", renaming);
    await renaming.getByRole("button", { name: "Rename" }).click();
    await expect(renaming.getByRole("alert")).toBeVisible();
    await walk("rename-refused-in-use", renaming);
    await page.keyboard.press("Escape");
    await expect(renaming).toHaveCount(0);
    await page.getByRole("button", { name: /^Close terminal/ }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(0);
    await created.click({ button: "right" });
    await rename.click();
    await renaming.getByLabel("Name").fill("fix-cart-total");
    await renaming.getByRole("button", { name: "Rename" }).click();
    await expect(renaming).toHaveCount(0);
    const renamed = tree(page).getByRole("button", { name: "fix-cart-total", exact: true });
    await expect(renamed).toBeVisible();
    await walk("renamed", leftTo(300));

    // Delete: asked, refused while a terminal stands in it, then "Delete anyway".
    await renamed.click();
    await newTerminal(page, 2);
    await renamed.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Delete…" }).click();
    const deleting = page.getByRole("dialog", { name: "Delete worktree" });
    await expect(deleting.getByRole("button", { name: "Cancel" })).toBeFocused();
    await walk("delete-asked", deleting);
    await deleting.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(deleting.getByRole("alert")).toBeVisible();
    await expect(deleting.getByRole("button", { name: "Delete anyway" })).toBeVisible();
    await walk("delete-refused-in-use", deleting);
    await deleting.getByRole("button", { name: "Delete anyway" }).click();
    await expect(deleting).toHaveCount(0);
    await expect(renamed).toHaveCount(0);
    await walk("deleted-its-tab-stays", leftTo(300));
  },
);

// 4. Follow an agent and answer it.

/** A terminal in `worktree` running the fake `claude`, set working by a prompt. */
async function agentIn(page: Page, worktree: string, id: number, prompt: string) {
  await tree(page).getByRole("button", { name: worktree, exact: true }).first().click();
  await newTerminal(page, id);
  await run(page, id, "claude");
  await run(page, id, prompt);
}

flow(
  "follow-agent",
  "follow an agent: it asks, the bell and F8 lead to it, it is answered and finishes",
  "/",
  async (page, walk) => {
    const agents = tree(page).locator(".tree-row.agent");
    await agentIn(page, "fix-login", 1, "fix the login redirect");
    await agentIn(page, "feat-checkout", 2, "add the shipping step");
    await expect(agents).toHaveCount(2);
    await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(2);
    // The user works elsewhere: a third terminal, in the project's main worktree.
    await tree(page).getByRole("button", { name: "main", exact: true }).first().click();
    await newTerminal(page, 3);
    await walk("two-agents-working");

    // fix-login's agent asks for a permission (the mock's `state`, typed in its terminal; the
    // tab bar holds the selected worktree's tabs only, so the agent's row leads to it).
    const main = tree(page).getByRole("button", { name: "main", exact: true }).first();
    const fixLogin = tabs(page).getByRole("tab", { name: /fix-login/ });
    await agents.first().getByRole("button", { name: "Claude" }).click();
    await expect(fixLogin).toHaveAttribute("aria-selected", "true");
    await page.locator(".terminal-pane:visible .xterm").click();
    await run(page, 1, "state waiting_permission");
    await main.click();
    await expect(tabs(page).getByRole("tab", { name: /main$/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    const bell = page.locator(".pending-bell");
    await expect(bell).toHaveAccessibleName("1 pending: notifications");
    await walk("an-agent-asks", across(320));
    await bell.click();
    const inbox = page.getByRole("menu", { name: "Notifications" });
    await expect(inbox.getByRole("menuitem").first()).toBeVisible();
    await walk("inbox-open", [bellEnd, menu(page)]);
    await page.keyboard.press("Escape");
    await expect(inbox).toHaveCount(0);
    // It was seen in the inbox: the count is gone, F8 still goes to it.
    await walk("inbox-closed-count-gone", bellEnd);
    await page.keyboard.press("F8");
    await expect(fixLogin).toHaveAttribute("aria-selected", "true");
    await walk("f8-shows-its-terminal", leftTo(320));
    await page.locator(".terminal-pane:visible .xterm").click();
    await run(page, 1, "yes");
    await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(2);
    await walk("answered-working-again", leftTo(320));

    // It finishes while the user is elsewhere: "waiting for you", and a notification.
    await run(page, 1, "state waiting_you");
    await main.click();
    await expect(tabs(page).getByRole("tab", { name: /main$/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await expect(tree(page).getByRole("img", { name: /^waiting for you/ })).toHaveCount(1);
    await walk("it-finished", across(320));
    // A click on the system notification (the mock's `notification-click`) goes to the agent.
    await page.locator(".terminal-pane:visible .xterm").click();
    await run(page, 3, "notification-click");
    await expect(fixLogin).toHaveAttribute("aria-selected", "true");
    await walk("notification-clicked", leftTo(320));
  },
);

flow(
  "follow-states",
  "agents in every state: the pending ones walked with F8 and from the bell",
  "/?mock=states",
  async (page, walk) => {
    const chip = page.getByRole("button", { name: "3 pending: notifications" });
    await expect(chip).toBeVisible();
    await expect(tree(page).locator(".tree-row.agent, .subagent-line")).toHaveCount(12);
    await walk("every-state");
    const selected = tree(page).locator(".tree-row.agent[data-selected=true] .state-label");
    await page.keyboard.press("F8");
    await expect(selected).toHaveText("waiting for permission");
    await walk("f8-first-pending", leftTo(680));
    await page.keyboard.press("F8");
    await expect(selected).toHaveText("error");
    await walk(
      "f8-next-pending",
      selected.locator("xpath=ancestor::*[contains(@class, 'tree-row')][1]"),
      70,
    );
    await chip.click();
    await expect(page.getByRole("menuitem").nth(2)).toBeVisible();
    await walk("inbox-lists-them", [bellEnd, menu(page)]);
    await page.getByRole("menuitem").nth(2).click();
    await expect(selected).toHaveText("waiting for you");
    await walk(
      "inbox-item-goes-to-it",
      selected.locator("xpath=ancestor::*[contains(@class, 'tree-row')][1]"),
      70,
    );
    await tree(page).getByRole("button", { name: "Collapse shop" }).click();
    await expect(
      tree(page).locator(".tree-row.project").first().locator(".state-icon"),
    ).toBeVisible();
    await walk("collapsed-project-shows-most-urgent", leftTo(300));
  },
);

// 5. Open and edit a file.

flow(
  "edit-file",
  "a file opened from Files, edited, saved; then an agent writes under unsaved edits",
  "/",
  async (page, walk) => {
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    const files = page.getByRole("region", { name: "Files" });
    const readme = files.getByRole("treeitem", { name: "README.md" });
    await expect(readme).toBeVisible();
    await walk("files-of-the-worktree");
    await readme.click();
    const file = page.getByRole("region", { name: "README.md" });
    await expect(file.locator(".cm-content")).toContainText("export const value = 1;");
    await walk("file-open", centreTo(320));
    await file.locator(".cm-line").first().click();
    await page.keyboard.press(`${mod}+Home`);
    await page.keyboard.type("// edited\n");
    const unsaved = page.getByRole("button", { name: "Close file README.md (unsaved changes)" });
    await expect(unsaved).toBeVisible();
    await walk("edited-unsaved", centreTo(320));
    await page.keyboard.press(`${mod}+s`);
    await expect(unsaved).toBeHidden();
    await expect(file.getByRole("button", { name: "Save" })).toBeDisabled();
    await walk("saved", centreTo(320));

    // An agent (the mock's `write`, typed in a terminal) writes the file under new edits.
    await file.locator(".cm-line").first().click();
    await page.keyboard.press("End");
    await page.keyboard.type(" and mine");
    await newTerminal(page, 1);
    await run(page, 1, "write README.md the agent's text");
    await tabs(page)
      .getByRole("tab", { name: /^README\.md/ })
      .click();
    const banner = file.getByRole("alert");
    await expect(banner).toContainText("Changed on disk.");
    await walk("changed-on-disk", centreTo(320));
    await banner.getByRole("button", { name: "View diff" }).click();
    await expect(file.locator(".cm-deletedChunk")).toContainText("the agent's text");
    await walk("mine-against-the-disk", centreTo(400));
    await banner.getByRole("button", { name: "Keep mine" }).click();
    await expect(banner).toBeHidden();
    await walk("kept-mine", centreTo(320));
    // Closing the tab with unsaved edits asks first.
    await unsaved.click();
    const asked = page.getByRole("dialog", { name: "Discard changes?" });
    await expect(asked.getByRole("button", { name: "Cancel" })).toBeFocused();
    await walk("close-asks", asked);
    await asked.getByRole("button", { name: "Discard" }).click();
    await expect(file).toBeHidden();
    await walk("discarded", leftTo(300));
  },
);

// 6. Review an agent's work and push it.

flow(
  "review",
  "an agent's changes reviewed, commented, committed, pushed and sent as a pull request",
  "/",
  async (page, walk) => {
    await agentIn(page, "feat-checkout", 1, "add the shipping step");
    // The program in the terminal asks for bracketed paste, as Claude Code does.
    await page.evaluate(async () => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      terminal(1).write("\x1b[?2004h");
    });
    await run(page, 1, "state waiting_you");
    await expect(tree(page).getByRole("img", { name: /^waiting for you/ })).toHaveCount(1);
    await walk("agent-finished");

    const panel = side(page);
    await view(page, "Diff");
    const files = panel.getByRole("tree", { name: "Files" });
    const seen = panel.locator(".files-seen-count");
    await expect(seen).toHaveText("0 of 2 seen");
    await walk("changes-listed", rightTo(460));
    await unfold(files, "src", "checkout");
    await files.getByRole("treeitem", { name: /CheckoutSummary\.tsx/ }).click();
    const diff = page.getByRole("region", { name: "src/checkout/CheckoutSummary.tsx" });
    await expect(diff.locator(".cm-changedLine").first()).toBeVisible();
    await expect(diff.locator(".cm-line span").first()).toBeVisible();
    await walk("file-diff", workTo(480));
    await diff.getByRole("checkbox", { name: "Seen" }).check();
    await expect(seen).toHaveText("1 of 2 seen");
    await walk("marked-seen", workTo(200));

    // A comment on an added line: selected, ⇧⌘M, typed, Enter.
    const added = diff.locator(".cm-changedLine");
    await added.first().click();
    await page.keyboard.press(`Shift+${mod === "Meta" ? "Meta+ArrowLeft" : "Home"}`);
    await page.keyboard.press(`${mod}+Shift+M`);
    const input = diff.getByRole("textbox", { name: /^Lines? \d+/ });
    await expect(input).toBeFocused();
    await page.keyboard.type("keep the total in cents");
    await walk("comment-being-written", centreTo(160));
    await page.keyboard.press("Enter");
    await expect(input).toBeHidden();
    await expect(diff.locator(".cm-line.cm-commented").first()).toBeVisible();
    await walk("comment-kept", centreTo(200));
    await view(page, "Comments");
    const open = panel.getByRole("region", { name: "Open" });
    await expect(open.locator(".comment-body")).toHaveText(["keep the total in cents"]);
    await walk("comments-listed", rightTo(360));
    await panel.getByRole("button", { name: "Paste all open (1)" }).click();
    await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
    await expect.poll(() => screen(page, 1)).toContain("keep the total in cents");
    await walk("sent-to-the-agent", centreTo(300));

    // Stage, commit (asked first), push (asked first).
    await view(page, "Diff");
    const box = panel.getByRole("region", { name: "Commit" });
    await files.getByRole("checkbox", { name: "Stage src/checkout/CheckoutSummary.tsx" }).click();
    await files.getByRole("checkbox", { name: "Stage src/checkout/shipping.ts" }).click();
    await expect(box).toContainText("2 of 2 staged");
    await box.getByLabel("Commit message").fill("Add the shipping step");
    await walk("staged-with-a-message", rightTo(460));
    await box.getByRole("button", { name: "Commit" }).click();
    const confirm = page.getByRole("dialog", { name: "Commit?" });
    await expect(confirm).toContainText("Commit 2 staged files");
    await walk("commit-asked", confirm);
    await confirm.getByRole("button", { name: "Commit" }).click();
    await expect(toasts(page)).toContainText("Committed");
    await walk("committed", toast(page));
    await dismiss(page);
    await box.getByRole("button", { name: "Push…" }).click();
    const push = page.getByRole("dialog", { name: "Push" });
    await expect(push).toContainText("Push worktree-feat-checkout to");
    await walk("push-asked", push);
    await push.getByRole("button", { name: "Push" }).click();
    await expect(push).toHaveCount(0);
    await expect(toasts(page)).toContainText("Pushed worktree-feat-checkout");
    await walk("pushed", toast(page));
    await dismiss(page);

    // The pull request, and its checks.
    await view(page, "PRs");
    const pulls = page.getByRole("region", { name: "PRs" });
    const create = pulls.getByRole("button", { name: /^Create pull request from/ });
    await expect(create).toBeVisible();
    await walk("pull-requests", rightTo(600));
    await create.click();
    const dialog = page.getByRole("dialog", { name: "Create pull request" });
    await dialog.getByLabel("Title").fill("Add the shipping step");
    await dialog.getByLabel("Description").fill("Shipping is chosen before the summary.");
    await walk("pull-request-written", dialog);
    await dialog.getByRole("button", { name: "Create", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    const listed = pulls.getByRole("button", { name: /Add the shipping step/ });
    await expect(listed).toBeVisible();
    await walk("pull-request-listed", rightTo(866));
    await dismiss(page);
    await listed.click();
    await expect(pulls.locator(".pull-heading")).toContainText("Add the shipping step");
    await walk("pull-request-details", rightTo(842));
    await view(page, "Actions");
    const actions = page.getByRole("region", { name: "Actions" });
    await expect(actions.locator(".run").first()).toBeVisible();
    await walk("its-runs", rightTo(600));
  },
);

// 7. Work on a remote host.

flow(
  "remote",
  "a remote host: added in Settings, its space shown, a terminal there, the link dropping",
  "/?mock=remote",
  async (page, walk) => {
    const item = page.locator(".hosts-item");
    await expect(item).toHaveText("1 host");
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toBeVisible();
    await walk("one-host-linked");

    // A host is added by its ssh alias in Settings → Hosts; one that cannot be reached says why.
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Hosts", exact: true }).click();
    await expect(settings.getByText("connected", { exact: true })).toBeVisible();
    await walk("settings-hosts", await slice(settings, 330));
    await settings.getByLabel("Host alias").fill("lab");
    await settings.getByRole("button", { name: "Add host" }).click();
    await expect(
      settings.getByText(/disconnected: ssh: Could not resolve hostname lab/),
    ).toBeVisible();
    await expect(item).toHaveText("1 of 2 hosts down");
    await walk("host-added-unreachable", await slice(settings, 330));
    await settings.getByRole("button", { name: "Remove lab" }).click();
    await expect(item).toHaveText("1 host");
    await page.keyboard.press("Escape");
    await expect(settings).toBeHidden();

    // Its spaces are in the switcher, as "Space · host".
    const space = page.getByRole("combobox", { name: "Space" });
    await space.click();
    await expect(
      page.getByRole("option", { name: "Default · gpu-box", exact: true }),
    ).toBeVisible();
    await walk("switcher-lists-the-host", [spaceEnd, options(page)]);
    await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
    await expect(space).toHaveText("Default · gpu-box");
    const models = tree(page).getByRole("button", { name: "models", exact: true });
    await expect(models).toBeVisible();
    await walk("the-hosts-projects", leftTo(300));
    await tree(page).getByRole("button", { name: "main", exact: true }).first().click();
    await newTerminal(page, 1);
    await run(page, 1, "echo up");
    await walk("a-terminal-there", leftTo(300));

    // The link drops: the terminal is dimmed and takes no input; the hosts' popover reconnects.
    await page.keyboard.type("drop-link");
    await page.keyboard.press("Enter");
    const overlay = page.locator(".host-overlay").filter({ hasText: "Reconnecting to gpu-box…" });
    await expect(overlay.first()).toBeVisible();
    await expect(item).toHaveText("1 host down");
    await walk("link-dropped", leftTo(900));
    await item.click();
    const popover = page.getByRole("dialog", { name: "Hosts" });
    await expect(popover).toContainText("reconnecting since");
    await walk("hosts-popover", popover, 40);
    await popover.getByRole("button", { name: "Reconnect gpu-box" }).click();
    await expect(item).toHaveText("1 host");
    await expect(page.locator(".host-overlay")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(popover).toHaveCount(0);
    await walk("linked-again", leftTo(300));
  },
  { hosts: "1 host" },
);

flow(
  "remote-join",
  "a teammate's Hive joined from Settings; one that refuses says so",
  "/?mock=remote",
  async (page, walk) => {
    await expect(page.locator(".hosts-item")).toHaveText("1 host");
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Hosts", exact: true }).click();
    const join = async (owner: string) => {
      await settings.getByLabel("Your alias of their host").fill("gpu-box");
      await settings.getByLabel("Their login name").fill(owner);
    };
    await join("alice");
    await settings.getByLabel("Their login name").scrollIntoViewIfNeeded();
    await walk("join-form-filled", await slice(settings, 420));
    await settings.getByRole("button", { name: "Join", exact: true }).click();
    await expect(settings.locator(".host-row", { hasText: "alice@gpu-box" })).toContainText(
      "connected",
    );
    await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
    await walk("joined", settings.locator(".host-row", { hasText: "alice@gpu-box" }), 60);
    await join("carol");
    await settings.getByRole("button", { name: "Join", exact: true }).click();
    const carol = settings.locator(".host-row", { hasText: "carol@gpu-box" });
    await expect(carol).toContainText("carol's Hive on gpu-box refused you");
    await carol.scrollIntoViewIfNeeded();
    await walk("refused", carol, 60);
  },
  { hosts: "1 host" },
);

for (const role of ["viewer", "collaborator"] as const) {
  flow(
    `guest-${role}`,
    `on a teammate's Hive as a ${role}`,
    `/?mock=guest${role === "collaborator" ? "&role=collaborator" : ""}`,
    async (page, walk) => {
      await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
      await walk("joined");
      await page.getByRole("combobox", { name: "Space" }).click();
      const hers = page.getByRole("option", { name: "Default · alice@gpu-box", exact: true });
      await expect(hers).toBeVisible();
      await walk("switcher", [spaceEnd, options(page)]);
      await hers.click();
      await expect(tree(page).getByRole("button", { name: "web", exact: true })).toBeVisible();
      const label = role === "viewer" ? "Viewer" : "Collaborator";
      await expect(
        page.getByRole("contentinfo").getByText(`Dev · ${label} on alice's Hive`),
      ).toBeVisible();
      await walk("her-space", role === "viewer" ? null : foot);
      const redesign = tree(page).getByRole("button", { name: "redesign", exact: true });
      await redesign.click({ button: "right" });
      await expect(page.getByRole("menuitem", { name: "Copy path" })).toBeVisible();
      await walk("what-the-role-may-do", [leftTo(160), menu(page)]);
      if (role === "viewer") {
        await page.keyboard.press("Escape");
        // A request her Hive refuses (sent as an app menu would): a toast says so.
        await page.evaluate(async () => {
          const url = "/src/transport/index.ts";
          const { transport } = await import(/* @vite-ignore */ url);
          await transport.listScripts("/home/alice/web");
        });
        await expect(page.locator(".toast-text", { hasText: "list scripts" })).toBeVisible();
        await walk("refused-by-her-hive", toast(page));
        await dismiss(page);
        // Her comment names this user: the bell counts it, and its item goes to the line.
        await view(page, "Comments");
        const bell = page.locator(".pending-bell");
        await expect(bell).toHaveAttribute("aria-label", "1 pending: notifications");
        await bell.click();
        const mention = page.getByRole("menuitem", { name: /alice mentioned you in README\.md:1/ });
        await expect(mention).toBeVisible();
        await walk("mentioned-in-a-comment", across(320));
        await mention.click();
        await expect(page.getByRole("region", { name: "README.md" })).toBeVisible();
        await walk("the-comments-line", workTo(400));
        return;
      }
      await page.getByRole("menuitem", { name: "New terminal here" }).click();
      await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
      await walk("a-terminal-on-her-hive", leftTo(300));
      // Her Hive drops this app past one of its caps: a toast says why while it reconnects.
      await page.keyboard.type("limit-link");
      await page.keyboard.press("Enter");
      await expect(page.locator(".toast-text", { hasText: "dropped this app" })).toBeVisible();
      await expect(page.locator(".hosts-item")).toHaveText("1 of 2 hosts down");
      await walk("dropped-past-a-cap");
      await page.locator(".hosts-item").click();
      const row = page.locator(".hosts-popover-row", { hasText: "alice@gpu-box" });
      await expect(row).toContainText("dropped, reconnecting since");
      await walk("hosts-popover", page.getByRole("dialog", { name: "Hosts" }), 40);
      await row.getByRole("button", { name: "Reconnect alice@gpu-box" }).click();
      await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
      await page.keyboard.press("Escape");
      await dismiss(page);
      await walk("linked-again", leftTo(300));
    },
    { hosts: "2 hosts" },
  );
}

flow(
  "shared-terminal",
  "a shared terminal watched, asked for, driven and handed over",
  "/?mock=shared",
  async (page, walk) => {
    const row = tree(page)
      .getByRole("button", { name: /^Terminal \d+ alice$/ })
      .first();
    await expect(row).toBeVisible();
    await walk("shared-terminals-in-the-tree");
    await row.click();
    const pane = page.locator(".terminal-pane:not([hidden])");
    await expect(page.getByRole("region", { name: "Alice's terminal, read-only" })).toBeVisible();
    await expect(pane.locator(".watched-label")).toHaveText("120×40 · Alice");
    await walk("watched-read-only", centreTo(300));
    await pane.click();
    await page.keyboard.type("x");
    const note = pane.getByRole("status", { name: "Who drives" });
    await expect(note).toContainText("Alice is driving");
    await walk("a-key-says-who-drives", [centreTo(140), note]);
    await note.getByRole("button", { name: "Ask to drive" }).click();
    await expect(note).toContainText("You are driving");
    await walk("handed-over-driving", [centreTo(140), note]);
    await pane.click();
    await page.keyboard.type("echo mine");
    const ask = pane.getByRole("status", { name: "Asked to drive" });
    await expect(ask).toContainText("Bob asks to drive");
    await walk("someone-asks-to-drive", [centreTo(140), ask]);
    await ask.getByRole("button", { name: "Hand over" }).click();
    await expect(page.getByRole("tab", { name: /bob is typing/ })).toBeVisible();
    await walk("handed-to-them", centreTo(140));
  },
);

// 8. Recover from an error.

flow(
  "recover-disconnected",
  "the service's connection lost: the block, and Reconnect",
  "/?mock=disconnected",
  async (page, walk) => {
    const block = page.getByRole("alertdialog");
    await expect(block).toContainText("mock: the hive bridge exited");
    await expect(block.getByRole("button", { name: "Reconnect" })).toBeFocused();
    await walk("connection-lost");
    await block.getByRole("button", { name: "Reconnect" }).click();
    // The mock keeps failing the same way: the block comes back.
    await expect(block).toContainText("mock: the hive bridge exited");
    await walk("reconnect-failed-again", block);
  },
  { connected: false },
);

flow(
  "recover-mismatch",
  "the app and the service at different versions: the block and its fixes",
  "/?mock=mismatch",
  async (page, walk) => {
    const block = page.getByRole("alertdialog");
    await expect(block).toContainText("The app and the Hive service versions differ");
    await walk("version-mismatch");
  },
  { connected: false },
);

flow(
  "recover-update",
  "an update offered in the title bar: asked while an agent runs, and an install that fails",
  "/?mock=update",
  async (page, walk) => {
    const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
    await expect(update).toBeVisible();
    await walk("update-offered", across(120));
    await agentIn(page, "fix-login", 1, "fix the login redirect");
    await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(1);
    await update.click();
    const dialog = page.getByRole("dialog", { name: "Update Hive?" });
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await walk("asked-while-an-agent-runs", dialog);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    // The fake app side always installs: a failure is put as its message would.
    await page.evaluate(async () => {
      const url = "/src/reduce.ts";
      const { apply } = await import(/* @vite-ignore */ url);
      apply({ type: "update_failed", error: "signature mismatch" });
    });
    await expect(toasts(page)).toContainText("Update failed: signature mismatch");
    await expect(update).toBeEnabled();
    await walk("install-failed", toast(page));
  },
);

flow(
  "recover-terminal",
  "a terminal whose shell exited, and a worktree removed under its open tab",
  "/",
  async (page, walk) => {
    const fixLogin = tree(page).getByRole("button", { name: "fix-login" });
    await fixLogin.click();
    await newTerminal(page, 1);
    await page.keyboard.type("exit");
    await page.keyboard.press("Enter");
    const tab = tabs(page).getByRole("tab", { name: /fix-login/ });
    await expect(tab.locator("xpath=..")).toContainText("exited");
    await walk("shell-exited", centreTo(200));
    await tab.click({ button: "right" });
    await expect(page.getByRole("menu")).toBeVisible();
    await walk("its-tab-menu", [centreTo(60), menu(page)]);
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: /^Close terminal/ }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(0);
    await walk("closed-no-terminal", centreTo(842));
    await page
      .getByRole("region", { name: "Terminals" })
      .getByRole("button", { name: "New terminal", exact: true })
      .click();
    await expect.poll(() => screen(page, 2)).toContain("mock$");
    await walk("a-new-terminal", centreTo(200));
    // The worktree is removed outside Hive (the mock's `worktree-remove`): its tab stays.
    await page.keyboard.type("worktree-remove fix-login");
    await page.keyboard.press("Enter");
    await expect(fixLogin).toHaveCount(0);
    await expect(tabs(page).getByRole("tab")).toHaveCount(1);
    await walk("worktree-removed-tab-stays", leftTo(300));
  },
);

flow("quit", "quitting while an agent works: asked first", "/", async (page, walk) => {
  await agentIn(page, "fix-login", 1, "fix the login redirect");
  await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(1);
  // ⌘Q, or the window's close button (the native one on macOS): the app's close request.
  await page.evaluate(async () => {
    const url = "/src/window.ts";
    const { windowAction } = await import(/* @vite-ignore */ url);
    windowAction("close");
  });
  const dialog = page.getByRole("dialog", { name: "Close Hive?" });
  await expect(dialog).toContainText("1 agent is running.");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await walk("close-asked", dialog);
});

flow(
  "uninstall",
  "uninstalling Hive from the app menu: what goes, what may stay",
  "/",
  async (page, walk) => {
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    await newTerminal(page, 1);
    // The app menu's "Uninstall Hive…" (the mock's `menu uninstall`).
    await page.keyboard.type("menu uninstall");
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog", { name: "Uninstall Hive?" });
    await expect(dialog).toContainText("1 terminal is open");
    await walk("what-goes", dialog);
    await dialog.getByRole("checkbox", { name: /Also remove the Claude account/ }).check();
    await expect(
      dialog.getByRole("region", { name: "Claude account folders Hive made" }),
    ).toBeVisible();
    await walk(
      "accounts-too",
      [
        dialog.getByRole("region", { name: "Claude account folders Hive made" }),
        dialog.getByRole("checkbox", { name: /Also remove the Claude account/ }),
      ],
      40,
    );
    await dialog.getByRole("checkbox", { name: "Keep my settings, spaces and accounts" }).check();
    await expect(dialog).toContainText("run /logout in claude first");
    await walk("keeping-the-data", dialog);
  },
);

// 9. Switch space and account.

flow(
  "spaces",
  "a new space with its own Claude account: the tree, the status bar and the usage follow",
  "/",
  async (page, walk) => {
    const bar = page.locator(".statusbar");
    const space = page.getByRole("combobox", { name: "Space" });
    await expect(bar.getByRole("button", { name: /^Session 42%/ })).toBeVisible();
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    await newTerminal(page, 1);
    await space.click();
    const fresh = page.getByRole("option", { name: "New space…" });
    await expect(fresh).toBeVisible();
    await walk("switcher", [spaceEnd, options(page)]);
    await fresh.click();
    const dialog = page.getByRole("dialog", { name: "New space" });
    await dialog.getByLabel("Name", { exact: true }).fill("Work");
    await dialog.getByLabel("Git email").fill("me@work.example");
    await walk("new-space-dialog", dialog);
    await dialog.getByLabel("Name", { exact: true }).press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(space).toHaveText("Work");
    await expect(tree(page)).toContainText("No projects");
    await walk("new-space-empty");

    // An account besides the default one is made in Settings → Accounts.
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Accounts" }).click();
    await settings.getByRole("button", { name: "New account" }).click();
    await settings.getByLabel("New account name").fill("Work");
    await walk("settings-new-account", await slice(settings, 300));
    await settings.getByRole("button", { name: "Add", exact: true }).click();
    await expect(settings.locator("p[role=status]")).toHaveText("Work is made: log in to it.");
    await walk("account-made-log-in", await slice(settings, 300));
    await page.keyboard.press("Escape");
    await expect(settings).toBeHidden();

    // The status bar names the space's account; its click opens the space's dialog.
    const account = bar.getByRole("button", { name: "Default", exact: true });
    await expect(account).toBeVisible();
    await walk("status-bar-names-the-account", foot);
    await account.click();
    const edit = page.getByRole("dialog", { name: "Edit space" });
    await edit.getByRole("combobox", { name: "Claude account" }).click();
    await expect(page.getByRole("option", { name: "Work" })).toBeVisible();
    await walk("edit-space-account-list", [edit, options(page)]);
    await page.getByRole("option", { name: "Work" }).click();
    await edit.getByRole("button", { name: /^Save/ }).click();
    await expect(edit).toHaveCount(0);
    await expect(bar.getByRole("button", { name: "Work", exact: true })).toBeVisible();
    // Never logged in: its mark says so, and it has no usage to show (34.1).
    await expect(bar.getByRole("button", { name: /^Work is not logged in/ })).toBeVisible();
    await expect(bar.locator(".session-usage")).toHaveCount(0);
    await walk("account-changed-not-logged-in", foot);

    // Back to the first space: its place and its tab as they were left, and its usage.
    await space.click();
    await page.getByRole("option", { name: "Default", exact: true }).click();
    await expect(tabs(page).getByRole("tab", { name: /fix-login/ })).toBeVisible();
    await expect(bar.getByRole("button", { name: /^Session 42%/ })).toBeVisible();
    await walk("back-in-the-first-space", leftTo(300));
    await bar.getByRole("button", { name: /^Session 42%/ }).hover();
    await expect(bar.locator(".usage-tip")).toBeVisible();
    await walk("usage-tooltip", corner, 0, true);
  },
);

// 10. Change a setting.

flow(
  "settings",
  "a setting found by search, the theme changed, a shortcut rebound",
  "/",
  async (page, walk, theme) => {
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    await newTerminal(page, 1);
    await page.keyboard.press(`${mod}+Comma`);
    const dialog = page.getByRole("dialog", { name: "Settings" });
    await expect(dialog.getByLabel("Font size", { exact: true })).toBeVisible();
    await walk("opened-by-shortcut", await slice(dialog, 300));
    const search = dialog.getByLabel("Search settings");
    await search.fill("theme");
    await expect(dialog.getByRole("combobox", { name: "Theme" })).toBeVisible();
    await walk("found-by-search", dialog);
    await dialog.getByRole("combobox", { name: "Theme" }).click();
    // Another theme of the same appearance, so the picture's name still says which it is.
    const other = theme.id === "one-dark" ? "Dusk" : "Dawn";
    await expect(page.getByRole("option", { name: other })).toBeVisible();
    await walk("theme-list", [dialog, options(page)]);
    await page.getByRole("option", { name: other }).click();
    await expect(dialog.getByRole("combobox", { name: "Theme" })).toContainText(other);
    await walk("theme-changed");
    await dialog.getByRole("combobox", { name: "Theme" }).click();
    await page
      .getByRole("option", { name: theme.id === "one-dark" ? "One Dark" : "One Light" })
      .click();
    await pickTheme(page, theme.id);

    // A shortcut: recorded, in conflict with another command's, kept, then reset.
    await search.fill("");
    await dialog.getByRole("button", { name: "Keyboard", exact: true }).click();
    const row = page
      .locator(".keymap-row")
      .filter({ has: page.locator(".keymap-label", { hasText: "Command palette" }) });
    await expect(row.locator("kbd")).toHaveText([keyLabel("Ctrl+Shift+P")]);
    await walk("keyboard-section", await slice(dialog, 320));
    await row.getByRole("button", { name: "Add a shortcut to Command palette" }).click();
    await expect(
      row.getByRole("textbox", { name: "New shortcut for Command palette" }),
    ).toBeFocused();
    await walk("recording-a-shortcut", await slice(dialog, 220));
    await page.keyboard.press(`${mod}+Shift+M`);
    await expect(row.getByRole("status")).toContainText("is also the shortcut of");
    await walk("conflict-asked", await slice(dialog, 240));
    await row.getByRole("button", { name: "Keep both" }).click();
    await expect(row.locator(".field-warning")).toContainText("this one runs");
    await walk("conflict-kept-both-rows-warn", dialog);
    await row.getByRole("button", { name: "Reset Command palette" }).click();
    await expect(row.locator("kbd")).toHaveText([keyLabel("Ctrl+Shift+P")]);
    await walk("reset", await slice(dialog, 220));
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
    await walk("closed-focus-back-in-the-terminal", leftTo(300));
  },
);

// 11. The command palette as the way to anything.

flow(
  "palette",
  "the command palette: a command, a worktree, text in files, a theme, a symbol",
  "/",
  async (page, walk) => {
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toBeVisible();
    const palette = page.getByRole("dialog", { name: "Command palette" });
    const field = palette.getByRole("combobox", { name: /Search commands/ });
    await page.keyboard.press(`${mod}+Shift+P`);
    await expect(field).toBeFocused();
    await walk("opened", palette);
    await page.keyboard.type("add proj");
    await expect(palette.getByRole("option", { name: /Add project/ }).first()).toBeVisible();
    await walk("a-command-typed", palette);
    await field.fill("fix-login");
    await expect(palette.getByRole("group", { name: "Agents and worktrees" })).toBeVisible();
    await walk("a-worktree-typed", palette);
    await page.keyboard.press("Enter");
    await expect(palette).toBeHidden();
    await expect(tree(page).getByRole("button", { name: "fix-login" })).toHaveAttribute(
      "aria-current",
      "true",
    );
    await walk("worktree-selected", leftTo(300));
    await page.keyboard.press(`${mod}+Shift+P`);
    await page.keyboard.type("rememberMe");
    const hit = palette
      .getByRole("group", { name: "Files" })
      .getByRole("option", { name: /src\/auth\/session\.ts:\d+/ })
      .first();
    await expect(hit).toBeVisible();
    await walk("text-in-files", palette);
    await hit.click();
    await expect(tabs(page).getByRole("tab", { name: /session\.ts/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await expect(page.locator(".cm-line span").first()).toBeVisible();
    await walk("file-open-at-the-line", page.locator(".cm-activeLine").first(), 90);
    await page.keyboard.press(`${mod}+Shift+P`);
    await page.keyboard.type("@");
    // Until the project's language server is allowed (in the file's status line), no symbols.
    await expect(palette.locator(".picker-note")).toHaveText("No language server for this file");
    await walk("symbols-need-a-language-server", palette);
    await field.fill("zzzqqqxxx");
    await expect(palette.getByText("No matches")).toBeVisible();
    await walk("no-matches", palette);
    await field.fill("Theme: Select");
    await page.keyboard.press("Enter");
    const themes = page.getByRole("dialog", { name: "Select a theme" });
    await expect(themes.getByRole("option", { name: /Dusk/ }).first()).toBeVisible();
    await walk("themes", themes);
    await page.keyboard.press("Escape");
    await expect(themes).toBeHidden();
    // The worktree picker: ⇧⌘T, a name, Enter, and a terminal is open there.
    await page.keyboard.press(`${mod}+Shift+T`);
    await page.keyboard.type("feat");
    await expect(page.getByRole("dialog")).toContainText("feat-checkout");
    await walk("worktree-picker", page.getByRole("dialog"));
    await page.keyboard.press("Enter");
    await expect.poll(() => screen(page, 1)).toContain("mock$");
    await walk("terminal-opened-there", leftTo(300));
  },
);

// 12. Split and arrange.

flow(
  "arrange",
  "two terminals split side by side, rearranged, a tab pinned, closed",
  "/",
  async (page, walk) => {
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    for (const id of [1, 2, 3]) await newTerminal(page, id);
    const tab = (i: number) => tabs(page).getByRole("tab").nth(i);
    await expect(tabs(page).getByRole("tab")).toHaveCount(3);
    await walk("three-terminals", centreTo(120));
    await tab(0).click();
    await page.keyboard.press(`${mod}+Shift+D`);
    const panes = page.locator(".terminal-pane:visible");
    await expect(panes).toHaveCount(2);
    await walk("split", centreTo(300));
    await tab(0).click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Swap sides" })).toBeVisible();
    await walk("tab-menu", [centreTo(60), menu(page)]);
    await page.getByRole("menuitem", { name: "Swap sides" }).click();
    await walk("sides-swapped", centreTo(300));
    // The third tab dragged onto the right pane takes it; held over it, the pane is marked.
    const over = await page.locator('.terminal-pane[data-pane="right"]:visible').boundingBox();
    const from = await tab(2).boundingBox();
    if (!over || !from) throw new Error("no layout");
    await page.mouse.move(from.x + 10, from.y + 10);
    await page.mouse.down();
    await page.mouse.move(over.x + over.width / 2, over.y + 200, { steps: 8 });
    await walk("dragging-a-tab-over-a-pane", centreTo(842), 0, true);
    await page.mouse.up();
    await expect(page.locator(".pane-drop")).toHaveCount(0);
    await walk("dropped", centreTo(300));
    await tab(0).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Pin tab" }).click();
    await expect(tabs(page).locator(".tab[data-pinned]")).toHaveCount(1);
    await walk("pinned", centreTo(120));
    // Closing a pinned tab (the palette's Close; ⌘W on macOS) leaves it, and says why.
    await tab(0).click();
    await page.keyboard.press(`${mod}+Shift+P`);
    const palette = page.getByRole("dialog", { name: "Command palette" });
    await palette.getByRole("combobox", { name: /Search commands/ }).fill("Close the tab");
    await palette.getByRole("option", { name: /^Close the tab/ }).click();
    await expect(toasts(page)).toContainText("is pinned. Unpin it to close it.");
    await walk("pinned-tab-stays", toast(page));
    await dismiss(page);
    await page.keyboard.press(`${mod}+Shift+D`);
    await expect(panes).toHaveCount(1);
    await walk("split-ended", centreTo(300));
  },
);

// A review in a worktree of its own (27.4), brought back and discarded.

flow(
  "review-worktree",
  "a review made in its own worktree, its commits brought back, then discarded",
  "/",
  async (page, walk) => {
    const main = tree(page).getByRole("button", { name: "main", exact: true }).first();
    await main.click({ button: "right" });
    const item = page.getByRole("menuitem", { name: "Review in a new worktree…" });
    await expect(item).toBeVisible();
    await walk("worktree-menu", [leftTo(160), menu(page)]);
    await item.click();
    const create = page.getByRole("dialog", { name: "Review in a new worktree" });
    await expect(create).toContainText("from the tip of main");
    await walk("asked", create);
    await create.getByRole("button", { name: "Create review" }).click();
    await expect(create).toHaveCount(0);
    const review = tree(page).getByRole("button", { name: /^review-main/ });
    await expect(review).toHaveAttribute("aria-current", "true");
    await walk("review-worktree-made", leftTo(300));
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Bring changes back…" }).click();
    const bring = page.getByRole("dialog", { name: "Bring changes back" });
    await expect(bring.locator(".review-commits li")).toHaveCount(2);
    await walk("bring-back-asked", bring);
    await bring.getByRole("button", { name: "Bring back" }).click();
    await expect(bring).toHaveCount(0);
    await expect(toasts(page)).toContainText("Brought 2 commits back into main");
    await walk("brought-back", toast(page));
    await dismiss(page);
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Discard review…" }).click();
    const discard = page.getByRole("dialog", { name: "Discard review" });
    await expect(discard).toBeVisible();
    await walk("discard-asked", discard);
    await discard.getByRole("button", { name: "Discard", exact: true }).click();
    await expect(discard).toHaveCount(0);
    await expect(review).toHaveCount(0);
    await walk("discarded", leftTo(300));
  },
);

// Start an agent in one click, resume a past session, run a project script.

flow("start-agent", "an agent started from the tree's New chat button", "/", async (page, walk) => {
  const row = tree(page).locator(".tree-row.worktree", { hasText: "feat-checkout" });
  await row.hover();
  const chat = row.getByRole("button", { name: "New chat in feat-checkout" });
  await expect(chat).toBeVisible();
  await walk("row-hovered-new-chat", leftTo(300), 0, true);
  await chat.click();
  await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
  await expect.poll(() => screen(page, 1)).toMatch(/mock\$$/);
  await walk("claude-running", leftTo(300));
});

flow(
  "resume-session",
  "a past session found in Sessions and resumed in a terminal",
  "/",
  async (page, walk) => {
    await tree(page).getByRole("button", { name: "main", exact: true }).first().click();
    await view(page, "Sessions");
    const list = side(page).getByRole("list", { name: "Sessions" });
    await expect(list.locator(".session").first()).toBeVisible();
    await walk("sessions-of-the-worktree", rightTo(400));
    await side(page).getByRole("button", { name: "Actions for Checkout totals" }).click();
    await expect(page.getByRole("menuitem", { name: "Continue in new session" })).toBeVisible();
    await walk("session-menu", [rightTo(200), menu(page)]);
    await page.keyboard.press("Escape");
    await side(page).getByTitle("Resume in its worktree").first().click();
    await expect.poll(() => screen(page, 1)).toContain("claude --resume");
    await walk("resumed-in-a-terminal", leftTo(300));
  },
);

flow("run-script", "a project script run from Scripts, and stopped", "/", async (page, walk) => {
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await view(page, "Scripts");
  const scripts = side(page).getByRole("region", { name: "Scripts" });
  await expect(scripts.locator(".scripts-group h3").first()).toBeVisible();
  await walk("scripts-listed", rightTo(842));
  await scripts.getByTitle("Run in a new terminal: task db:up").click();
  await expect.poll(() => screen(page, 1)).toContain("task db:up");
  const running = scripts.getByRole("region", { name: "Running" });
  await expect(running.locator(".script")).toHaveCount(1);
  await walk("running-in-a-terminal", workTo(420));
  await running.getByTitle("Stop db:up (sends Ctrl+C)").click();
  await expect(running).toHaveCount(0);
  await walk("stopped", rightTo(420));
  // A project without scripts points to Settings.
  await tree(page).getByRole("button", { name: "refactor-auth" }).click();
  await expect(scripts.getByRole("button", { name: "Open Settings" })).toBeVisible();
  await walk("no-scripts-open-settings", rightTo(420));
});
