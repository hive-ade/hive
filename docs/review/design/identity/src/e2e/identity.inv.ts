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

scene("main", "/", async (page, theme) => {
  await mainScene(page);
  await snap(page, theme, "main");
  await snap(page, theme, "main-sidebar", sidebar(page));
  await snap(page, theme, "main-tabs", page.locator(".terminals > .bar"));
});

// All nine states for real. The mock's seven agents already carry with_subagents, waiting_permission,
// waiting_you, error, ended, working and idle; two more agents bring waiting_plan and waiting_answer.
scene("states", "/?mock=states", async (page, theme) => {
  await expect(sidebar(page).locator(".tree-row.agent")).toHaveCount(7);
  const more = (n: number, dir: string, agentState: string, urgency: number, activity: string) => {
    const path = `/home/user/projects/${dir}`;
    const id = `mock-state-${n}`;
    return [
      {
        type: "agent_detected",
        channel: 1000 + n,
        id,
        project: `/home/user/projects/${dir.split("/")[0]}`,
        worktree: path,
        cwd: path,
      },
      {
        type: "agent_state",
        id,
        state: agentState,
        urgency,
        pending: true,
        interrupted: false,
        alert: null,
        notify: false,
        subagents: [],
        activity,
        since_ms: NOW - n * 97_000,
      },
      {
        type: "agent_usage",
        id,
        context_tokens: n * 11_000,
        context_limit: 200_000,
        output_tokens: n * 2_100,
      },
    ];
  };
  await send(
    page,
    ...more(8, "shop/.claude/worktrees/feat-checkout", "waiting_plan", 7, "Plan: split the coupon form"),
    ...more(9, "api/.claude/worktrees/refactor-auth", "waiting_answer", 6, "Which token lifetime?"),
  );
  await expect(sidebar(page).locator(".tree-row.agent")).toHaveCount(9);
  for (const state of [
    "idle",
    "working",
    "with_subagents",
    "waiting_permission",
    "waiting_plan",
    "waiting_answer",
    "waiting_you",
    "error",
    "ended",
  ]) {
    await expect(
      sidebar(page).locator(`.tree-row.agent .state-icon[data-state=${state}]`),
    ).toHaveCount(1);
  }
  await park(page);
  await snap(page, theme, "states", sidebar(page));
  await snap(page, theme, "states-window");
});

scene("diff", "/", async (page, theme) => {
  await sidebar(page).getByRole("button", { name: "fix-login", exact: true }).first().click();
  await side(page)
    .getByRole("tablist", { name: "Panel" })
    .getByRole("tab", { name: "Diff" })
    .click();
  await expect(side(page).locator(".panel-title")).toHaveText("Diff");
  const files = side(page).getByRole("tree", { name: "Files" });
  for (const folder of ["src", "auth"]) {
    const row = files
      .getByRole("treeitem")
      .filter({ has: page.getByText(folder, { exact: true }) });
    if ((await row.first().getAttribute("aria-expanded")) !== "true") await row.first().click();
  }
  await files
    .getByRole("treeitem")
    .filter({ has: page.getByText("session.ts", { exact: true }) })
    .first()
    .click();
  await expect(page.locator(".cm-changedLine").nth(1)).toBeVisible();
  await park(page);
  await snap(page, theme, "diff");
});

scene("settings", "/", async (page, theme) => {
  await page.keyboard.press(`${mod}+,`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Appearance" }).click();
  await page.mouse.move(1, 1);
  await snap(page, theme, "settings");
  await dialog.getByRole("button", { name: "Agents", exact: true }).click();
  await page.mouse.move(1, 1);
  await snap(page, theme, "settings-agents");
});

scene("switcher", "/", async (page, theme) => {
  const switcher = page.getByRole("combobox", { name: "Space" });
  for (const name of ["Work", "Client"]) {
    await switcher.click();
    await page.getByRole("option", { name: "New space…" }).click();
    const dialog = page.getByRole("dialog", { name: "New space" });
    await dialog.getByLabel("Name", { exact: true }).fill(name);
    await dialog.getByRole("button", { name: /^Create/ }).click();
    await expect(dialog).toHaveCount(0);
  }
  await switcher.click();
  await page.getByRole("option", { name: "Default", exact: true }).click();
  await switcher.click();
  await expect(page.locator(".space-list")).toBeVisible();
  await page.getByRole("option", { name: "Work", exact: true }).hover();
  await snap(page, theme, "switcher");
  await snap(page, theme, "switcher-crop", page.locator(".space-list"), 60);
});

scene("empty", "/?mock=empty", async (page, theme) => {
  await expect(page.getByRole("heading", { name: "No project open" })).toBeVisible();
  await park(page);
  await snap(page, theme, "empty");
});

scene("dialog", "/", async (page, theme) => {
  await sidebar(page).getByRole("button", { name: "shop", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: /^New worktree…/ }).click();
  const dialog = page.getByRole("dialog", { name: "New worktree" });
  await expect(dialog).toHaveAttribute("data-placed", "");
  await dialog.getByRole("textbox").first().fill("coupon-codes");
  await park(page);
  await snap(page, theme, "dialog");
  await snap(page, theme, "dialog-crop", dialog, 40);
});

scene("palette", "/", async (page, theme) => {
  await page.keyboard.press(`${mod}+Shift+P`);
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog.getByRole("textbox")).toBeFocused();
  await park(page);
  await snap(page, theme, "palette");
});

scene("menu and toast", "/", async (page, theme) => {
  await mainScene(page);
  await send(page, { type: "notice", message: "Pushed fix-login to origin" });
  await sidebar(page)
    .getByRole("button", { name: /^fix-login/ })
    .first()
    .click({ button: "right" });
  await expect(page.getByRole("menu", { name: /^Worktree/ })).toBeVisible();
  await park(page);
  await snap(page, theme, "menu");
});
