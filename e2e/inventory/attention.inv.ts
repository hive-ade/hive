import { mod } from "../host";
import { pickTheme } from "../theme";
import { expect, type Page, state } from "./shots";

// What Stage 36 added for following agents, in 36.1's area: the bell's list (what each asks, those
// stopped together, the summary of a return), the agent's menu (reminders, numbered places), the
// silence dialog, the agent switcher, the resume card and its note, Undo close and a terminal's
// path links.

const AREA = "attention";
/** Around a dialog, and around a menu or a list. */
const AROUND = 28;
const HANGS = 40;

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const tabs = (page: Page) =>
  page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab");
const list = (page: Page) => page.getByRole("menu", { name: "Notifications" });
const menu = (page: Page) => page.getByRole("menu");
const space = (page: Page) => page.getByRole("combobox", { name: "Space" });
const park = (page: Page) => page.mouse.move(720, 890);

async function terminal(page: Page) {
  const count = await tabs(page).count();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(tabs(page)).toHaveCount(count + 1);
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm").last()).toBeVisible();
}

/** Starts an agent in `worktree`'s terminal, named `title`. */
async function agentIn(page: Page, worktree: string, title: string) {
  const agents = tree(page).locator(".tree-row.agent");
  const count = await agents.count();
  await tree(page).getByRole("button", { name: worktree, exact: true }).click();
  await terminal(page);
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(agents).toHaveCount(count + 1);
  await page.keyboard.insertText(`title ${title}`);
  await page.keyboard.press("Enter");
  await expect(tree(page).getByText(title, { exact: true })).toBeVisible();
}

/** Goes to the agent `title` in the tree and types `line` to it. */
async function tell(page: Page, title: string, line: string) {
  await tree(page).getByText(title, { exact: true }).click();
  await page.locator(".terminal-pane:not([hidden])").last().click();
  await page.keyboard.insertText(line);
  await page.keyboard.press("Enter");
}

const windowFocus = (page: Page, type: "blur" | "focus") =>
  page.evaluate((type) => window.dispatchEvent(new Event(type)), type);

state(AREA, "the bell's list after a while away", "/", async (page, shot) => {
  await page.clock.install();
  await agentIn(page, "fix-login", "login form");
  await agentIn(page, "feat-checkout", "checkout");
  await agentIn(page, "fix-login", "schema");
  await agentIn(page, "feat-checkout", "payments");
  await windowFocus(page, "blur");
  await tell(page, "login form", "state waiting_you");
  await tell(page, "checkout", "state waiting_permission bun run migrate --all --and-then-some");
  await tell(page, "schema", "state error rate_limit");
  await tell(page, "payments", "state error rate_limit");
  await expect(page.locator(".tree-row.agent").getByLabel("error")).toHaveCount(2);
  await page.clock.fastForward("25:00");
  await windowFocus(page, "focus");
  await park(page);
  const bell = page.locator(".pending-bell");
  await bell.focus();
  await page.keyboard.press("Enter");
  await expect(list(page).getByRole("menuitem", { name: /^While you were away/ })).toBeVisible();
  await shot("bell-away", list(page), HANGS);
  const rows = list(page).locator(".inbox-group");
  await rows.first().click();
  await list(page)
    .getByRole("menuitem", { name: /^While you were away/ })
    .click();
  await park(page);
  await shot("bell-away-open", list(page), HANGS);
});

state(AREA, "the agent's menu", "/?mock=states", async (page, shot) => {
  const row = page.locator(".tree-row.agent").nth(1);
  await expect(row).toBeVisible();
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const agents: { terminal: number; cwd: string }[] = Object.values(useHive.getState().agents);
    useHive.setState({ tabs: agents.map((a) => ({ id: a.terminal, cwd: a.cwd })) });
  });
  await row.getByRole("button").click({ button: "right" });
  await park(page);
  await shot("agent-menu-waits", menu(page), HANGS);
  await menu(page).getByRole("menuitemcheckbox", { name: "Place 3" }).click();
  await row.getByRole("button").click({ button: "right" });
  await menu(page).getByRole("menuitem", { name: "Remind me tomorrow" }).click();
  await row.getByRole("button").click({ button: "right" });
  await park(page);
  await shot("agent-menu-reminded", menu(page), HANGS);
  await page.keyboard.press("Escape");
  await page.locator(".tree-row.agent").first().getByRole("button").click({ button: "right" });
  await park(page);
  await shot("agent-menu-works", menu(page), HANGS);
});

state(AREA, "silence a space", "/?mock=states", async (page, shot) => {
  await page.clock.install({ time: new Date(2026, 11, 26, 14, 40) });
  await space(page).click();
  await page.getByRole("option", { name: "Silence this space…" }).click();
  const dialog = page.getByRole("dialog", { name: /^Silence / });
  await expect(dialog).toBeVisible();
  await park(page);
  await shot("silence", dialog, AROUND);
  await dialog.getByRole("combobox").click();
  await park(page);
  await shot("silence-choices", dialog, AROUND);
  await page.keyboard.press("Escape");
  await dialog.getByRole("button", { name: "Silence", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await space(page).click();
  await park(page);
  await shot("space-silenced", page.getByRole("listbox", { name: "Space" }), HANGS);
  await page.getByRole("option", { name: "Change silence…" }).click();
  await expect(dialog).toBeVisible();
  await park(page);
  await shot("silence-change", dialog, AROUND);
});

state(AREA, "the agent switcher", "/?mock=states", async (page, shot) => {
  const switcher = page.getByRole("dialog", { name: "Switch agent" });
  await page.keyboard.press(`${mod}+Shift+E`);
  await expect(switcher).toBeVisible();
  await shot("switcher-empty", switcher, AROUND);
  await page.keyboard.press("Escape");
  await expect(page.locator("dialog.palette")).toHaveCount(0);
  await page.evaluate(async () => {
    const [store, places, reduce] = ["/src/store.ts", "/src/agentPlaces.ts", "/src/reduce.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { putInPlace } = await import(/* @vite-ignore */ places);
    const { apply } = await import(/* @vite-ignore */ reduce);
    const agents: { id: string; terminal: number; cwd: string }[] = Object.values(
      useHive.getState().agents,
    );
    useHive.setState({ tabs: agents.map((a) => ({ id: a.terminal, cwd: a.cwd })) });
    for (const [i, a] of agents.entries()) {
      const title = i % 2 ? "fix login" : "rewrite the whole checkout flow of the shop, again";
      apply({ type: "agent_title", channel: a.terminal, id: a.id, title });
      if (i < 9) putInPlace(a.id, i + 1);
    }
    useHive.setState({ notices: [], agentVisits: agents.map((a) => a.id) });
  });
  await page.keyboard.press(`${mod}+Shift+E`);
  await expect(switcher).toBeVisible();
  await park(page);
  await shot("switcher", switcher, AROUND);
});

state(AREA, "the resume card and a note", "/", async (page, shot, theme) => {
  // The time away is counted by the clock the page starts with.
  await page.clock.install();
  await page.reload();
  await pickTheme(page, theme.id);
  await tree(page).getByRole("button", { name: "fix-login", exact: true }).click();
  await terminal(page);
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
  await terminal(page);
  await page.clock.fastForward(10 * 60_000);
  await tabs(page).first().click();
  const strip = page.getByRole("region", { name: "Resume card" });
  await expect(strip).toBeVisible();
  await park(page);
  await shot("resume-card", strip, HANGS);
  await strip.getByRole("button", { name: /You asked/ }).click();
  await strip.getByRole("textbox", { name: "Note on this session" }).fill("test the login");
  await park(page);
  await shot("resume-card-open", strip, HANGS);
  await page.keyboard.press("Escape");
  await tree(page).getByRole("button", { name: "fix-login", exact: true }).click({
    button: "right",
  });
  await page.getByRole("menuitem", { name: "Note…" }).click();
  const note = page.getByRole("dialog", { name: "Note" });
  await expect(note).toBeVisible();
  await park(page);
  await shot("note", note, AROUND);
});

state(AREA, "a tab closed, with its Undo", "/", async (page, shot) => {
  await tree(page).getByRole("button", { name: "fix-login", exact: true }).click();
  for (let i = 0; i < 3; i++) await terminal(page);
  const toasts = page.getByRole("status", { name: "Messages" });
  await tabs(page).last().hover();
  await page
    .getByRole("button", { name: /^Close/ })
    .last()
    .click();
  await park(page);
  await expect(toasts.locator(".toast")).toBeVisible();
  await shot("undo-close", toasts, HANGS);
  await tabs(page).last().hover();
  await page
    .getByRole("button", { name: /^Close/ })
    .last()
    .click();
  await park(page);
  await shot("undo-close-two", toasts, HANGS);
});

state(AREA, "a path a terminal printed, under the pointer", "/", async (page, shot) => {
  await tree(page).getByRole("button", { name: "fix-login", exact: true }).click();
  await terminal(page);
  await page.keyboard.type("at run (src/auth/login.ts:2:7)");
  await page.keyboard.press("Enter");
  const pane = page.locator(".terminal-pane:not([hidden])");
  const box = await pane.locator(".xterm-screen").boundingBox();
  if (!box) throw new Error("no terminal");
  await page.mouse.move(box.x + 100, box.y + 26);
  await page.keyboard.down(mod);
  await expect(pane.locator(".xterm-cursor-pointer")).toHaveCount(1);
  await shot("terminal-path", pane, 0);
  await page.keyboard.up(mod);
});
