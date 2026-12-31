import { mod } from "../host";
import { expect, type Locator, type Page, state } from "./shots";

// The editor, the diff and reviews (33.5): what opens in the middle area for a file (its header,
// the text, the diff, the previews, the table), the code intelligence around it, review comments,
// "Who wrote this line?", and commit and push.

const AREA = "editor";

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const side = (page: Page) => page.getByRole("complementary", { name: "Side panel" });
const view = (page: Page, path: string) => page.getByRole("region", { name: path, exact: true });

/** Parks the pointer where nothing reacts to it (the title bar's empty part). */
const park = (page: Page) => page.mouse.move(600, 4);

/** Selects the worktree `name` in the sidebar. */
async function worktree(page: Page, name: string) {
  await tree(page).getByRole("button", { name, exact: true }).first().click();
}

/** Shows the side panel's view `name`. */
async function panelTab(page: Page, name: string) {
  await side(page).getByRole("tablist", { name: "Panel" }).getByRole("tab", { name }).click();
}

/** Opens `path` from the files tree `files` (its folders opened on the way). */
async function pick(page: Page, files: Locator, path: string) {
  const parts = path.split("/");
  const name = parts.pop() as string;
  for (const folder of parts) {
    const row = files
      .getByRole("treeitem")
      .filter({ has: page.getByText(folder, { exact: true }) });
    if ((await row.first().getAttribute("aria-expanded")) !== "true") await row.first().click();
  }
  await files
    .getByRole("treeitem")
    .filter({ has: page.getByText(name, { exact: true }) })
    .first()
    .click();
}

/** Opens `path` of the selected worktree from the panel's Files: its text, editable. */
async function openText(page: Page, path: string) {
  await panelTab(page, "Files");
  await pick(page, page.getByRole("region", { name: "Files" }).getByRole("tree"), path);
  const shown = view(page, path);
  await expect(shown).toBeVisible();
  return shown;
}

/** Opens `path` of the selected worktree from the panel's Diff: its diff, read-only. */
async function openDiff(page: Page, path: string) {
  await panelTab(page, "Diff");
  await pick(page, side(page).getByRole("tree", { name: "Files" }), path);
  const shown = view(page, path);
  await expect(shown).toBeVisible();
  return shown;
}

/** Replaces the text of the editor of `shown` with `text` (unsaved). */
async function setText(page: Page, shown: Locator, text: string) {
  await shown.locator(".cm-content").click();
  await page.keyboard.press(`${mod}+a`);
  await page.keyboard.insertText(text);
}

/** Opens a terminal tab in the selected worktree and runs `lines` in it (the mock's commands). */
async function terminal(page: Page, ...lines: string[]) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
  for (const line of lines) {
    await page.keyboard.type(line);
    await page.keyboard.press("Enter");
  }
}

/** A message as the service would send it, through the app's own intake (`connect.ts`). */
async function say(page: Page, message: Record<string, unknown>) {
  await page.evaluate(async (message) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    onMessage(message);
  }, message);
}

/**
 * A part of `of`'s box to clip a picture to (the harness clips to a locator): `height` pixels from
 * `top`, `width` from `left` (to its end when left out). A fixed, transparent element nothing
 * reacts to.
 */
async function part(
  page: Page,
  of: Locator,
  {
    top = 0,
    left = 0,
    height,
    width,
  }: { top?: number; left?: number; height?: number; width?: number },
) {
  const box = await of.boundingBox();
  if (!box) throw new Error("the picture's element is not shown");
  const rect = {
    x: box.x + left,
    y: box.y + top,
    w: width ?? box.width - left,
    h: height ?? box.height - top,
  };
  await page.evaluate(({ x, y, w, h }) => {
    const id = "inventory-frame";
    const el =
      document.getElementById(id) ?? document.body.appendChild(document.createElement("div"));
    el.id = id;
    el.style.cssText = `position:fixed;pointer-events:none;left:${x}px;top:${y}px;width:${w}px;height:${h}px`;
  }, rect);
  return page.locator("#inventory-frame");
}

/**
 * Makes the fake service answer `open_file` for `path` with `answer` (a `file` message's fields):
 * the texts it has no file for (a binary one, one too large, one it cannot read).
 */
async function answerFile(page: Page, path: string, answer: Record<string, unknown>) {
  await page.evaluate(
    async ({ path, answer }) => {
      const [index, connect] = ["/src/transport/index.ts", "/src/connect.ts"];
      const { transport } = await import(/* @vite-ignore */ index);
      const { onMessage } = await import(/* @vite-ignore */ connect);
      const open = transport.openFile.bind(transport);
      transport.openFile = (worktree: string, asked: string, ...rest: unknown[]) => {
        if (asked !== path) return open(worktree, asked, ...rest);
        const none = { content: null, base: null, version: null, binary: false, too_large: false };
        setTimeout(() =>
          onMessage({ type: "file", worktree, path, ...none, error: null, ...answer }),
        );
        return Promise.resolve();
      };
    },
    { path, answer },
  );
}

/**
 * Brings the keyboard's focus to `target`, so its focus ring shows: from `from`, with ⌥Tab (in
 * WebKit on a Mac plain Tab stops only at text fields).
 */
async function focusByKey(page: Page, from: Locator, target: Locator) {
  await from.focus();
  for (let i = 0; i < 20; i++) {
    await page.keyboard.press("Alt+Tab");
    if (await target.evaluate((e) => e === document.activeElement)) return;
  }
  throw new Error("the keyboard never reached the element");
}

/** Creates `name` at the root of the selected worktree (the Files tree's "New file…"). */
async function newFile(page: Page, name: string) {
  await panelTab(page, "Files");
  const files = page.getByRole("region", { name: "Files" });
  await files.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "New file…" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill(name);
  await page.keyboard.press("Enter");
  const shown = view(page, name);
  await expect(shown).toBeVisible();
  return shown;
}

const FIX_LOGIN = "/home/user/projects/shop/.claude/worktrees/fix-login";

/** A TypeScript text with every kind of token, and a line longer than any view. */
const CODE = [
  'import { type User, findUser } from "../users";',
  "",
  "/** How long a session lives, in seconds. */",
  "const SESSION_TTL = 60 * 60 * 24;",
  "",
  "export class Session<T extends User> {",
  "  private readonly created = Date.now();",
  "  constructor(public user: T, private remember = false) {}",
  "",
  "  get expired(): boolean {",
  "    // A remembered session lives thirty times longer.",
  "    const ttl = this.remember ? SESSION_TTL * 30 : SESSION_TTL;",
  "    return Date.now() - this.created > ttl * 1000;",
  "  }",
  "}",
  "",
  "export async function login(name: string, password: string): Promise<Session<User> | null> {",
  "  const user = await findUser(name);",
  // biome-ignore lint/suspicious/noTemplateCurlyInString: the sample's own template string
  "  if (!user || user.hash !== hash(`${name}:${password}`)) return null;",
  "  return new Session(user, /remember=1/.test(location.search));",
  "}",
  "",
].join("\n");

// ── The file as text ──────────────────────────────────────────────────────────────────────────

state(AREA, "a changed file open as editable text", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/session.ts");
  await expect(shown.locator(".cm-changeGutter .cm-change-modified")).toHaveCount(4);
  await shown.locator(".cm-line").nth(7).click();
  await park(page);
  await shot("text-window");
  await shot("text-header-changed", shown.locator(".file-view-bar"));
  // The pointer over a header button, then the keyboard's focus on it.
  await shown.getByRole("button", { name: "Diff" }).hover();
  await shot("text-header-hover", shown.locator(".file-view-bar"));
  await park(page);
  await focusByKey(
    page,
    page.getByRole("tab", { name: /^session\.ts/ }),
    shown.getByRole("button", { name: "Diff" }),
  );
  await shot("text-header-focus", shown.locator(".file-view-bar"));
});

state(AREA, "an unchanged file: header, active line, selection", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/login.ts");
  await setText(page, shown, CODE);
  await page.keyboard.press(`${mod}+s`);
  await expect(shown.getByRole("button", { name: "Save" })).toBeDisabled();
  await shown.locator(".cm-line").nth(11).click();
  await park(page);
  await shot("text-header-unchanged", shown.locator(".file-view-bar"));
  await shot(
    "text-typescript",
    await part(page, shown.locator(".file-view-body"), { height: 410 }),
    0,
  );
  // Three lines selected: Comment is offered; no agent runs here, so nothing to send to.
  await shown.locator(".cm-line").nth(9).click();
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await expect(shown.getByRole("button", { name: "Comment", exact: true })).toBeEnabled();
  await park(page);
  await shot("text-selection", await part(page, shown, { height: 330 }), 0);
});

state(AREA, "unsaved edits", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/login.ts");
  await shown.locator(".cm-line").first().click();
  await page.keyboard.type("// mine ");
  const unsaved = page.getByRole("button", { name: "Close file login.ts (unsaved changes)" });
  await expect(unsaved.locator(".dirty")).toBeVisible();
  await park(page);
  await shot("text-unsaved", await part(page, shown, { top: -34, height: 34 + 64 }), 0);
});

state(AREA, "gutter markers: added, modified and removed lines", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/session.ts");
  const gutter = shown.locator(".cm-changeGutter");
  await expect(gutter.locator(".cm-change-modified")).toHaveCount(4);
  await shown.locator(".cm-line").first().click();
  await page.keyboard.press(`${mod}+ArrowUp`);
  await page.keyboard.type("// new\n");
  for (let i = 0; i < 8; i++) await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Delete");
  await expect(gutter.locator(".cm-change-added")).toHaveCount(1);
  await expect(gutter.locator(".cm-change-deleted")).toHaveCount(1);
  await park(page);
  await shot("text-gutter-markers", shown.locator(".cm-gutters"), 0);
  await shot("text-gutter-markers-top", shown.locator(".cm-line").nth(4), 90);
});

state(AREA, "a long line, an empty buffer, a long file scrolled", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/login.ts");
  const long = `export const TRACKING_URL = "https://tracking.example.com/v2/${"0123456789".repeat(30)}";`;
  await setText(page, shown, `// a long line\n${long}\nexport const short = 1;\n`);
  await park(page);
  await shot("text-long-line", await part(page, shown, { height: 160 }), 0);
  await shot(
    "text-long-line-scrollbar",
    await part(page, shown, { top: -70 + 824, height: 70 }),
    0,
  );
  await setText(page, shown, "");
  await page.keyboard.press("Backspace");
  await park(page);
  await shot("text-empty", await part(page, shown, { height: 160 }), 0);
  const server = await openText(page, "src/server.ts");
  await expect(server.locator(".cm-line").first()).toHaveText("// server line 1");
  await server.locator(".cm-scroller").evaluate((e) => e.scrollTo(0, 900));
  await expect(server.locator(".cm-lineNumbers")).toContainText("60");
  await server.locator(".cm-scroller").hover();
  await shot("text-scrolled", await part(page, server, { height: 330 }), 0);
});

state(AREA, "an editor outside the app asked for in a browser", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/login.ts");
  await expect(shown.locator(".cm-content")).toContainText("export const value = 1;");
  // Outside the app nothing opens, and the view says so.
  await shown.getByRole("button", { name: "Open in external editor" }).click();
  await expect(shown.locator(".files-error")).toContainText("Only the Hive app opens");
  await park(page);
  await shot("notice-external-editor", await part(page, shown, { height: 160 }), 0);
});

state(AREA, "a save the service refused", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const path = "src/auth/login.ts";
  const shown = await openText(page, path);
  await shown.locator(".cm-line").first().click();
  await page.keyboard.type("// mine ");
  // As the service would say it.
  const message = `cannot write ${path}: Permission denied (os error 13)`;
  await say(page, { type: "save_failed", worktree: FIX_LOGIN, path, error: "io", message });
  await expect(shown.locator(".files-error")).toContainText("Permission denied");
  await park(page);
  await shot("notice-save-failed", await part(page, shown, { height: 160 }), 0);
});

for (const [name, why, text] of [
  ["binary", { binary: true }, "Binary file not shown."],
  ["too-large", { too_large: true }, "File too large to show."],
  [
    "error",
    { error: "cannot open src/auth/login.ts: No such file or directory (os error 2)" },
    "cannot open",
  ],
] as const) {
  state(AREA, `a file with no text to show: ${name}`, "/", async (page, shot) => {
    await worktree(page, "fix-login");
    await answerFile(page, "src/auth/login.ts", why);
    const shown = await openText(page, "src/auth/login.ts");
    await expect(shown.locator(".file-view-body")).toContainText(text);
    await park(page);
    // The whole view: why it shows no text sits in its middle (35.1).
    await shot(`notice-${name}`, shown, 0);
  });
}

state(AREA, "the conflict banner: changed on disk under unsaved edits", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "README.md");
  await expect(shown.locator(".cm-content")).toContainText("export const value = 1;");
  await shown.locator(".cm-line").first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" and mine");
  await terminal(page, "write README.md the agent's text");
  await page.getByRole("tab", { name: /^README\.md/ }).click();
  const banner = shown.getByRole("alert");
  await expect(banner).toContainText("Changed on disk.");
  await park(page);
  await shot("conflict-changed", await part(page, shown, { height: 190 }), 0);
  await banner.getByRole("button", { name: "Keep mine" }).hover();
  await shot("conflict-choice-hover", banner, 4);
  await banner.getByRole("button", { name: "View diff" }).click();
  await expect(shown.locator(".cm-deletedChunk")).toContainText("the agent's text");
  await park(page);
  await shot("conflict-view-diff", await part(page, shown, { height: 190 }), 0);
  await banner.getByRole("button", { name: "View diff" }).click();
  // Gone from the disk: the service's answer for the open file, with no text.
  const none = { content: null, base: null, version: null, binary: false, too_large: false };
  await say(page, { type: "file", worktree: FIX_LOGIN, path: "README.md", ...none, error: null });
  await expect(banner).toContainText("Deleted on disk.");
  await shot("conflict-deleted", await part(page, shown, { height: 190 }), 0);
});

// ── Code intelligence ─────────────────────────────────────────────────────────────────────────

/** fix-login's src/server.ts as editable text (400 lines, "// server line N"). */
async function openServer(page: Page) {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/server.ts");
  await expect(shown.locator(".cm-line").first()).toHaveText("// server line 1");
  return shown;
}

/** Allows the project's language servers and waits for the file's to be ready. */
async function allow(shown: Locator) {
  await shown.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  await expect(shown.locator(".code-status")).toHaveAttribute("data-state", "ready");
}

state(AREA, "the language server's line under the header", "/", async (page, shot) => {
  const shown = await openServer(page);
  const status = shown.locator(".code-status");
  const line = () => part(page, shown, { height: 100 });
  await expect(status.getByRole("status")).toHaveText(/can run this project's code/);
  await park(page);
  await shot("code-status-ask", await line(), 0);
  await status.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(status).toHaveAttribute("data-state", "ready");
  await expect(status.locator(".code-status-count")).toHaveText("1 error, 1 warning");
  await park(page);
  await shot("code-status-ready-diagnostics", await line(), 0);
  // 38.21c: the project's TypeScript is older than Hive's.
  await say(page, {
    type: "code_diagnostics",
    worktree: FIX_LOGIN,
    path: "src/server.ts",
    seq: 0,
    items: [],
    hidden: "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.",
  });
  await expect(status.getByRole("button")).toHaveText(["Show errors"]);
  await park(page);
  await shot("code-status-errors-hidden", await line(), 0);
  // The states the fake server passes through or never reaches, as the service would say them.
  const server = {
    type: "code_status",
    worktree: FIX_LOGIN,
    project: "/home/user/projects/shop",
    path: null,
    language: "typescript",
    progress: null,
    help: null,
  };
  await say(page, { ...server, state: "starting", message: "TypeScript: starting…" });
  await expect(status).toHaveAttribute("data-state", "starting");
  await shot("code-status-starting", await line(), 0);
  await say(page, {
    ...server,
    state: "indexing",
    message: "TypeScript: indexing…",
    progress: "3/12",
  });
  await expect(status).toHaveAttribute("data-state", "indexing");
  await shot("code-status-indexing", await line(), 0);
  await say(page, { ...server, state: "off", message: "TypeScript: off in Settings" });
  await expect(status).toHaveAttribute("data-state", "off");
  await shot("code-status-off", await line(), 0);
  // As a remote host's service says it; this Mac's shows no line.
  await say(page, { ...server, state: "not_trusted", message: "Not allowed for this project" });
  await expect(status).toHaveAttribute("data-state", "not_trusted");
  await shot("code-status-not-allowed", await line(), 0);
  await say(page, { ...server, state: "stopped", message: "TypeScript: stopped" });
  await expect(status).toHaveAttribute("data-state", "stopped");
  await shot("code-status-stopped", await line(), 0);
  await say(page, {
    ...server,
    state: "crashed",
    message: "TypeScript: the server stopped 3 times",
  });
  await expect(status).toHaveAttribute("data-state", "crashed");
  await shot("code-status-crashed", await line(), 0);
  await status.getByRole("button", { name: "Show log" }).click();
  const log = page.getByRole("dialog", { name: "Server log" });
  await expect(log).toContainText("unknown option");
  await shot("code-status-log", log, 24);
});

state(AREA, "a server Hive can install, and what one lacks (38.21d)", "/", async (page, shot) => {
  const shown = await openServer(page);
  const status = shown.locator(".code-status");
  await expect(status).toHaveAttribute("data-state", "ask");
  const line = () => part(page, shown, { height: 100 });
  const say_ = async (state: string, message: string, more: Record<string, unknown>) => {
    await say(page, {
      type: "code_status",
      worktree: FIX_LOGIN,
      project: "/home/user/projects/shop",
      path: null,
      language: "typescript",
      state,
      message,
      progress: null,
      ...more,
    });
    await expect(status).toHaveAttribute("data-state", state);
    await park(page);
    await shot(`code-status-${state.replace("_", "-")}`, await line(), 0);
  };
  const server = { kind: "server", plugin: "rust", size: 14_628_291, report: false };
  await say_("offer", "Rust can show definitions, references and errors here.", { help: server });
  await say_("installing", "Installing Rust", { help: server, progress: "6.1 of 14.6 MB" });
  await say_("failed", "The download is not the file Hive's list names. It was deleted.", {
    help: { ...server, report: true },
  });
  await say_("damaged", "Rust's files are damaged", { help: server });
  await say_("needs_tool", "Rust needs cargo, which is not on your PATH.", {
    help: { kind: "tool", name: "Rust", url: "https://www.rust-lang.org/tools/install" },
  });
  await say_("command", "No Go server: gopls not found on PATH", {
    help: { kind: "command", command: "go install golang.org/x/tools/gopls@latest" },
  });
});

state(AREA, "no server for the file's language", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await newFile(page, "main.rs");
  await shown.locator(".code-status").getByRole("button", { name: "Not now" }).click();
  await expect(shown.locator(".code-status")).toHaveAttribute("data-state", "missing");
  await shown.locator(".cm-content").click();
  await page.keyboard.insertText('fn main() {\n    println!("hello, {}", 1 + 2);\n}\n');
  await expect(shown.locator(".cm-line span").first()).toBeVisible();
  await park(page);
  await shot("code-status-missing", await part(page, shown, { height: 160 }), 0);
});

state(
  AREA,
  "diagnostics: the gutter's dots, the underlines, the message",
  "/",
  async (page, shot) => {
    const shown = await openServer(page);
    await allow(shown);
    await expect(shown.locator(".cm-diagnosticGutter .cm-diagnostic-dot")).toHaveCount(2);
    await park(page);
    await shot("diagnostics-marks", await part(page, shown, { height: 180 }), 0);
    await shown.locator(".cm-content .cm-diagnostic-error").hover();
    const tooltip = page.locator(".cm-diagnostic-tooltip");
    await expect(tooltip).toHaveText("Error: Cannot find name 'shop'. (2304)");
    await shot("diagnostics-hover-error", await part(page, shown, { height: 180 }), 0);
    await park(page);
    await expect(tooltip).toHaveCount(0);
    // By keyboard: the next one from the text's start is the warning, shown at the cursor.
    await shown.locator(".cm-content").click();
    await page.keyboard.press(`${mod}+ArrowUp`);
    await page.keyboard.press("Alt+F8");
    await expect(page.locator(".cm-tooltip.cm-diagnostic-tooltip")).toHaveText(/^Warning:/);
    await park(page);
    await shot("diagnostics-keyboard-warning", await part(page, shown, { height: 180 }), 0);
  },
);

state(AREA, "occurrences of the name under the cursor", "/", async (page, shot) => {
  const shown = await openServer(page);
  const onName = async () => {
    await shown.locator(".cm-line").nth(2).click();
    await page.keyboard.press(`${mod}+ArrowLeft`);
    for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowRight");
  };
  await onName();
  const count = shown.locator(".cm-occurrence-count");
  await expect(count).toHaveText("400 text matches");
  await park(page);
  await shot("occurrences-text", await part(page, shown, { height: 230 }), 0);
  await allow(shown);
  await onName();
  await expect(count).toHaveText("400 occurrences");
  await park(page);
  await shot("occurrences-server", await part(page, shown, { height: 230 }), 0);
});

state(AREA, "hover: the server's text over a name", "/", async (page, shot) => {
  const shown = await openServer(page);
  await allow(shown);
  const at = await shown
    .locator(".cm-line")
    .nth(4)
    .evaluate((el) => {
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      const node = walker.nextNode() as Text;
      const range = document.createRange();
      range.setStart(node, 4);
      range.setEnd(node, 6);
      const r = range.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    });
  await page.mouse.move(at.x, at.y);
  const tooltip = page.locator(".cm-tooltip-hover .hover-info");
  await expect(tooltip).toBeVisible();
  await shot("hover-info", await part(page, shown, { height: 260 }), 0);
});

state(AREA, "completion while typing", "/", async (page, shot) => {
  const shown = await openServer(page);
  await allow(shown);
  await shown.locator(".cm-line").first().click();
  await page.keyboard.press(`${mod}+ArrowUp`);
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowUp");
  const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
  const options = popup.getByRole("option");
  await page.keyboard.type("cons");
  await expect(options.first()).toHaveText("const");
  await park(page);
  // The first item's docs only repeat its label: no docs box.
  await shot("completion-list", await part(page, shown, { height: 300 }), 0);
  await page.waitForTimeout(100);
  await page.keyboard.press("ArrowDown");
  await expect(popup.locator(".cm-completionInfo .completion-doc")).toContainText(
    "debugging console",
  );
  await shot("completion-docs", await part(page, shown, { height: 300 }), 0);
  await page.keyboard.press("Escape");
  await expect(popup).toHaveCount(0);
  // A label longer than the list is wide, its docs under a long text.
  await page.keyboard.press(`${mod}+a`);
  await page.keyboard.insertText("\n// server line 2\n");
  await page.keyboard.press(`${mod}+ArrowUp`);
  await page.keyboard.type("drawE");
  await expect(options.first()).toHaveText(/^drawEvery/);
  await expect(popup.locator(".cm-completionInfo .completion-doc")).toContainText("Draws every");
  await shot("completion-long-label", await part(page, shown, { height: 300 }), 0);
});

// ── Find and replace ──────────────────────────────────────────────────────────────────────────

state(AREA, "the editor's find bar", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "README.md");
  await setText(page, shown, "foo one\nfoo two\nFoo food\nbar\n");
  await page.keyboard.press(`${mod}+ArrowUp`);
  await page.keyboard.press(`${mod}+f`);
  const bar = shown.getByRole("search", { name: "Find in the file" });
  const find = bar.getByRole("textbox", { name: "Find" });
  await expect(find).toBeFocused();
  const top = () => part(page, shown, { height: 200 });
  await park(page);
  await shot("find-empty", await top(), 0);
  await page.keyboard.type("foo");
  await expect(shown.locator(".cm-searchMatch")).toHaveCount(4);
  await page.keyboard.press("Enter");
  await shot("find-matches", await top(), 0);
  await bar.getByRole("button", { name: "Match case" }).click();
  await bar.getByRole("button", { name: "Match whole word" }).click();
  await expect(shown.locator(".cm-searchMatch")).toHaveCount(2);
  await bar.getByRole("button", { name: "Next match" }).hover();
  await shot("find-toggles-pressed", await top(), 0);
  await bar.getByRole("button", { name: "Match case" }).click();
  await bar.getByRole("button", { name: "Match whole word" }).click();
  await find.fill("nothing like it");
  await expect(shown.locator(".cm-searchMatch")).toHaveCount(0);
  await park(page);
  await shot("find-no-results", await top(), 0);
  await bar.getByRole("button", { name: "Use regular expression" }).click();
  await find.fill("fo(");
  await expect(bar.locator(".find-status")).toHaveText("Invalid regular expression");
  await shot("find-invalid-regexp", await top(), 0);
  await bar.getByRole("button", { name: "Use regular expression" }).click();
  await find.fill("foo");
  await bar.getByRole("textbox", { name: "Replace" }).fill("bar");
  await focusByKey(page, find, bar.getByRole("button", { name: "Replace all" }));
  await shot("find-replace", await top(), 0);
});

// ── Definitions, references, the outline ──────────────────────────────────────────────────────

/** fix-login's src/auth/login.ts with the cursor inside `value` of its second line. */
async function onValue(page: Page) {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/login.ts");
  await expect(shown.locator(".cm-line").nth(1)).toHaveText("export const value = 1;");
  const put = async () => {
    await shown.locator(".cm-line").nth(1).click();
    await page.keyboard.press(`${mod}+ArrowLeft`);
    for (let i = 0; i < 14; i++) await page.keyboard.press("ArrowRight");
  };
  await put();
  return { shown, put };
}

state(AREA, "find all references: the side panel's References view", "/", async (page, shot) => {
  const { shown, put } = await onValue(page);
  const panel = page.getByRole("region", { name: "References" });
  await page.keyboard.press("Shift+F12");
  await expect(panel.getByRole("status")).toContainText("Text matches for “value”");
  await expect(panel.locator(".result-file").first()).toBeVisible();
  await park(page);
  await shot("references-text-matches", await part(page, side(page), { height: 420 }), 0);
  await allow(shown);
  await put();
  await page.keyboard.press("Shift+F12");
  await expect(panel.getByRole("status")).toContainText("References to “value”");
  await panel.locator(".result-line").nth(1).hover();
  await shot("references-server-row-hover", await part(page, side(page), { height: 420 }), 0);
  await panel.getByTitle("src/components/Button.tsx:2").click();
  const opened = view(page, "src/components/Button.tsx");
  await expect(opened.locator(".cm-activeLine")).toHaveText("export const value = 1;");
  await park(page);
  await shot("references-opened-line", await part(page, opened, { height: 160 }), 0);
});

state(
  AREA,
  "references: nothing asked yet, searching, none, too many, an error",
  "/",
  async (page, shot) => {
    const { put } = await onValue(page);
    const top = () => part(page, side(page), { height: 200 });
    await side(page)
      .getByRole("tablist", { name: "Panel" })
      .getByRole("tab", { name: "References" })
      .click();
    await expect(side(page).locator(".search-hint")).toContainText("on a name in the editor");
    await park(page);
    await shot("references-hint", await top(), 0);
    // The list as the store holds it while the service searches, then as it could answer.
    const shownAs = (references: Record<string, unknown>) =>
      page.evaluate(
        async ({ worktree, references }) => {
          const url = "/src/store.ts";
          const { useHive } = await import(/* @vite-ignore */ url);
          const base = {
            worktree,
            symbol: "value",
            kind: "references",
            error: null,
            truncated: false,
          };
          useHive.setState({ references: { ...base, ...references } });
        },
        { worktree: FIX_LOGIN, references },
      );
    await put();
    await shownAs({ files: null });
    await expect(side(page).locator(".search-hint")).toHaveText("Searching…");
    await shot("references-searching", await top(), 0);
    await shownAs({ files: [] });
    await expect(side(page).getByText("None found.")).toBeVisible();
    await shot("references-none", await top(), 0);
    const long = {
      path: "src/routes/orders/shipments/tracking/events/nested/nested/nested/handler-with-a-long-name.ts",
      external: false,
      matches: [
        {
          line: 11,
          character: 13,
          length: 5,
          text: `export const value = "${"0123456789".repeat(12)}";`,
        },
        { line: 1041, character: 9, length: 5, text: "  return value;" },
      ],
    };
    await shownAs({ files: [long], truncated: true, error: "git grep stopped: too many matches" });
    await expect(side(page).getByText("Too many: only the first 2 show.")).toBeVisible();
    await shot("references-long-truncated-error", await part(page, side(page), { height: 250 }), 0);
  },
);

state(AREA, "go to definition: a file outside the worktree, read-only", "/", async (page, shot) => {
  const { shown, put } = await onValue(page);
  await allow(shown);
  await put();
  await page.keyboard.press("F12");
  const library = view(page, "/usr/local/lib/node_modules/typescript/lib/lib.es5.d.ts");
  await expect(library.getByText("Read-only: outside the worktree.")).toBeVisible();
  await expect(library.locator(".cm-content")).toContainText("readonly value: number;");
  await park(page);
  await shot(
    "definition-external-file",
    await part(page, library, { top: -34, height: 34 + 200 }),
    0,
  );
  await shot("definition-list", await part(page, side(page), { height: 330 }), 0);
});

state(AREA, "the outline: the open file's symbols in the palette", "/", async (page, shot) => {
  const shown = await openServer(page);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  const field = palette.getByRole("combobox", { name: /Search commands/ });
  await page.keyboard.press(`${mod}+Shift+P`);
  await field.fill("@");
  await expect(palette.locator(".picker-note")).toHaveText("No language server for this file");
  await shot("outline-no-server", palette, 24);
  await page.keyboard.press("Escape");
  await allow(shown);
  await page.keyboard.press(`${mod}+Shift+P`);
  await field.fill("@");
  const symbols = palette.getByRole("group", { name: "Symbols in server.ts" });
  await expect(symbols.locator(".picker-name")).toHaveCount(5);
  await shot("outline-symbols", palette, 24);
  await field.fill("@tot");
  await expect(symbols.locator(".picker-name")).toHaveText(["total"]);
  await shot("outline-filtered", palette, 24);
});

// ── Who wrote this line? ──────────────────────────────────────────────────────────────────────

/** fix-login's src/auth/session.ts as editable text, and its line numbers. */
async function sessionText(page: Page) {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/session.ts");
  await expect(shown.locator(".cm-changeGutter .cm-change-modified")).toHaveCount(4);
  const number = (n: number) =>
    shown.locator(".cm-lineNumbers .cm-gutterElement").filter({ hasText: new RegExp(`^${n}$`) });
  const ask = async (n: number) => {
    await number(n).scrollIntoViewIfNeeded();
    await number(n).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Who wrote this line?" }).click();
  };
  return { shown, number, ask };
}

state(
  AREA,
  "who wrote this line: the line number's menu and the answers by the line",
  "/",
  async (page, shot) => {
    const { shown, number, ask } = await sessionText(page);
    await number(6).click({ button: "right" });
    const menu = page.getByRole("menu", { name: "Line 6" });
    await expect(menu).toBeVisible();
    await menu.getByRole("menuitem").hover();
    await shot("line-menu", menu, 40);
    await menu.getByRole("menuitem").click();
    const popover = page.getByRole("dialog", { name: "Who wrote this line?" });
    await expect(popover).toContainText("No session recorded for this line.");
    await park(page);
    const top = () => part(page, shown, { height: 260 });
    await shot("line-author-commit-only", await top(), 0);
    await page.keyboard.press("Escape");
    await ask(2);
    await expect(popover).toContainText("You, in Hive's editor");
    await shot("line-author-editor", await top(), 0);
    await page.keyboard.press("Escape");
    await ask(1);
    await expect(popover.getByRole("button", { name: "Show session" })).toBeVisible();
    await shot("line-author-probably", await top(), 0);
    await focusByKey(
      page,
      shown.locator(".cm-content"),
      popover.getByRole("button", { name: "Show session" }),
    );
    await shot("line-author-probably-focus", popover, 12);
  },
);

state(
  AREA,
  "who wrote this line: a session's edit opens its row in Sessions",
  "/",
  async (page, shot) => {
    const { ask } = await sessionText(page);
    await ask(40);
    const row = side(page).locator(".session[data-focused]");
    await expect(row.locator(".session-edit")).toContainText("Edited lines 39–41");
    await expect(
      row.getByRole("list", { name: "Files changed" }).locator(".session-file"),
    ).toHaveCount(5);
    await park(page);
    await shot("line-author-session-row", row, 12);
  },
);

state(AREA, "who wrote this line: a file with no record at all", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await openText(page, "src/auth/login.ts");
  await expect(shown.locator(".cm-content")).toContainText("export const value = 1;");
  await shown
    .locator(".cm-lineNumbers .cm-gutterElement")
    .filter({ hasText: /^2$/ })
    .click({ button: "right" });
  await page.getByRole("menuitem", { name: "Who wrote this line?" }).click();
  const popover = page.getByRole("dialog", { name: "Who wrote this line?" });
  await expect(popover).toContainText("No session recorded for this line.");
  await park(page);
  await shot("line-author-unknown", await part(page, shown, { height: 190 }), 0);
});

// ── Markdown, pages, media, tables ────────────────────────────────────────────────────────────

const MARKDOWN = [
  "# Release notes",
  "",
  "A paragraph with **bold**, *italic*, ~~struck~~ and `inline code`, a [link](https://example.com/docs)",
  "and a path: `src/routes/orders/shipments/tracking/handler.ts`.",
  "",
  "## What changed",
  "",
  "- [x] Keep the session after a restart",
  "- [ ] Test the expired token",
  "- A plain item",
  "  - nested under it",
  "",
  "1. First",
  "2. Second",
  "",
  "> Quoted: nothing is pushed until you choose to.",
  "",
  "| Name | Type | Notes |",
  "|---|---|---|",
  "| id | number | The order's id |",
  "| total | number | In cents |",
  "",
  "```ts",
  "export function total(items: Item[]): number {",
  "  return items.reduce((sum, item) => sum + item.price, 0); // cents",
  "}",
  "```",
  "",
  "![The checkout flow](docs/checkout.png)",
  "",
  "---",
  "",
  "### Smaller heading",
  "",
  "#### And smaller",
  "",
  "Last paragraph.",
  "",
].join("\n");

/** fix-login's README.md with `MARKDOWN` as its (unsaved) text, pinned in its tab. */
async function markdown(page: Page) {
  await worktree(page, "fix-login");
  const shown = await openText(page, "README.md");
  await setText(page, shown, MARKDOWN);
  await page.keyboard.press(`${mod}+ArrowUp`);
  return shown;
}

state(AREA, "a Markdown file: its text, then rendered", "/", async (page, shot) => {
  const shown = await markdown(page);
  // The fence's language loads by itself: its tokens are coloured once it has.
  await expect(
    shown.locator(".cm-line", { hasText: "export function total" }).locator(".tok-keyword").first(),
  ).toBeVisible();
  await park(page);
  await shot("markdown-text", await part(page, shown, { height: 470 }), 0);
  const eye = shown.getByRole("button", { name: "Show rendered Markdown" });
  await eye.hover();
  await shot("markdown-eye-hover", shown.locator(".file-view-bar"));
  await eye.click();
  const preview = shown.locator(".markdown-view");
  await expect(preview.getByRole("heading", { name: "Release notes" })).toBeVisible();
  await park(page);
  await shot("markdown-preview", shown, 0);
  await shot("markdown-eye-pressed", shown.locator(".file-view-bar"));
  // A code block's copy button shows under the pointer, then says it copied.
  const code = preview.locator(".md-code");
  await code.hover();
  await expect
    .poll(() =>
      code.getByRole("button", { name: "Copy code" }).evaluate((e) => getComputedStyle(e).opacity),
    )
    .toBe("1");
  await shot("markdown-code-hover", code, 10);
  await preview.getByRole("link", { name: "link" }).hover();
  await shot("markdown-link-hover", preview.locator("p").first(), 10);
});

state(AREA, "a Markdown block edited in the preview", "/", async (page, shot) => {
  const shown = await markdown(page);
  await shown.getByRole("button", { name: "Show rendered Markdown" }).click();
  const preview = shown.locator(".markdown-view");
  await preview.getByText("A paragraph with").click();
  const box = preview.getByRole("textbox");
  await expect(box).toBeFocused();
  await park(page);
  await shot("markdown-block-edit", await part(page, shown, { height: 300 }), 0);
  await page.keyboard.press("Escape");
  await preview.locator("table").click();
  await expect(box).toBeFocused();
  await shot("markdown-block-edit-table", await part(page, shown, { top: 250, height: 300 }), 0);
});

state(
  AREA,
  "a Markdown preview: a table, a path and a code line wider than the view",
  "/",
  async (page, shot) => {
    await worktree(page, "fix-login");
    const shown = await openText(page, "docs/api.md");
    await shown.getByRole("button", { name: "Show rendered Markdown" }).click();
    await expect(
      shown.locator(".markdown-view").getByRole("heading", { name: "API" }),
    ).toBeVisible();
    await park(page);
    await shot("markdown-preview-wide", await part(page, shown, { height: 420 }), 0);
  },
);

state(
  AREA,
  "a rendered Markdown file changed on disk under unsaved edits",
  "/",
  async (page, shot) => {
    const shown = await markdown(page);
    await terminal(page, "write README.md the agent's text");
    await page.getByRole("tab", { name: /^README\.md/ }).click();
    await expect(shown.getByRole("alert")).toContainText("Changed on disk.");
    await shown.getByRole("button", { name: "Show rendered Markdown" }).click();
    await expect(shown.locator(".markdown-view")).toBeVisible();
    await park(page);
    await shot("markdown-preview-conflict", await part(page, shown, { height: 200 }), 0);
  },
);

const PAGE = `<!doctype html><title>Checkout</title>
<style>body{font:16px system-ui;margin:32px;color:#222;background:#fff}button{padding:8px 14px}</style>
<h1>Checkout</h1><p>Two items, 42.00 in total.</p><button>Pay</button>`;

state(AREA, "an HTML page: its text, then its preview", "/", async (page, shot) => {
  // The scheme the mock names for a page's preview, which nothing serves in a browser.
  await page.route("http://hive-file.localhost/mock/**", (route) =>
    route.fulfill({ body: PAGE, contentType: "text/html; charset=utf-8" }),
  );
  await worktree(page, "fix-login");
  const shown = await newFile(page, "page.html");
  await setText(page, shown, PAGE);
  await expect(shown.locator(".cm-line span").first()).toBeVisible();
  await park(page);
  await shot("page-text", await part(page, shown, { height: 180 }), 0);
  await shown.getByRole("button", { name: "Preview the page" }).click();
  const inside = shown.frameLocator("iframe.page-frame");
  await expect(inside.getByRole("heading", { name: "Checkout" })).toBeVisible();
  await park(page);
  await shot("page-preview", await part(page, shown, { height: 300 }), 0);
});

state(AREA, "an image", "/", async (page, shot) => {
  await worktree(page, "refactor-auth");
  const shown = await openDiff(page, "assets/logo.png");
  const image = shown.getByRole("img", { name: "assets/logo.png" });
  await expect.poll(() => image.evaluate((e: HTMLImageElement) => e.naturalWidth)).toBe(24);
  await park(page);
  await shot("media-image-changed", shown, 0);
});

state(AREA, "a PDF", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await newFile(page, "guide.pdf");
  await expect(shown.locator("iframe.media-view")).toBeVisible();
  await park(page);
  // Only the header: the frame is the browser's own viewer, which a headless one may not draw.
  await shot("media-pdf-header", await part(page, shown, { height: 300 }), 0);
});

/** fix-login's data/orders.csv as its table. */
async function orders(page: Page) {
  await worktree(page, "fix-login");
  const shown = await openText(page, "data/orders.csv");
  const grid = shown.getByRole("table", { name: "data/orders.csv" });
  await expect(grid.getByRole("columnheader")).toHaveText(["id", "customer", "total", "status"]);
  return { shown, grid };
}

state(
  AREA,
  "a CSV file as a table: selection, a cell being edited, the menu",
  "/",
  async (page, shot) => {
    const { shown, grid } = await orders(page);
    await park(page);
    await shot("table-default", await part(page, shown, { height: 300 }), 0);
    await shown.getByRole("button", { name: "Show as a table" }).hover();
    await shot("table-toggle-hover", shown.locator(".file-view-bar"));
    const customer = grid.getByRole("cell", { name: "Customer 2", exact: true });
    await customer.click();
    await park(page);
    await shot("table-cell-selected", await part(page, shown, { height: 200 }), 0);
    await customer.dblclick();
    const input = shown.getByRole("textbox", { name: "Cell value" });
    await expect(input).toBeFocused();
    await shot("table-cell-editing", await part(page, shown, { height: 200 }), 0);
    await input.fill("Ann");
    await page.keyboard.press("Enter");
    await expect(grid.getByRole("cell", { name: "Ann", exact: true })).toBeVisible();
    await shot(
      "table-cell-edited-unsaved",
      await part(page, shown, { top: -34, height: 34 + 200 }),
      0,
    );
    await grid.getByRole("cell", { name: "Customer 4", exact: true }).click({ button: "right" });
    const menu = page.getByRole("menu", { name: "Table" });
    await expect(menu).toBeVisible();
    await menu.getByRole("menuitem", { name: "Delete row" }).hover();
    await shot("table-menu", menu, 40);
    await page.keyboard.press("Escape");
    // The end of the table: the short last row padded.
    await shown.locator(".table-view").evaluate((e) => e.scrollTo(0, e.scrollHeight));
    await expect(grid.getByRole("row").filter({ hasText: "Late" })).toBeVisible();
    await park(page);
    await shot("table-end", await part(page, shown, { top: 600, height: 224 }), 0);
  },
);

state(AREA, "a table's find bar, and the file as text", "/", async (page, shot) => {
  const { shown, grid } = await orders(page);
  await grid.getByRole("cell", { name: "Customer 1", exact: true }).click();
  await page.keyboard.press(`${mod}+f`);
  const bar = shown.getByRole("search", { name: "Find in the table" });
  await expect(bar.getByRole("textbox", { name: "Find" })).toBeFocused();
  await page.keyboard.type("customer 1");
  await expect(bar.locator(".find-status")).toHaveText("11 matches");
  await page.keyboard.press("Enter");
  await expect(bar.locator(".find-status")).toHaveText("1 of 11");
  await park(page);
  await shot("table-find", await part(page, shown, { height: 330 }), 0);
  await bar.getByRole("textbox", { name: "Find" }).fill("nothing like it");
  await expect(bar.locator(".find-status")).toHaveText("No results");
  await shot("table-find-no-results", await part(page, shown, { height: 130 }), 0);
  await page.keyboard.press("Escape");
  await shown.getByRole("button", { name: "Show as a table" }).click();
  await expect(shown.locator(".cm-content")).toContainText("id,customer,total,status");
  await park(page);
  await shot("table-as-text", await part(page, shown, { height: 160 }), 0);
});

state(AREA, "a table with no rows, with sheets, cut short, unreadable", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const path = "data/orders.csv";
  const shown = await openText(page, path);
  await expect(shown.getByRole("table", { name: path })).toBeVisible();
  const table = { type: "table", worktree: FIX_LOGIN, path, error: null };
  const top = () => part(page, shown, { height: 200 });
  // As the service would answer for other files than the mock's one.
  await say(page, { ...table, sheets: [{ name: "", rows: [], total: 0, partial: false }] });
  await expect(shown.getByText("No rows.")).toBeVisible();
  await park(page);
  await shot("table-no-rows", await top(), 0);
  const rows = [
    ["sku", "name", "stock"],
    [
      "A-1",
      "A name long enough to be cut by its column, which is as wide as the widest allowed",
      "12",
    ],
    ["A-2", "Mug", "0"],
  ];
  const sheets = [
    { name: "Stock", rows, total: 12_000, partial: true },
    { name: "Prices", rows: [["sku", "price"]], total: 1, partial: false },
  ];
  await say(page, { ...table, sheets });
  await expect(shown.getByRole("tablist", { name: "Sheets" })).toBeVisible();
  await shot("table-sheets-partial", await part(page, shown, { height: 824 }), 0);
  await say(page, { ...table, sheets: [], error: `cannot read ${path}: invalid UTF-8 in row 3` });
  await expect(shown.getByText("invalid UTF-8")).toBeVisible();
  await shot("table-error", await top(), 0);
});

// ── The diff ──────────────────────────────────────────────────────────────────────────────────

/** fix-login's src/auth/session.ts as its diff. */
async function sessionDiff(page: Page) {
  await worktree(page, "fix-login");
  const shown = await openDiff(page, "src/auth/session.ts");
  await expect(shown.locator(".cm-changedLine").nth(1)).toHaveText(/opts\.rememberMe/);
  await expect(shown.locator(".cm-changedLine .tok-keyword").first()).toBeVisible();
  return shown;
}

/** Picks `option` of the select `label` in Settings → Appearance. */
async function appearance(page: Page, label: string, option: string) {
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Appearance" }).click();
  await dialog.getByRole("group", { name: label }).getByRole("button", { name: option }).click();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
}

state(AREA, "a changed file as a unified diff", "/", async (page, shot) => {
  const shown = await sessionDiff(page);
  await park(page);
  await shot("diff-window");
  await shot("diff-header", shown.locator(".file-view-bar"));
  await shot("diff-modified", await part(page, shown, { height: 330 }), 0);
  // An unchanged stretch, collapsed: under the pointer, then opened.
  const collapsed = shown.locator(".cm-collapsedLines").first();
  await collapsed.hover();
  await shot("diff-collapsed-hover", await part(page, shown, { top: 100, height: 100 }), 0);
  await collapsed.click();
  await expect(shown.locator(".cm-line", { hasText: "session helper 12" })).toBeVisible();
  await park(page);
  await shot("diff-expanded", await part(page, shown, { height: 330 }), 0);
});

state(
  AREA,
  "lines selected in the diff, and the diff's colour-blind palette",
  "/",
  async (page, shot) => {
    const shown = await sessionDiff(page);
    const added = shown.locator(".cm-changedLine");
    await added.nth(1).click();
    await page.keyboard.press(`${mod}+ArrowLeft`);
    await added.nth(3).click({ modifiers: ["Shift"] });
    await expect(shown.getByRole("button", { name: "Comment", exact: true })).toBeEnabled();
    await park(page);
    const lines = () => part(page, shown, { top: 0, height: 300 });
    await shot("diff-selection", await lines(), 0);
    await added.nth(1).click();
    await appearance(page, "Diff colors", "Color-blind");
    await park(page);
    await shot("diff-color-blind", await lines(), 0);
  },
);

state(AREA, "the diff of a new file, with a teammate's seen count", "/", async (page, shot) => {
  await worktree(page, "feat-checkout");
  const shown = await openDiff(page, "src/checkout/shipping.ts");
  await expect(shown.locator(".cm-changedLine")).toHaveCount(2);
  await expect(shown.getByRole("img", { name: "bob saw 1 of 2" })).toBeVisible();
  await park(page);
  await shot("diff-added-file", await part(page, shown, { height: 160 }), 0);
  const seen = shown.getByRole("checkbox", { name: "Seen" });
  await seen.check();
  await expect(seen).toBeChecked();
  await park(page);
  await shot("diff-seen-checked", shown.locator(".file-view-bar"));
  await focusByKey(page, shown.getByRole("button", { name: "Open in external editor" }), seen);
  await shot("diff-seen-focus", shown.locator(".file-view-bar"));
});

state(
  AREA,
  "the diff of a deleted file, a renamed one, one with no changes",
  "/",
  async (page, shot) => {
    await worktree(page, "refactor-auth");
    const deleted = await openDiff(page, "src/legacy/jwt.ts");
    await expect(deleted.locator(".cm-deletedChunk")).toHaveText(/export const value = 1;/);
    await park(page);
    await shot("diff-deleted-file", await part(page, deleted, { height: 160 }), 0);
    const renamed = await openDiff(page, "src/auth/token.ts");
    await expect(renamed.locator(".cm-changedLine").first()).toBeVisible();
    await park(page);
    await shot("diff-renamed-file", await part(page, renamed, { height: 160 }), 0);
    // Since an agent's last turn, which did not touch this file.
    const json = await openDiff(page, "package.json");
    await side(page).getByRole("combobox", { name: "Compare with" }).click();
    await page.getByRole("option", { name: "Since fix login redirect's last turn" }).click();
    await expect(json.getByText("No changes in this file.")).toBeVisible();
    await park(page);
    await shot("diff-no-changes", await part(page, json, { height: 160 }), 0);
  },
);

state(AREA, "what a diff compares with: the base menu", "/", async (page, shot) => {
  await worktree(page, "refactor-auth");
  await panelTab(page, "Diff");
  const base = side(page).getByRole("combobox", { name: "Compare with" });
  await expect(side(page).locator(".files-summary")).toContainText("5 files changed");
  await base.hover();
  await shot("diff-base-closed-hover", side(page).locator(".files-summary"), 8);
  await base.click();
  const list = page.getByRole("listbox");
  await expect(list.getByRole("option")).toHaveCount(6);
  await list.getByRole("option", { name: /write the tests/ }).hover();
  await shot("diff-base-menu", list, 44);
  await list.getByRole("option", { name: "HEAD" }).click();
  await expect(base).toHaveText("HEAD");
  await park(page);
  await shot("diff-base-head", side(page).locator(".files-summary"), 8);
  // The main worktree has no branch to compare with: the option says why.
  await worktree(page, "main");
  await expect(side(page).locator(".files-summary")).toBeVisible();
  await base.click();
  await expect(list.getByRole("option").first()).toBeVisible();
  await shot("diff-base-menu-main", list, 44);
});

state(AREA, "the commit picker", "/", async (page, shot) => {
  await worktree(page, "refactor-auth");
  await panelTab(page, "Diff");
  const base = side(page).getByRole("combobox", { name: "Compare with" });
  const picker = page.getByRole("dialog", { name: "Compare with a commit" });
  const pick = async () => {
    await base.click();
    await page.getByRole("option", { name: "A commit…" }).click();
    await expect(picker).toBeVisible();
  };
  await pick();
  await expect(picker.locator(".commit-short")).toHaveCount(4);
  await park(page);
  await shot("commit-picker", picker, 24);
  await picker.locator(".commit-row").nth(2).hover();
  await shot("commit-picker-row-hover", picker, 24);
  const filter = picker.getByRole("combobox", { name: "Filter commits" });
  await filter.fill("depend");
  await expect(picker.locator(".commit-short")).toHaveText(["c3d4e5f"]);
  await shot("commit-picker-filtered", picker, 24);
  await filter.fill("nothing like it");
  await expect(picker.getByText("No commits found")).toBeVisible();
  await shot("commit-picker-none", picker, 24);
  // The list as the store holds it before the service answers, cut short, and refused.
  const listed = (commits: unknown) =>
    page.evaluate(
      async ({ path, commits }) => {
        const url = "/src/store.ts";
        const { useHive } = await import(/* @vite-ignore */ url);
        const all = { ...useHive.getState().commits };
        if (commits) all[path] = commits;
        else delete all[path];
        useHive.setState({ commits: all });
      },
      { path: "/home/user/projects/api/.claude/worktrees/refactor-auth", commits },
    );
  await filter.fill("");
  await listed(null);
  await expect(picker.getByText("Loading commits…")).toBeVisible();
  await shot("commit-picker-loading", picker, 24);
  await listed({ commits: [], truncated: false, error: "git log failed: not a git repository" });
  await expect(picker.getByText("git log failed")).toBeVisible();
  await shot("commit-picker-error", picker, 24);
  await page.keyboard.press("Escape");
  await pick();
  await picker.locator(".commit-row").nth(2).click();
  await expect(base).toHaveText("c3d4e5f");
  await park(page);
  await shot("diff-base-commit", side(page).locator(".files-summary"), 8);
});

// ── Review comments ───────────────────────────────────────────────────────────────────────────

/** A comment of fix-login's session.ts, as the file view's Comment would add it. */
async function addComment(
  page: Page,
  from: number,
  to: number,
  body: string,
  worktree = FIX_LOGIN,
) {
  await page.evaluate(
    async ({ worktree, from, to, body }) => {
      const url = "/src/transport/index.ts";
      const { transport } = await import(/* @vite-ignore */ url);
      await transport.addComment(worktree, "src/auth/session.ts", from, to, body);
    },
    { worktree, from, to, body },
  );
}

state(AREA, "a comment written on lines of the diff", "/", async (page, shot) => {
  const shown = await sessionDiff(page);
  const added = shown.locator(".cm-changedLine");
  await added.nth(1).click();
  await page.keyboard.press(`${mod}+ArrowLeft`);
  await added.nth(3).click({ modifiers: ["Shift"] });
  const comment = shown.getByRole("button", { name: "Comment", exact: true });
  await comment.hover();
  await shot("comment-button-hover", shown.locator(".file-view-bar"));
  await comment.click();
  const input = shown.getByLabel("Lines 39–41");
  await expect(input).toBeFocused();
  await park(page);
  await shot("comment-input-empty", await part(page, shown, { height: 130 }), 0);
  await page.keyboard.type(
    "handle the expired token: what happens when the remembered session is older than thirty days and the store was restarted in between?",
  );
  await shot("comment-input-typed", await part(page, shown, { height: 130 }), 0);
  await page.keyboard.press("Enter");
  await expect(shown.locator(".cm-line.cm-commented")).toHaveCount(3);
  await added.first().click();
  await park(page);
  await shot("comment-marked-lines", await part(page, shown, { height: 330 }), 0);
});

state(
  AREA,
  "the worktree's comments: open, outdated, resolved, one being edited",
  "/",
  async (page, shot) => {
    await worktree(page, "fix-login");
    await panelTab(page, "Comments");
    await expect(side(page).locator(".comments .hint")).toContainText("No comments.");
    await park(page);
    await shot("comments-none", await part(page, side(page), { height: 160 }), 0);
    await addComment(page, 39, 41, "handle the expired token");
    await addComment(
      page,
      39,
      39,
      "rename this: `ttl` says nothing about remember me, and the next reader will not know which of the two lifetimes it holds",
    );
    await addComment(page, 1, 1, "sort the imports");
    await addComment(page, 43, 43, "resolved already");
    const open = side(page).getByRole("region", { name: "Open" });
    await expect(open.locator(".comment-body")).toHaveCount(4);
    await open.getByRole("listitem").nth(3).getByRole("button", { name: "Resolve" }).click();
    await expect(
      side(page).getByRole("region", { name: "Resolved" }).locator(".comment-body"),
    ).toHaveCount(1);
    // The agent rewrites the file: the comments whose code is gone are outdated.
    await terminal(page, 'write src/auth/session.ts import type { User } from "../types";');
    await expect(
      side(page).getByRole("region", { name: "Outdated" }).locator(".comment-body"),
    ).toHaveCount(2);
    await park(page);
    await shot("comments-groups", side(page), 0);
    const first = open.getByRole("listitem").first();
    await first.getByRole("button", { name: "Edit" }).click();
    const field = first.getByRole("textbox", { name: "Edit comment" });
    await expect(field).toBeFocused();
    await field.fill("sort the imports, types first");
    await shot("comments-editing", first, 8);
    await page.keyboard.press("Enter");
    await expect(first.locator(".comment-edited")).toBeVisible();
    await first.getByRole("button", { name: "Delete comment" }).hover();
    await shot("comments-edited-delete-hover", first, 8);
  },
);

state(AREA, "comments sent to an agent: one agent, several, none", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  await addComment(page, 39, 39, "rename this");
  await panelTab(page, "Comments");
  const bar = side(page).locator(".comments-bar");
  const all = bar.getByRole("button", { name: "Paste all open (1)" });
  await expect(all).toBeDisabled();
  await park(page);
  // No agent in the worktree: nothing to send to.
  await shot("comments-send-disabled", await part(page, side(page), { height: 240 }), 0);
  await terminal(page, "claude", "title fix the login");
  await terminal(page, "claude", "title write the tests");
  await expect(page.getByRole("tab", { name: "write the tests" })).toBeVisible();
  await expect(all).toBeEnabled();
  await all.hover();
  await shot("comments-send-enabled-hover", await part(page, side(page), { height: 240 }), 0);
  await all.click();
  const menu = page.getByRole("menu", { name: "Paste into agent" });
  await expect(menu.getByRole("menuitem")).toHaveCount(2);
  await menu.getByRole("menuitem").nth(1).hover();
  await shot("comments-send-menu", menu, 44);
});

state(AREA, "the file header's Paste into agent with lines selected", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  await terminal(page, "claude");
  await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
  const shown = await openDiff(page, "src/auth/session.ts");
  const added = shown.locator(".cm-changedLine");
  await added.nth(1).click();
  await page.keyboard.press(`${mod}+ArrowLeft`);
  await added.nth(3).click({ modifiers: ["Shift"] });
  const send = shown.getByRole("button", { name: "Paste into agent" });
  await expect(send).toBeEnabled();
  await send.hover();
  await shot("send-reference-enabled-hover", shown.locator(".file-view-bar"));
});

state(
  AREA,
  "a teammate's Hive: a file read as a Viewer, the owner's comment",
  "/?mock=guest",
  async (page, shot) => {
    // Two hosts: the status bar counts them, where one says "connected".
    await expect(page.locator(".hosts-item")).toContainText("2 hosts");
    await page.getByRole("combobox", { name: "Space" }).click();
    await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
    await expect(tree(page).getByRole("button", { name: "web", exact: true })).toBeVisible();
    await worktree(page, "main");
    const shown = await openText(page, "README.md");
    await expect(shown.locator(".cm-content")).toContainText("export const value");
    await park(page);
    await shot("guest-viewer-file", await part(page, shown, { top: -34, height: 34 + 160 }), 0);
    const csv = await openText(page, "data/orders.csv");
    await expect(csv.getByRole("table")).toBeVisible();
    await csv.locator(".table-view").evaluate((e) => e.scrollTo(0, e.scrollHeight));
    await expect(csv.locator(".table-note")).toContainText("Read-only");
    await shot("guest-viewer-table-note", await part(page, csv, { top: 700, height: 124 }), 0);
    await panelTab(page, "Comments");
    const item = side(page).getByRole("region", { name: "Open" }).getByRole("listitem").first();
    await expect(item.locator(".comment-body")).toHaveText("Keep the header sticky");
    await park(page);
    await shot("guest-owner-comment", item, 8);
  },
  { connected: false },
);

state(
  AREA,
  "a teammate's Hive as a Collaborator: a file to edit, a commit box with no push",
  "/?mock=guest&role=collaborator",
  async (page, shot) => {
    await expect(page.locator(".hosts-item")).toContainText("2 hosts");
    await page.getByRole("combobox", { name: "Space" }).click();
    await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
    await expect(tree(page).getByRole("button", { name: "web", exact: true })).toBeVisible();
    await worktree(page, "main");
    const shown = await openText(page, "README.md");
    await setText(page, shown, "# Web\n\nEdited by a Collaborator.\n");
    await expect(shown.getByRole("button", { name: "Save" })).toBeEnabled();
    await park(page);
    await shot(
      "guest-collaborator-file",
      await part(page, shown, { top: -34, height: 34 + 160 }),
      0,
    );
    await panelTab(page, "Diff");
    const box = side(page).getByRole("region", { name: "Commit" });
    await expect(box.getByRole("button", { name: "Commit" })).toBeVisible();
    await expect(box.getByRole("button", { name: "Push…" })).toHaveCount(0);
    await shot("guest-collaborator-commit-box", box, 8);
  },
  { connected: false },
);

// ── Review worktrees ──────────────────────────────────────────────────────────────────────────

state(
  AREA,
  "a review in a new worktree: made, brought back, discarded",
  "/",
  async (page, shot) => {
    const main = tree(page).getByRole("button", { name: "main", exact: true }).first();
    await main.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
    const create = page.getByRole("dialog", { name: "Review in a new worktree" });
    await expect(create).toContainText("from the tip of main");
    await shot("review-create", create, 24);
    await create.getByRole("button", { name: "Create review" }).click();
    await expect(create).toHaveCount(0);
    const review = tree(page).getByRole("button", { name: /^review-main/ });
    await expect(review).toHaveAttribute("aria-current", "true");
    await park(page);
    await shot("review-in-tree", review, 30);
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Bring changes back…" }).click();
    const bring = page.getByRole("dialog", { name: "Bring changes back" });
    await expect(bring.locator(".review-commits li")).toHaveCount(2);
    await shot("review-bring-back", bring, 24);
    await page.keyboard.press("Escape");
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Discard review…" }).click();
    const discard = page.getByRole("dialog", { name: "Discard review" });
    await expect(discard).toContainText("Delete the review");
    await shot("review-discard", discard, 24);
  },
);

state(
  AREA,
  "bringing a review back: refused, nothing to bring, still looking",
  "/",
  async (page, shot) => {
    await tree(page)
      .getByRole("button", { name: /^fix-login/ })
      .click({ button: "right" });
    await page.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
    await page.getByRole("button", { name: "Create review" }).click();
    const review = tree(page).getByRole("button", { name: /^review-fix-login/ });
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Bring changes back…" }).click();
    const bring = page.getByRole("dialog", { name: "Bring changes back" });
    await bring.getByRole("button", { name: "Bring back" }).click();
    await expect(bring.getByRole("alert")).toContainText("uncommitted changes");
    await park(page);
    await shot("review-bring-back-refused", bring, 24);
    // The dialog as the store holds it before the plan comes, then with a plan of no commits.
    const planned = (plan: unknown) =>
      page.evaluate(async (plan) => {
        const url = "/src/store.ts";
        const { useHive } = await import(/* @vite-ignore */ url);
        const s = useHive.getState();
        const answer = plan ? { ...s.worktreeDialog.plan, plan } : null;
        useHive.setState({
          worktreeDialog: { ...s.worktreeDialog, plan: answer, bringFailure: null },
        });
        return s.worktreeDialog.plan?.plan;
      }, plan);
    const was = (await planned(null)) as Record<string, unknown>;
    await expect(bring.getByText("Looking at the review's commits…")).toBeVisible();
    await shot("review-bring-back-looking", bring, 24);
    await page.keyboard.press("Escape");
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Bring changes back…" }).click();
    await expect(bring.locator(".review-commits li")).toHaveCount(2);
    await planned({ ...was, total: 0, commits: [] });
    await expect(bring.getByText("Nothing to bring back")).toBeVisible();
    await shot("review-bring-back-nothing", bring, 24);
  },
);

// ── Commit and push ───────────────────────────────────────────────────────────────────────────

state(AREA, "the commit box", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  await panelTab(page, "Diff");
  const box = side(page).getByRole("region", { name: "Commit" });
  await expect(box).toContainText("0 of 2 staged");
  await park(page);
  await shot("commit-box-empty", box, 8);
  const files = side(page).getByRole("tree", { name: "Files" });
  await pick(page, files, "src/auth");
  await files.getByRole("checkbox", { name: "Stage src/auth/session.ts" }).click();
  await expect(box).toContainText("1 of 2 staged");
  const message = box.getByLabel("Commit message");
  await message.fill("Keep the session longer\n\nA remembered session lives thirty days.");
  await park(page);
  await shot("commit-box-ready", box, 8);
  await box.getByRole("button", { name: "Commit" }).hover();
  await shot("commit-box-commit-hover", box, 8);
  await focusByKey(page, message, box.getByRole("button", { name: "Push…" }));
  await shot("commit-box-push-focus", box, 8);
  await box.getByRole("checkbox").check();
  await expect(box).toContainText("2 of 2 staged");
  await park(page);
  await shot("commit-box-all-staged", box, 8);
  await box.getByRole("button", { name: "Commit" }).click();
  const confirm = page.getByRole("dialog", { name: "Commit?" });
  await expect(confirm).toContainText("Commit 2 staged files");
  await shot("commit-confirm", confirm, 24);
  await confirm.getByRole("button", { name: "Commit" }).click();
  await expect(page.getByRole("status", { name: "Messages" })).toContainText("Committed 4f2a9c1");
  await expect(box).toContainText("0 of 0 staged");
  await park(page);
  await shot("commit-box-nothing-left", box, 8);
});

state(AREA, "the commit box: git's refusal, a jj repository", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  await panelTab(page, "Diff");
  const box = side(page).getByRole("region", { name: "Commit" });
  await expect(box).toContainText("0 of 2 staged");
  // A commit git refuses, asked of the fake service as the button would.
  await page.evaluate(async (worktree) => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    await transport.commit(worktree, "Keep the session longer");
  }, FIX_LOGIN);
  await expect(box.getByRole("alert")).toContainText("no changes added to commit");
  await park(page);
  await shot("commit-box-error", box, 8);
  // The main worktree of a jj repository: the project as the service would list it.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const { projects } = useHive.getState();
    const id = "/home/user/projects/api";
    useHive.setState({ projects: { ...projects, [id]: { ...projects[id], jj: true } } });
  });
  await tree(page).getByRole("button", { name: "main", exact: true }).nth(1).click();
  await expect(box.getByRole("note")).toContainText("jj repository");
  await park(page);
  await shot("commit-box-jj", box, 8);
});

state(AREA, "the push dialog", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  await panelTab(page, "Diff");
  const box = side(page).getByRole("region", { name: "Commit" });
  await box.getByRole("button", { name: "Push…" }).click();
  const push = page.getByRole("dialog", { name: "Push" });
  await expect(push).toContainText("and make it its upstream?");
  await park(page);
  await shot("push-new-branch", push, 24);
  // Before the service says where the branch goes, and when it cannot say.
  const target = (answer: unknown) =>
    page.evaluate(
      async ({ worktree, answer }) => {
        const url = "/src/store.ts";
        const { useHive } = await import(/* @vite-ignore */ url);
        const all = { ...useHive.getState().pushTargets };
        if (answer) all[worktree] = { ...all[worktree], ...answer };
        else delete all[worktree];
        useHive.setState({ pushTargets: all });
        return all[worktree];
      },
      { worktree: FIX_LOGIN, answer },
    );
  const was = await page.evaluate(async (worktree) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    return useHive.getState().pushTargets[worktree];
  }, FIX_LOGIN);
  await target(null);
  await expect(push.getByText(/Looking for where/)).toBeVisible();
  await shot("push-looking", push, 24);
  const error = "This worktree is on no branch (a detached HEAD): nothing to push";
  await target({ ...was, branch: null, target: null, at: null, error });
  await expect(push.getByRole("alert")).toContainText("detached HEAD");
  await shot("push-no-branch", push, 24);
  await target({ ...was, set_upstream: false, ahead: 0 });
  await expect(push).toContainText("It has no commit to send.");
  await shot("push-nothing-to-send", push, 24);
});

state(AREA, "a push with commits to send, then refused by the remote", "/", async (page, shot) => {
  await tree(page)
    .getByRole("button", { name: "main", exact: true })
    .first()
    .click({ button: "right" });
  await page.getByRole("menuitem", { name: "Push…" }).click();
  const push = page.getByRole("dialog", { name: "Push" });
  await expect(push).toContainText("1 commit to send.");
  await park(page);
  await shot("push-ahead", push, 24);
  await page.keyboard.press("Escape");
  await tree(page).getByRole("button", { name: "refactor-auth" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Push…" }).click();
  await push.getByRole("button", { name: "Push" }).click();
  await expect(push.getByRole("alert")).toContainText("! [rejected]");
  await park(page);
  await shot("push-rejected", push, 24);
});

// ── Syntax colours ────────────────────────────────────────────────────────────────────────────

const FENCES = [
  "# Languages",
  "",
  "```tsx",
  'export const Cart = ({ items }: Props) => <ul className="cart">{items.map(row)}</ul>;',
  "```",
  "",
  "```json",
  '{ "name": "shop", "private": true, "version": 2, "tags": null }',
  "```",
  "",
  "```css",
  ".cart > li:hover { color: #74ade8; padding: 4px 8px; }",
  "```",
  "",
  "```python",
  "def total(items: list[Item]) -> int:",
  "    return sum(i.price for i in items)  # cents",
  "```",
  "",
  "```rust",
  "pub fn total(items: &[Item]) -> u32 { items.iter().map(|i| i.price).sum() }",
  "```",
  "",
  "```bash",
  'for f in src/*.ts; do echo "$f" | wc -l; done',
  "```",
  "",
  "```yaml",
  "runs-on: ubuntu-latest # the runner",
  "```",
  "",
  "```sql",
  "SELECT id, total FROM orders WHERE status = 'paid' LIMIT 10;",
  "```",
  "",
].join("\n");

state(
  AREA,
  "syntax colours of several languages, in the editor and rendered",
  "/",
  async (page, shot) => {
    await worktree(page, "fix-login");
    const shown = await openText(page, "README.md");
    await setText(page, shown, FENCES);
    const line = (text: string) => shown.locator(".cm-line", { hasText: text });
    for (const text of [
      "export const Cart",
      "def total",
      "pub fn total",
      "SELECT id",
      "runs-on",
      "for f in",
    ]) {
      await expect(line(text).locator("[class*='tok-']").first()).toBeVisible();
    }
    await page.keyboard.press(`${mod}+ArrowUp`);
    await park(page);
    await shot("syntax-fences-text", await part(page, shown, { height: 690 }), 0);
    await shown.getByRole("button", { name: "Show rendered Markdown" }).click();
    const preview = shown.locator(".markdown-view");
    await expect(preview.locator(".md-code").nth(7).locator("span").first()).toBeVisible();
    await shot("syntax-fences-rendered", shown, 0);
  },
);

state(AREA, "a plugin's grammar colours its files", "/", async (page, shot) => {
  await worktree(page, "fix-login");
  const shown = await newFile(page, "schema.dusk");
  await shown.locator(".cm-content").click();
  const text = [
    "# settings",
    "/* a block",
    "   comment */ let Total = 42",
    "fn greet(name) {",
    '  return "hi" + name',
    "}",
  ];
  await page.keyboard.insertText(text.join("\n"));
  await expect(shown.locator(".cm-content")).toContainText("fn greet(name) {");
  // The grammar comes from the plugin's own files: on a busy machine, some seconds later.
  await expect(shown.locator(".cm-content span").filter({ hasText: /^greet$/ })).toBeVisible({
    timeout: 20_000,
  });
  await park(page);
  await shot("syntax-plugin-grammar", await part(page, shown, { height: 190 }), 0);
});
