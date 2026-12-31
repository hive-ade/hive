import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { fontsIn } from "./ready";
import { pickTheme } from "./theme";

// 38.10: a failed job's log and a pull request's review threads go to an agent of the worktree
// on their branch as quoted text, pasted without Enter.

/** Records each terminal write the page makes, as [terminal, text]; returns a reader. */
async function recordWrites(page: Page): Promise<() => Promise<[number, string][]>> {
  await page.evaluate(async () => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    const write = transport.writeTerminal.bind(transport);
    const w = window as unknown as { writes: [number, string][] };
    w.writes = [];
    transport.writeTerminal = (id: number, data: string) => {
      w.writes.push([id, data]);
      return write(id, data);
    };
  });
  return () => page.evaluate(() => (window as unknown as { writes: [number, string][] }).writes);
}

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page) => tree(page).locator(".tree-row.worktree", { hasText: "fix-login" });

/** `count` terminals of fix-login, each running an agent that takes bracketed pastes. */
async function startAgents(page: Page, count: number, bracketed = true) {
  await fontsIn(page);
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  for (let n = 1; n <= count; n++) {
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
    await page.keyboard.type("claude");
    await page.keyboard.press("Enter");
    await expect(tree(page).locator(".tree-row.agent")).toHaveCount(n);
  }
  if (!bracketed) return;
  await page.evaluate(async (count) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    for (let id = 1; id <= count; id++) terminal(id).write("\x1b[?2004h");
  }, count);
}

const setup = (page: Page, storage: Record<string, string>) =>
  page.addInitScript((items) => {
    for (const [key, value] of Object.entries(items)) localStorage.setItem(key, value);
  }, storage);

test("a failed job's log goes to the agent as quoted text, without Enter", async ({ page }) => {
  await page.goto("/");
  await startAgents(page, 1);
  const writes = await recordWrites(page);
  await row(page).locator(".run-badge").click();
  const panel = page.getByRole("region", { name: "Actions" });
  // Sent as it is shown: nothing to send before the log is there.
  const send = panel.getByRole("button", { name: "Paste into agent" });
  await expect(send).toHaveCount(0);
  await panel.getByRole("button", { name: "Show the end of its log" }).click();
  await expect(panel.locator(".run-log")).toContainText("##[error]");
  await send.focus();
  await page.keyboard.press("Enter");
  await expect.poll(writes).toHaveLength(1);
  const [[terminal, text]] = (await writes()) as [[number, string]];
  expect(terminal).toBe(1);
  expect(text.startsWith("\x1b[200~A failed GitHub Actions job ")).toBe(true);
  expect(text).toContain("quoted by Hive");
  expect(text).toContain("\r> Job: test\r> Run: CI #101\r> Branch: worktree-fix-login\r");
  const end = "\r> ##[error]Process completed with exit code 1.\r\x1b[201~";
  expect(text.endsWith(end)).toBe(true);
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
});

test("a review thread goes to the agent picked in the menu, by keyboard", async ({ page }) => {
  await page.goto("/");
  await startAgents(page, 2);
  const writes = await recordWrites(page);
  await row(page).locator(".pull-badge").click();
  const threads = page.getByRole("region", { name: "Review threads (4)" });
  await expect(threads.locator(".pull-thread details[open]")).toHaveCount(2);
  const where = "src/auth/login.ts:12–14";
  await threads
    .getByRole("button", { name: `Paste into agent: ${where}` })
    .first()
    .focus();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu", { name: "Paste into agent" });
  await expect(menu.getByRole("menuitem")).toHaveCount(2);
  await expect(menu.getByRole("menuitem").first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect.poll(writes).toHaveLength(1);
  const [[terminal, text]] = (await writes()) as [[number, string]];
  expect(terminal).toBe(2);
  expect(text).toContain("> Pull request: #12\r> File: src/auth/login.ts\r> Lines: 12-14\r");
  expect(text).toContain("> octo-reviewer wrote:\r> > This loses the page asked for:\r");

  // An outdated thread is folded, opened by keyboard.
  const outdated = threads.locator(".pull-thread", { hasText: "Outdated" });
  await outdated.locator("summary").focus();
  await page.keyboard.press("Enter");
  await expect(outdated.getByText("Rename this.")).toBeVisible();
});

/** Enter as a finger that holds it gives it: one press, its repeats, its release. */
async function holdEnter(page: Page) {
  for (let n = 0; n < 12; n++) {
    await page.keyboard.down("Enter");
    await page.waitForTimeout(30);
  }
  await page.keyboard.up("Enter");
}

/** Two presses, 150 ms apart. */
async function doubleEnter(page: Page) {
  await page.keyboard.press("Enter");
  await page.waitForTimeout(150);
  await page.keyboard.press("Enter");
}

// The agent's terminal has the keyboard as soon as the text is in it: what is left of the Enter
// that sent it would submit someone else's words (#52).
for (const [how, enter] of [
  ["held", holdEnter],
  ["pressed twice", doubleEnter],
] as const) {
  for (const agents of [1, 2]) {
    const on = agents === 1 ? "the button" : "an agent of the menu";
    test(`an Enter ${how} on ${on} sends once and submits nothing`, async ({ page }) => {
      await page.goto("/");
      await startAgents(page, agents);
      const writes = await recordWrites(page);
      await row(page).locator(".pull-badge").click();
      const threads = page.getByRole("region", { name: "Review threads (4)" });
      await threads.getByRole("button", { name: "Paste into agent: README.md" }).focus();
      if (agents === 2) {
        // Held, it opens the menu and picks nothing in it.
        await holdEnter(page);
        await expect(page.getByRole("menu", { name: "Paste into agent" })).toBeVisible();
        await expect(page.getByRole("menuitem").first()).toBeFocused();
        expect(await writes()).toEqual([]);
      }
      await enter(page);
      await expect.poll(writes).not.toEqual([]);
      await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
      // The user's own, once they have seen the text, is as any other: the only one there.
      await page.waitForTimeout(700);
      await page.keyboard.press("Enter");
      await expect.poll(async () => (await writes()).at(-1)?.[1]).toBe("\r");
      const [[, text], ...after] = (await writes()) as [[number, string], ...[number, string][]];
      expect(text.startsWith("\x1b[200~A review thread ")).toBe(true);
      expect(text.indexOf("\x1b[201~")).toBe(text.length - "\x1b[201~".length);
      expect(after.map(([, typed]) => typed)).toEqual(["\r"]);
    });
  }
}

test("an agent not at a prompt gets nothing, and Hive says why", async ({ page }) => {
  await page.goto("/");
  await startAgents(page, 1, false);
  const writes = await recordWrites(page);
  await row(page).locator(".pull-badge").click();
  const threads = page.getByRole("region", { name: "Review threads (4)" });
  await threads.getByRole("button", { name: "Paste into agent: README.md" }).click();
  await expect(
    page.getByText(/Cannot paste into the agent: Hive has not seen the program/),
  ).toBeVisible();
  expect((await writes()).filter(([, text]) => text.includes("quoted by Hive"))).toEqual([]);
});

test("no worktree, no thread, and a GitHub that has none to give each say so", async ({ page }) => {
  await page.goto("/");
  await row(page).locator(".pull-badge").click();
  const panel = page.getByRole("region", { name: "PRs" });
  // No agent runs there yet.
  const send = panel.getByRole("button", { name: "Paste into agent: README.md" });
  await expect(send).toBeDisabled();
  await expect(send).toHaveAttribute("title", "No agent in this worktree");
  await panel.getByRole("button", { name: "Pull requests" }).click();
  await panel.getByRole("button", { name: /Rate limit the API/ }).click();
  await expect(panel.getByRole("region", { name: "Review threads (0)" })).toContainText("None");
  await panel.getByRole("button", { name: "Pull requests" }).click();
  await panel.getByRole("button", { name: /New checkout flow/ }).click();
  await expect(panel.getByRole("alert")).toContainText("Cannot load the review threads: gh api");
  await expect(panel.getByRole("region", { name: "Files (1)" })).toBeVisible();
});

test("threads that come after the details move nothing above them", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/");
  // The threads are held back until the details are measured.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const w = window as unknown as { threads: unknown; release: () => void };
    const stop = useHive.subscribe((s: { openPull: { threads: unknown } | null }) => {
      if (!s.openPull?.threads) return;
      stop();
      w.threads = s.openPull.threads;
      const without = { ...s.openPull, threads: null };
      useHive.setState({ openPull: without });
      w.release = () => useHive.setState({ openPull: { ...without, threads: w.threads } });
    });
  });
  await row(page).locator(".pull-badge").click();
  const panel = page.locator(".pulls");
  await expect(panel.locator(".pull-heading")).toBeVisible();
  await page.waitForFunction(() => "release" in window);
  const places = () =>
    panel.evaluate((el) =>
      [...el.querySelectorAll(".pulls-bar, .pull-heading, .pull-meta, .pull-actions")].map((e) => {
        const { x, y, width, height } = e.getBoundingClientRect();
        return [x, y, width, height];
      }),
    );
  const before = await places();
  expect(before).toHaveLength(4);
  await page.evaluate(() => (window as unknown as { release: () => void }).release());
  await expect(page.getByRole("region", { name: "Review threads (4)" })).toBeVisible();
  expect(await places()).toEqual(before);
  // Scrolled now, by the threads.
  expect(await panel.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
});

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the threads and the log's buttons fit a narrow panel (${theme})`, async ({ page }) => {
    await setup(page, { "hive.widths": JSON.stringify({ panelWidth: 280 }) });
    await page.setViewportSize({ width: 640, height: 500 });
    await page.goto("/");
    await pickTheme(page, theme);
    // 640 px hides the sidebar or the panel's tree: the pull request is opened from the store.
    await page.evaluate(async () => {
      const [store, pulls] = ["/src/store.ts", "/src/pulls.ts"];
      const { select, setPanelView, setRightPanel, useHive } = await import(store);
      const shop = "/home/user/projects/shop";
      select(`${shop}/.claude/worktrees/fix-login`);
      setRightPanel("files");
      setPanelView("pulls");
      (await import(pulls)).showPull(shop, 12);
      const long = "a-very-long-folder-name/".repeat(8);
      const wait = setInterval(() => {
        const open = useHive.getState().openPull;
        if (!open?.threads) return;
        clearInterval(wait);
        const [first, ...rest] = open.threads.threads;
        const path = `${long}${"a-very-long-file-name".repeat(4)}.ts`;
        const body = `${"x".repeat(300)} \`${"y".repeat(300)}\``;
        const comments = [{ ...first.comments[0], author: "z".repeat(39), body }];
        const threads = [first, { ...first, id: "long", path, comments }, ...rest];
        useHive.setState({ openPull: { ...open, threads: { ...open.threads, threads } } });
      }, 20);
    });
    const threads = page.getByRole("region", { name: "Review threads (5)" });
    await expect(threads).toBeVisible();
    await threads.evaluate((section) => section.scrollIntoView({ block: "start" }));
    const fit = await threads.evaluate((section) => {
      const panel = section.closest(".pulls") as HTMLElement;
      const box = section.getBoundingClientRect();
      const inside = [...section.querySelectorAll("button, .pull-thread-lines, .session-meta")];
      return {
        // The panel itself: a row's own step under the pointer reaches past the text (35.2).
        scrolls: panel.scrollWidth > panel.clientWidth,
        out: inside
          .map((el) => el.getBoundingClientRect())
          .filter((r) => r.width > 0 && r.right > box.right + 1).length,
      };
    });
    expect(fit).toEqual({ scrolls: false, out: 0 });
    await expectNoAxeViolations(page, [".pulls"]);
    await page.screenshot({ path: `target/e2e/send-ci-${theme}.png` });
  });
}
