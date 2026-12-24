import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 33.20 (`docs/review/design/identity.md` §5.1): the approved state cell, Hive's own drawing,
// wherever an agent's state shows. Its colours are the theme's state colours: under Hive Dark and
// Hive Light that is three (neutral, amber, red), under any other theme the theme's own.

const THEMES = ["hive-dark", "hive-light", "one-dark", "one-light"];

/** The colour variable each state's cell takes. */
const COLOUR: Record<string, string> = {
  waiting_permission: "--state-permission",
  waiting_plan: "--state-permission",
  waiting_answer: "--state-permission",
  waiting_you: "--state-you",
  error: "--state-error",
  working: "--state-working",
  with_subagents: "--state-subagents",
  idle: "--state-idle",
  ended: "--state-ended",
};
const STATES = Object.keys(COLOUR);

/** The computed colour of CSS variable `name`, as a cell's `color` reads it (`rgb(…)`). */
const colourOf = (page: Page, name: string) =>
  page.evaluate((name) => {
    const probe = document.createElement("i");
    probe.style.color = `var(${name})`;
    document.body.append(probe);
    const colour = getComputedStyle(probe).color;
    probe.remove();
    return colour;
  }, name);

/** Each cell in `where`: its state, its colour, and its fill, edge and cut-out where it has them. */
const drawn = (where: Locator) =>
  where.locator(".state-icon").evaluateAll((cells) =>
    cells.map((cell) => {
      const fill = cell.querySelector(".cell-solid, .cell-fill");
      const solid = cell.querySelector(".cell-solid");
      const ink = cell.querySelector(".cell-ink, .cell-ink-line");
      return {
        state: cell.getAttribute("data-state") ?? "",
        colour: getComputedStyle(cell).color,
        fill: fill && getComputedStyle(fill).fill,
        edge: solid && getComputedStyle(solid).stroke,
        ink: ink && getComputedStyle(ink)[ink.matches(".cell-ink") ? "fill" : "stroke"],
      };
    }),
  );

/** Expects every cell in `where` in its state's colour, the amber ones filled, edged and cut out
 * in the theme's amber (`--amber`, `--amber-edge`, `--amber-ink`). */
async function expectStateColours(page: Page, where: Locator) {
  const [fill, edge, ink] = await Promise.all(
    ["--amber", "--amber-edge", "--amber-ink"].map((name) => colourOf(page, name)),
  );
  for (const cell of await drawn(where)) {
    const colour = await colourOf(page, COLOUR[cell.state] ?? "");
    expect(cell.colour, cell.state).toBe(colour);
    if (cell.fill !== null) expect(cell.fill, cell.state).toBe(fill);
    if (cell.edge !== null) expect(cell.edge, cell.state).toBe(edge);
    if (cell.ink !== null) expect(cell.ink, cell.state).toBe(ink);
  }
}

/** The frozen pictures' amber (identity.md §5.1): fill, edge and cut-out, per Hive theme. */
const FROZEN_AMBER: Record<string, [string, string, string]> = {
  "hive-dark": ["rgb(249, 180, 52)", "rgb(249, 180, 52)", "rgb(22, 22, 23)"],
  "hive-light": ["rgb(245, 175, 32)", "rgb(163, 106, 0)", "rgb(20, 22, 27)"],
};

test("state cells: the empty screen's legend draws the nine, in each theme's colours", async ({
  page,
}) => {
  await page.goto("/?mock=empty");
  const legend = page.getByRole("region", { name: "Agent states" });
  await expect(legend.getByRole("listitem")).toHaveCount(9);
  await expect(legend.locator(".state-icon")).toHaveCount(9);
  expect((await drawn(legend)).map((cell) => cell.state)).toEqual([
    "waiting_permission",
    "waiting_plan",
    "waiting_answer",
    "waiting_you",
    "error",
    "working",
    "with_subagents",
    "idle",
    "ended",
  ]);
  for (const theme of THEMES) {
    await pickTheme(page, theme);
    await expectStateColours(page, legend);
    await legend.screenshot({ path: `target/e2e/state-cells-legend-${theme}.png` });
    await expectNoAxeViolations(page, [".empty-state"]);
  }
  // Under the Hive themes, three colours: neutral greys, amber (you) and red (error).
  for (const theme of ["hive-dark", "hive-light"]) {
    await pickTheme(page, theme);
    const [permission, you, working, subagents, idle, ended, error] = await Promise.all(
      ["permission", "you", "working", "subagents", "idle", "ended", "error"].map((key) =>
        colourOf(page, `--state-${key}`),
      ),
    );
    expect([you, subagents], theme).toEqual([permission, working]);
    const cells = await drawn(legend);
    const colours = new Set(cells.map((cell) => cell.colour));
    expect(colours, theme).toEqual(new Set([permission, error, working, idle, ended]));
    const plan = cells.find((cell) => cell.state === "waiting_plan");
    expect([plan?.fill, plan?.edge, plan?.ink], theme).toEqual(FROZEN_AMBER[theme]);
  }
});

/** Opens the next terminal in the selected worktree from the "+" menu. */
async function terminal(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
}

/** Agent `id` on terminal `channel`, in `state` (pending as the mock service says). */
const agent = (page: Page, id: string, channel: number, state: string) =>
  page.evaluate(
    async ({ id, channel, state }) => {
      const [reduce, mock] = ["/src/reduce.ts", "/src/transport/mock.ts"];
      const { apply } = await import(/* @vite-ignore */ reduce);
      const { agentStatus } = await import(/* @vite-ignore */ mock);
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
      apply({ type: "agent_state", id, ...agentStatus(state), subagents: [] });
    },
    { id, channel, state },
  );

test("state cells: the tree, the tabs and the bell list, in each theme", async ({ page }) => {
  // Ten terminals, then four themes, each with its axe check.
  test.slow();
  await page.setViewportSize({ width: 2400, height: 900 });
  await page.goto("/?mock=states");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.locator(".tree-row.agent")).toHaveCount(7);
  // Nine terminals of fix-login's, each an agent in one state, and a plain terminal last.
  await tree.getByRole("button", { name: "fix-login", exact: true }).first().click();
  for (let id = 1; id <= STATES.length + 1; id++) await terminal(page);
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" });
  await expect(tabs.getByRole("tab")).toHaveCount(STATES.length + 1);
  for (const [i, state] of STATES.entries()) await agent(page, `cell-${i}`, i + 1, state);
  await expect(tabs.locator(".state-icon")).toHaveCount(STATES.length);
  expect((await drawn(tabs)).map((cell) => cell.state)).toEqual(STATES);
  // Only an agent's tab has something in front of its name (identity.md §5.3, on probation).
  const plain = tabs.locator(".tab").last();
  await expect(plain.getByRole("tab").locator("svg")).toHaveCount(0);

  const bell = page.locator(".pending-bell");
  for (const theme of THEMES) {
    await pickTheme(page, theme);
    await expectStateColours(page, tree);
    await expectStateColours(page, tabs);
    await tree.screenshot({ path: `target/e2e/state-cells-tree-${theme}.png` });
    await page
      .locator(".terminals > .bar")
      .screenshot({ path: `target/e2e/state-cells-tabs-${theme}.png` });
    // The cells themselves: each named as its state, in both places.
    await expectNoAxeViolations(page, ["nav.sidebar .state-icon", ".terminals > .bar .state-icon"]);
    // The bell's list: each pending agent's cell leads its row.
    await bell.click();
    const inbox = page.getByRole("menu", { name: "Notifications" });
    await expect(inbox.locator(".state-icon").first()).toBeVisible();
    await expectStateColours(page, inbox);
    await inbox.screenshot({ path: `target/e2e/state-cells-bell-${theme}.png` });
    await page.keyboard.press("Escape");
    await expect(inbox).toHaveCount(0);
  }
});

/** The names of the animations running on `el` and inside it. */
const animations = (el: Locator) =>
  el.evaluate((node) =>
    node.getAnimations({ subtree: true }).map((a) => (a as CSSAnimation).animationName),
  );

const focus = (page: Page) => page.evaluate(() => window.dispatchEvent(new Event("focus")));

test("state cells: only working breathes; a cell that starts to wait for you stays still", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  await focus(page);
  const tree = page.getByRole("navigation", { name: "Projects" });
  const rows = tree.locator(".tree-row.agent");
  await expect(rows).toHaveCount(7);
  // Working's core breathes; with subagents, its three cores. Nothing else moves (P6, the frozen
  // `10-states.css`); the call keyed on the service's alert is 34.1's.
  const working = rows.locator(".state-icon[data-state=working]").first();
  await expect.poll(() => animations(working)).toEqual(["cell-breath"]);
  const subagents = rows.locator(".state-icon[data-state=with_subagents]").first();
  await expect
    .poll(() => animations(subagents))
    .toEqual(["cell-breath", "cell-breath", "cell-breath"]);
  for (const state of ["idle", "ended", "error", "waiting_permission", "waiting_you"]) {
    const cell = rows.locator(`.state-icon[data-state=${state}]`).first();
    expect(await animations(cell), state).toEqual([]);
  }
  // The working agent (the mock's sixth) starts to wait for permission: its cell changes, still.
  const row = rows.nth(5);
  const cell = row.locator(".state-icon");
  await expect(cell).toHaveAttribute("data-state", "working");
  const toState = (state: string) =>
    page.evaluate(async (state) => {
      const [reduce, mock] = ["/src/reduce.ts", "/src/transport/mock.ts"];
      const { apply } = await import(/* @vite-ignore */ reduce);
      const { agentStatus } = await import(/* @vite-ignore */ mock);
      apply({ type: "agent_state", id: "mock-state-6", ...agentStatus(state), subagents: [] });
    }, state);
  await toState("waiting_permission");
  await expect(cell).toHaveAttribute("data-state", "waiting_permission");
  expect(await animations(cell)).toEqual([]);
  await expect(cell).toHaveCSS("animation-name", "none");

  // A call from the service (its `alert`) makes the cell arrive, once (33.23).
  await page.evaluate(async () => {
    const [reduce, mock] = ["/src/reduce.ts", "/src/transport/mock.ts"];
    const { apply } = await import(/* @vite-ignore */ reduce);
    const { agentStatus } = await import(/* @vite-ignore */ mock);
    const status = agentStatus("waiting_answer", null, 0, "action");
    apply({ type: "agent_state", id: "mock-state-6", ...status, subagents: [] });
  });
  await expect(cell).toHaveAttribute("data-arrive", "true");
  await expect(cell).toHaveCSS("animation-name", "arrive");
  await expect(cell).toHaveCSS("animation-duration", "0.14s");

  // Under reduced motion the breath stops too.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await toState("working");
  await expect(cell).toHaveAttribute("data-state", "working");
  await expect.poll(() => animations(cell)).toEqual([]);
  // And a call arrives as a fade, with no scale (motion.md §2.5).
  await page.evaluate(async () => {
    const [reduce, mock] = ["/src/reduce.ts", "/src/transport/mock.ts"];
    const { apply } = await import(/* @vite-ignore */ reduce);
    const { agentStatus } = await import(/* @vite-ignore */ mock);
    const status = agentStatus("waiting_permission", null, 0, "action");
    apply({ type: "agent_state", id: "mock-state-6", ...status, subagents: [] });
  });
  await expect(cell).toHaveAttribute("data-state", "waiting_permission");
  await expect(cell).toHaveAttribute("data-arrive", "true");
  await expect(cell).toHaveCSS("animation-name", "arrive-still");
});

test("state cells: a split pair's left tab is the one plain tab with something before its name", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).first().click();
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" });
  for (let i = 1; i <= 2; i++) {
    await terminal(page);
    await expect(tabs.getByRole("tab")).toHaveCount(i);
  }
  const [left, right] = [tabs.getByRole("tab").nth(0), tabs.getByRole("tab").nth(1)];
  await expect(tabs.getByRole("tab").locator("svg")).toHaveCount(0);
  // Paired, the left half shows the split mark (the pair's own sign, 20.5) and no state cell;
  // the right half stays bare.
  await left.click();
  await page.keyboard.press(`${mod}+Shift+D`);
  await expect(left.locator("svg")).toHaveCount(1);
  await expect(left.locator("svg.tab-split")).toHaveCount(1);
  await expect(left.locator(".state-icon")).toHaveCount(0);
  await expect(right.locator("svg")).toHaveCount(0);
});
