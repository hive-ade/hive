import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import fixture from "../../src/transport/mockThemes.json" with { type: "json" };
import { mod } from "../host";
import { expect, type Locator, open, type Page, test, THEMES } from "./shots";

// SCRATCH SPEC OF 33.2 (never committed): the key screens of the app on the mock transport, as
// they are today (ID_KEY=today) or with one identity direction's prototype theme, style sheet
// and DOM patch on top (ID_KEY=a|b|c, read from ID_SRC/<key>/).
//   theme.json  { "dark": { "vars": {..}, "terminal": {..}, "font_family": ".." }, "light": {..} }
//   style.css   the prototype style sheet (may use [data-appearance=dark|light])
//   patch.js    a function body run in the page before each picture: (scene, appearance) => void
const KEY = process.env.ID_KEY ?? "today";
const ROOT = "@ROOT@";
const SRC = resolve(process.env.ID_SRC ?? `${ROOT}/identity-src/dir`, KEY);
const OUT = resolve(process.env.ID_OUT ?? `${ROOT}/identity/img/${KEY}`);
const NOW = new Date("2026-12-20T15:00:00-03:00").getTime();
type Theme = (typeof THEMES)[number];
type Over = {
  vars?: Record<string, string>;
  terminal?: Record<string, string>;
  font_family?: string;
};

const read = (name: string) =>
  existsSync(`${SRC}/${name}`) ? readFileSync(`${SRC}/${name}`, "utf8") : "";
const OVER = (read("theme.json") ? JSON.parse(read("theme.json")) : {}) as Record<string, Over>;
const CSS = read("style.css");
const PATCH = read("patch.js");

function keep(png: Buffer, path: string) {
  mkdirSync(OUT, { recursive: true });
  const run = spawnSync("cwebp", ["-quiet", "-lossless", "-z", "6", "-o", path, "--", "-"], {
    input: png,
  });
  if (run.error || run.status !== 0) throw new Error(`cwebp: ${path}`);
}

async function clip(page: Page, target: Locator, pad: number) {
  const box = await target.boundingBox();
  if (!box) throw new Error("not shown");
  const view = page.viewportSize() ?? { width: 1440, height: 900 };
  const x = Math.max(0, Math.floor(box.x - pad));
  const y = Math.max(0, Math.floor(box.y - pad));
  return {
    x,
    y,
    width: Math.min(view.width, Math.ceil(box.x + box.width + pad)) - x,
    height: Math.min(view.height, Math.ceil(box.y + box.height + pad)) - y,
  };
}

async function send(page: Page, ...messages: object[]) {
  await page.evaluate(async (messages) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    for (const message of messages) onMessage(message);
  }, messages);
}

/** The direction's look on top of the built-in theme shown. */
async function dress(page: Page, theme: Theme) {
  const over = OVER[theme.suffix];
  if (over) {
    const base = (fixture as never as Record<string, Record<string, Record<string, unknown>>>)[
      theme.suffix
    ][theme.id] as {
      vars: Record<string, string>;
      terminal: { colors: Record<string, string>; font_family: string };
    };
    const resolved = {
      ...base,
      id: `hive-${KEY}-${theme.suffix}`,
      name: `Hive ${KEY}`,
      vars: { ...base.vars, ...(over.vars ?? {}) },
      terminal: {
        ...base.terminal,
        colors: { ...base.terminal.colors, ...(over.terminal ?? {}) },
        font_family: over.font_family ?? base.terminal.font_family,
      },
    };
    await send(page, { type: "theme", shown: theme.suffix, [theme.suffix]: resolved });
    await expect
      .poll(() =>
        page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg")),
      )
      .toBe(resolved.vars["--bg"]);
  }
  if (CSS) await page.addStyleTag({ content: CSS });
}

/** One picture: `<scene>-<theme>.webp` (the whole window, or `target` with `pad` around it). */
async function snap(
  page: Page,
  theme: Theme,
  scene: string,
  target: Locator | null = null,
  pad = 0,
) {
  if (PATCH) {
    await page.evaluate(
      ([code, scene, appearance]) => new Function("scene", "appearance", code)(scene, appearance),
      [PATCH, scene, theme.suffix],
    );
  }
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(200);
  const png = await page.screenshot({
    clip: target ? await clip(page, target, pad) : undefined,
    animations: "disabled",
  });
  keep(png, `${OUT}/${scene}-${theme.suffix}.webp`);
}

const sidebar = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const side = (page: Page) => page.getByRole("complementary", { name: "Side panel" });
const park = (page: Page) => page.mouse.move(700, 560);

async function terminalIn(page: Page, name: string) {
  await sidebar(page).getByRole("button", { name, exact: true }).first().click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".xterm-helper-textarea").last()).toBeFocused();
}
async function type(page: Page, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}
/** Replaces what the `n`th terminal opened shows with `text` (ANSI), as a program would print it. */
async function print(page: Page, n: number, text: string) {
  await page.evaluate(
    async ([n, text]) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      const found = [];
      for (let id = 0; id < 64; id += 1) if (terminal(id)) found.push(terminal(id));
      const term = found[n as number];
      if (!term) throw new Error(`no terminal ${n}`);
      await new Promise<void>((done) => term.write(`\x1b[2J\x1b[3J\x1b[H${text}`, done));
    },
    [n, text] as const,
  );
}

const E = "\x1b[";
const R = `${E}0m`;
const c = (code: string, text: string) => `${E}${code}m${text}${R}`;
const dim = (t: string) => c("90", t);
/** A session as a coding agent prints it: every ANSI colour the palette has to carry. */
const WORKING = [
  `${c("34", "~/projects/shop/.claude/worktrees/fix-login")} ${c("35", "fix-login")} ${c("32", "❯")} claude`,
  "",
  `${dim("╭──────────────────────────────────────────────────────────╮")}`,
  `${dim("│")} ${c("33", "✻")} ${c("1", "Fix the login redirect on Safari")}                       ${dim("│")}`,
  `${dim("╰──────────────────────────────────────────────────────────╯")}`,
  "",
  `${c("1;37", ">")} fix the login redirect on Safari: the cookie is dropped after the OAuth hop`,
  "",
  `${c("32", "●")} The session cookie is set with ${c("36", "SameSite=Strict")}, so Safari drops it on the`,
  "  cross-site redirect. I'll relax it and keep it secure.",
  "",
  `${c("32", "●")} ${c("1", "Read")}(${c("36", "src/auth/session.ts")})`,
  `  ${dim("⎿  Read 118 lines")}`,
  "",
  `${c("32", "●")} ${c("1", "Update")}(${c("36", "src/auth/session.ts")})`,
  `  ${dim("⎿  Updated with 3 additions and 1 removal")}`,
  `     ${dim("41")}    const cookie = serialize(token, {`,
  `     ${dim("42")} ${c("31", '-    sameSite: "strict",')}`,
  `     ${dim("42")} ${c("32", '+    sameSite: "lax",')}`,
  `     ${dim("43")} ${c("32", "+    secure: opts.secure ?? true,")}`,
  `     ${dim("44")}      path: "/",`,
  "",
  `${c("32", "●")} ${c("1", "Bash")}(${c("36", "bun test src/auth")})`,
  `  ${dim("⎿")}  ${c("32", "✓ 12 pass")}   ${c("31", "✗ 1 fail")}   ${c("4;34", "session.test.ts:88")}`,
  `     ${c("91", "error:")} expected ${c("33", '"lax"')} to be ${c("33", '"strict"')}`,
  `     ${c("93", "warn:")} 2 snapshots are obsolete  ${c("95", "bun 1.3")} ${c("96", "[1.42s]")}`,
  "",
  `${c("35", "✻")} ${c("35", "Updating the test…")} ${dim("(42s · ↓ 3.1k tokens · esc to interrupt)")}`,
  "",
].join("\r\n");
const PERMISSION = [
  `${c("32", "●")} ${c("1", "Bash")}(${c("36", "git push origin fix-login")})`,
  "",
  `${c("33", "╭──────────────────────────────────────────────────────────╮")}`,
  `${c("33", "│")} ${c("1", "Bash command")}                                             ${c("33", "│")}`,
  `${c("33", "│")}                                                          ${c("33", "│")}`,
  `${c("33", "│")}   git push origin fix-login                              ${c("33", "│")}`,
  `${c("33", "│")}   ${dim("Push the branch to the remote")}                          ${c("33", "│")}`,
  `${c("33", "│")}                                                          ${c("33", "│")}`,
  `${c("33", "│")} Do you want to proceed?                                  ${c("33", "│")}`,
  `${c("33", "│")} ${c("34", "❯ 1. Yes")}                                                 ${c("33", "│")}`,
  `${c("33", "│")}   2. Yes, and don't ask again for git push               ${c("33", "│")}`,
  `${c("33", "│")}   3. No, and tell the agent what to do ${dim("(esc)")}             ${c("33", "│")}`,
  `${c("33", "╰──────────────────────────────────────────────────────────╯")}`,
  "",
].join("\r\n");

/** shop/fix-login with one agent working and one waiting for permission, feat-checkout's waiting for you. */
async function mainScene(page: Page) {
  await terminalIn(page, "feat-checkout");
  await type(page, "claude");
  await type(page, "title Checkout: coupon field");
  await type(page, "state waiting_you");
  await terminalIn(page, "fix-login");
  await type(page, "claude");
  await type(page, "title Rate-limit the login endpoint");
  await type(page, "state waiting_permission");
  await expect(sidebar(page).locator(".state-icon[data-state=waiting_permission]")).toHaveCount(1);
  await terminalIn(page, "fix-login");
  await type(page, "claude");
  await type(page, "title Fix the login redirect on Safari");
  await type(page, "Updating the test");
  await expect(sidebar(page).locator(".state-icon[data-state=working]")).toHaveCount(1);
  await print(page, 1, PERMISSION);
  await print(page, 2, WORKING);
  await park(page);
}

function scene(title: string, url: string, reach: (page: Page, theme: Theme) => Promise<void>) {
  for (const theme of THEMES) {
    test(`${title} (${theme.suffix})`, async ({ page }) => {
      test.setTimeout(180_000);
      await page.clock.setFixedTime(new Date(NOW));
      await open(page, url, theme);
      await page.addStyleTag({ content: "*{caret-color:transparent !important}" });
      await dress(page, theme);
      await reach(page, theme);
    });
  }
}

// ── fork K2's scenes (33.2, round 2): menus, the bell's list, toasts, the empty screens, the lost service ──
/** Capture aid only: a confirmation's fade would be fast-forwarded to invisible by `animations: "disabled"`. */
async function prep(page: Page, theme: Theme, scene: string) {
  if (!PATCH) return;
  await page.evaluate(
    ([code, scene, appearance]) => new Function("scene", "appearance", code)(scene, appearance),
    [PATCH, scene, theme.suffix],
  );
  await page.waitForTimeout(250);
}
const HOLD = ".toast[data-kind='info']{animation:none !important}";
const notice = (page: Page, kind: "error" | "info", text: string) =>
  page.evaluate(
    async ([kind, text]) => {
      const url = "/src/store.ts";
      const { showNotice } = await import(/* @vite-ignore */ url);
      showNotice(kind, text);
    },
    [kind, text] as const,
  );

scene("k2 menus", "/", async (page, theme) => {
  await mainScene(page);
  await sidebar(page)
    .getByRole("button", { name: /^fix-login/ })
    .first()
    .click({ button: "right" });
  const menu = page.getByRole("menu", { name: /^Worktree/ });
  await expect(menu).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-menu");
  await snap(page, theme, "k2-menu");
  await prep(page, theme, "k2-menu-crop");
  await snap(page, theme, "k2-menu-crop", menu, 28);
  // the same menu with the icons of 7.7 kept, for the human to compare (only where the look hides them)
  const icons = await page.addStyleTag({
    content: ".context-menu:not(.inbox) [role='menuitem'] > svg:not(.state-icon){display:inline-block !important}",
  });
  await snap(page, theme, "k2-menu-icons-crop", menu, 28);
  await icons.evaluate((node) => node.remove());
  await page.keyboard.press("Escape");
  await sidebar(page).getByRole("button", { name: "shop", exact: true }).click({ button: "right" });
  const project = page.getByRole("menu").first();
  await expect(project.getByRole("menuitem", { name: /^New worktree…/ })).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-project-menu-crop");
  await snap(page, theme, "k2-project-menu-crop", project, 28);
  await page.keyboard.press("Escape");
  // a tab's menu: the tab of the agent waiting for permission
  await page.locator(".tab").first().click({ button: "right" });
  const tabMenu = page.getByRole("menu", { name: "Terminal" });
  await expect(tabMenu).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-tab-menu-crop");
  await snap(page, theme, "k2-tab-menu-crop", tabMenu, 28);
  await page.keyboard.press("Escape");
  await page.locator(".pending-bell").click();
  const inbox = page.getByRole("menu", { name: "Notifications" });
  await expect(inbox).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-inbox");
  await snap(page, theme, "k2-inbox");
  await prep(page, theme, "k2-inbox-crop");
  await snap(page, theme, "k2-inbox-crop", inbox, 28);
});

// The toast scenes, redone with the toast (fork OV). OV_AS renames the pictures, so that today's app
// (ID_KEY=today OV_AS=ov-today-) is kept beside the recommended one's `k2-*`.
const OV = (name: string) => (process.env.OV_AS ? name.replace(/^k2-/, process.env.OV_AS) : name);
const clearNotices = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState({ notices: [], update: null });
  });
const countdown = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState({ update: { phase: "countdown", version: "0.38.0", seconds: 8 } });
  });
// 33.1's own long samples (inventory/dialogs/toast-long-stack): the longest messages a toast carries today.
const LONG_ERROR =
  "git worktree add failed: fatal: '/home/user/projects/shop/.claude/worktrees/a-very-long-worktree-name-that-goes-on-and-on-without-a-single-space-to-break-at' already exists and is not an empty directory";
const LONG_COPY =
  "Copied /home/user/projects/shop/.claude/worktrees/a-very-long-worktree-name-that-goes-on-and-on-without-a-single-space-to-break-at";
const LONG_MERGE =
  "The pull request could not be merged: the base branch requires all conversations on code to be resolved, and 2 of 5 required status checks are still pending (build, e2e)";

scene("k2 toasts", "/", async (page, theme) => {
  await page.addStyleTag({ content: HOLD });
  await mainScene(page);
  const stack = page.locator(".toasts");
  const shot = async (name: string, whole = false) => {
    await park(page);
    if (whole) {
      await prep(page, theme, name);
      await snap(page, theme, OV(name));
    }
    await prep(page, theme, `${name}-crop`);
    await snap(page, theme, OV(`${name}-crop`), stack, 36);
  };
  // one confirmation
  await notice(page, "info", "Pushed fix-login to origin");
  await expect(page.locator(".toast")).toHaveCount(1);
  await shot("k2-toast-info");
  // one error, its reason a literal from the system
  await clearNotices(page);
  await notice(page, "error", "Cannot open a terminal: in use by fish (1485): close its terminals first");
  await expect(page.locator(".toast")).toHaveCount(1);
  await shot("k2-toast-error");
  // one error, the longest message
  await clearNotices(page);
  await notice(page, "error", LONG_ERROR);
  await expect(page.locator(".toast")).toHaveCount(1);
  await shot("k2-toast-long");
  // the update's countdown, with its action
  await clearNotices(page);
  await countdown(page);
  await expect(page.locator(".toast-action")).toHaveCount(1);
  await shot("k2-toast-update");
  // an error and a confirmation (the pair the page showed before), in the whole window too
  await clearNotices(page);
  await notice(page, "error", "Cannot open a terminal: in use by fish (1485): close its terminals first");
  await notice(page, "info", "Pushed fix-login to origin");
  await expect(page.locator(".toast")).toHaveCount(2);
  await shot("k2-toasts", true);
  // three stacked (the most, 10.3), the newest the menu's own "Copied <path>"
  await notice(page, "info", "Copied /home/user/projects/shop/.claude/worktrees/fix-login");
  await expect(page.locator(".toast")).toHaveCount(3);
  await shot("k2-toasts3");
  // three stacked, each the longest of its kind
  await clearNotices(page);
  await notice(page, "error", LONG_ERROR);
  await notice(page, "info", LONG_COPY);
  await notice(page, "error", LONG_MERGE);
  await expect(page.locator(".toast")).toHaveCount(3);
  await shot("k2-toasts-long", true);
});

scene("k2 empty", "/?mock=empty", async (page, theme) => {
  await expect(page.getByRole("heading", { name: "No project open" })).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-empty");
  await snap(page, theme, "k2-empty");
});

scene("k2 no terminal", "/", async (page, theme) => {
  await sidebar(page).getByRole("button", { name: /^feat-checkout/ }).first().click();
  await expect(page.getByText(/^No terminal in/)).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-noterminal");
  await snap(page, theme, "k2-noterminal");
});

scene("k2 disconnected", "/", async (page, theme) => {
  await mainScene(page);
  // The app's own words when the link to the service ends (`src-tauri/src/lib.rs`).
  await send(page, { type: "disconnected", reason: "the hive bridge exited", bundled: true });
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await park(page);
  await prep(page, theme, "k2-disconnected");
  await snap(page, theme, "k2-disconnected");
});
