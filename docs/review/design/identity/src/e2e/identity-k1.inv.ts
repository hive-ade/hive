import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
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
      test.setTimeout(Number(process.env.K1_T ?? 180_000));
      await page.clock.setFixedTime(new Date(NOW));
      await open(page, url, theme);
      await page.addStyleTag({ content: "*{caret-color:transparent !important}" });
      await dress(page, theme);
      await reach(page, theme);
    });
  }
}


// ── fork K1's scenes (33.2, round 2): tab bar, dialog, buttons, select, Settings, tooltip ──
// Today's pictures of these scenes: ID_KEY=today ID_OUT=<…/identity/img/r> writes k1-today-<scene>.
const P = KEY === "today" ? "k1-today-" : "k1-";
const DUMP = process.env.K1_DUMP;
async function dump(page: Page, name: string, selector: string) {
  if (!DUMP) return;
  const html = await page.evaluate((s) => document.querySelector(s)?.outerHTML ?? "", selector);
  writeFileSync(`${DUMP}/${name}.html`, html);
}

scene("k1 tabs", "/", async (page, theme) => {
  await mainScene(page);
  await dump(page, "terminals", ".terminals");
  await dump(page, "right-panel", ".right-panel");
  await dump(page, "sidebar", ".sidebar");
  await snap(page, theme, `${P}tabs`);
  await snap(page, theme, `${P}tabs-bar`, page.locator(".terminals > .bar"), 10);
});

scene("k1 dialog", "/", async (page, theme) => {
  await sidebar(page).getByRole("button", { name: "shop", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: /^New worktree…/ }).click();
  const dialog = page.getByRole("dialog", { name: "New worktree" });
  await expect(dialog).toHaveAttribute("data-placed", "");
  await dialog.getByRole("textbox").first().fill("coupon-codes");
  await park(page);
  await dump(page, "dialog", "dialog[open]");
  await snap(page, theme, `${P}dialog`);
  await snap(page, theme, `${P}dialog-crop`, dialog, 40);
});

scene("k1 settings", "/", async (page, theme) => {
  await page.keyboard.press(`${mod}+,`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  await dump(page, "settings-first", "dialog[open]");
  await dialog.getByRole("button", { name: "Appearance" }).click();
  await page.mouse.move(1, 1);
  await dress(page, theme);
  await dump(page, "settings-appearance", "dialog[open]");
  await snap(page, theme, `${P}settings`);
  await dialog.getByRole("button", { name: "Agents", exact: true }).click();
  await page.mouse.move(1, 1);
  await dress(page, theme); // the Appearance page asks the mock for its theme again: put the look back
  await dump(page, "settings-agents", "dialog[open]");
  await snap(page, theme, `${P}settings-agents`);
});

scene("k1 palette", "/", async (page, theme) => {
  await page.keyboard.press(`${mod}+Shift+P`);
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog.getByRole("textbox")).toBeFocused();
  await park(page);
  await dump(page, "palette", "dialog[open]");
  await snap(page, theme, `${P}palette`);
});

scene("k1 settings terminal", "/", async (page, theme) => {
  await page.keyboard.press(`${mod}+,`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Terminal", exact: true }).click();
  await page.mouse.move(1, 1);
  await snap(page, theme, `${P}settings-terminal`);
  await dialog.getByRole("button", { name: "Appearance" }).click();
  await dress(page, theme);
  await dialog.getByRole("combobox", { name: "Theme" }).click();
  await expect(page.getByRole("listbox")).toBeVisible();
  await page.mouse.move(1, 1);
  await dump(page, "select-list", ".select-list");
  await snap(page, theme, `${P}select`);
  await snap(page, theme, `${P}select-crop`, page.getByRole("listbox"), 150);
});

scene("k1 confirm", "/", async (page, theme) => {
  await sidebar(page)
    .getByRole("button", { name: /^feat-checkout/ })
    .first()
    .click({ button: "right" });
  await page.getByRole("menuitem", { name: /^Delete…/ }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await park(page);
  await dump(page, "confirm", "dialog[open]");
  await snap(page, theme, `${P}confirm`);
  await snap(page, theme, `${P}confirm-crop`, dialog, 40);
});

scene("k1 split", "/", async (page, theme) => {
  await mainScene(page);
  await page.keyboard.press(`${mod}+Shift+D`);
  await page.waitForTimeout(400);
  await park(page);
  await snap(page, theme, `${P}split`);
});

scene("k1 tips", "/", async (page, theme) => {
  await mainScene(page);
  for (const which of ["tip-key", "tip-tab"]) {
    await snap(page, theme, `${P}${which}`);
    const tipBox = page.locator(".rk1-tip");
    if (await tipBox.count()) await snap(page, theme, `${P}${which}-crop`, tipBox, 110);
  }
});

// The strip under load: seven agents' tabs with long titles, the last one active.
scene("k1 many", "/", async (page, theme) => {
  const titles = [
    "Rate-limit the login endpoint",
    "Fix the login redirect on Safari after the OAuth hop drops the session cookie",
    "Checkout: coupon field",
    "refactor/payments-gateway-adapter-v2",
    "Write the migration for orders.shipping_address_id",
    "Docs",
    "Bump dependencies and fix what breaks in the build",
  ];
  for (const [i, title] of titles.entries()) {
    await terminalIn(page, i % 2 ? "feat-checkout" : "fix-login");
    await type(page, "claude");
    await type(page, `title ${title}`);
    await type(page, `state ${["waiting_permission", "working", "waiting_you", "idle", "working", "idle", "waiting_answer"][i]}`);
  }
  await park(page);
  await snap(page, theme, `${P}many`);
  await snap(page, theme, `${P}many-bar`, page.locator(".terminals > .bar"), 8);
});

// The default action while it cannot run yet: the dialog before a name is typed.
scene("k1 disabled", "/", async (page, theme) => {
  await sidebar(page).getByRole("button", { name: "shop", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: /^New worktree…/ }).click();
  const dialog = page.getByRole("dialog", { name: "New worktree" });
  await expect(dialog).toHaveAttribute("data-placed", "");
  await park(page);
  await snap(page, theme, `${P}dialog-empty-foot`, dialog.locator("footer"), 6);
});

// The three kinds of tab side by side: an agent's terminal, a plain terminal, a file.
scene("k1 kinds", "/", async (page, theme) => {
  await terminalIn(page, "fix-login");
  await type(page, "claude");
  await type(page, "title Rate-limit the login endpoint");
  await type(page, "state waiting_permission");
  await terminalIn(page, "fix-login");
  const files = side(page).getByRole("tree", { name: "Files" });
  await files
    .getByRole("treeitem")
    .filter({ has: page.getByText("README.md", { exact: true }) })
    .first()
    .dblclick();
  await page.waitForTimeout(500);
  await park(page);
  await snap(page, theme, `${P}kinds`);
  await snap(page, theme, `${P}kinds-bar`, page.locator(".terminals > .bar"), 8);
});

// A name the service refuses: the row's error line.
scene("k1 error", "/", async (page, theme) => {
  await sidebar(page).getByRole("button", { name: "shop", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: /^New worktree…/ }).click();
  const dialog = page.getByRole("dialog", { name: "New worktree" });
  await expect(dialog).toHaveAttribute("data-placed", "");
  await dialog.getByRole("textbox").first().fill("fix login?");
  await page.waitForTimeout(600);
  await park(page);
  await snap(page, theme, `${P}dialog-error-crop`, dialog, 40);
});
