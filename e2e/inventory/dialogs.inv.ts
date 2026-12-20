import { keyLabel, mod } from "../host";
import { pickTheme } from "../theme";
import { expect, type Locator, type Page, state } from "./shots";

// The design inventory's dialogs (33.1, for 33.7's pass): every dialog but Settings, the command
// palette and the pickers, every context menu, the selects and the toasts, each state reached on
// the mock transport. What the UI offers no path to on the mock is put into the store through the
// dev server's own modules (`hive`), as `e2e/theme.ts` picks a theme.

const AREA = "dialogs";
/** Around a dialog: its shadow and some of the backdrop. */
const AROUND = 28;
/** Around a menu or a list: what it hangs from shows. */
const HANGS = 40;

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const worktree = (page: Page, name: string | RegExp) =>
  tree(page).getByRole("button", { name, exact: typeof name === "string" });
const project = (page: Page, name: string) => tree(page).getByRole("button", { name, exact: true });
const panel = (page: Page) => page.getByRole("complementary", { name: "Side panel" });
const panelTab = (page: Page, name: string) =>
  panel(page).getByRole("tablist", { name: "Panel" }).getByRole("tab", { name });
const toasts = (page: Page) => page.getByRole("status", { name: "Messages" });

/** Runs `run` with the app's own store module (and `arg`), as the app's code would. */
function hive<T>(page: Page, run: string, arg?: T): Promise<void> {
  return page.evaluate(
    async ([run, arg]) => {
      const url = "/src/store.ts";
      const store = await import(/* @vite-ignore */ url);
      new Function("store", "arg", run)(store, arg);
    },
    [run, arg] as const,
  );
}

/** The pointer away from everything, so no row shows a hover the state does not mean. */
const park = (page: Page) => page.mouse.move(720, 890);

/** A new terminal in the selected worktree, its prompt shown. */
async function terminal(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm").last()).toBeVisible();
}

/** Types `line` and Enter in the terminal shown. */
async function typeLine(page: Page, line: string) {
  await page.locator(".terminal-pane:not([hidden]) .xterm").last().click();
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

/** A dialog once it sits where it stays (its first place is set a frame after it opens). */
async function placed(dialog: Locator) {
  await expect(dialog).toBeVisible();
  await expect(dialog).toHaveAttribute("data-placed", "");
  return dialog;
}

/**
 * Moves the keyboard focus to `target` with Tab (Option+Tab: WebKit on a Mac skips buttons
 * otherwise), `back` with Shift, so its focus ring shows as the keyboard gives it.
 */
async function tabTo(page: Page, target: Locator, back = false) {
  for (let i = 0; i < 40; i++) {
    if (await target.evaluate((el) => el === document.activeElement)) return;
    await page.keyboard.press(back ? "Alt+Shift+Tab" : "Alt+Tab");
  }
  await expect(target).toBeFocused();
}

/** `theme` picked once the service's projects are in, for a page `open` could not theme. */
async function themed(page: Page, theme: { id: string }) {
  await expect(tree(page).locator(".tree-row").first()).toBeVisible();
  await pickTheme(page, theme.id);
}

const addProject = async (page: Page) => {
  await page.getByTitle(keyLabel("Add project (Ctrl+Shift+O)")).click();
  const dialog = await placed(page.getByRole("dialog", { name: "Add project" }));
  // The home folder's listing is in: what is typed next is not overtaken by it.
  await expect(dialog.getByLabel("Folder", { exact: true })).not.toHaveValue("");
  return dialog;
};

// ── Add project ──────────────────────────────────────────────────────────────────────────────

state(AREA, "add project: existing folder", "/", async (page, shot) => {
  const dialog = await addProject(page);
  const field = dialog.getByLabel("Folder", { exact: true });
  await expect(field).toHaveValue("/home/user/");
  await expect(dialog.getByRole("list", { name: "Folders" }).getByText("projects")).toBeVisible();
  await park(page);
  await shot("add-project-window");
  await shot("add-project-initial", dialog, AROUND);

  // A folder entered: its repositories marked, "Up a level" on top.
  await dialog
    .getByRole("list", { name: "Folders" })
    .getByText("projects", { exact: true })
    .click();
  await expect(dialog.getByRole("button", { name: "Repository shop" })).toBeVisible();
  await park(page);
  await shot("add-project-folder-entered", dialog, AROUND);

  await dialog.getByRole("button", { name: "Repository shop" }).hover();
  await shot(
    "add-project-folder-row-hover",
    await around(page, dialog.getByRole("list", { name: "Folders" })),
    12,
  );

  // The text after the last separator filters the list; nothing left says so.
  await field.fill("/home/user/projects/zz");
  await expect(dialog.getByText("No folders here")).toBeVisible();
  await park(page);
  await shot(
    "add-project-no-folders",
    await around(
      page,
      dialog.getByLabel("Folder", { exact: true }),
      dialog.getByText("No folders here"),
    ),
    AROUND,
  );

  // A folder that is not there: the service's words in the list.
  await field.fill("/nowhere/at/all");
  await expect(dialog.locator(".folder-empty")).toContainText("cannot open");
  await shot(
    "add-project-cannot-open",
    await around(
      page,
      dialog.getByLabel("Folder", { exact: true }),
      dialog.locator(".folder-empty"),
    ),
    AROUND,
  );

  // Refused by the service on Enter.
  await field.fill("/home/user/nowhere");
  await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
  await field.press("Enter");
  await expect(dialog.getByRole("alert")).toContainText("cannot open /home/user/nowhere");
  await shot(
    "add-project-refused",
    await around(page, dialog.getByLabel("Folder", { exact: true }), dialog.getByRole("alert")),
    AROUND,
  );

  // A folder on a network volume: the service's warning, still addable.
  await field.fill("/mnt/share/wiki");
  await expect(dialog.getByRole("status")).toContainText("network volume");
  await shot(
    "add-project-network-warning",
    await around(page, dialog.getByLabel("Folder", { exact: true }), dialog.getByRole("status")),
    AROUND,
  );

  // The buttons' focus rings, reached with the keyboard.
  await field.fill("/home/user/projects/shop");
  await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
  await tabTo(page, dialog.getByRole("button", { name: /^Add project/ }));
  await shot("add-project-focus-primary", dialog.locator("footer"), 12);
  await tabTo(page, dialog.getByRole("button", { name: "Cancel" }), true);
  await shot("add-project-focus-cancel", dialog.locator("footer"), 12);
  await tabTo(page, dialog.getByTitle("Close (Esc)"), true);
  await shot("add-project-focus-close", dialog.locator("header"), 12);
});

state(AREA, "add project: the folder kind select and Windows paths", "/", async (page, shot) => {
  const dialog = await addProject(page);
  const kind = dialog.getByRole("combobox", { name: "Folder kind" });
  await expect(dialog.getByLabel("Folder", { exact: true })).toHaveValue("/home/user/");
  await kind.click();
  const list = page.getByRole("listbox", { name: "Folder kind" });
  await expect(list).toBeVisible();
  await park(page);
  await shot("add-project-kind-open", await around(page, kind, list), HANGS);
  await list.getByRole("option", { name: "Windows" }).click();
  await expect(dialog.getByLabel("Folder", { exact: true })).toHaveValue("C:\\Users\\user\\");
  await expect(dialog.getByText("Windows folders are slower")).toBeVisible();
  await park(page);
  await shot("add-project-windows-side", dialog, AROUND);
});

state(AREA, "add project: a new project", "/", async (page, shot) => {
  const dialog = await addProject(page);
  await dialog.getByRole("button", { name: "New project" }).click();
  const parent = dialog.getByLabel("Parent folder");
  await expect(parent).toHaveValue("/home/user/");
  await park(page);
  await shot("add-project-new-initial", dialog, AROUND);

  // "New folder": its name row on top of the list.
  await dialog.getByRole("button", { name: "New folder" }).click();
  const folderName = dialog.getByLabel("New folder name");
  await expect(folderName).toBeFocused();
  await park(page);
  await shot("add-project-new-folder-naming", dialog, AROUND);
  await folderName.fill("bad/name");
  await folderName.press("Enter");
  await expect(dialog.getByRole("alert")).toBeVisible();
  await shot(
    "add-project-new-folder-refused",
    await around(page, folderName, dialog.getByRole("alert")),
    AROUND,
  );
  await folderName.fill("clients");
  await folderName.press("Enter");
  await expect(parent).toHaveValue("/home/user/clients/");

  // A taken name: the service's refusal under the fields.
  await parent.fill("/home/user/");
  const name = dialog.getByLabel("Name", { exact: true });
  await name.fill("projects");
  await dialog.getByRole("button", { name: "Create project" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("/home/user/projects already exists");
  await park(page);
  await shot(
    "add-project-new-refused",
    await around(page, parent, name, dialog.getByRole("alert")),
    AROUND,
  );

  await name.fill("acme");
  await dialog.getByRole("checkbox", { name: "Initialize git" }).uncheck();
  await dialog.getByRole("checkbox", { name: "Open a terminal running claude" }).focus();
  await shot("add-project-new-filled", dialog, AROUND);
});

state(
  AREA,
  "add project: the service on Windows itself",
  "/?mock=choose",
  async (page, shot, theme) => {
    await page.getByRole("alertdialog").getByRole("button", { name: "Windows" }).click();
    await expect(page.getByTitle("Service connection")).toHaveText("Windowsconnected");
    // The theme, now that a service runs (`open` could not pick it: none yet).
    await pickTheme(page, theme.id);
    const dialog = await addProject(page);
    await expect(dialog.getByLabel("Folder", { exact: true })).toHaveValue("C:\\Users\\user\\");
    await park(page);
    await shot("add-project-native-windows", dialog, AROUND);
  },
  { connected: false },
);

/** The space of the fake remote host shown (`?mock=remote`), as its sidebar's switcher picks it. */
async function remoteSpace(page: Page) {
  await tree(page).getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default" }).nth(1).click();
  await expect(project(page, "models")).toBeVisible();
}

state(
  AREA,
  "add project: on a remote host",
  "/?mock=remote",
  async (page, shot, theme) => {
    await themed(page, theme);
    // The remote host's space shown: the dialog browses that host's folders.
    await remoteSpace(page);
    const dialog = await addProject(page);
    await expect(dialog.getByLabel("Folder", { exact: true })).not.toHaveValue("");
    await park(page);
    await shot("add-project-remote-host", dialog, AROUND);
  },
  { connected: false },
);

// ── New worktree ─────────────────────────────────────────────────────────────────────────────

/** A service message delivered as the transport delivers one, for what the mock never sends. */
function service(page: Page, message: object): Promise<void> {
  return page.evaluate(async (message) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    onMessage(message);
  }, message);
}

/** A row's menu, opened with a right click. */
async function menuOf(page: Page, row: Locator, name: string | RegExp) {
  await row.click({ button: "right" });
  const menu = page.getByRole("menu", { name });
  await expect(menu).toBeVisible();
  await park(page);
  return menu;
}

async function newWorktree(page: Page, of = "shop") {
  const menu = await menuOf(page, project(page, of), "Project");
  await menu.getByRole("menuitem", { name: /^New worktree…/ }).click();
  const dialog = await placed(page.getByRole("dialog", { name: "New worktree" }));
  await expect(dialog.getByRole("button", { name: "main default" })).toBeVisible();
  await park(page);
  return dialog;
}

state(AREA, "new worktree: a new branch", "/", async (page, shot) => {
  const dialog = await newWorktree(page);
  const name = dialog.getByLabel("Worktree name");
  await shot("new-worktree-initial", dialog, AROUND);

  // The service's verdicts on the name, worded as the CLI says them.
  await name.fill("Fix Cart");
  await expect(dialog.getByRole("alert")).toContainText("invalid worktree name");
  await shot(
    "new-worktree-name-invalid",
    await around(page, name, dialog.getByRole("alert")),
    AROUND,
  );
  await name.fill("fix-login");
  await expect(dialog.getByRole("alert")).toContainText("already exists");
  await shot(
    "new-worktree-name-taken",
    await around(page, name, dialog.getByRole("alert")),
    AROUND,
  );

  // A valid name and a remote branch picked through the filter.
  await name.fill("fix-cart");
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  const filter = dialog.getByLabel("Base branch");
  await filter.fill("release");
  await expect(dialog.locator(".branch-name")).toHaveText(["origin/release/2.4"]);
  await shot(
    "new-worktree-filter-match",
    await around(page, filter, dialog.locator(".branch-picker")),
    12,
  );
  await filter.fill("zzz");
  await expect(dialog.getByText("No branches found")).toBeVisible();
  await shot(
    "new-worktree-filter-none",
    await around(page, filter, dialog.locator(".branch-picker")),
    12,
  );

  // The long remote list, scrolled with the arrow keys from the filter.
  await filter.fill("renovate");
  const pressed = dialog.locator(".branch-row[aria-pressed=true]");
  await expect(pressed).toHaveText("origin/renovate/dependency-1");
  for (let i = 0; i < 12; i++) await filter.press("ArrowDown");
  await expect(pressed).toHaveText("origin/renovate/dependency-13");
  await shot(
    "new-worktree-branches-scrolled",
    await around(page, filter, dialog.locator(".branch-picker")),
    12,
  );
  await filter.fill("");
  await dialog.locator(".branch-row", { hasText: "develop" }).first().hover();
  await shot("new-worktree-branch-hover", dialog.locator(".branch-picker"), 12);

  // No terminal asked for: "Start claude" has nothing to start in.
  await dialog.getByLabel("Open a terminal in the new worktree").uncheck();
  await expect(dialog.getByLabel("Start claude in the terminal")).toBeDisabled();
  await park(page);
  await shot(
    "new-worktree-no-terminal",
    await around(
      page,
      dialog.locator("label.checkbox").first(),
      dialog.locator("label.checkbox").last(),
    ),
    12,
  );
  await tabTo(page, dialog.getByLabel("Open a terminal in the new worktree"));
  await shot("new-worktree-checkbox-focus", dialog.locator("label.checkbox").first(), 12);
});

state(AREA, "new worktree: the project select and from an issue", "/", async (page, shot) => {
  const dialog = await newWorktree(page);
  await dialog.getByRole("combobox", { name: "Project" }).click();
  const list = page.getByRole("listbox", { name: "Project" });
  await expect(list).toBeVisible();
  await list.getByRole("option", { name: "api" }).hover();
  await shot(
    "new-worktree-project-open",
    await around(page, dialog.getByRole("combobox", { name: "Project" }), list),
    HANGS,
  );
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);

  await dialog.getByRole("button", { name: "From issue" }).click();
  const issue = dialog.getByLabel("Issue number");
  await park(page);
  await shot("new-worktree-issue-initial", dialog, AROUND);
  await issue.fill("abc");
  await expect(dialog.getByRole("alert")).toHaveText("Type the issue's number");
  await shot(
    "new-worktree-issue-invalid",
    await around(page, issue, dialog.getByRole("alert")),
    AROUND,
  );
  // GitHub knows no such issue: `gh`'s refusal, as the service passes it on.
  await issue.fill("99999");
  await dialog.getByRole("button", { name: "Create worktree" }).click();
  await expect(dialog.getByRole("alert")).toContainText("Could not resolve to an issue");
  await park(page);
  await shot(
    "new-worktree-issue-refused",
    await around(page, issue, dialog.getByRole("alert")),
    AROUND,
  );
});

state(AREA, "new worktree: created, with the service's notes", "/", async (page, shot) => {
  const dialog = await newWorktree(page, "api");
  await dialog.getByLabel("Worktree name").fill("fix-cart");
  await dialog.getByLabel("Open a terminal in the new worktree").uncheck();
  // The mock's service never has a note: one is sent as the real one sends it.
  const shop = "/home/user/projects/api";
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    (window as unknown as { api: unknown }).api =
      useHive.getState().projects["/home/user/projects/api"];
  });
  const made = await page.evaluate(() => (window as unknown as { api: object }).api);
  await service(page, {
    type: "worktree_created",
    project: made,
    path: `${shop}/.claude/worktrees/fix-cart`,
    notes: [
      "copied .env from the main worktree",
      "skipped node_modules: run the project's setup script to install it (a long note wraps under its bullet, as the CLI's stderr lines do)",
    ],
  });
  await expect(dialog.getByRole("button", { name: "Close", exact: true })).toBeVisible();
  await park(page);
  await shot("new-worktree-created-notes", dialog, AROUND);
});

// ── A worktree's dialogs: delete, rename, review, bring back, discard, remove merged ─────────

state(AREA, "delete worktree: asked, then refused", "/", async (page, shot) => {
  const menu = await menuOf(page, worktree(page, /^fix-login/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Delete…" }).click();
  const dialog = await placed(page.getByRole("dialog", { name: "Delete worktree" }));
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await shot("delete-worktree-initial", dialog, AROUND);
  // fix-login has uncommitted changes: a plain delete is refused, the button turns to "anyway".
  await dialog.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(dialog.getByRole("button", { name: "Delete anyway" })).toBeVisible();
  await park(page);
  await shot("delete-worktree-refused", dialog, AROUND);
  await dialog.getByRole("button", { name: "Delete anyway" }).hover();
  await shot("delete-worktree-danger-hover", dialog.locator("footer"), 12);
});

state(AREA, "rename worktree", "/", async (page, shot) => {
  const menu = await menuOf(page, worktree(page, /^feat-checkout/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Rename…" }).click();
  const dialog = await placed(page.getByRole("dialog", { name: "Rename worktree" }));
  const name = dialog.getByLabel("New name");
  await expect(dialog.locator(".plan")).toContainText("feat-checkout");
  await shot("rename-worktree-initial", dialog, AROUND);
  await name.fill("Feat Checkout");
  await expect(dialog.getByRole("alert")).toContainText("invalid worktree name");
  await shot("rename-worktree-invalid", dialog, AROUND);
  await name.fill("checkout-v2");
  await expect(dialog.getByRole("button", { name: "Rename" })).toBeEnabled();
  await shot("rename-worktree-valid", dialog, AROUND);
});

state(AREA, "rename worktree: refused while in use", "/", async (page, shot) => {
  await worktree(page, /^feat-checkout/).click();
  await terminal(page);
  const menu = await menuOf(page, worktree(page, /^feat-checkout/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Rename…" }).click();
  const dialog = await placed(page.getByRole("dialog", { name: "Rename worktree" }));
  await dialog.getByLabel("New name").fill("checkout-v2");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog.getByRole("alert")).toContainText("close its terminals first");
  await park(page);
  await shot("rename-worktree-refused", dialog, AROUND);
});

state(AREA, "review worktree, bring back and discard", "/", async (page, shot) => {
  const main = worktree(page, "main").first();
  let menu = await menuOf(page, main, /^Worktree/);
  await menu.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
  const create = await placed(page.getByRole("dialog", { name: "Review in a new worktree" }));
  await expect(create.getByRole("button", { name: "Create review" })).toBeFocused();
  await shot("review-worktree-initial", create, AROUND);
  await create.getByRole("button", { name: "Create review" }).click();
  await expect(create).toHaveCount(0);
  const review = worktree(page, /^review-main/);
  await expect(review).toBeVisible();

  // The review's own menu: bring back and discard.
  menu = await menuOf(page, review, /^Worktree/);
  await shot("menu-worktree-review", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Bring changes back…" }).click();
  const bring = await placed(page.getByRole("dialog", { name: "Bring changes back" }));
  await expect(bring.locator(".review-commits li")).toHaveCount(2);
  await park(page);
  await shot("bring-back-plan", bring, AROUND);
  await bring.getByRole("button", { name: "Bring back" }).click();
  await expect(bring).toHaveCount(0);
  await expect(toasts(page)).toContainText("Brought 2 commits back");

  // Nothing left to bring back.
  menu = await menuOf(page, review, /^Worktree/);
  await menu.getByRole("menuitem", { name: "Bring changes back…" }).click();
  await expect(bring).toContainText("Nothing to bring back");
  await placed(bring);
  await park(page);
  await shot("bring-back-nothing", bring, AROUND);
  await page.keyboard.press("Escape");

  // A terminal in the review: a plain discard is refused.
  menu = await menuOf(page, review, /^Worktree/);
  await menu.getByRole("menuitem", { name: "New terminal here" }).click();
  menu = await menuOf(page, review, /^Worktree/);
  await menu.getByRole("menuitem", { name: "Discard review…" }).click();
  const discard = await placed(page.getByRole("dialog", { name: "Discard review" }));
  await shot("discard-review-initial", discard, AROUND);
  await discard.getByRole("button", { name: "Discard", exact: true }).click();
  await expect(discard.getByRole("button", { name: "Discard anyway" })).toBeVisible();
  await park(page);
  await shot("discard-review-refused", discard, AROUND);
});

state(AREA, "bring back: refused, and a review that fails", "/", async (page, shot) => {
  // fix-login has uncommitted changes: bringing its review back is refused.
  let menu = await menuOf(page, worktree(page, /^fix-login/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
  await page.getByRole("button", { name: "Create review" }).click();
  const review = worktree(page, /^review-fix-login/);
  await expect(review).toBeVisible();
  menu = await menuOf(page, review, /^Worktree/);
  await menu.getByRole("menuitem", { name: "Bring changes back…" }).click();
  const bring = await placed(page.getByRole("dialog", { name: "Bring changes back" }));
  await bring.getByRole("button", { name: "Bring back" }).click();
  await expect(bring.getByRole("alert")).toContainText("uncommitted changes");
  await park(page);
  await shot("bring-back-refused", bring, AROUND);
  await page.keyboard.press("Escape");

  // The plan not answered yet, and the service's refusal of the plan (sent as it sends them).
  menu = await menuOf(page, review, /^Worktree/);
  await menu.getByRole("menuitem", { name: "Bring changes back…" }).click();
  await expect(bring.locator(".review-commits li")).toHaveCount(2);
  await hive(
    page,
    "store.useHive.setState((s) => ({ worktreeDialog: { ...s.worktreeDialog, plan: null } }))",
  );
  await expect(bring).toContainText("Looking at the review's commits…");
  await park(page);
  await shot("bring-back-loading", bring, AROUND);
  const path = "/home/user/projects/shop/.claude/worktrees/review-fix-login";
  await service(page, {
    type: "bring_back_plan",
    path,
    plan: null,
    error: "review-fix-login is not a review",
  });
  await expect(bring.getByRole("alert")).toContainText("is not a review");
  await shot("bring-back-plan-error", bring, AROUND);
  await page.keyboard.press("Escape");

  // Creating a review refused: the service's words under the text.
  menu = await menuOf(page, worktree(page, /^feat-checkout/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
  const create = await placed(page.getByRole("dialog", { name: "Review in a new worktree" }));
  const reviewed = "/home/user/projects/shop/.claude/worktrees/feat-checkout";
  await service(page, {
    type: "create_worktree_failed",
    project: "/home/user/projects/shop",
    name: reviewed,
    message: "git worktree add failed: fatal: 'review-feat-checkout' is already checked out",
  });
  await expect(create.getByRole("alert")).toBeVisible();
  await park(page);
  await shot("review-worktree-refused", create, AROUND);
});

state(AREA, "remove merged worktrees", "/", async (page, shot) => {
  // None to remove at first: refactor-auth is merged but has changes.
  let menu = await menuOf(page, project(page, "api"), "Project");
  await menu.getByRole("menuitem", { name: "Remove merged worktrees…" }).click();
  const dialog = page.getByRole("dialog", { name: "Remove merged worktrees" });
  await placed(dialog);
  await shot("remove-merged-none", dialog, AROUND);
  await page.keyboard.press("Escape");

  // Two new worktrees count as merged and clean; one keeps a terminal, so its removal is refused.
  for (const [name, keep] of [
    ["done", false],
    ["a-worktree-with-a-rather-long-name-that-goes-on", true],
  ] as const) {
    const create = await newWorktree(page, "api");
    await create.getByLabel("Worktree name").fill(name);
    if (!keep) await create.getByLabel("Open a terminal in the new worktree").uncheck();
    else await create.getByLabel("Start claude in the terminal").uncheck();
    await create.getByRole("button", { name: "Create worktree" }).click();
    await expect(create).toHaveCount(0);
  }
  menu = await menuOf(page, project(page, "api"), "Project");
  await menu.getByRole("menuitem", { name: "Remove merged worktrees…" }).click();
  await placed(dialog);
  await expect(dialog.getByRole("button", { name: "Remove (2)" })).toBeEnabled();
  await shot("remove-merged-list", dialog, AROUND);
  await dialog.getByRole("button", { name: "Remove (2)" }).click();
  await expect(dialog.locator(".field-error")).toContainText("close its terminals first");
  await expect(dialog.getByText("Removed", { exact: true })).toBeVisible();
  await park(page);
  await shot("remove-merged-results", dialog, AROUND);
});

// ── File and folder names ────────────────────────────────────────────────────────────────────

const files = (page: Page) => page.getByRole("region", { name: "Files" });

state(AREA, "file names: new file, new folder, rename", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  const panel = files(page);
  await expect(panel.getByRole("treeitem", { name: "README.md" })).toBeVisible();

  // The "+" menu of the tab bar, then "New file…" at the worktree's root.
  await page.getByTitle("New terminal or file").click();
  const plus = page.getByRole("menu", { name: "New tab" });
  await expect(plus).toBeVisible();
  await park(page);
  await shot("menu-new-tab", plus, HANGS);
  await plus.getByRole("menuitem", { name: "New file…" }).click();
  const dialog = page.getByRole("dialog");
  await placed(dialog);
  await shot("file-name-new-file", dialog, AROUND);
  await dialog.getByLabel("Name").fill("package.json");
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("alert")).toHaveText("package.json already exists");
  await park(page);
  await shot("file-name-refused", dialog, AROUND);
  await page.keyboard.press("Escape");

  // A file's menu, then its rename.
  let menu = await menuOf(page, panel.getByRole("treeitem", { name: "README.md" }), "README.md");
  await shot("menu-file", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Rename…" }).click();
  await placed(dialog);
  await expect(dialog.getByLabel("Name")).toHaveValue("README.md");
  await shot("file-name-rename-file", dialog, AROUND);
  await page.keyboard.press("Escape");

  // A folder's menu, a new folder in it, and its rename.
  const src = panel.getByRole("treeitem", { name: /^src\b/ });
  menu = await menuOf(page, src, "src");
  await shot("menu-folder", menu, HANGS);
  await menu.getByRole("menuitem", { name: "New Folder…" }).click();
  await placed(dialog);
  await dialog.getByLabel("Name").fill("payments");
  await shot("file-name-new-folder", dialog, AROUND);
  await page.keyboard.press("Escape");
  menu = await menuOf(page, src, "src");
  await menu.getByRole("menuitem", { name: "Rename…" }).click();
  await placed(dialog);
  await shot("file-name-rename-folder", dialog, AROUND);
  await page.keyboard.press("Escape");

  // The tree's own background: only what makes something new.
  const tree = panel.getByRole("tree");
  const box = await tree.boundingBox();
  if (!box) throw new Error("the files tree is not shown");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height - 12, { button: "right" });
  menu = page.getByRole("menu", { name: "Files" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("menu-files-background", menu, HANGS);
});

// ── The yes/no question (ConfirmDialog), by caller ───────────────────────────────────────────

/** The confirm dialog titled `title`, placed. */
const confirm = (page: Page, title: string) => placed(page.getByRole("dialog", { name: title }));

state(
  AREA,
  "confirm: files (discard edits, delete file, delete folder)",
  "/",
  async (page, shot) => {
    await worktree(page, /^fix-login/).click();
    const panel = files(page);
    await panel.getByRole("treeitem", { name: "README.md" }).click();
    const view = page.getByRole("region", { name: "README.md" });
    await expect(view.locator(".cm-content")).toContainText("export const value = 1;");
    await view.locator(".cm-line").first().click();
    await page.keyboard.type("// mine\n");
    await page.getByRole("button", { name: "Close file README.md (unsaved changes)" }).click();
    let dialog = await confirm(page, "Discard changes?");
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await park(page);
    await shot("confirm-discard-changes", dialog, AROUND);
    await tabTo(page, dialog.getByRole("button", { name: "Discard" }));
    await shot("confirm-focus-danger", dialog.locator("footer"), 12);
    await page.keyboard.press("Escape");

    let menu = await menuOf(
      page,
      panel.getByRole("treeitem", { name: "package.json" }),
      "package.json",
    );
    await menu.getByRole("menuitem", { name: "Delete…" }).click();
    dialog = await confirm(page, "Delete file?");
    await shot("confirm-delete-file", dialog, AROUND);
    await page.keyboard.press("Escape");

    menu = await menuOf(page, panel.getByRole("treeitem", { name: /^src\b/ }), "src");
    await menu.getByRole("menuitem", { name: "Delete…" }).click();
    dialog = await confirm(page, "Delete folder?");
    await shot("confirm-delete-folder", dialog, AROUND);
  },
);

state(AREA, "confirm: remove a project, and a group", "/", async (page, shot) => {
  let menu = await menuOf(page, project(page, "shop"), "Project");
  await shot("menu-project", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Remove project…" }).click();
  let dialog = await confirm(page, "Remove project?");
  await shot("confirm-remove-project", dialog, AROUND);
  await page.keyboard.press("Escape");

  // A folder holding two repositories is followed as a group; a plain folder as a folder project.
  for (const path of ["/home/user/work", "/home/user/projects/notes"]) {
    const add = await addProject(page);
    const field = add.getByLabel("Folder", { exact: true });
    await field.fill(path);
    await expect(add.getByRole("button", { name: /^Add project/ })).toBeEnabled();
    await field.press("Enter");
    await expect(add).toHaveCount(0);
  }
  menu = await menuOf(page, project(page, "work"), "Project");
  await shot("menu-project-group", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Remove group…" }).click();
  dialog = await confirm(page, "Remove group?");
  await shot("confirm-remove-group", dialog, AROUND);
  await page.keyboard.press("Escape");

  menu = await menuOf(page, project(page, "notes"), "Project");
  await shot("menu-project-folder", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Remove project…" }).click();
  dialog = await confirm(page, "Remove project?");
  await shot("confirm-remove-folder-project", dialog, AROUND);
});

state(AREA, "confirm: commit, and the push dialog", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  await panelTab(page, "Diff").click();
  const box = panel(page).getByRole("region", { name: "Commit" });
  const tree = panel(page).getByRole("tree", { name: "Files" });
  await tree.getByRole("treeitem").filter({ hasText: "src" }).first().click();
  await tree.getByRole("treeitem").filter({ hasText: "auth" }).first().click();
  await tree.getByRole("checkbox", { name: "Stage src/auth/session.ts" }).click();
  await expect(box).toContainText("1 of 2 staged");
  await box.getByLabel("Commit message").fill("Keep the session longer");
  await box.getByRole("button", { name: "Commit" }).click();
  const dialog = await confirm(page, "Commit?");
  await park(page);
  await shot("confirm-commit", dialog, AROUND);
  await page.keyboard.press("Escape");

  // Push: where the branch goes, then the wait for git.
  await box.getByRole("button", { name: "Push…" }).click();
  const push = await placed(page.getByRole("dialog", { name: "Push" }));
  await expect(push).toContainText("and make it its upstream?");
  await park(page);
  await shot("push-set-upstream", push, AROUND);
  const path = "/home/user/projects/shop/.claude/worktrees/fix-login";
  // What the mock answers at once: the target not known yet, the push running, no branch.
  await hive(
    page,
    "store.useHive.setState((s) => ({ git: { ...s.git, [arg]: { busy: 'push', error: null } } }))",
    path,
  );
  await expect(push.getByRole("button", { name: "Pushing…" })).toBeVisible();
  await shot("push-busy", await around(page, push.locator("footer")), 12);
  await hive(
    page,
    "store.useHive.setState((s) => ({ git: { ...s.git, [arg]: { busy: null, error: null } }, pushTargets: { ...s.pushTargets, [arg]: undefined } }))",
    path,
  );
  await expect(push).toContainText("Looking for where");
  await shot("push-looking", push, AROUND);
  await service(page, {
    type: "push_target",
    worktree: path,
    branch: null,
    target: null,
    at: null,
    set_upstream: false,
    ahead: null,
    error: "This worktree is on no branch (a detached HEAD): nothing to push",
  });
  await expect(push.getByRole("alert")).toBeVisible();
  await shot("push-no-branch", push, AROUND);
});

state(AREA, "push: an upstream with commits, and git's refusal", "/", async (page, shot) => {
  // The main worktree's branch has its upstream and one commit to send.
  let menu = await menuOf(page, worktree(page, "main").first(), /^Worktree/);
  await shot("menu-worktree-main", menu, HANGS);
  await menu.getByRole("menuitem", { name: "Push…" }).click();
  const push = await placed(page.getByRole("dialog", { name: "Push" }));
  await expect(push).toContainText("1 commit to send.");
  await park(page);
  await shot("push-ahead", push, AROUND);
  await page.keyboard.press("Escape");

  // refactor-auth's remote branch moved on: git's own words, in its font.
  menu = await menuOf(page, worktree(page, /^refactor-auth/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Push…" }).click();
  await placed(push);
  await push.getByRole("button", { name: "Push" }).click();
  await expect(push.getByRole("alert")).toContainText("! [rejected]");
  await park(page);
  await shot("push-rejected", push, AROUND);
});

state(AREA, "confirm: sessions, runs and pull requests; their dialogs", "/", async (page, shot) => {
  // A session's menu and its delete.
  await worktree(page, "main").first().click();
  await panelTab(page, "Sessions").click();
  await panel(page).getByRole("button", { name: "Actions for Checkout totals" }).click();
  const sessionMenu = page.getByRole("menu", { name: /^Session/ });
  await expect(sessionMenu).toBeVisible();
  await park(page);
  await shot("menu-session", sessionMenu, HANGS);
  await sessionMenu.getByRole("menuitem", { name: "Delete" }).click();
  let dialog = await confirm(page, "Delete session?");
  await shot("confirm-delete-session", dialog, AROUND);
  await page.keyboard.press("Escape");

  // A pull request: merge and close, each asked first.
  await tree(page)
    .locator(".tree-row.worktree", { hasText: "fix-login" })
    .locator(".pull-badge")
    .click();
  const pulls = page.getByRole("region", { name: "PRs" });
  await expect(pulls.locator(".pull-heading")).toContainText("Fix the login redirect");
  await pulls.getByRole("button", { name: "Merge", exact: true }).click();
  dialog = await confirm(page, "Merge pull request?");
  await park(page);
  await shot("confirm-merge-pull", dialog, AROUND);
  await page.keyboard.press("Escape");
  await pulls.getByRole("button", { name: "Close", exact: true }).click();
  dialog = await confirm(page, "Close pull request?");
  await park(page);
  await shot("confirm-close-pull", dialog, AROUND);
  await page.keyboard.press("Escape");

  // A run: re-run its failed jobs so it runs, then its cancel.
  await tree(page)
    .locator(".tree-row.worktree", { hasText: "fix-login" })
    .locator(".run-badge")
    .click();
  const actions = page.getByRole("region", { name: "Actions" });
  await actions.getByRole("button", { name: "Re-run failed jobs" }).click();
  await actions.getByRole("button", { name: "Cancel", exact: true }).click();
  dialog = await confirm(page, "Cancel run?");
  await park(page);
  await shot("confirm-cancel-run", dialog, AROUND);
  await page.keyboard.press("Escape");

  // "Run workflow…": the first workflow has no input, Release has one of each kind.
  await actions.getByRole("button", { name: "Runs" }).click();
  await actions.getByRole("button", { name: "Run workflow…" }).click();
  const run = await placed(page.getByRole("dialog", { name: "Run workflow" }));
  await expect(run.getByRole("combobox", { name: "Workflow" })).toBeVisible();
  await park(page);
  await shot("run-workflow-initial", run, AROUND);
  await run.getByRole("combobox", { name: "Workflow" }).click();
  await page.getByRole("option", { name: "Release (release.yml)" }).click();
  await expect(run.getByRole("combobox", { name: "level *" })).toBeVisible();
  await park(page);
  await shot("run-workflow-inputs", run, AROUND);
  await run.getByLabel("Branch").fill("");
  await shot(
    "run-workflow-no-branch",
    await around(page, run.getByLabel("Branch"), run.locator("footer")),
    12,
  );
  await run.getByLabel("Branch").fill("main");
  // `gh`'s refusal, the workflows not read yet, none to run and a failed read: sent as the
  // service sends them (the mock always lists two and starts them).
  await service(page, {
    type: "workflow_failed",
    project: "/home/user/projects/shop",
    message: "gh workflow run failed: HTTP 422: Workflow does not have 'workflow_dispatch' trigger",
  });
  await expect(run.getByRole("alert")).toBeVisible();
  await shot(
    "run-workflow-refused",
    await around(page, run.getByRole("alert"), run.locator("footer")),
    12,
  );
  await hive(page, "store.useHive.setState({ workflowBusy: true, workflowError: null })");
  await expect(run.getByRole("button", { name: "Starting…" })).toBeVisible();
  await shot("run-workflow-busy", await around(page, run.locator("footer")), 12);
  const listed = {
    type: "workflows",
    project: "/home/user/projects/shop",
    worktree: "/home/user/projects/shop/.claude/worktrees/fix-login",
  };
  await hive(page, "store.useHive.setState({ workflowBusy: false, workflows: null })");
  await expect(run).toContainText("Reading the workflows…");
  await shot("run-workflow-reading", run, AROUND);
  await service(page, { ...listed, workflows: [], error: null });
  await expect(run).toContainText("No workflow of this repository can be run by hand");
  await shot("run-workflow-none", run, AROUND);
  await service(page, {
    ...listed,
    workflows: [],
    error: "gh: not logged in to github.com: run gh auth login",
  });
  await expect(run.getByRole("alert")).toBeVisible();
  await shot("run-workflow-error", run, AROUND);
});

state(AREA, "create pull request", "/", async (page, shot) => {
  // A new worktree's branch has no pull request: the PRs view offers to create one.
  const create = await newWorktree(page);
  await create.getByLabel("Worktree name").fill("coupons");
  await create.getByLabel("Open a terminal in the new worktree").uncheck();
  await create.getByRole("button", { name: "Create worktree" }).click();
  await expect(create).toHaveCount(0);
  await worktree(page, "coupons").click();
  await panelTab(page, "PRs").click();
  const pulls = page.getByRole("region", { name: "PRs" });
  await pulls.getByRole("button", { name: /^Create pull request/ }).click();
  const dialog = await placed(page.getByRole("dialog", { name: "Create pull request" }));
  await expect(dialog.getByRole("checkbox", { name: /^Push worktree-coupons/ })).toBeVisible();
  await park(page);
  await shot("new-pull-initial", dialog, AROUND);
  await dialog.getByLabel("Title").fill("Coupon codes at checkout");
  await dialog
    .getByLabel("Description")
    .fill("Adds a coupon field to the cart.\n\n- validates the code\n- shows the discount");
  await dialog.getByRole("checkbox", { name: "Draft" }).check();
  await dialog.getByLabel("Description").focus();
  await shot("new-pull-filled", dialog, AROUND);
  // `gh`'s refusal and the wait, as the service's messages leave them.
  await service(page, {
    type: "pull_failed",
    project: "/home/user/projects/shop",
    number: null,
    message:
      "gh pr create failed: GraphQL: No commits between main and worktree-coupons (createPullRequest)",
  });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await shot(
    "new-pull-refused",
    await around(page, dialog.getByRole("alert"), dialog.locator("footer")),
    12,
  );
  await hive(
    page,
    "store.useHive.setState({ pullError: null, pullBusy: { project: '/home/user/projects/shop', number: null, action: 'create' } })",
  );
  await expect(dialog.getByRole("button", { name: "Creating…" })).toBeVisible();
  await shot("new-pull-busy", await around(page, dialog.locator("footer")), 12);
});

// ── The app's own dialogs: close, update, moved, uninstall, a plugin's install ───────────────

/** A working agent: the fake `claude` in a new terminal of the selected worktree, then a prompt. */
async function workingAgent(page: Page) {
  const before = await tree(page).getByRole("img", { name: "working" }).count();
  await terminal(page);
  await typeLine(page, "claude");
  await expect(tree(page).getByRole("img", { name: "idle" }).first()).toBeVisible();
  await typeLine(page, "fix the login bug");
  await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(before + 1);
}

/** The close request the title bar's Close (or macOS's traffic light) sends. */
const closeWindow = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/window.ts";
    const { windowAction } = await import(/* @vite-ignore */ url);
    windowAction("close");
  });

state(AREA, "close Hive with agents running", "/", async (page, shot) => {
  await worktree(page, "main").first().click();
  await workingAgent(page);
  await closeWindow(page);
  const dialog = await placed(page.getByRole("dialog", { name: "Close Hive?" }));
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await park(page);
  await shot("close-app-one-agent", dialog, AROUND);
  await page.keyboard.press("Escape");
  await worktree(page, /^fix-login/).click();
  await workingAgent(page);
  await closeWindow(page);
  await placed(dialog);
  await expect(dialog).toContainText("2 agents are running");
  await park(page);
  await shot("close-app-agents", dialog, AROUND);
});

state(
  AREA,
  "close Hive with agents on a remote host",
  "/?mock=remote",
  async (page, shot, theme) => {
    await themed(page, theme);
    await remoteSpace(page);
    await worktree(page, "main").first().click();
    await workingAgent(page);
    await closeWindow(page);
    const dialog = await placed(page.getByRole("dialog", { name: "Close Hive?" }));
    await expect(dialog.getByRole("checkbox")).toBeChecked();
    await park(page);
    await shot("close-app-remote-agents", dialog, AROUND);
  },
  { connected: false },
);

state(AREA, "update Hive with agents running", "/?mock=update", async (page, shot) => {
  await worktree(page, "main").first().click();
  await workingAgent(page);
  await page.getByRole("button", { name: "Restart to update to v9.9.9" }).click();
  const dialog = await placed(page.getByRole("dialog", { name: "Update Hive?" }));
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await park(page);
  await shot("update-app", dialog, AROUND);
});

state(AREA, "moved to Applications (a translocated app)", "/", async (page, shot) => {
  // The app side's `translocated` (macOS only), sent as it sends it once per run.
  await service(page, { type: "translocated", notice: true });
  const dialog = await placed(page.getByRole("dialog", { name: "Move Hive to Applications" }));
  await park(page);
  await shot("translocated", dialog, AROUND);
});

state(AREA, "uninstall Hive", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  await terminal(page);
  await typeLine(page, "menu uninstall");
  const dialog = await placed(page.getByRole("dialog", { name: "Uninstall Hive?" }));
  await expect(dialog.getByRole("button", { name: "Uninstall", exact: true })).toBeEnabled();
  await park(page);
  await shot("uninstall-list", dialog, AROUND);
  await dialog.getByRole("checkbox", { name: /Also remove the Claude account/ }).check();
  await expect(
    dialog.getByRole("region", { name: "Claude account folders Hive made" }),
  ).toBeVisible();
  await park(page);
  await shot(
    "uninstall-with-accounts",
    await around(
      page,
      dialog.getByRole("region", { name: "Claude account folders Hive made" }),
      dialog.getByRole("checkbox", { name: /Also remove the Claude account/ }),
    ),
    AROUND,
  );
  await dialog.getByRole("checkbox", { name: "Keep my settings, spaces and accounts" }).check();
  await expect(
    dialog.getByRole("checkbox", { name: /Also remove the Claude account/ }),
  ).toBeDisabled();
  await park(page);
  await shot(
    "uninstall-keep-data",
    await around(
      page,
      dialog.getByRole("checkbox", { name: "Keep my settings, spaces and accounts" }),
      dialog.getByRole("checkbox", { name: /Also remove the Claude account/ }),
      dialog.locator("footer"),
    ),
    12,
  );

  // The list not answered yet, nothing left to remove, and what could not go: the service's
  // answers the mock never gives, put as its messages leave them.
  await hive(page, "store.useHive.setState({ uninstallList: null })");
  await expect(dialog).toContainText("Listing…");
  await shot("uninstall-listing", dialog, AROUND);
  await service(page, {
    type: "uninstall_list",
    keep_data: true,
    accounts: false,
    items: [],
    account_folders: [],
  });
  await expect(dialog).toContainText("Nothing of Hive's is left to remove.");
  await shot("uninstall-nothing", dialog, AROUND);
  await service(page, {
    type: "uninstalled",
    failed: [
      { path: "/Applications/Hive.app", error: "Operation not permitted (os error 1)" },
      {
        path: "/home/mock/Library/Caches/com.lucas.hive",
        error: "Directory not empty (os error 66)",
      },
    ],
  });
  const failed = page.getByRole("dialog", { name: "Hive is uninstalled" });
  await expect(failed.getByRole("button", { name: "Quit" })).toBeVisible();
  await park(page);
  await shot("uninstall-failed", failed, AROUND);
});

state(AREA, "a plugin's install, a blocked one and an update", "/", async (page, shot) => {
  await expect(tree(page)).toBeVisible();
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Plugins" }).click();
  const check = async (folder: string) => {
    await settings.getByRole("button", { name: "Install from folder…" }).click();
    await settings.getByLabel("Plugin folder").fill(folder);
    await settings.getByRole("button", { name: "Check…" }).click();
  };
  await check("/home/mock/plugins/prisma");
  let dialog = await placed(page.getByRole("dialog", { name: "Install prisma?" }));
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await park(page);
  await shot("plugin-install", dialog, AROUND);
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await check("/home/mock/plugins/bad");
  dialog = await placed(page.getByRole("dialog", { name: "Install bad?" }));
  await expect(dialog.getByRole("alert")).toBeVisible();
  await park(page);
  await shot("plugin-install-blocked", dialog, AROUND);
  await dialog.getByRole("button", { name: "Close", exact: true }).click();

  await settings.getByRole("button", { name: "Check for updates" }).click();
  await settings.getByRole("button", { name: "Update to v1.1.0…" }).click();
  dialog = await placed(page.getByRole("dialog", { name: "Update Docker?" }));
  await park(page);
  await shot("plugin-update", dialog, AROUND);
  await dialog.getByRole("button", { name: "Cancel" }).click();

  // An update that asks nothing new, drops a permission and keeps one off; and a plugin that
  // asks for none: the service's reviews the mock never makes.
  const review = {
    review: 90,
    id: "docker",
    name: "Docker",
    version: "1.2.0",
    description: "Containers of the project, in the side panel.",
    source: {
      kind: "git",
      url: "https://github.com/hive-ade/example-docker",
      ref: "v1.2.0",
      commit: "9b1e07d4c2aa",
    },
    adds: "1 view, 1 status item, code",
    asks: ["Run docker", "Connect to hub.docker.com"],
    problems: [],
    update: {
      version: "1.1.0",
      asks: [],
      drops: ["Read the project's files"],
      off: ["Show notifications"],
    },
  };
  await service(page, { type: "plugin_review", review });
  dialog = await placed(page.getByRole("dialog", { name: "Update Docker?" }));
  await expect(dialog).toContainText("Nothing new is asked.");
  await park(page);
  await shot("plugin-update-nothing-new", dialog, AROUND);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await service(page, {
    type: "plugin_review",
    review: {
      ...review,
      review: 91,
      id: "dusk",
      name: "Dusk themes",
      version: "0.3.0",
      description: "",
      source: { kind: "dev", path: "/home/mock/dev/dusk" },
      adds: "2 themes",
      asks: [],
      update: null,
    },
  });
  dialog = await placed(page.getByRole("dialog", { name: "Install Dusk themes?" }));
  await expect(dialog).toContainText("It asks for no permission.");
  await park(page);
  await shot("plugin-install-no-permission", dialog, AROUND);
});

// ── A space ──────────────────────────────────────────────────────────────────────────────────

async function spaceDialog(page: Page, option: "New space…" | "Edit space…") {
  await tree(page).getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: option }).click();
  const dialog = page.getByRole("dialog", {
    name: option === "New space…" ? "New space" : "Edit space",
  });
  await placed(dialog);
  await park(page);
  return dialog;
}

state(AREA, "a new space, and the current one edited", "/", async (page, shot) => {
  let dialog = await spaceDialog(page, "New space…");
  await shot("space-new", dialog, AROUND);

  // A GitHub account with no git name: the warning, and gh's own active account's switch.
  await dialog.getByLabel("Name", { exact: true }).fill("Work");
  await dialog.getByRole("combobox", { name: "GitHub account" }).click();
  const accounts = page.getByRole("listbox", { name: "GitHub account" });
  await expect(accounts).toBeVisible();
  await park(page);
  await shot(
    "space-gh-account-open",
    await around(page, dialog.getByRole("combobox", { name: "GitHub account" }), accounts),
    HANGS,
  );
  await accounts.getByRole("option", { name: "mock-personal" }).click();
  await expect(dialog.getByRole("button", { name: "Make active in gh…" })).toBeVisible();
  await expect(dialog.getByText("Commits will use git's own guess")).toBeVisible();
  await park(page);
  await shot(
    "space-identity-warning",
    await around(
      page,
      dialog.getByRole("combobox", { name: "GitHub account" }),
      dialog.getByRole("button", { name: "Make active in gh…" }),
      dialog.getByRole("button", { name: "Use the GitHub account's" }),
    ),
    AROUND,
  );
  await dialog.getByRole("button", { name: "Make active in gh…" }).click();
  const asked = await confirm(page, "Switch gh's active account?");
  // The space's dialog stays open under the question.
  await shot("confirm-switch-gh-account", asked, AROUND);
  await page.keyboard.press("Escape");
  await dialog.getByRole("button", { name: "Use the GitHub account's" }).click();
  await expect(dialog.getByLabel("Git name")).not.toHaveValue("");
  await park(page);
  await shot(
    "space-filled",
    await around(page, dialog.locator("header"), dialog.getByLabel("Git email")),
    AROUND,
  );

  // The service's refusal (the mock's has none for a name): sent as the service sends it.
  await service(page, { type: "space_failed", message: "A space named Work already exists" });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await park(page);
  await shot(
    "space-refused",
    await around(page, dialog.getByRole("alert"), dialog.locator("footer")),
    AROUND,
  );
  await page.keyboard.press("Escape");

  // The current space: one with projects cannot be deleted.
  dialog = await spaceDialog(page, "Edit space…");
  await expect(dialog.getByRole("button", { name: "Delete space" })).toBeDisabled();
  await shot("space-edit", dialog, AROUND);
});

state(AREA, "an empty space can be deleted; a short window", "/", async (page, shot) => {
  let dialog = await spaceDialog(page, "New space…");
  await dialog.getByLabel("Name", { exact: true }).fill("Work");
  await dialog.getByLabel("Name", { exact: true }).press("Enter");
  await expect(dialog).toHaveCount(0);
  dialog = await spaceDialog(page, "Edit space…");
  await expect(dialog.getByRole("button", { name: "Delete space" })).toBeEnabled();
  await shot("space-edit-empty", await around(page, dialog.locator("footer")), 12);
  // The smallest window's height: the dialog is centred, its body scrolls, its footer shows.
  await page.setViewportSize({ width: 1440, height: 500 });
  await expect(dialog.getByRole("button", { name: "Save" })).toBeInViewport();
  await shot("space-short-window");
});

state(
  AREA,
  "a new space on a remote host",
  "/?mock=remote&hosts=3",
  async (page, shot, theme) => {
    await themed(page, theme);
    const dialog = await spaceDialog(page, "New space…");
    await expect(dialog.getByRole("listbox", { name: "Where" })).toBeVisible();
    await shot(
      "space-new-where",
      await around(
        page,
        dialog.getByText("Where", { exact: true }),
        dialog.getByRole("listbox", { name: "Where" }),
      ),
      AROUND,
    );
    await dialog
      .getByRole("listbox", { name: "Where" })
      .getByRole("option", { name: "gpu-box" })
      .click();
    await expect(dialog).toContainText("one of gpu-box's own");
    await tabTo(page, dialog.getByRole("listbox", { name: "Where" }));
    await park(page);
    await shot(
      "space-new-on-host",
      await around(
        page,
        dialog.getByRole("listbox", { name: "Where" }),
        dialog.getByText(/one of gpu-box's own/),
      ),
      AROUND,
    );
  },
  { connected: false },
);

state(
  AREA,
  "a new space with many hosts",
  "/?mock=remote&hosts=50",
  async (page, shot, theme) => {
    await themed(page, theme);
    const dialog = await spaceDialog(page, "New space…");
    const filter = dialog.getByRole("searchbox", { name: "Filter hosts" });
    await expect(filter).toBeVisible();
    await shot(
      "space-new-many-hosts",
      await around(page, filter, dialog.getByRole("listbox", { name: "Where" })),
      AROUND,
    );
    await filter.fill("zzz");
    await expect(dialog.getByText("No host matches")).toBeVisible();
    await shot(
      "space-new-no-host-matches",
      await around(page, filter, dialog.getByText("No host matches")),
      AROUND,
    );
  },
  { connected: false },
);

// ── The connection block ─────────────────────────────────────────────────────────────────────

const block = (page: Page) => page.getByRole("alertdialog");

state(
  AREA,
  "connection: lost",
  "/?mock=disconnected",
  async (page, shot) => {
    await expect(block(page)).toContainText("Lost the connection");
    await park(page);
    await shot("connection-window");
    await shot("connection-disconnected", block(page), AROUND);
    await block(page).getByRole("button", { name: "Reconnect" }).hover();
    await shot("connection-reconnect-hover", block(page).locator(".actions"), 12);
  },
  { connected: false },
);

state(
  AREA,
  "connection: another version",
  "/?mock=mismatch",
  async (page, shot) => {
    await expect(block(page)).toContainText("versions differ");
    await park(page);
    await shot("connection-mismatch", block(page), AROUND);
  },
  { connected: false },
);

state(
  AREA,
  "connection: where the service runs (first run on Windows)",
  "/?mock=choose",
  async (page, shot) => {
    await expect(block(page)).toContainText("Where should Hive run?");
    await park(page);
    await shot("connection-choose", block(page), AROUND);
  },
  { connected: false },
);

state(AREA, "connection: a development build's texts", "/", async (page, shot) => {
  // What an installed app never shows: `bundled` false, the app's Rust side's own verdict.
  await service(page, {
    type: "disconnected",
    reason: "the hive bridge exited (signal 9)",
    bundled: false,
  });
  await expect(block(page)).toContainText("cargo install");
  await park(page);
  await shot("connection-disconnected-dev", block(page), AROUND);
  await service(page, {
    type: "version_mismatch",
    protocol: 41,
    version: "0.36.2",
    app_protocol: 42,
    app_version: "0.37.1",
    bundled: false,
  });
  await expect(block(page)).toContainText("build both from the same commit");
  await shot("connection-mismatch-dev", block(page), AROUND);
});

// ── The command palette and the worktree picker ──────────────────────────────────────────────

const palette = (page: Page) => page.getByRole("dialog", { name: "Command palette" });

async function openPalette(page: Page) {
  await page.keyboard.press(`${mod}+Shift+P`);
  await expect(palette(page).getByRole("textbox")).toBeFocused();
  await park(page);
  return palette(page);
}

state(AREA, "palette: commands, places and files", "/?mock=states", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  await expect(files(page).getByRole("treeitem", { name: "README.md" })).toBeVisible();
  const dialog = await openPalette(page);
  await expect(dialog.getByRole("button", { name: /Open settings/ })).toBeVisible();
  await shot("palette-empty", dialog, AROUND);

  // The arrow keys move the selection; the pointer moves it too.
  for (let i = 0; i < 3; i++) await page.keyboard.press("ArrowDown");
  await shot("palette-selected-row", dialog.locator(".picker-list"), 12);

  // The end of the list: agents by their state, then worktrees.
  await dialog.locator(".picker-list").evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await shot("palette-scrolled-end", dialog, AROUND);

  await page.keyboard.type("work");
  await expect(dialog.getByRole("region", { name: "Agents and worktrees" })).toBeVisible();
  await expect(dialog.getByText("Searching files…")).toHaveCount(0);
  await park(page);
  await shot("palette-query", dialog, AROUND);

  // Text in the shown worktree's files, searched by the service once typing pauses.
  await dialog.getByRole("textbox").fill("rememberMe");
  await expect(dialog.getByRole("region", { name: "Files" })).toBeVisible();
  await park(page);
  await shot("palette-files", dialog, AROUND);

  await dialog.getByRole("textbox").fill("zzzqqqxxx");
  await expect(dialog.getByText("No matches")).toBeVisible();
  await shot("palette-no-matches", dialog, AROUND);
});

state(AREA, "palette: searching, and the symbols of a file", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  const panel = files(page);
  await panel.getByRole("treeitem", { name: /^src\b/ }).click();
  await panel.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  await expect(view.locator(".cm-content")).toBeVisible();
  let dialog = await openPalette(page);
  const field = dialog.getByRole("textbox");

  // No server for the file yet: the palette says so.
  await field.fill("@");
  await expect(dialog.locator(".branch-empty[role=status]")).toHaveText(
    "No language server for this file",
  );
  await shot("palette-outline-no-server", dialog, AROUND);
  await page.keyboard.press("Escape");
  await view.locator(".code-status").getByRole("button", { name: "Allow" }).click();
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");

  dialog = await openPalette(page);
  await field.fill("@");
  await expect(dialog.getByRole("region", { name: "Symbols in server.ts" })).toBeVisible();
  await park(page);
  await shot("palette-outline", dialog, AROUND);
  await field.fill("@total");
  await expect(dialog.locator(".picker-name")).toHaveText(["total"]);
  await shot("palette-outline-filtered", dialog, AROUND);

  // Still waiting for the server, and for the files' search: put as the store has them then.
  await field.fill("@");
  await expect(dialog.getByRole("region", { name: "Symbols in server.ts" })).toBeVisible();
  await hive(page, "store.useHive.setState({ symbols: null })");
  await expect(dialog.locator(".branch-empty[role=status]")).toHaveText(
    "Asking the language server…",
  );
  await shot("palette-outline-asking", dialog, AROUND);
  await field.fill("zzzqqq");
  await expect(dialog.getByText("No matches")).toBeVisible();
  await hive(page, "store.useHive.setState({ searchResults: null })");
  await expect(dialog.getByText("Searching files…")).toBeVisible();
  await shot("palette-searching", dialog, AROUND);
});

state(AREA, "palette: no file open for the symbols", "/", async (page, shot) => {
  await expect(tree(page)).toBeVisible();
  const dialog = await openPalette(page);
  await dialog.getByRole("textbox").fill("@");
  await expect(dialog.locator(".branch-empty[role=status]")).toHaveText(
    "Open a file in the editor to list its symbols",
  );
  await shot("palette-outline-no-file", dialog, AROUND);
});

state(AREA, "palette: the theme list", "/", async (page, shot, theme) => {
  await worktree(page, /^fix-login/).click();
  await openPalette(page);
  await page.keyboard.type("Theme: Select");
  await page.keyboard.press("Enter");
  const picker = page.getByRole("dialog", { name: "Select a theme" });
  await expect(picker.getByRole("textbox")).toBeFocused();
  await park(page);
  await shot("palette-themes", picker, AROUND);
  // An arrow shows the theme it reaches: the other of the two, behind the list.
  const other = theme.id === "one-dark" ? "One Light" : "One Dark";
  await picker.getByRole("textbox").fill(other);
  await expect(picker.locator(".picker-name")).toHaveText([other]);
  await picker.getByRole("textbox").fill("One");
  await expect(picker.locator(".picker-name")).toHaveCount(2);
  const at = await picker.locator(".picker-name").allTextContents();
  for (let i = 0; i < at.indexOf(other); i++) await page.keyboard.press("ArrowDown");
  if (at.indexOf(other) === 0) {
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowUp");
  }
  await expect(page.locator("html")).toHaveAttribute(
    "data-appearance",
    theme.id === "one-dark" ? "light" : "dark",
  );
  await shot("palette-themes-preview");
});

state(AREA, "the worktree picker", "/", async (page, shot) => {
  await expect(tree(page)).toBeVisible();
  await page.keyboard.press(`${mod}+Shift+T`);
  const picker = page.getByRole("dialog", { name: "Open a terminal in worktree" });
  await expect(picker.getByRole("textbox")).toBeFocused();
  await park(page);
  await shot("picker-list", picker, AROUND);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await shot("picker-selected-row", picker, AROUND);
  await page.keyboard.type("api");
  await expect(picker.locator(".picker-row")).toHaveCount(2);
  await shot("picker-filter", picker, AROUND);
  await picker.getByRole("textbox").fill("zzz");
  await expect(picker.getByText("No worktrees found")).toBeVisible();
  await shot("picker-none", picker, AROUND);
});

// ── Context menus ────────────────────────────────────────────────────────────────────────────

/**
 * A see-through box over `parts` together, for a picture of a menu with what hangs from it (a
 * submenu, the row it opened on): `shot` takes one element. It takes no pointer and no focus.
 */
async function around(page: Page, ...parts: Locator[]) {
  const boxes = [];
  for (const part of parts) {
    const box = await part.boundingBox();
    if (!box) throw new Error("a part of the picture is not shown");
    boxes.push(box);
  }
  await page.evaluate((boxes) => {
    document.querySelector("[data-inventory-frame]")?.remove();
    const left = Math.min(...boxes.map((b) => b.x));
    const top = Math.min(...boxes.map((b) => b.y));
    const frame = document.createElement("div");
    frame.dataset.inventoryFrame = "";
    Object.assign(frame.style, {
      position: "fixed",
      pointerEvents: "none",
      left: `${left}px`,
      top: `${top}px`,
      width: `${Math.max(...boxes.map((b) => b.x + b.width)) - left}px`,
      height: `${Math.max(...boxes.map((b) => b.y + b.height)) - top}px`,
    });
    document.body.append(frame);
  }, boxes);
  return page.locator("[data-inventory-frame]");
}

const tabBar = (page: Page) => page.getByRole("tablist", { name: "Open terminals and files" });

state(AREA, "menus: a worktree's, its items hovered and focused", "/", async (page, shot) => {
  const row = worktree(page, /^fix-login/);
  const menu = await menuOf(page, row, /^Worktree/);
  await shot("menu-worktree-linked", await around(page, menu, row), HANGS);
  await menu.getByRole("menuitem", { name: "Copy path" }).hover();
  await shot(
    "menu-item-hover",
    await around(page, menu.getByRole("menuitem", { name: "Copy path" })),
    28,
  );
  await menu.getByRole("menuitem", { name: "Delete…" }).hover();
  await shot(
    "menu-danger-hover",
    await around(page, menu.getByRole("menuitem", { name: "Delete…" })),
    28,
  );
  await park(page);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await shot(
    "menu-item-focus",
    await around(page, menu.getByRole("menuitem", { name: "Run: build" })),
    28,
  );
});

state(AREA, "menus: a terminal's tab, pane and pair", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  await terminal(page);
  const tabs = tabBar(page).getByRole("tab");
  let menu = await menuOf(page, tabs.first(), "Terminal");
  await shot("menu-tab-terminal", await around(page, menu, tabs.first()), HANGS);
  await menu.getByRole("menuitem", { name: "Pin tab" }).click();
  menu = await menuOf(page, tabs.first(), "Terminal");
  await expect(menu.getByRole("menuitem", { name: /Close terminal/ })).toBeDisabled();
  await shot("menu-tab-pinned", await around(page, menu, tabs.first()), HANGS);
  await menu.getByRole("menuitem", { name: "Unpin tab" }).click();

  // The terminal's own menu: nothing selected, so nothing to copy.
  const pane = page.locator(".terminal-pane:not([hidden]) .xterm");
  const box = await pane.boundingBox();
  if (!box) throw new Error("no terminal is shown");
  await page.mouse.click(box.x + 200, box.y + 120, { button: "right" });
  menu = page.getByRole("menu", { name: "Terminal" });
  await expect(menu.getByRole("menuitem", { name: /^Copy/ })).toBeDisabled();
  await park(page);
  await shot("menu-terminal-pane", menu, HANGS);
  await menu.getByRole("menuitem", { name: /^Split right/ }).click();

  // In a pair, with one more tab to put in its place: "Replace with" and its submenu.
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm")).toHaveCount(2);
  await files(page).getByRole("treeitem", { name: "README.md" }).dblclick();
  await expect(tabs).toHaveCount(3);
  menu = await menuOf(page, tabs.first(), "Terminal");
  await menu.getByRole("menuitem", { name: "Replace with" }).click();
  const sub = page.getByRole("menu", { name: "Replace with" });
  await expect(sub.getByRole("menuitem").first()).toBeFocused();
  await park(page);
  await shot("menu-tab-pair-submenu", await around(page, menu, sub), HANGS);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);

  // A file's tab has the same menu, under its own name.
  const file = tabs.filter({ hasText: "README.md" });
  menu = await menuOf(page, file, "File");
  await shot("menu-tab-file", await around(page, menu, file), HANGS);
  await page.keyboard.press("Escape");

  // With more than one Claude account in use, a terminal's menus say which it runs as: put in
  // the store as the service's `spaces` and `terminals` leave it (the mock has one account).
  await hive(
    page,
    `store.useHive.setState((s) => {
      const work = { name: "Work", config_dir: "/home/mock/.hive/accounts/work" };
      const [id] = Object.keys(s.terminals);
      const first = s.spaces[0];
      return {
        settings: { ...s.settings, claude: { ...s.settings.claude, accounts: [work] } },
        spaces: [...s.spaces, { ...first, id: "inventory", name: "Work", env: { ...first.env, claude_account: work.config_dir } }],
        terminals: { ...s.terminals, [id]: { ...s.terminals[id], account: "Work" } },
      };
    })`,
  );
  menu = await menuOf(page, tabs.first(), "Terminal");
  await expect(menu.locator(".menu-note")).toHaveText("Claude account: Work");
  await shot("menu-tab-account-note", menu, HANGS);
});

state(AREA, "menus: at the window's edges", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  const row = files(page).getByRole("treeitem", { name: "package.json" });
  const box = await row.boundingBox();
  if (!box) throw new Error("the file is not listed");
  // By the right edge: the menu is kept inside the window, left of the pointer.
  await page.mouse.click(box.x + box.width - 4, box.y + box.height / 2, { button: "right" });
  let menu = page.getByRole("menu", { name: "package.json" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("menu-at-right-edge", await around(page, menu, row), HANGS);
  await page.keyboard.press("Escape");
  // In a short window, by its bottom: the menu is kept above the edge.
  await page.setViewportSize({ width: 1440, height: 420 });
  const low = files(page).getByRole("treeitem", { name: "tsconfig.json" });
  await low.scrollIntoViewIfNeeded();
  await low.click({ button: "right" });
  menu = page.getByRole("menu", { name: "tsconfig.json" });
  await expect(menu).toBeVisible();
  await page.mouse.move(720, 10);
  await shot("menu-at-bottom-edge", await around(page, menu, low), HANGS);
});

state(AREA, "menus: a line's, a table's and the agents to send to", "/", async (page, shot) => {
  await worktree(page, /^fix-login/).click();
  // A table's cell.
  const listed = files(page);
  await listed.getByRole("treeitem", { name: "data" }).click();
  await listed.getByRole("treeitem", { name: "orders.csv" }).click();
  const grid = page.getByRole("region", { name: "data/orders.csv" }).getByRole("table");
  const cell = grid.getByRole("cell").nth(5);
  await cell.click({ button: "right" });
  let menu = page.getByRole("menu", { name: "Table" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("menu-table", menu, HANGS);
  await page.keyboard.press("Escape");

  // A line's number in the editor, and the answer by the line.
  await panelTab(page, "Diff").click();
  const diff = panel(page);
  for (const name of ["src", "auth"])
    await diff
      .getByRole("treeitem")
      .filter({ has: page.getByText(name, { exact: true }) })
      .click();
  await diff.getByRole("treeitem", { name: /session\.ts/ }).click();
  const view = page.getByRole("region", { name: "src/auth/session.ts" });
  await view.getByRole("button", { name: "Edit", exact: true }).click();
  const number = view.locator(".cm-lineNumbers .cm-gutterElement").filter({ hasText: /^10$/ });
  await number.scrollIntoViewIfNeeded();
  await number.click({ button: "right" });
  menu = page.getByRole("menu", { name: "Line 10" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("menu-line", await around(page, menu, number), HANGS);
  await menu.getByRole("menuitem", { name: "Who wrote this line?" }).click();
  const popover = page.getByRole("dialog", { name: "Who wrote this line?" });
  await expect(popover).toContainText("No session recorded for this line.");
  await park(page);
  await shot("popover-line-author", await around(page, popover, number), HANGS);
  await page.keyboard.press("Escape");

  // Two agents in the worktree and a comment to send: the button lists them.
  for (const title of ["fix the login", "write the tests"]) {
    await terminal(page);
    await typeLine(page, "claude");
    await typeLine(page, `title ${title}`);
    await expect(tabBar(page).getByRole("tab", { name: title })).toBeVisible();
  }
  await page.evaluate(async () => {
    const [store, index] = ["/src/store.ts", "/src/transport/index.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { transport } = await import(/* @vite-ignore */ index);
    const worktree = useHive.getState().selection;
    await transport.addComment(worktree, "src/auth/session.ts", 39, 39, "rename this");
  });
  await panelTab(page, "Comments").click();
  const send = panel(page)
    .getByRole("region", { name: "Open" })
    .getByRole("button", { name: "Send" });
  await send.click();
  menu = page.getByRole("menu", { name: "Send to agent" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("menu-send-to-agent", await around(page, menu, send), HANGS);
});

state(AREA, "menus: a session's accounts", "/", async (page, shot) => {
  await worktree(page, "main").first().click();
  await panelTab(page, "Sessions").click();
  // "Continue in" shows with a second Claude account: put in the store as the service's
  // settings leave it (the mock starts with one).
  await hive(
    page,
    `store.useHive.setState((s) => ({
      settings: { ...s.settings, claude: { ...s.settings.claude, accounts: [
        { name: "Work", config_dir: "/home/mock/.hive/accounts/work" },
        { name: "Personal", config_dir: "/home/mock/.hive/accounts/personal" },
      ] } },
    }))`,
  );
  await panel(page).getByRole("button", { name: "Actions for Checkout totals" }).click();
  const menu = page.getByRole("menu", { name: /^Session/ });
  await menu.getByRole("menuitem", { name: "Continue in", exact: true }).click();
  const sub = page.getByRole("menu", { name: "Continue in" });
  await expect(sub.getByRole("menuitem").first()).toBeFocused();
  await park(page);
  await shot("menu-session-continue-in", await around(page, menu, sub), HANGS);
});

// ── The select and the number field ──────────────────────────────────────────────────────────

async function settings(page: Page, section: string) {
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: section, exact: true }).click();
  return dialog;
}

state(AREA, "select: closed, open, grouped, moved by keys", "/", async (page, shot, theme) => {
  await expect(tree(page)).toBeVisible();
  const dialog = await settings(page, "Appearance");
  const select = dialog.getByRole("combobox", { name: "Theme" });
  await park(page);
  await shot("select-closed", select, 12);
  await tabTo(page, select);
  await shot("select-focus", select, 12);
  await select.hover();
  await shot("select-hover", select, 12);
  await park(page);

  // Open: groups with their headings, the chosen option ticked, the active one marked.
  await page.keyboard.press("Enter");
  const list = page.getByRole("listbox", { name: "Theme" });
  await expect(list).toBeVisible();
  await shot("select-open-grouped", await around(page, select, list), HANGS);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await shot("select-option-active", await around(page, select, list), HANGS);
  await list.getByRole("option").first().hover();
  await shot("select-option-hover", await around(page, select, list), HANGS);
  await park(page);
  // Typing a letter moves to the option that starts with it.
  await page.keyboard.type("d");
  await shot("select-typeahead", await around(page, select, list), HANGS);
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  // The keys above only moved the active option: the theme under test is still set.
  await expect(page.locator("html")).toHaveAttribute(
    "data-appearance",
    theme.id === "one-dark" ? "dark" : "light",
  );
});

state(AREA, "select: a long option, and a list that opens upward", "/", async (page, shot) => {
  await expect(tree(page)).toBeVisible();
  const dialog = await settings(page, "Appearance");
  const select = dialog.getByRole("combobox", { name: "Diff colors" });
  await select.scrollIntoViewIfNeeded();
  await select.click();
  let list = page.getByRole("listbox", { name: "Diff colors" });
  await expect(list).toBeVisible();
  await park(page);
  await shot("select-long-option", await around(page, select, list), HANGS);
  await page.keyboard.press("Escape");

  // In a short window, a select near the bottom: its list opens above it.
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 1440, height: 560 });
  const space = await spaceDialog(page, "New space…");
  const gh = space.getByRole("combobox", { name: "GitHub account" });
  await gh.scrollIntoViewIfNeeded();
  await gh.click();
  list = page.getByRole("listbox", { name: "GitHub account" });
  await expect(list).toBeVisible();
  await park(page);
  await shot("select-opens-upward", await around(page, gh, list), HANGS);
});

state(
  AREA,
  "select: a disabled option",
  "/?mock=remote",
  async (page, shot, theme) => {
    await themed(page, theme);
    await expect(page.locator(".hosts-item")).toHaveText("1 host");
    const dialog = await settings(page, "Sharing");
    const form = dialog.locator("form.sharing");
    const select = form.getByRole("combobox", { name: "Unix group" });
    await select.click();
    const list = page.getByRole("listbox", { name: "Unix group" });
    await expect(list.getByRole("option", { name: "Pick a group" })).toBeVisible();
    await park(page);
    await shot("select-option-disabled", await around(page, select, list), HANGS);
  },
  { connected: false },
);

state(AREA, "number field", "/", async (page, shot) => {
  await expect(tree(page)).toBeVisible();
  const dialog = await settings(page, "Terminal");
  const field = dialog.getByLabel("Font size", { exact: true });
  const stepper = dialog
    .locator(".stepper")
    .filter({ has: page.getByLabel("Font size", { exact: true }) });
  const label = dialog.getByText("Font size", { exact: true });
  const whole = () => around(page, label, stepper);
  // Empty is the setting's own default (the theme's size).
  await park(page);
  await shot("number-input-empty", await whole(), 12);
  await field.fill("14");
  await shot("number-input-focus", await whole(), 12);
  await dialog.getByRole("button", { name: "Increase Font size" }).hover();
  await shot("number-input-button-hover", await whole(), 12);
  await field.fill("32");
  await expect(dialog.getByRole("button", { name: "Increase Font size" })).toBeDisabled();
  await park(page);
  await shot("number-input-max", await whole(), 12);
  await field.fill("8");
  await expect(dialog.getByRole("button", { name: "Decrease Font size" })).toBeDisabled();
  await shot("number-input-min", await whole(), 12);
  await field.blur();
  await shot("number-input-filled", await whole(), 12);
});

// ── Toasts ───────────────────────────────────────────────────────────────────────────────────

/** A confirmation fades by itself (and `shot` ends every animation): kept still for a picture. */
const stillToasts = (page: Page) =>
  page.addStyleTag({ content: '.toast[data-kind="info"] { animation: none !important; }' });

state(AREA, "toasts: a refusal, a confirmation, a stack", "/", async (page, shot) => {
  await stillToasts(page);
  // A project with a terminal open cannot be removed: the service's refusal is a toast.
  await worktree(page, /^fix-login/).click();
  await terminal(page);
  let menu = await menuOf(page, project(page, "shop"), "Project");
  await menu.getByRole("menuitem", { name: "Remove project…" }).click();
  await (await confirm(page, "Remove project?")).getByRole("button", { name: "Remove" }).click();
  const refused = toasts(page).locator(".toast", { hasText: "close its terminals first" });
  await expect(refused).toBeVisible();
  await park(page);
  await shot("toast-error", refused, HANGS);
  await refused.getByRole("button", { name: "Dismiss" }).hover();
  await shot("toast-close-hover", refused, HANGS);
  await park(page);

  // A confirmation under it: the newest is at the bottom.
  menu = await menuOf(page, worktree(page, /^fix-login/), /^Worktree/);
  await menu.getByRole("menuitem", { name: "Copy path" }).click();
  const copied = toasts(page).locator(".toast", { hasText: "Copied" });
  await expect(copied).toBeVisible();
  await shot("toast-stack", toasts(page), HANGS);
  await refused.getByRole("button", { name: "Dismiss" }).click();
  await expect(copied).toBeVisible();
  await shot("toast-info", copied, HANGS);
});

state(AREA, "toasts: long texts and many", "/", async (page, shot) => {
  await stillToasts(page);
  await expect(tree(page)).toBeVisible();
  // No path of the mock gives texts this long: shown as the app shows any
  // notice (`showNotice`).
  await hive(
    page,
    `store.showNotice("error", "git worktree add failed: fatal: '/home/user/projects/shop/.claude/worktrees/a-very-long-worktree-name-that-goes-on-and-on-without-a-single-space-to-break-at' already exists and is not an empty directory");
     store.showNotice("info", "Copied /home/user/projects/shop/.claude/worktrees/a-very-long-worktree-name-that-goes-on-and-on-without-a-single-space-to-break-at");
     store.showNotice("error", "The pull request could not be merged: the base branch requires all conversations on code to be resolved, and 2 of 5 required status checks are still pending (build, e2e)");`,
  );
  // Three at most show: a fourth drops the oldest.
  await expect(toasts(page).locator(".toast")).toHaveCount(3);
  await park(page);
  await shot("toast-long-stack", toasts(page), HANGS);
});

state(AREA, "confirm: a plugin view's danger button", "/?views=on", async (page, shot) => {
  await worktree(page, /^fix-login/)
    .first()
    .click();
  await panel(page).getByRole("tab", { name: "Containers" }).click();
  const view = panel(page).getByRole("region", { name: "Containers" });
  await view.getByRole("button", { name: "Remove stopped" }).click();
  const dialog = await confirm(page, "Remove stopped?");
  await park(page);
  await shot("confirm-plugin-danger", dialog, AROUND);
});
