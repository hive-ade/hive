import { HOME } from "../host";
import { pickTheme } from "../theme";
import { expect as expectSoon, type Locator, type Page, type Shot, state, test } from "./shots";

// The right panel's views (33.6): the rail, the panel's frame and widths, and every view with
// its states, on the mock transport. A state the mock's data does not give is reached by a
// service message applied to the store (`apply`), by setting the store (`set`), or by holding a
// request of the page's transport (`hold`), each through a dev-server import as `e2e/theme.ts`
// does; `inventory.md` says which.

// Long paths (a terminal, a dialog, a dozen pictures) on a machine other runs share: each
// wait and each path get more time than the config's.
test.describe.configure({ timeout: 240_000 });
const expect = expectSoon.configure({ timeout: 30_000 });

const AREA = "panel";
const SHOP = "/home/user/projects/shop";
const FIX_LOGIN = `${SHOP}/.claude/worktrees/fix-login`;

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const side = (page: Page) => page.getByRole("complementary", { name: "Side panel" });
const rail = (page: Page) => side(page).getByRole("tablist", { name: "Panel" });
/** The open view's content, named as its rail icon. */
const region = (page: Page, label: string) => side(page).getByRole("region", { name: label });
const files = (page: Page) => side(page).getByRole("tree", { name: "Files" });

/** The time every picture is taken at: what a state says of "now" never changes between runs. */
const NOW = new Date("2026-12-19T15:00:00Z");

/**
 * A state of this area, with the clock stopped at `NOW` before the app loads (an "Updated now",
 * a running job's duration and a comment's age stay as they are however long the path takes);
 * the pointer is parked on the title bar before each picture.
 */
function panel(
  title: string,
  url: string,
  reach: (page: Page, shot: Shot, hover: Shot) => Promise<void>,
) {
  state(
    AREA,
    title,
    // A small file first: the harness opens the page before the clock can be set.
    "/@vite/client",
    async (page, shot, theme) => {
      await page.clock.setFixedTime(NOW);
      await page.goto(url);
      // The service's state, or the hosts' count where there are several.
      await expect(page.locator(".statusbar")).toContainText(/connected|\d+ hosts?/);
      await pickTheme(page, theme.id);
      const parked: Shot = async (name, target, pad) => {
        await page.mouse.move(700, 17);
        await shot(name, target, pad);
      };
      // `hover` keeps the pointer where the state put it.
      await reach(page, parked, shot);
    },
    { connected: false },
  );
}

/** Selects `worktree` in the sidebar (shop's for a name both projects have). */
const select = (page: Page, worktree: string) =>
  tree(page).getByRole("button", { name: worktree, exact: true }).first().click();

/** Shows the view `label` of `worktree`. */
async function show(page: Page, worktree: string, label: string) {
  await select(page, worktree);
  await rail(page).getByRole("tab", { name: label }).click();
  await expect(side(page).locator(".panel-title")).toHaveText(label);
}

/** Applies a service message to the store, as the service's would be. */
const apply = (page: Page, message: object) =>
  page.evaluate(async (message) => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    apply(message);
  }, message);

/** Sets part of the store. */
const set = (page: Page, part: object) =>
  page.evaluate(async (part) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState(part);
  }, part);

/** Holds the transport's requests `names`: the service never answers them (a view's "Loading…"). */
const hold = (page: Page, ...names: string[]) =>
  page.evaluate(async (names) => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    for (const name of names) transport[name] = async () => {};
  }, names);

/** The panel `width` pixels wide, as the resize handle leaves it. */
const widen = (page: Page, width: number) => set(page, { panelWidth: width });

/** The folder `name` of a files tree. */
const folder = (page: Page, name: string) =>
  files(page)
    .getByRole("treeitem")
    .filter({ has: page.getByText(name, { exact: true }) });

/** Opens the folders `names` of the shown files tree, in order. */
async function unfold(page: Page, ...names: string[]) {
  for (const name of names) {
    await folder(page, name).click();
    await expect(folder(page, name)).toHaveAttribute("aria-expanded", "true");
  }
}

/** A new terminal in the selected worktree, with `lines` typed into its fake shell. */
async function terminal(page: Page, ...lines: string[]) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
  for (const line of lines) {
    await page.keyboard.type(line);
    await page.keyboard.press("Enter");
  }
}

/**
 * The keyboard's focus on `target`, shown with its ring: Option+Tab and back (WebKit's plain Tab
 * skips buttons, as Safari's does without "full keyboard access"), so the engine takes the
 * focus for the keyboard's.
 */
async function focusByKey(page: Page, target: Locator) {
  await target.focus();
  await page.keyboard.press("Alt+Tab");
  await page.keyboard.press("Alt+Shift+Tab");
  await expect(target).toBeFocused();
}

/**
 * What a picture of several elements clips to: an unseen box over all of `parts` (the harness
 * clips to one element).
 */
async function around(page: Page, ...parts: Locator[]): Promise<Locator> {
  const boxes = [];
  for (const part of parts) {
    const box = await part.boundingBox();
    if (!box) throw new Error("a part of the picture is not shown");
    boxes.push(box);
  }
  await page.evaluate((boxes) => {
    document.getElementById("inventory-box")?.remove();
    const left = Math.min(...boxes.map((b) => b.x));
    const top = Math.min(...boxes.map((b) => b.y));
    const right = Math.max(...boxes.map((b) => b.x + b.width));
    const bottom = Math.max(...boxes.map((b) => b.y + b.height));
    const box = document.createElement("div");
    box.id = "inventory-box";
    box.style.cssText = `position:fixed;pointer-events:none;left:${left}px;top:${top}px;width:${right - left}px;height:${bottom - top}px`;
    document.body.append(box);
  }, boxes);
  return page.locator("#inventory-box");
}

/**
 * Takes the focus out of a text field whose caret is not what the picture is of: the caret
 * blinks, and no picture taken while it does is the same twice.
 */
const blur = (page: Page) =>
  page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });

/** The rail's icons, without the empty rail below them. */
const icons = (page: Page) =>
  around(page, rail(page).getByRole("tab").first(), rail(page).getByRole("tab").last());

// --- The rail and the panel's frame --------------------------------------------------------

panel("the frame with nothing selected", "/", async (page, shot) => {
  await expect(side(page).locator(".right-panel-empty")).toBeVisible();
  await shot("frame-nothing-selected", side(page), 0);
  await shot("frame-window");
});

panel("the rail's icons", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Files");
  await expect(files(page).getByRole("treeitem").first()).toBeVisible();
  await shot("rail-files-selected", await icons(page), 6);
  await rail(page).getByRole("tab", { name: "Scripts" }).hover();
  await hover("rail-icon-hover", await icons(page), 6);
  // The keyboard on the rail: ↓ moves, selecting as it goes, and the ring follows.
  await rail(page).getByRole("tab", { name: "Files" }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(rail(page).getByRole("tab", { name: "Diff" })).toBeFocused();
  await shot("rail-icon-focus", await icons(page), 6);
  // The bar's close button.
  const close = side(page).locator(":scope > .bar .ghost");
  await shot("bar-default", side(page).locator(":scope > .bar"), 4);
  await close.hover();
  await hover("bar-close-hover", side(page).locator(":scope > .bar"), 4);
  await focusByKey(page, close);
  await shot("bar-close-focus", side(page).locator(":scope > .bar"), 4);
});

panel("the view closed: the rail alone", "/", async (page, shot) => {
  await show(page, "fix-login", "Files");
  await side(page).locator(":scope > .bar .ghost").click();
  await expect(side(page).locator(".panel-title")).toHaveCount(0);
  await shot("frame-closed-window");
  await shot("rail-closed", await icons(page), 24);
});

panel("the rail with a plugin's view", "/?views=on", async (page, shot) => {
  await show(page, "fix-login", "Containers");
  await expect(region(page, "Containers").locator(".plugin-row").first()).toBeVisible();
  await shot("rail-plugin-view", await icons(page), 6);
});

panel("the rail of a folder project", "/", async (page, shot) => {
  await page.getByTitle(/^Add project/).click();
  const dialog = page.getByRole("dialog", { name: "Add project" });
  await dialog.getByLabel("Folder", { exact: true }).fill("/home/user/projects/notes");
  await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
  await dialog.getByLabel("Folder", { exact: true }).press("Enter");
  await expect(dialog).toHaveCount(0);
  await tree(page).getByRole("button", { name: "notes", exact: true }).click();
  await expect(rail(page).getByRole("tab")).toHaveCount(2);
  await expect(side(page).getByRole("treeitem", { name: "todo.md" })).toBeVisible();
  await shot("frame-folder-project", side(page), 0);
});

panel("the resize handle", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Files");
  const handle = side(page).getByRole("separator", { name: "Resize the side panel" });
  // The edge's whole height: its line starts below the panel's bar (36.7).
  await handle.hover();
  await hover("resize-handle-hover", handle, 24);
  await focusByKey(page, handle);
  await shot("resize-handle-focus", handle, 24);
});

// --- Files ---------------------------------------------------------------------------------

panel("files: the tree of a worktree", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Files");
  await expect(files(page).getByRole("treeitem", { name: "README.md" })).toBeVisible();
  // Folders closed: a changed folder's counts and dot, the ignored entries dimmed.
  await shot("files-tree-closed", side(page), 0);
  await unfold(page, "src", "auth");
  await shot("files-tree-open", side(page), 0);
  const row = files(page).getByRole("treeitem", { name: "README.md" });
  await row.hover();
  await hover("files-row-hover", await around(page, row, folder(page, "tests")), 4);
  // The keyboard in the tree: the active row, the tree focused.
  await focusByKey(page, files(page));
  await page.keyboard.press("ArrowDown");
  await shot(
    "files-row-active",
    await around(page, folder(page, "src"), folder(page, "checkout")),
    0,
  );
  // A file open in the middle is the selected row.
  await files(page)
    .getByRole("treeitem", { name: /session\.ts/ })
    .click();
  await expect(page.getByRole("region", { name: "src/auth/session.ts" })).toBeVisible();
  await shot(
    "files-row-selected",
    await around(page, folder(page, "src"), folder(page, "checkout")),
    0,
  );
});

panel("files: what git ignores, opened", "/", async (page, shot) => {
  await show(page, "fix-login", "Files");
  await unfold(page, "node_modules", "react");
  await expect(files(page).getByRole("treeitem", { name: "index.js" })).toBeVisible();
  await shot(
    "files-ignored-open",
    await around(page, folder(page, "docs"), folder(page, "src")),
    0,
  );
});

panel("files: every status, and a deleted file", "/", async (page, shot) => {
  await show(page, "refactor-auth", "Files");
  await unfold(page, "assets", "src", "auth", "legacy", "middleware");
  await expect(files(page).getByRole("treeitem", { name: /jwt\.ts/ })).toBeVisible();
  await shot("files-statuses", side(page), 0);
});

panel("files: many files, scrolled", "/", async (page, shot) => {
  await show(page, "main", "Files");
  await unfold(page, "src", "icons");
  const scroller = side(page).locator(".files-tree");
  await scroller.evaluate((e) => {
    e.scrollTop = 2000;
  });
  await expect(files(page).getByRole("treeitem", { name: "icon-180.tsx" })).toBeVisible();
  // The pointer over the list, so the scrollbar's thumb shows.
  await scroller.hover();
  await shot("files-many-scrolled", side(page), 0);
});

panel("files: long names and a deep path", "/", async (page, shot) => {
  await select(page, "fix-login");
  await terminal(
    page,
    "touch a-file-with-a-very-long-name-that-does-not-fit-the-panel-at-its-default-width.config.ts",
    "touch packages/application/services/authentication/providers/enterprise/saml/metadata/descriptor.ts",
  );
  await rail(page).getByRole("tab", { name: "Files" }).click();
  await unfold(
    page,
    "packages",
    "application",
    "services",
    "authentication",
    "providers",
    "enterprise",
    "saml",
    "metadata",
  );
  await expect(files(page).getByRole("treeitem", { name: "descriptor.ts" })).toBeVisible();
  await shot("files-long-names", side(page), 0);
  await widen(page, 280);
  await shot("files-long-names-narrow", side(page), 0);
});

panel("files: the list cut short", "/", async (page, shot) => {
  await show(page, "fix-login", "Files");
  await expect(files(page).getByRole("treeitem", { name: "README.md" })).toBeVisible();
  await apply(page, {
    type: "files",
    path: FIX_LOGIN,
    files: ["README.md", "package.json"],
    ignored: [],
    truncated: true,
  });
  await expect(side(page).getByText("Too many files: the list is cut short.")).toBeVisible();
  await shot("files-truncated", side(page).locator(".panel-view"), 0);
});

panel("files: the search field and its switch", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Files");
  const bar = side(page).locator(".files-search");
  const field = page.getByRole("searchbox", { name: "Find files" });
  await shot("files-search-empty", bar, 4);
  await field.click();
  await shot("files-search-focus", bar, 4);
  await field.fill("session");
  await expect(page.getByRole("button", { name: "Clear search" })).toBeVisible();
  await shot("files-search-typed", bar, 4);
  await blur(page);
  await page.getByRole("button", { name: "Clear search" }).hover();
  await hover("files-search-clear-hover", bar, 4);
  await side(page).getByRole("button", { name: "Contents" }).hover();
  await hover("files-search-switch-hover", bar, 4);
  await focusByKey(page, side(page).getByRole("button", { name: "Contents" }));
  await shot("files-search-switch-focus", bar, 4);
});

panel("files: a search by name", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Files");
  const field = page.getByRole("searchbox", { name: "Find files" });
  await field.fill("s");
  const results = side(page).getByRole("list", { name: "Matching files" });
  await expect(results.getByRole("button").first()).toBeVisible();
  await blur(page);
  await shot("files-names-results", side(page), 0);
  await results.getByRole("button").nth(1).hover();
  await hover("files-names-row-hover", results.getByRole("button").nth(1), 6);
  await field.fill("nothing-like-this");
  await expect(side(page).getByText("No file name holds")).toBeVisible();
  await blur(page);
  await shot("files-names-none", side(page).locator(".panel-view"), 0);
});

panel("files: a search by name with too many results", "/", async (page, shot) => {
  await show(page, "fix-login", "Files");
  await expect(files(page).getByRole("treeitem", { name: "README.md" })).toBeVisible();
  await apply(page, {
    type: "files",
    path: FIX_LOGIN,
    files: Array.from(
      { length: 620 },
      (_, i) => `src/icons/icon-${String(i).padStart(3, "0")}.tsx`,
    ),
    ignored: [],
    truncated: false,
  });
  await page.getByRole("searchbox", { name: "Find files" }).fill("icon");
  const results = side(page).getByRole("list", { name: "Matching files" });
  await expect(results.getByRole("button").first()).toBeVisible();
  await results.evaluate((e) => {
    e.scrollTop = e.scrollHeight;
  });
  await expect(side(page).getByText("Showing 500 of 620 files")).toBeVisible();
  await blur(page);
  await shot("files-names-limit", side(page).locator(".panel-view"), 0);
});

panel("files: a search in the contents", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Files");
  await side(page).getByRole("button", { name: "Contents" }).click();
  const field = page.getByRole("searchbox", { name: "Find files" });
  await shot("files-contents-empty", side(page).locator(".files-search"), 4);
  await field.fill("value");
  const results = side(page).getByRole("list", { name: "Matching lines" });
  await expect(results.locator("mark").first()).toBeVisible();
  await blur(page);
  await shot("files-contents-results", side(page), 0);
  await results.locator(".result-line").first().hover();
  await hover("files-contents-line-hover", results.locator("li").first(), 4);
  await field.fill("nothing-like-this");
  await expect(side(page).getByText("No file holds")).toBeVisible();
  await blur(page);
  await shot("files-contents-none", side(page).locator(".panel-view"), 0);
  // The service's refusal, and a list it cut short.
  await apply(page, {
    type: "search_results",
    worktree: FIX_LOGIN,
    query: "nothing-like-this",
    matches: [],
    truncated: false,
    error: "rg: regex parse error: unclosed group",
  });
  await expect(side(page).locator(".panel-error")).toBeVisible();
  await shot("files-contents-error", side(page).locator(".panel-view"), 0);
  await apply(page, {
    type: "search_results",
    worktree: FIX_LOGIN,
    query: "nothing-like-this",
    matches: Array.from({ length: 6 }, (_, i) => ({
      path: i < 3 ? "src/auth/session.ts" : "src/server.ts",
      line: 10 + i * 7,
      text: `  const nothing-like-this = ${i};`,
    })),
    truncated: true,
    error: null,
  });
  await expect(side(page).getByText("Too many matches")).toBeVisible();
  await shot("files-contents-truncated", side(page).locator(".panel-view"), 0);
});

panel("files: the contents search while the service looks", "/", async (page, shot) => {
  await show(page, "fix-login", "Files");
  await hold(page, "searchFiles");
  await side(page).getByRole("button", { name: "Contents" }).click();
  await page.getByRole("searchbox", { name: "Find files" }).fill("value");
  await expect(side(page).getByText("Searching…")).toBeVisible();
  await blur(page);
  await shot("files-contents-searching", side(page).locator(".panel-view"), 0);
});

// --- Diff ----------------------------------------------------------------------------------

/** The changes of `path` as the store has them, sent again with `patch` over them. */
const changed = (page: Page, path: string, patch: object) =>
  page.evaluate(
    async ([path, patch]) => {
      const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
      const { useHive } = await import(/* @vite-ignore */ store);
      const { apply } = await import(/* @vite-ignore */ reduce);
      apply({
        type: "changes",
        ...useHive.getState().changes[path as string],
        ...(patch as object),
      });
    },
    [path, patch] as const,
  );

/** Changes in every worktree asked about so far, so the Diff has rows and their boxes. */
const someChanges = async (page: Page) => {
  const paths = await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    return Object.keys(useHive.getState().changes);
  });
  const file = (path: string, added: number, removed: number) => ({
    path,
    status: "modified",
    old_path: null,
    added,
    removed,
    staged: "no",
    class: "docs",
  });
  const two = [file("README.md", 4, 1), file("package.json", 1, 1)];
  for (const path of paths) await changed(page, path, { files: two, added: 5, removed: 2 });
  // In their group of the reading order (37.14), whose row is one more.
  await expect(files(page).getByRole("treeitem", { name: /^Docs and settings/ })).toBeVisible();
  await expect(files(page).getByRole("treeitem")).toHaveCount(3);
};

const summary = (page: Page) => side(page).locator(".files-summary");
const commitBox = (page: Page) => side(page).getByRole("region", { name: "Commit" });
/** A row of the Diff tree by its file's name. */
const diffRow = (page: Page, name: string) =>
  files(page).getByRole("treeitem", { name: new RegExp(name.replaceAll(".", "\\.")) });

panel("diff: a worktree's changes, staged and seen", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Diff");
  await expect(summary(page)).toContainText("2 files changed");
  // Folders closed: each sums its files' counts.
  await shot("diff-closed", side(page), 0);
  await unfold(page, "src", "auth");
  await shot("diff-open", side(page), 0);
  const rows = await around(page, folder(page, "src"), diffRow(page, "session.ts"));
  await diffRow(page, "constants.ts").hover();
  await hover("diff-row-hover", rows, 0);
  await files(page).getByRole("button", { name: "Seen: src/auth/constants.ts" }).hover();
  await hover("diff-row-eye-hover", rows, 0);
  await focusByKey(page, files(page));
  await page.keyboard.press("ArrowDown");
  await shot("diff-row-active", rows, 0);
  // One file staged, the other seen: the header's box is mixed, each count follows.
  await files(page).getByRole("checkbox", { name: "Stage src/auth/session.ts" }).click();
  await expect(commitBox(page)).toContainText("1 of 2 staged");
  await files(page).getByRole("button", { name: "Seen: src/auth/constants.ts" }).click();
  await expect(side(page).locator(".files-seen-count")).toHaveText("1 of 2 seen");
  await shot("diff-staged-seen", side(page), 0);
  // "Unseen only", then nothing left unseen.
  const filter = side(page).getByRole("button", { name: "Unseen only" });
  await filter.hover();
  await hover("diff-unseen-hover", side(page).locator(".files-seen"), 4);
  await filter.click();
  await expect(diffRow(page, "constants.ts")).toHaveCount(0);
  await shot("diff-unseen-only", side(page), 0);
  await files(page).getByRole("button", { name: "Seen: src/auth/session.ts" }).click();
  await expect(side(page).getByText("Every changed file is seen.")).toBeVisible();
  await shot("diff-unseen-none", side(page), 0);
  // Both off again, for the commit box.
  await filter.click();
  await files(page).getByRole("button", { name: "Seen: src/auth/session.ts" }).click();
  // A message makes the commit possible.
  await commitBox(page).getByLabel("Commit message").fill("Keep the session longer");
  await blur(page);
  await shot("diff-commit-ready", commitBox(page), 4);
  await commitBox(page).getByRole("button", { name: "Commit" }).hover();
  await hover("diff-commit-hover", commitBox(page), 4);
  await focusByKey(page, commitBox(page).getByRole("button", { name: "Push…" }));
  await shot("diff-push-focus", commitBox(page), 4);
  // The commit running, then refused, as git said it.
  await set(page, { git: { [FIX_LOGIN]: { busy: "commit", error: null } } });
  await expect(commitBox(page).getByRole("button", { name: "Committing…" })).toBeVisible();
  await shot("diff-commit-busy", commitBox(page), 4);
  await apply(page, {
    type: "git_failed",
    worktree: FIX_LOGIN,
    action: "commit",
    message:
      "husky - pre-commit hook exited with code 1\n\nsrc/auth/session.ts:39:3 lint/style/useConst\n  This let declares a variable that is only assigned once.",
  });
  await expect(commitBox(page).getByRole("alert")).toBeVisible();
  await shot("diff-commit-error", commitBox(page), 4);
});

panel("diff: a file changed since it was seen, and one partly staged", "/", async (page, shot) => {
  await show(page, "fix-login", "Diff");
  await unfold(page, "src", "auth");
  await files(page).getByRole("button", { name: "Seen: src/auth/session.ts" }).click();
  await expect(side(page).locator(".files-seen-count")).toHaveText("1 of 2 seen");
  await terminal(page, "write src/auth/session.ts edited");
  await expect(diffRow(page, "session.ts").locator(".seen-changed")).toBeVisible();
  // Partly staged, as `git add -p` leaves a file.
  await page.evaluate(async (path) => {
    const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { apply } = await import(/* @vite-ignore */ reduce);
    const changes = useHive.getState().changes[path];
    const files = changes.files.map((f: { path: string }) =>
      f.path.endsWith("constants.ts") ? { ...f, staged: "partly" } : f,
    );
    apply({ type: "changes", ...changes, files });
  }, FIX_LOGIN);
  await expect(commitBox(page)).toContainText("1 of 2 staged");
  await shot("diff-changed-since-seen", side(page), 0);
});

panel("diff: every status", "/", async (page, shot) => {
  await show(page, "refactor-auth", "Diff");
  await expect(summary(page)).toContainText("5 files changed");
  await unfold(page, "assets", "src", "auth", "legacy", "middleware");
  await shot("diff-statuses", side(page), 0);
});

panel("diff: a new file", "/", async (page, shot) => {
  await show(page, "feat-checkout", "Diff");
  await expect(summary(page)).toContainText("2 files changed");
  await unfold(page, "src", "checkout");
  await shot("diff-new-file", side(page), 0);
});

panel("diff: no changes", "/", async (page, shot) => {
  await show(page, "main", "Diff");
  await expect(side(page).locator(".files-summary")).toContainText("No changes");
  await shot("diff-none", side(page), 0);
});

panel("diff: what the changes are compared with", "/", async (page, shot, hover) => {
  await show(page, "refactor-auth", "Diff");
  const base = side(page).getByRole("combobox", { name: "Compare with" });
  await expect(base).toHaveText("main");
  await base.hover();
  await hover("diff-base-hover", summary(page), 4);
  await focusByKey(page, base);
  await shot("diff-base-focus", summary(page), 4);
  await base.click();
  const list = page.getByRole("listbox");
  await expect(page.getByRole("option")).toHaveCount(6);
  await shot("diff-base-menu", await around(page, summary(page), list), 12);
  await page.getByRole("option", { name: "Since fix login redirect's last turn" }).hover();
  await hover("diff-base-menu-hover", await around(page, summary(page), list), 12);
  await page.getByRole("option", { name: "Since fix login redirect's last turn" }).click();
  await expect(summary(page)).toContainText("1 file changed");
  // The longest label: the summary's line with it.
  await shot("diff-base-turn", side(page).locator(".files-info"), 0);
  await base.click();
  await page.getByRole("option", { name: "A commit…" }).click();
  const picker = page.getByRole("dialog", { name: "Compare with a commit" });
  await expect(picker.locator(".commit-short").first()).toBeVisible();
  await shot("diff-commit-picker", picker, 24);
  await picker.getByRole("combobox", { name: "Filter commits" }).fill("depend");
  await expect(picker.locator(".commit-short")).toHaveText(["c3d4e5f"]);
  await shot("diff-commit-picker-filtered", picker, 24);
  await picker.getByRole("combobox", { name: "Filter commits" }).fill("no such commit");
  await expect(picker.locator(".commit-short")).toHaveCount(0);
  await shot("diff-commit-picker-none", picker, 24);
  await picker.getByRole("combobox", { name: "Filter commits" }).fill("depend");
  await page.keyboard.press("Enter");
  await expect(base).toHaveText("c3d4e5f");
  await shot("diff-base-commit", side(page).locator(".files-info"), 0);
});

panel("diff: the base menu at the panel's narrowest", "/", async (page, shot) => {
  await show(page, "refactor-auth", "Diff");
  await widen(page, 280);
  await side(page).getByRole("combobox", { name: "Compare with" }).click();
  await expect(page.getByRole("option")).toHaveCount(6);
  await shot("diff-base-menu-narrow", await around(page, side(page), page.getByRole("listbox")), 0);
});

panel("diff: a base that fell back, and git's refusal", "/", async (page, shot) => {
  await show(page, "fix-login", "Diff");
  await expect(summary(page)).toContainText("2 files changed");
  // The branch could not be compared with: HEAD is, the reason under the summary, the branch's
  // item disabled.
  await changed(page, FIX_LOGIN, {
    base: "head",
    base_error: "No merge base with main: the branches share no commit",
  });
  await expect(side(page).locator(".files-base-error")).toBeVisible();
  await shot("diff-base-error", side(page).locator(".files-info"), 0);
  await side(page).getByRole("combobox", { name: "Compare with" }).click();
  await expect(page.getByRole("option", { name: "main" })).toBeVisible();
  await shot(
    "diff-base-menu-disabled",
    await around(page, summary(page), page.getByRole("listbox")),
    12,
  );
  await page.keyboard.press("Escape");
  await changed(page, FIX_LOGIN, {
    base: "branch",
    base_error: null,
    files: [],
    added: 0,
    removed: 0,
    error:
      "git status failed: fatal: not a git repository (or any of the parent directories): .git",
  });
  await expect(side(page).locator(".panel-error")).toBeVisible();
  await shot("diff-error", side(page), 0);
});

panel("diff: a jj repository's main worktree", "/", async (page, shot) => {
  await page.evaluate(async (shop) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const projects = useHive.getState().projects;
    useHive.setState({ projects: { ...projects, [shop]: { ...projects[shop], jj: true } } });
  }, SHOP);
  await show(page, "main", "Diff");
  await expect(commitBox(page).getByRole("note")).toBeVisible();
  await shot("diff-jj-note", side(page).locator(".files-info"), 0);
});

// --- Comments ------------------------------------------------------------------------------

/** A review comment of the selected worktree, as the service keeps it. */
const comment = (page: Page, file: string, from: number, to: number, body: string) =>
  page.evaluate(
    async ([file, from, to, body]) => {
      const [store, index] = ["/src/store.ts", "/src/transport/index.ts"];
      const { useHive } = await import(/* @vite-ignore */ store);
      const { transport } = await import(/* @vite-ignore */ index);
      await transport.addComment(useHive.getState().selection, file, from, to, body);
    },
    [file, from, to, body] as const,
  );

panel("comments: none", "/", async (page, shot) => {
  await show(page, "fix-login", "Comments");
  await expect(side(page).locator(".comments .hint")).toBeVisible();
  await shot("comments-none", side(page), 0);
});

panel(
  "comments: open, outdated and resolved, with no agent to send to",
  "/",
  async (page, shot, hover) => {
    await select(page, "fix-login");
    await comment(page, "src/auth/session.ts", 39, 41, "handle the expired token");
    await comment(page, "src/auth/session.ts", 39, 39, "rename this");
    await comment(
      page,
      "src/checkout/payments/providers/stripe/webhooks/handlers/intent.ts",
      1,
      1,
      "A longer comment, to see how its text wraps in the panel: the handler should answer 200 before it does the work, or Stripe sends the event again and the order is charged twice.",
    );
    await comment(page, "src/auth/constants.ts", 1, 1, "why 30 days?");
    await rail(page).getByRole("tab", { name: "Comments" }).click();
    const open = side(page).getByRole("region", { name: "Open" });
    await expect(open.locator(".comment-body")).toHaveCount(4);
    // No agent in the worktree: nothing to send to.
    await shot("comments-open", side(page), 0);
    await open.getByRole("button", { name: "Resolve" }).first().hover();
    await hover("comments-action-hover", open.getByRole("listitem").first(), 4);
    await open.locator(".comment-where").first().hover();
    await hover("comments-where-hover", open.getByRole("listitem").first(), 4);
    await focusByKey(page, open.getByRole("button", { name: "Resolve" }).first());
    await shot("comments-action-focus", open.getByRole("listitem").first(), 4);
    // One being edited.
    await open.getByRole("button", { name: "Edit" }).nth(1).click();
    const field = open.getByRole("textbox", { name: "Edit comment" });
    await expect(field).toBeFocused();
    await shot("comments-editing", open.getByRole("listitem").nth(1), 4);
    await field.fill("rename this to ttlFor");
    await page.keyboard.press("Enter");
    await expect(open.locator(".comment-edited")).toBeVisible();
    // One resolved; one whose code an agent's edit removed.
    await open.getByRole("button", { name: "Resolve" }).last().click();
    await expect(side(page).getByRole("region", { name: "Resolved" })).toBeVisible();
    await terminal(page, "write src/auth/session.ts edited");
    await expect(side(page).getByRole("region", { name: "Outdated" })).toBeVisible();
    await shot("comments-groups", side(page), 0);
  },
);

panel("comments: sent to an agent, or to one of two", "/", async (page, shot, hover) => {
  await select(page, "fix-login");
  await terminal(page, "claude", "title fix the login");
  await comment(page, "src/auth/session.ts", 39, 39, "rename this");
  await rail(page).getByRole("tab", { name: "Comments" }).click();
  const all = side(page).getByRole("button", { name: "Paste all open (1)" });
  await expect(all).toBeEnabled();
  await shot("comments-send-enabled", side(page).locator(".comments-bar"), 4);
  await all.hover();
  await hover("comments-send-hover", side(page).locator(".comments-bar"), 4);
  await terminal(page, "claude", "title write the tests");
  const send = side(page)
    .getByRole("region", { name: "Open" })
    .getByRole("button", { name: "Paste into agent" });
  await send.click();
  const menu = page.getByRole("menu", { name: "Paste into agent" });
  await expect(menu.getByRole("menuitem")).toHaveCount(2);
  await shot("comments-send-menu", await around(page, send, menu), 24);
});

// --- Scripts -------------------------------------------------------------------------------

const scripts = (page: Page) => region(page, "Scripts").locator(".scripts");

panel("scripts: listed by source, one running", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Scripts");
  await expect(scripts(page).locator(".scripts-group .panel-head")).toHaveText([
    /^package\.json/,
    /^Taskfile/,
    /^Makefile/,
  ]);
  await shot("scripts-list", side(page), 0);
  const dev = scripts(page).getByTitle("Run in a new terminal: pnpm run dev");
  await dev.hover();
  await hover("scripts-row-hover", scripts(page).getByRole("region", { name: "package.json" }), 4);
  await focusByKey(page, dev);
  await shot("scripts-row-focus", scripts(page).getByRole("region", { name: "package.json" }), 4);
  await scripts(page).getByRole("button", { name: "Preview" }).hover();
  await hover("scripts-ports-hover", scripts(page).locator(".scripts-ports"), 4);
  await scripts(page)
    .getByRole("button", { name: "Edit this project's scripts in Settings" })
    .hover();
  await hover("scripts-link-hover", scripts(page).locator(".hint").last(), 4);
  // One started: it shows as running until it stops.
  await scripts(page).getByTitle("Run in a new terminal: task db:up").click();
  const running = scripts(page).getByRole("region", { name: "Running" });
  await expect(running.locator(".script")).toHaveCount(1);
  await shot("scripts-running", side(page), 0);
  await running.getByTitle("Stop db:up (sends Ctrl+C)").hover();
  await hover("scripts-running-stop-hover", running, 4);
});

panel("scripts: a project's own, set in Settings", "/", async (page, shot) => {
  await select(page, "fix-login");
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { openModal, useHive } = await import(/* @vite-ignore */ url);
    openModal("settings", Object.keys(useHive.getState().projects)[0]);
  });
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByLabel("New run script name").fill("greet");
  await dialog.getByLabel("New run script command").fill("echo hello-from-greet");
  await dialog.getByRole("button", { name: "Add" }).click();
  await expect(dialog.getByLabel("Command of greet")).toHaveValue("echo hello-from-greet");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await rail(page).getByRole("tab", { name: "Scripts" }).click();
  await expect(scripts(page).getByRole("region", { name: "Settings" })).toBeVisible();
  await shot("scripts-settings-group", side(page), 0);
});

panel("scripts: none", "/", async (page, shot) => {
  await show(page, "refactor-auth", "Scripts");
  await expect(scripts(page).getByRole("button", { name: "Open Settings" })).toBeVisible();
  await shot("scripts-none", side(page), 0);
});

panel("scripts: while the service lists them", "/", async (page, shot) => {
  await select(page, "fix-login");
  await hold(page, "listScripts");
  await rail(page).getByRole("tab", { name: "Scripts" }).click();
  await expect(scripts(page).getByText("Loading…")).toBeVisible();
  await shot("scripts-loading", side(page), 0);
});

panel("scripts: the dev server's preview", "/", async (page, shot) => {
  await show(page, "fix-login", "Scripts");
  await scripts(page).getByRole("button", { name: "Preview" }).click();
  const bar = scripts(page).locator(".scripts-preview-bar");
  await expect(bar).toBeVisible();
  // Nothing listens on the port: the frame stays empty.
  await shot("scripts-preview", side(page), 0);
  await bar.getByRole("combobox", { name: "Port" }).click();
  await expect(page.getByRole("option")).toHaveCount(10);
  await shot("scripts-preview-ports", await around(page, bar, page.getByRole("listbox")), 12);
});

// --- References ----------------------------------------------------------------------------

panel("references: nothing asked yet, then what was found", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "References");
  await expect(side(page).locator(".search-hint")).toBeVisible();
  await shot("references-hint", side(page), 0);
  const found = (kind: string, files: object[] | null, more: object = {}) =>
    set(page, {
      references: {
        worktree: FIX_LOGIN,
        symbol: "value",
        kind,
        files,
        truncated: false,
        error: null,
        ...more,
      },
    });
  const match = (line: number) => ({
    line,
    character: 13,
    length: 5,
    text: "export const value = 1;",
  });
  await found("references", null);
  await expect(side(page).getByText("Searching…")).toBeVisible();
  await shot("references-searching", side(page).locator(".panel-view"), 0);
  await found("references", []);
  await expect(side(page).getByText("None found.")).toBeVisible();
  await shot("references-none", side(page).locator(".panel-view"), 0);
  await found("references", [], { error: "typescript-language-server: request timed out" });
  await expect(side(page).locator(".panel-error")).toBeVisible();
  await shot("references-error", side(page).locator(".panel-view"), 0);
  await found(
    "definitions",
    [
      {
        path: "/usr/local/lib/node_modules/typescript/lib/lib.es5.d.ts",
        external: true,
        matches: [{ line: 4, character: 11, length: 5, text: "  readonly value: number;" }],
      },
      { path: "src/auth/login.ts", matches: [match(1)] },
      {
        path: "src/checkout/payments/providers/stripe/webhooks/handlers/intent.ts",
        matches: [match(1), match(40), match(212)],
      },
    ],
    { truncated: true },
  );
  await expect(side(page).getByText("Too many: only the first 5 show.")).toBeVisible();
  await shot("references-definitions", side(page), 0);
  await side(page).locator(".result-line").first().hover();
  await hover("references-line-hover", side(page).locator(".references-list > li").first(), 4);
});

panel("references: text matches, then a server's", "/", async (page, shot) => {
  await show(page, "fix-login", "Files");
  await unfold(page, "src", "auth");
  await files(page).getByRole("treeitem", { name: "login.ts" }).click();
  const view = page.getByRole("region", { name: "src/auth/login.ts" });
  await expect(view.locator(".cm-line").nth(1)).toHaveText("export const value = 1;");
  const onValue = async () => {
    await view.locator(".cm-line").nth(1).click();
    await page.keyboard.press(HOME);
    for (let i = 0; i < 14; i++) await page.keyboard.press("ArrowRight");
  };
  await onValue();
  await page.keyboard.press("Shift+F12");
  await expect(region(page, "References").getByRole("status")).toContainText("Text matches for");
  await shot("references-text", side(page), 0);
  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");
  await onValue();
  await page.keyboard.press("Shift+F12");
  await expect(region(page, "References").getByRole("status")).toContainText("References to");
  // The same list under another title: the title and the first files.
  const found = region(page, "References");
  await shot(
    "references-server",
    await around(page, found.getByRole("status"), found.locator(".result-file").nth(2)),
    4,
  );
});

// --- Pull requests -------------------------------------------------------------------------

const pulls = (page: Page) => region(page, "PRs");
const REPO = {
  name: "user/shop",
  url: "https://github.com/user/shop",
  merge_methods: ["merge", "squash"],
  default_merge: "squash",
};

/** The pull requests of shop as the store has them, sent again with `patch` over them. */
const pullsSent = (page: Page, patch: object) =>
  page.evaluate(
    async ([shop, patch]) => {
      const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
      const { useHive } = await import(/* @vite-ignore */ store);
      const { apply } = await import(/* @vite-ignore */ reduce);
      const now = useHive.getState().pulls[shop as string];
      apply({ type: "pulls", project: shop, ...now, ...(patch as object) });
    },
    [SHOP, patch] as const,
  );

panel("pull requests: the list", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "PRs");
  await expect(pulls(page).locator(".pull")).toHaveCount(4);
  // fix-login's own pull request is marked; no "Create" button.
  await shot("pulls-list", side(page), 0);
  await pulls(page).locator(".pull").nth(1).hover();
  await hover("pulls-row-hover", pulls(page).getByRole("region", { name: "Yours" }), 4);
  await focusByKey(page, pulls(page).locator(".pull .session-main").nth(1));
  await shot("pulls-row-focus", pulls(page).getByRole("region", { name: "Yours" }), 4);
  await pulls(page).getByRole("button", { name: "user/shop" }).hover();
  await hover("pulls-bar-link-hover", pulls(page).locator(".pulls-bar"), 4);
  await pulls(page).getByTitle("Refresh").hover();
  await hover("pulls-bar-refresh-hover", pulls(page).locator(".pulls-bar"), 4);
  // A worktree with no pull request of its own offers to create one.
  await select(page, "feat-checkout");
  await expect(pulls(page).locator(".pulls-create")).toBeVisible();
  await shot("pulls-list-create", side(page), 0);
  await pulls(page).locator(".pulls-create").hover();
  await hover("pulls-create-hover", pulls(page).locator(".pulls-create"), 8);
});

panel("pull requests: every state and mark, and none", "/", async (page, shot) => {
  await show(page, "feat-checkout", "PRs");
  await expect(pulls(page).locator(".pull")).toHaveCount(4);
  const pull = (number: number, title: string, extra: object) => ({
    number,
    title,
    url: `${REPO.url}/pull/${number}`,
    state: "open",
    branch: `feature-${number}`,
    base: "main",
    author: "mock-work",
    review: null,
    checks: null,
    updated_at: "2026-09-27T09:00:00Z",
    worktree: null,
    ...extra,
  });
  await pullsSent(page, {
    mine: [
      pull(31, "Open, checks passing, approved", { review: "approved", checks: "passing" }),
      pull(30, "Open, checks failing, changes requested", {
        review: "changes_requested",
        checks: "failing",
      }),
      pull(29, "Draft, checks running", { state: "draft", checks: "running" }),
      pull(28, "Merged, checks skipped", { state: "merged", checks: "skipped" }),
      pull(27, "Closed, no checks", { state: "closed" }),
      pull(
        26,
        "A pull request with a title long enough to need more than the one line a row of the list has at the panel's default width",
        { review: "review_required", checks: "passing" },
      ),
    ],
    review: [],
  });
  await expect(pulls(page).locator(".pull")).toHaveCount(6);
  await shot("pulls-states", side(page), 0);
  await pullsSent(page, { mine: [], review: [] });
  await expect(pulls(page).getByText("None")).toHaveCount(2);
  await shot("pulls-none", side(page), 0);
  // GitHub's rate limit: as every error, the service sends it with no repository and no list.
  await pullsSent(page, {
    repo: null,
    mine: [],
    review: [],
    error:
      "GitHub's rate limit: Hive asks again in 4 min. gh: API rate limit exceeded for user ID 1.",
  });
  await expect(pulls(page).getByRole("alert")).toBeVisible();
  await shot("pulls-list-error", side(page).locator(".panel-view"), 0);
});

panel("pull requests: a repository that is not on GitHub", "/", async (page, shot) => {
  await show(page, "refactor-auth", "PRs");
  // A quiet note, not a failure (36.5).
  await expect(
    pulls(page).getByText("No remote of this repository is on github.com"),
  ).toBeVisible();
  await expect(pulls(page).getByRole("alert")).toHaveCount(0);
  await shot("pulls-no-repository", side(page), 0);
});

panel("pull requests: while the service lists them", "/", async (page, shot) => {
  await hold(page, "listPulls");
  // Before the sidebar's badges asked: another project's list.
  await set(page, { pulls: {} });
  await show(page, "fix-login", "PRs");
  await expect(pulls(page).getByText("Loading…")).toBeVisible();
  await shot("pulls-loading", side(page), 0);
});

panel("pull requests: one's details", "/", async (page, shot, hover) => {
  // Nothing from outside the page: a comment's remote pictures stay unloaded.
  await page.route(/^https?:\/\/(?!localhost)/, (route) => route.abort());
  await show(page, "fix-login", "PRs");
  await pulls(page)
    .getByRole("button", { name: /Fix the login redirect/ })
    .click();
  await expect(pulls(page).locator(".pull-heading")).toHaveText("Fix the login redirect #12");
  await expect(pulls(page).getByRole("region", { name: "Checks (1)" })).toBeVisible();
  await shot("pull-open", side(page), 0);
  await pulls(page).getByRole("button", { name: "Pull requests" }).hover();
  await hover("pull-back-hover", pulls(page).locator(".pulls-bar"), 4);
  await pulls(page).getByRole("button", { name: "Merge…", exact: true }).hover();
  await hover("pull-merge-hover", pulls(page).locator(".pull-actions"), 4);
  await pulls(page).getByRole("button", { name: "Close…", exact: true }).hover();
  await hover("pull-close-hover", pulls(page).locator(".pull-actions"), 4);
  await focusByKey(page, pulls(page).getByRole("button", { name: "Close…", exact: true }));
  await shot("pull-close-focus", pulls(page).locator(".pull-actions"), 4);
  await pulls(page).getByRole("combobox", { name: "Merge method" }).click();
  await expect(page.getByRole("option")).toHaveCount(2);
  await shot(
    "pull-merge-methods",
    await around(page, pulls(page).locator(".pull-actions"), page.getByRole("listbox")),
    12,
  );
  await page.keyboard.press("Escape");
  await pulls(page).getByRole("button", { name: "test" }).hover();
  await hover("pull-check-hover", pulls(page).getByRole("region", { name: "Checks (1)" }), 4);
  // A draft: checked out, or made ready.
  await pulls(page).getByRole("button", { name: "Pull requests" }).click();
  await pulls(page)
    .getByRole("button", { name: /New checkout flow/ })
    .click();
  await expect(pulls(page).getByRole("button", { name: "Ready for review" })).toBeVisible();
  await shot("pull-draft", side(page), 0);
  // Merged: nothing left to do with it.
  await pulls(page).getByRole("button", { name: "Pull requests" }).click();
  await pulls(page)
    .getByRole("button", { name: /Bump dependencies/ })
    .click();
  await expect(pulls(page).locator(".pull-heading")).toContainText("#5");
  await shot("pull-merged", side(page), 0);
  // One asking for this account's review, whose merge GitHub refuses.
  await pulls(page).getByRole("button", { name: "Pull requests" }).click();
  await pulls(page)
    .getByRole("button", { name: /Rate limit the API/ })
    .click();
  await expect(pulls(page).locator(".pull-heading")).toContainText("#14");
  await pulls(page).getByRole("button", { name: "Merge…", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Merge pull request?" })
    .getByRole("button", { name: "Merge" })
    .click();
  await expect(pulls(page).getByRole("alert")).toBeVisible();
  await shot("pull-review-refused", side(page), 0);
  await pulls(page)
    .locator(".pulls")
    .evaluate((e) => {
      e.scrollTop = e.scrollHeight;
    });
  await pulls(page).locator(".pulls").hover();
  await hover("pull-scrolled", side(page), 0);
});

panel(
  "pull requests: details that conflict, closed, loading and not found",
  "/",
  async (page, shot) => {
    await show(page, "fix-login", "PRs");
    await pulls(page)
      .getByRole("button", { name: /New checkout flow/ })
      .click();
    await expect(pulls(page).getByRole("button", { name: "Ready for review" })).toBeVisible();
    const sent = (patch: object, summary: object) =>
      page.evaluate(
        async ([shop, patch, summary]) => {
          const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
          const { useHive } = await import(/* @vite-ignore */ store);
          const { apply } = await import(/* @vite-ignore */ reduce);
          const detail = useHive.getState().openPull.detail;
          const pull = {
            ...detail,
            ...(patch as object),
            summary: { ...detail.summary, ...(summary as object) },
          };
          apply({ type: "pull", project: shop, number: 9, pull, error: null });
        },
        [SHOP, patch, summary] as const,
      );
    await sent(
      { conflicts: true, body: "", checks: [], files: [], notes: [] },
      { state: "open", review: "changes_requested" },
    );
    await expect(pulls(page).getByText("Conflicts with the base")).toBeVisible();
    await shot("pull-conflicts-empty", side(page), 0);
    await sent({ conflicts: false }, { state: "closed", review: null });
    await expect(pulls(page).locator(".pull-heading + .pull-meta .pull-state")).toHaveText(
      "Closed",
    );
    await shot("pull-closed", side(page), 0);
    // An action sent and not answered: its buttons wait.
    await sent({}, { state: "open" });
    await set(page, { pullBusy: { project: SHOP, number: 9, action: "merge" } });
    await expect(pulls(page).getByRole("button", { name: "Merge…", exact: true })).toBeDisabled();
    await shot("pull-busy", pulls(page).locator(".pull-actions"), 4);
    await set(page, { pullBusy: null });
    await hold(page, "openPull");
    await pulls(page).getByRole("button", { name: "Pull requests" }).click();
    await pulls(page)
      .getByRole("button", { name: /Bump dependencies/ })
      .click();
    await expect(pulls(page).getByText("Loading #5…")).toBeVisible();
    await shot("pull-loading", side(page).locator(".panel-view"), 0);
    await apply(page, {
      type: "pull",
      project: SHOP,
      number: 5,
      pull: null,
      error: "no pull request #5",
    });
    await expect(pulls(page).getByRole("alert")).toBeVisible();
    await shot("pull-error", side(page).locator(".panel-view"), 0);
  },
);

// --- Actions -------------------------------------------------------------------------------

const actions = (page: Page) => region(page, "Actions");

panel("actions: the runs of a branch, and of all", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Actions");
  await expect(actions(page).locator(".run")).toHaveCount(1);
  await shot("runs-branch", side(page), 0);
  const branch = actions(page).getByRole("combobox", { name: "Branch" });
  await branch.click();
  await expect(page.getByRole("option", { name: "All branches" })).toBeVisible();
  await shot(
    "runs-branch-menu",
    await around(page, actions(page).locator(".pulls-bar"), page.getByRole("listbox")),
    12,
  );
  await page.getByRole("option", { name: "All branches" }).click();
  // Every state's mark: running, failing, passing, skipped.
  await expect(actions(page).locator(".run")).toHaveCount(4);
  await shot("runs-all", side(page), 0);
  await actions(page).locator(".run").nth(1).hover();
  await hover("runs-row-hover", actions(page).locator(".pulls > ul"), 4);
  await actions(page).getByRole("button", { name: "Run workflow…" }).hover();
  await hover("runs-bar-run-hover", actions(page).locator(".pulls-bar"), 4);
  await focusByKey(page, actions(page).getByRole("button", { name: "Run workflow…" }));
  await shot("runs-bar-run-focus", actions(page).locator(".pulls-bar"), 4);
});

panel("actions: no runs, a refusal, and while the service lists them", "/", async (page, shot) => {
  await show(page, "fix-login", "Actions");
  await expect(actions(page).locator(".run")).toHaveCount(1);
  const sent = (patch: object) =>
    apply(page, {
      type: "runs",
      project: SHOP,
      branch: "worktree-fix-login",
      runs: [],
      fetched_ms: Date.now(),
      error: null,
      ...patch,
    });
  await sent({});
  await expect(actions(page).getByText("No runs")).toBeVisible();
  await shot("runs-none", side(page), 0);
  await sent({
    error: "gh: HTTP 403: API rate limit exceeded for user ID 1 (https://api.github.com/)",
  });
  await expect(actions(page).getByRole("alert")).toBeVisible();
  await shot("runs-error", side(page).locator(".panel-view"), 0);
  // Another project's, asked and not answered yet.
  await hold(page, "listRuns");
  await set(page, { runs: {} });
  await select(page, "refactor-auth");
  await expect(actions(page).getByText("Loading…")).toBeVisible();
  await shot("runs-loading", side(page), 0);
});

panel("actions: a repository that is not on GitHub", "/", async (page, shot) => {
  await show(page, "refactor-auth", "Actions");
  // A quiet note, not a failure (36.5).
  await expect(
    actions(page).getByText("No remote of this repository is on github.com"),
  ).toBeVisible();
  await expect(actions(page).getByRole("alert")).toHaveCount(0);
  await shot("runs-no-repository", side(page), 0);
});

panel("actions: a failed run, its jobs and its log", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Actions");
  await actions(page).locator(".run .session-main").click();
  await expect(actions(page).locator(".pull-heading")).toHaveText("Fix the login redirect #101");
  const jobs = actions(page).getByRole("region", { name: "Jobs (2)" });
  await expect(jobs).toBeVisible();
  await shot("run-failed", side(page), 0);
  await jobs.locator("summary").first().hover();
  await hover("run-job-hover", jobs, 4);
  await focusByKey(page, jobs.locator("summary").first());
  await shot("run-job-focus", jobs, 4);
  // A passed job opened by hand.
  await jobs.locator("summary").first().click();
  await expect(jobs.locator(".run-step").first()).toBeVisible();
  await shot("run-job-opened", jobs, 4);
  await jobs.getByRole("button", { name: "Show the end of its log" }).hover();
  await hover("run-log-button-hover", jobs.locator(".run-log-actions"), 4);
  await jobs.getByRole("button", { name: "Show the end of its log" }).click();
  await expect(jobs.locator(".run-log")).toContainText("##[error]");
  await shot("run-log", side(page), 0);
  // The log asked for and not there yet, then refused.
  await apply(page, { type: "job_log", project: SHOP, job: 3011, log: null, error: null });
  await expect(jobs.getByText("Loading the log…")).toBeVisible();
  await shot("run-log-loading", jobs, 4);
  await apply(page, {
    type: "job_log",
    project: SHOP,
    job: 3011,
    log: null,
    error: "gh: the log of job 3011 is gone (HTTP 410)",
  });
  await expect(jobs.getByRole("alert")).toBeVisible();
  await shot("run-log-error", jobs, 4);
  // A re-run refused, as `gh` said it.
  await apply(page, {
    type: "run_failed",
    project: SHOP,
    run: 301,
    message: "gh run rerun failed: run 301 cannot be rerun; its workflow file may be broken",
  });
  await expect(actions(page).locator(".pull-body > .panel-error")).toBeVisible();
  await shot("run-action-error", side(page).locator(".panel-view"), 0);
});

panel(
  "actions: a run in progress, passed, cancelled, loading and not found",
  "/",
  async (page, shot) => {
    await show(page, "fix-login", "Actions");
    await actions(page).getByRole("combobox", { name: "Branch" }).click();
    await page.getByRole("option", { name: "All branches" }).click();
    await expect(actions(page).locator(".run")).toHaveCount(4);
    const open = async (title: RegExp, heading: string) => {
      await actions(page).getByRole("button", { name: title }).click();
      await expect(actions(page).locator(".pull-heading")).toContainText(heading);
      await expect(actions(page).getByRole("region", { name: "Jobs (2)" })).toBeVisible();
    };
    const back = () => actions(page).getByRole("button", { name: "Runs" }).click();
    await open(/New checkout flow/, "#102");
    await shot("run-running", side(page), 0);
    await back();
    await open(/Bump dependencies/, "#100");
    await shot("run-passed", side(page), 0);
    await back();
    await open(/v0\.3\.0/, "#99");
    await shot("run-cancelled", side(page), 0);
    // Its action sent and not answered: the buttons wait.
    await set(page, { runBusy: { project: SHOP, run: 299 } });
    await expect(actions(page).getByRole("button", { name: "Re-run all jobs" })).toBeDisabled();
    await shot("run-busy", actions(page).locator(".pull-actions"), 4);
    await set(page, { runBusy: null });
    await back();
    await hold(page, "openRun");
    await actions(page)
      .getByRole("button", { name: /Bump dependencies/ })
      .click();
    await expect(actions(page).getByText("Loading the run…")).toBeVisible();
    await shot("run-loading", side(page).locator(".panel-view"), 0);
    await apply(page, { type: "run", project: SHOP, run: 300, detail: null, error: "no run 300" });
    await expect(actions(page).getByRole("alert")).toBeVisible();
    await shot("run-error", side(page).locator(".panel-view"), 0);
  },
);

// --- Sessions ------------------------------------------------------------------------------

const sessions = (page: Page) => region(page, "Sessions");
const sessionRows = (page: Page) =>
  sessions(page).getByRole("list", { name: "Sessions" }).locator(".session");

/** Shows `rows` as the service's sessions: copies of the first one the store has, changed. */
const sessionsSent = (page: Page, rows: object[], more: object = {}) =>
  page.evaluate(
    async ([rows, more]) => {
      const [store, reduce, index] = ["/src/store.ts", "/src/reduce.ts", "/src/transport/index.ts"];
      const { useHive } = await import(/* @vite-ignore */ store);
      const { apply } = await import(/* @vite-ignore */ reduce);
      const { transport } = await import(/* @vite-ignore */ index);
      // The view's refresh would bring the mock's own sessions back.
      transport.listSessions = async () => {};
      const kept = window as unknown as { base?: object };
      kept.base ??= useHive
        .getState()
        .sessions.find((x: { title: string }) => x.title === "Checkout totals");
      const sessions = (rows as object[]).map((row, i) => ({
        ...kept.base,
        id: `inventory-${i}`,
        ...row,
      }));
      apply({ type: "sessions", sessions, error: null, truncated: false, ...(more as object) });
    },
    [rows, more] as const,
  );

panel("sessions: a worktree's sessions", "/", async (page, shot, hover) => {
  await show(page, "main", "Sessions");
  await expect(sessionRows(page)).toHaveCount(2);
  await shot("sessions-list", side(page), 0);
  await sessionRows(page).first().hover();
  await hover("sessions-row-hover", sessionRows(page).first(), 4);
  await sessionRows(page).first().locator(".session-more").hover();
  await hover("sessions-more-hover", sessionRows(page).first(), 4);
  await focusByKey(page, sessionRows(page).first().locator(".session-main"));
  await shot("sessions-row-focus", sessionRows(page).first(), 4);
  await focusByKey(page, sessionRows(page).first().locator(".session-more"));
  await shot("sessions-more-focus", sessionRows(page).first(), 4);
  // Its actions.
  await sessionRows(page).first().locator(".session-more").click();
  const menu = page.getByRole("menu", { name: /^Session / });
  await expect(menu).toBeVisible();
  await shot("sessions-menu", await around(page, sessionRows(page).first(), menu), 16);
  await page.keyboard.press("Escape");
  // The search: a match, then none.
  const search = page.getByRole("searchbox", { name: "Search sessions" });
  await search.fill("checkout");
  await expect(sessionRows(page)).toHaveCount(1);
  await blur(page);
  await shot("sessions-search", side(page), 0);
  await search.fill("nothing-like-this");
  await expect(sessions(page).getByText("No Claude sessions in this worktree.")).toBeVisible();
  await blur(page);
  await shot("sessions-search-none", side(page), 0);
  await sessions(page).getByRole("button", { name: "Refresh sessions" }).hover();
  await hover("sessions-bar-refresh-hover", sessions(page).locator(".sessions-search"), 4);
});

panel("sessions: none, and while the service lists them", "/", async (page, shot) => {
  await show(page, "feat-checkout", "Sessions");
  await expect(sessions(page).getByText("No Claude sessions in this worktree.")).toBeVisible();
  await shot("sessions-none", side(page), 0);
  await hold(page, "listSessions");
  await set(page, { sessions: null });
  await expect(sessions(page).getByText("Loading…")).toBeVisible();
  await shot("sessions-loading", side(page), 0);
});

panel("sessions: one running outside Hive, its changed files", "/", async (page, shot, hover) => {
  await show(page, "fix-login", "Sessions");
  await expect(sessionRows(page)).toHaveCount(1);
  await shot("sessions-running-outside", side(page), 0);
  const toggle = sessionRows(page).first().locator(".session-files-toggle");
  await toggle.hover();
  await hover("sessions-files-toggle-hover", sessionRows(page).first(), 4);
  await toggle.click();
  const changed = sessions(page).getByRole("list", { name: "Files changed" });
  await expect(changed.locator(".session-file")).toHaveCount(5);
  await shot("sessions-files", side(page), 0);
  await changed.locator(".session-file").nth(1).hover();
  await hover("sessions-file-hover", changed, 4);
  await widen(page, 280);
  await shot("sessions-files-narrow", side(page), 0);
});

panel("sessions: one live in a Hive terminal", "/", async (page, shot) => {
  await select(page, "main");
  await terminal(page);
  await rail(page).getByRole("tab", { name: "Sessions" }).click();
  await expect(sessionRows(page)).toHaveCount(2);
  // The service finds the session's `claude` in that terminal, at work.
  const id = "0b1d2c3e-1111-4a4a-9b9b-000000000002";
  await apply(page, {
    type: "agent_detected",
    channel: 1,
    id,
    project: SHOP,
    worktree: SHOP,
    cwd: SHOP,
  });
  await apply(page, {
    type: "agent_state",
    id,
    state: "working",
    urgency: 2,
    pending: false,
    interrupted: false,
    alert: null,
    notify: false,
    subagents: [],
  });
  await expect(sessionRows(page).first()).toHaveAttribute("data-live", "true");
  await shot("sessions-live", sessionRows(page).first(), 4);
  await sessionRows(page).first().locator(".session-more").click();
  const menu = page.getByRole("menu", { name: /^Session / });
  await expect(menu.getByRole("menuitem", { name: "Show its terminal" })).toBeVisible();
  await shot("sessions-menu-live", await around(page, sessionRows(page).first(), menu), 16);
});

panel("sessions: every state, long texts, accounts, many", "/", async (page, shot) => {
  await show(page, "main", "Sessions");
  await expect(sessionRows(page)).toHaveCount(2);
  // A second Claude account: each row names the one it last ran as.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const settings = useHive.getState().settings;
    const accounts = [{ name: "Work", config_dir: "/home/user/.claude-work" }];
    useHive.setState({ settings: { ...settings, claude: { ...settings.claude, accounts } } });
  });
  const long =
    "Moved the token check into its own middleware, then renamed every caller and updated the tests that still read the old header. ";
  await sessionsSent(page, [
    {
      title: "Waiting for permission",
      state: "waiting_permission",
      last_role: "assistant",
      last_text: "May I run `bun test`?",
    },
    {
      title: "Waiting for plan approval",
      state: "waiting_plan",
      last_role: "assistant",
      last_text: "Here is the plan.",
    },
    {
      title: "Waiting for your answer",
      state: "waiting_answer",
      last_role: "assistant",
      last_text: "Which base branch?",
    },
    {
      title: "Error",
      state: "error",
      last_role: "assistant",
      last_text: "API Error: 529 overloaded",
    },
    { title: "Waiting for you", state: "waiting_you", last_role: "assistant", last_text: "Done." },
    { title: "Working", state: "working", running: true, last_role: "user", last_text: "go on" },
    {
      title: "Running subagents",
      state: "with_subagents",
      running: true,
      last_role: "user",
      last_text: "split it",
    },
    { title: "Idle", state: "idle", last_role: null, last_text: null },
    {
      title: "Ended, on the other account",
      state: "ended",
      config_dir: "/home/user/.claude-work",
      model: "claude-fable-5-2",
    },
    {
      title:
        "A session whose title is long enough to be cut at the panel's default width and beyond",
      state: "ended",
      last_role: "assistant",
      last_text: long.repeat(3),
      messages: 1234,
      files_changed: 12,
    },
    { title: null, state: "ended", last_role: null, last_text: null, messages: 0 },
  ]);
  await expect(sessionRows(page).first()).toContainText("Waiting for permission");
  await shot("sessions-states", side(page), 0);
  // The rest of them: the other account's, a long title and last text, one with no title.
  await sessions(page)
    .locator(".sessions")
    .evaluate((e) => {
      e.scrollTop = e.scrollHeight;
    });
  await expect(sessionRows(page).last()).toBeInViewport();
  await shot("sessions-states-end", side(page), 0);
  // With a second account, the menu moves a session to it.
  await sessionRows(page).nth(4).locator(".session-more").click();
  const menu = page.getByRole("menu", { name: /^Session / });
  await menu.getByRole("menuitem", { name: "Continue in", exact: true }).click();
  await expect(page.getByRole("menu", { name: "Continue in" })).toBeVisible();
  await shot(
    "sessions-menu-accounts",
    await around(page, menu, page.getByRole("menu", { name: "Continue in" })),
    16,
  );
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  // Hundreds, the older ones left out, and the service's refusal over them.
  await sessionsSent(
    page,
    Array.from({ length: 240 }, (_, i) => ({ title: `Session ${i + 1}`, last_text: "Done." })),
    {
      truncated: true,
      error: "Cannot read /home/user/.claude/projects: Permission denied (os error 13)",
    },
  );
  await expect(sessions(page).locator(".sessions-count")).toHaveText("240 shown");
  await expect(sessions(page).locator(".panel-error")).toBeVisible();
  // Still scrolled to the end from the step before: back to the top, where the refusal is.
  await sessions(page)
    .locator(".sessions")
    .evaluate((e) => {
      e.scrollTop = 0;
    });
  await shot(
    "sessions-many-error",
    await around(page, sessions(page).locator(".sessions-search"), sessionRows(page).nth(1)),
    0,
  );
  // The list draws only the rows in sight: scrolled until its last line is.
  const older = sessions(page).getByText("Older sessions are not listed.");
  await expect(async () => {
    await sessions(page)
      .locator(".sessions")
      .evaluate((e) => {
        e.scrollTop = e.scrollHeight;
      });
    await expect(older).toBeInViewport({ timeout: 1000 });
  }).toPass();
  await shot("sessions-many-end", await around(page, sessionRows(page).last(), older), 8);
});

panel("sessions: the session that wrote a line", "/", async (page, shot) => {
  await show(page, "fix-login", "Diff");
  await unfold(page, "src", "auth");
  await diffRow(page, "session.ts").click();
  const view = page.getByRole("region", { name: "src/auth/session.ts" });
  await view.getByRole("button", { name: "Edit", exact: true }).click();
  const number = view.locator(".cm-lineNumbers .cm-gutterElement").filter({ hasText: /^40$/ });
  await number.scrollIntoViewIfNeeded();
  await number.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Who wrote this line?" }).click();
  const row = sessions(page).locator(".session[data-focused]");
  await expect(row.locator(".session-file")).toHaveCount(5);
  await shot("sessions-focused", side(page), 0);
  // The same edit while another worktree shows (the view drops it on the way there: set again).
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    (window as unknown as { focus: object }).focus = useHive.getState().sessionFocus;
  });
  await select(page, "feat-checkout");
  await expect(sessions(page).getByText("No Claude sessions in this worktree.")).toBeVisible();
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState({ sessionFocus: (window as unknown as { focus: object }).focus });
  });
  await expect(sessions(page).getByRole("region", { name: "From fix-login" })).toBeVisible();
  await shot("sessions-focused-from", side(page), 0);
  // A session deleted since: its record stays.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const focus = useHive.getState().sessionFocus;
    const edit = { ...focus.edit, session: "gone", deleted: true, title: "Fix the login redirect" };
    useHive.setState({ sessionFocus: { ...focus, edit } });
  });
  await expect(sessions(page).locator(".sessions-from .session[data-focused]")).toBeVisible();
  await shot("sessions-focused-deleted", side(page), 0);
});

// --- A plugin's view -----------------------------------------------------------------------

const containers = (page: Page) => region(page, "Containers");

/**
 * Leaves the plugin's indeterminate bar out of the pictures: a native `<progress>`, which WebKit
 * moves by itself and nothing holds still (its label and its place stay).
 */
const still = (page: Page) =>
  page.addStyleTag({ content: "progress:indeterminate { visibility: hidden; }" });

panel("a plugin's view: every kind of node", "/?views=on", async (page, shot, hover) => {
  await show(page, "fix-login", "Containers");
  await expect(containers(page).locator(".plugin-row")).toHaveCount(3);
  await still(page);
  await shot("plugin-view", side(page), 0);
  await containers(page).getByRole("button", { name: "Stop web" }).hover();
  await hover("plugin-row-hover", containers(page).locator(".plugin-view-list"), 4);
  await focusByKey(page, containers(page).getByRole("button", { name: "Stop web" }));
  await shot("plugin-row-focus", containers(page).locator(".plugin-view-list"), 4);
  await containers(page).getByRole("button", { name: "Remove stopped" }).hover();
  await hover("plugin-buttons-hover", containers(page).locator(".plugin-view"), 0);
  // An action that says what it did, then one that fails.
  await containers(page).getByRole("button", { name: "Pull images" }).click();
  await expect(containers(page).getByText("Pulled 3 images")).toBeVisible();
  await containers(page).getByRole("button", { name: "Remove stopped" }).click();
  await page
    .getByRole("dialog", { name: "Remove stopped?" })
    .getByRole("button", { name: "Remove stopped" })
    .click();
  await expect(containers(page).getByRole("alert")).toBeVisible();
  await shot("plugin-action-error", side(page), 0);
  await widen(page, 280);
  await shot("plugin-view-narrow", side(page), 0);
});

panel("a plugin's view: loading, and its own error", "/?views=on", async (page, shot) => {
  await select(page, "fix-login");
  await hold(page, "showPluginViews");
  await rail(page).getByRole("tab", { name: "Containers" }).click();
  await expect(containers(page).getByRole("status")).toHaveText("Loading…");
  await shot("plugin-loading", side(page), 0);
  await page.evaluate(async (worktree) => {
    const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { apply } = await import(/* @vite-ignore */ reduce);
    const place = { plugin: "docker", view: "containers", host: useHive.getState().host, worktree };
    const message = "Docker: its render took longer than 5 s and was stopped";
    apply({ type: "plugin_view", place, content: { kind: "error", message } });
  }, FIX_LOGIN);
  await expect(containers(page).getByRole("alert")).toBeVisible();
  await shot("plugin-error", side(page), 0);
});

// --- Files: a drag ------------------------------------------------------------------------

panel("files: a file dragged onto a folder", "/", async (page, _shot, hover) => {
  await show(page, "fix-login", "Files");
  const from = await files(page).getByRole("treeitem", { name: "README.md" }).boundingBox();
  const to = await folder(page, "docs").boundingBox();
  if (!from || !to) throw new Error("the rows are not shown");
  await page.mouse.move(from.x + 60, from.y + from.height / 2);
  await page.mouse.down();
  // A drag's updates, as a real one sends them.
  await page.mouse.move(to.x + 60, to.y + to.height / 2, { steps: 6 });
  await page.mouse.move(to.x + 60, to.y + to.height / 2);
  await expect(folder(page, "docs")).toHaveAttribute("data-file-drop", "true");
  await hover("files-drag-over-folder", side(page).locator(".files-tree"), 0);
  // Below the rows: the root takes it.
  const tree = await side(page).locator(".files-tree").boundingBox();
  if (!tree) throw new Error("the tree is not shown");
  await page.mouse.move(tree.x + 60, tree.y + tree.height - 40, { steps: 6 });
  await page.mouse.move(tree.x + 60, tree.y + tree.height - 40);
  await page.mouse.move(tree.x + 80, tree.y + tree.height - 40);
  await hover("files-drag-over-root", side(page).locator(".files-tree"), 0);
  await page.keyboard.press("Escape");
  await page.mouse.up();
});

// --- The panel elsewhere: a project, a remote host, a joined Hive ---------------------------

panel("a project selected: its main worktree", "/", async (page, shot) => {
  await tree(page).getByRole("button", { name: "api", exact: true }).click();
  await rail(page).getByRole("tab", { name: "Diff" }).click();
  await expect(summary(page)).toContainText("3 files changed");
  await shot("frame-project-selected", side(page), 0);
});

/** Shows the space `name` ("Default · gpu-box") from the switcher. */
async function space(page: Page, name: string) {
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name, exact: true }).click();
}

panel("a remote host's worktree", "/?mock=remote", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await space(page, "Default · gpu-box");
  await show(page, "train-run", "Files");
  await expect(files(page).getByRole("treeitem", { name: "README.md" })).toBeVisible();
  await shot("remote-files", side(page), 0);
  // No preview: its dev server is on the host.
  await rail(page).getByRole("tab", { name: "Scripts" }).click();
  await expect(scripts(page).locator(".scripts-ports, .hint").first()).toBeVisible();
  await shot("remote-scripts", side(page), 0);
  await rail(page).getByRole("tab", { name: "Sessions" }).click();
  await expect(sessions(page).locator(".sessions-count")).toContainText("shown");
  await shot("remote-sessions", side(page), 0);
});

panel("a joined Hive, as a Viewer", "/?mock=guest", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await space(page, "Default · alice@gpu-box");
  await show(page, "main", "Files");
  await expect(files(page).getByRole("treeitem").first()).toBeVisible();
  await shot("viewer-files", side(page), 0);
  // No commit box and no staging boxes: a Viewer changes nothing.
  await rail(page).getByRole("tab", { name: "Diff" }).click();
  await expect(summary(page)).toBeVisible();
  await someChanges(page);
  await expect(side(page).locator(".stage-box")).toHaveCount(0);
  await shot("viewer-diff", side(page), 0);
  // The owner's comment: read, sent nowhere, not edited or deleted.
  await rail(page).getByRole("tab", { name: "Comments" }).click();
  await expect(
    side(page).getByRole("region", { name: "Open" }).locator(".comment-body"),
  ).toHaveCount(1);
  await shot("viewer-comments", side(page), 0);
  await rail(page).getByRole("tab", { name: "Scripts" }).click();
  await expect(scripts(page).getByText("A Viewer of this Hive runs no scripts.")).toBeVisible();
  await shot("viewer-scripts", side(page), 0);
});

panel("a joined Hive, as a Collaborator", "/?mock=guest&role=collaborator", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await space(page, "Default · alice@gpu-box");
  // A commit box without "Push…".
  await show(page, "main", "Diff");
  await expect(commitBox(page)).toBeVisible();
  await someChanges(page);
  await expect(side(page).locator(".stage-box")).toHaveCount(2);
  await shot("collaborator-diff", side(page), 0);
});

// --- Every view at the panel's narrowest and widest -----------------------------------------

for (const [width, name] of [
  [280, "narrow"],
  [640, "wide"],
] as const) {
  panel(`every view at ${width} px`, "/", async (page, shot) => {
    await select(page, "fix-login");
    await comment(page, "src/auth/session.ts", 39, 41, "handle the expired token");
    await widen(page, width);
    // Every view at the narrowest, where rows wrap and cut; at the widest the ones with the
    // most to stretch (the pictures' folder has a size to keep).
    const narrow: Shot = async (...picture) => {
      if (width === 280) await shot(...picture);
    };
    await shot(`${name}-window`);
    const to = (label: string) => rail(page).getByRole("tab", { name: label }).click();
    await to("Files");
    await unfold(page, "src", "auth");
    await shot(`${name}-files`, side(page), 0);
    await page.getByRole("searchbox", { name: "Find files" }).fill("s");
    await expect(side(page).getByRole("list", { name: "Matching files" })).toBeVisible();
    await blur(page);
    await narrow(`${name}-files-search`, side(page), 0);
    await to("Diff");
    await unfold(page, "src", "auth");
    await shot(`${name}-diff`, side(page), 0);
    await to("Comments");
    await expect(side(page).locator(".comment-body")).toHaveCount(1);
    await narrow(`${name}-comments`, side(page), 0);
    await to("Scripts");
    await expect(scripts(page).locator(".scripts-group").first()).toBeVisible();
    await narrow(`${name}-scripts`, side(page), 0);
    await to("References");
    await set(page, {
      references: {
        worktree: FIX_LOGIN,
        symbol: "createSessionForTheUserWhoJustLoggedIn",
        kind: "references",
        files: [
          {
            path: "src/checkout/payments/providers/stripe/webhooks/handlers/intent.ts",
            matches: [
              {
                line: 40,
                character: 15,
                length: 38,
                text: "  const next = createSessionForTheUserWhoJustLoggedIn(user, { rememberMe: true });",
              },
            ],
          },
        ],
        truncated: false,
        error: null,
      },
    });
    await expect(side(page).locator(".references-title")).toBeVisible();
    await narrow(`${name}-references`, side(page), 0);
    await to("PRs");
    await expect(pulls(page).locator(".pull")).toHaveCount(4);
    await narrow(`${name}-pulls`, side(page), 0);
    await pulls(page)
      .getByRole("button", { name: /Fix the login redirect/ })
      .click();
    await expect(pulls(page).getByRole("region", { name: "Checks (1)" })).toBeVisible();
    await shot(`${name}-pull`, side(page), 0);
    await to("Actions");
    await expect(actions(page).locator(".run")).toHaveCount(1);
    await narrow(`${name}-runs`, side(page), 0);
    await actions(page).locator(".run .session-main").click();
    const jobs = actions(page).getByRole("region", { name: "Jobs (2)" });
    await jobs.getByRole("button", { name: "Show the end of its log" }).click();
    await expect(jobs.locator(".run-log")).toContainText("##[error]");
    await shot(`${name}-run`, side(page), 0);
    await to("Sessions");
    await expect(sessionRows(page)).toHaveCount(1);
    await shot(`${name}-sessions`, side(page), 0);
  });
}
