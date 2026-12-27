import { expect, test } from "@playwright/test";
import { pickTheme } from "./theme";

test("states: every agent and subagent shows the state cell the service sent", async ({ page }) => {
  await page.goto("/?mock=states");
  // One Dark's state tokens (a new install shows Hive Dark, 33.20).
  await pickTheme(page, "one-dark");
  const tree = page.getByRole("navigation", { name: "Projects" });
  const rows = tree.locator(".tree-row.agent, .subagent-line");
  await expect(rows).toHaveCount(12);
  const shown = await rows.evaluateAll((els) =>
    els.map((el) => {
      const icon = el.querySelector(".state-icon") as SVGElement;
      // The layout box, whatever its drawing's motion.
      const box = getComputedStyle(icon);
      return [
        el.className,
        icon.getAttribute("aria-label"),
        el.querySelector(".label, .subagent-type")?.textContent,
        box.width,
        box.height,
      ];
    }),
  );
  expect(shown).toEqual([
    ["tree-row agent", "running subagents", "Claude", "14px", "14px"],
    ["subagent-line", "working", "Explore", "11px", "11px"],
    ["subagent-line", "working", "subagent", "11px", "11px"],
    ["tree-row agent", "waiting for permission", "Claude", "14px", "14px"],
    ["subagent-line", "waiting for permission", "general-purpose", "11px", "11px"],
    ["subagent-line", "waiting for your answer", "Explore", "11px", "11px"],
    ["tree-row agent", "waiting for you", "Claude", "14px", "14px"],
    ["subagent-line", "idle", "researcher", "11px", "11px"],
    ["tree-row agent", "error", "Claude", "14px", "14px"],
    ["tree-row agent", "ended", "Claude", "14px", "14px"],
    ["tree-row agent", "working", "Claude", "14px", "14px"],
    ["tree-row agent", "idle", "Claude", "14px", "14px"],
  ]);
  // The cells take the state tokens; the names do not (R, 34.1): a state that needs the user
  // names itself in the text's ink, the others in the quiet one.
  const permission = tree.locator(".tree-row.agent .state-label[data-state=waiting_permission]");
  await expect(permission).toHaveCSS("color", "rgb(220, 224, 229)");
  const working = tree.locator(".tree-row.agent .state-label[data-state=working]");
  await expect(working).toHaveCSS("color", "rgb(154, 158, 171)");
  // Working's core breathes, in its state's color, on a subagent's line too.
  const breathing = tree.locator(".tree-row.agent .state-icon[data-state=working]");
  await expect(breathing.locator(".cell-breath")).toHaveCSS("animation-name", "cell-breath");
  await expect(breathing).toHaveCSS("color", "rgb(116, 173, 232)");
  const subWorking = tree.locator(".subagent-line .state-icon[data-state=working]").first();
  await expect(subWorking).toHaveCSS("color", "rgb(116, 173, 232)");
  // After the state's name: what the agent is doing, then the time in it at the right, on one
  // line (the row's second, 34.1).
  const line = permission.locator("xpath=..");
  await expect(line.locator(".state-activity")).toHaveText("Editing src/auth/login.ts");
  await expect(line.locator(".state-activity")).toHaveCSS("white-space", "nowrap");
  await expect(line.locator(".state-time")).toHaveText(/^\d+m$/);
});

test("states: a subagent is one quiet line under its agent that does nothing when clicked", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  const tree = page.getByRole("navigation", { name: "Projects" });
  const line = tree.locator(".subagent-line").first();
  const agent = tree.locator(".tree-row.agent").first();
  // Its type, what it is doing and the time in its state, on one line shorter than an agent's
  // row, smaller and muted as the agent's time and activity are.
  await expect(line.locator(".subagent-type")).toHaveText("Explore");
  await expect(line.locator(".subagent-activity")).toHaveText("Searching useSession");
  await expect(line.locator(".subagent-activity")).toHaveCSS("text-overflow", "ellipsis");
  await expect(line.locator(".subagent-time")).toHaveText(/^\d+[smh]$/);
  const [lineBox, agentBox] = [await line.boundingBox(), await agent.boundingBox()];
  expect(lineBox?.height).toBe(18);
  expect(agentBox?.height).toBeGreaterThan(18);
  await expect(line).toHaveCSS("font-size", "11px");
  const muted = await agent.locator(".state-activity").evaluate((el) => getComputedStyle(el).color);
  await expect(line).toHaveCSS("color", muted);
  // No hover state, nothing to focus, and a click or a right-click changes nothing.
  const current = page.locator("[aria-current=true]");
  const before = await current.count();
  await line.hover();
  await expect(line).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await expect(line).toHaveCSS("cursor", "default");
  await expect(line.locator("button, [tabindex]")).toHaveCount(0);
  await line.click();
  await line.click({ button: "right" });
  await expect(current).toHaveCount(before);
  await expect(agent).toHaveAttribute("data-selected", "false");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(page.locator(".file-view")).toHaveCount(0);
});

test("states: collapsed nodes show the most urgent state inside; F8 walks the pending agents", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  await pickTheme(page, "one-dark");
  const tree = page.getByRole("navigation", { name: "Projects" });
  const chip = page.getByRole("button", { name: "3 pending: notifications" });
  await expect(chip).toBeVisible();
  // Agents wait: the bell in amber (One Dark's permission colour), its count in ink (34.1).
  await expect(chip.locator("svg")).toHaveCSS("color", "rgb(222, 193, 132)");
  await expect(chip.locator(".pending-count")).toHaveCSS("color", "rgb(220, 224, 229)");

  // Collapsed: the project shows waiting for permission (a subagent's, via its agent).
  await tree.getByRole("button", { name: "Collapse shop" }).click();
  const shop = tree.locator(".tree-row.project").first();
  const icon = shop.locator(".state-icon");
  await expect(icon).toHaveAttribute("data-state", "waiting_permission");
  expect(await icon.boundingBox()).toMatchObject({ width: 14, height: 14 });
  await tree.getByRole("button", { name: "Collapse refactor-auth" }).click();
  const refactor = tree.locator(".tree-row.worktree", { hasText: "refactor-auth" });
  await expect(refactor.locator(".state-icon")).toHaveAttribute("data-state", "working");

  // F8 opens the collapsed project and selects each pending agent, the most urgent first,
  // wrapping (36.14).
  const selected = tree.locator(".tree-row.agent[data-selected=true] .state-label");
  const expected = ["waiting for permission", "error", "waiting for you", "waiting for permission"];
  for (const label of expected) {
    await page.keyboard.press("F8");
    await expect(selected).toHaveText(label);
  }
  await expect(icon).toHaveCount(0);
  // The bell's inbox lists them in the same order; clicking one goes to it.
  await chip.click();
  await page.getByRole("menuitem").nth(1).click();
  await expect(selected).toHaveText("error");
});

test("states: a subagent's own worktree has no row; its path is the line's tooltip", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  const tree = page.getByRole("navigation", { name: "Projects" });
  const line = tree.locator(".subagent-line", { hasText: "general-purpose" });
  await expect(line).toHaveAttribute(
    "title",
    "/home/user/projects/shop/.claude/worktrees/tests-login",
  );
  await expect(tree.locator(".tree-row", { hasText: "tests-login" })).toHaveCount(0);
  // At the subagents' indent, with the agent's tree line down to each; the last one stops at its
  // line.
  const lines = await tree
    .locator(".subagent-line")
    .evaluateAll((els) =>
      els.map((el) => [getComputedStyle(el).paddingLeft, getComputedStyle(el, "::before").height]),
    );
  // 52px inside the tree's 4px inset (34.1): the text where it was.
  expect(lines).toEqual([
    ["52px", "18px"],
    ["52px", "9px"],
    ["52px", "18px"],
    ["52px", "9px"],
    ["52px", "9px"],
  ]);
});

// 15.6: a 🟠 the service no longer counts as pending (looked at) is drawn muted beside one that
// still is, in both themes; its colors are the muted text tokens.
test("states: a seen and an unseen agent waiting for you side by side, dark and light", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.locator(".tree-row.agent")).toHaveCount(7);
  // api's first two agents become an unseen and a seen 🟠, as the service would send them.
  await page.evaluate(async () => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    const status = {
      type: "agent_state",
      state: "waiting_you",
      urgency: 4,
      interrupted: false,
      alert: null,
      notify: false,
      subagents: [],
      activity: null,
      since_ms: Date.now() - 60_000,
    };
    apply({ ...status, id: "mock-state-4", pending: true });
    apply({ ...status, id: "mock-state-5", pending: false });
  });
  await expect(tree.locator(".tree-row.agent .state-icon[data-state=waiting_you]")).toHaveCount(3);
  const unseen = tree.locator(".tree-row.agent").nth(3);
  const seen = tree.locator(".tree-row.agent").nth(4);
  await expect(seen.locator(".state-icon")).toHaveAttribute("aria-label", "waiting for you, seen");
  const both = seen.locator("xpath=ancestor::ul[1]");
  const themes = {
    dark: ["rgb(224, 138, 90)", "rgb(220, 224, 229)", "rgb(169, 175, 188)", "rgb(154, 158, 171)"],
    light: ["rgb(160, 102, 34)", "rgb(46, 48, 54)", "rgb(85, 87, 92)", "rgb(98, 100, 105)"],
  };
  for (const [theme, [you, text, text2, text3]] of Object.entries(themes)) {
    await pickTheme(page, theme === "light" ? "one-light" : "one-dark");
    // Unseen: its state's colour, highlighted title, the state's name in ink (it waits, 34.1).
    await expect(unseen.locator(".state-icon")).toHaveCSS("color", you);
    await expect(unseen.locator(".label")).toHaveCSS("color", text);
    await expect(unseen.locator(".state-label")).toHaveCSS("color", text);
    // Seen: cell and "waiting for you" in the muted text color, the title not highlighted.
    await expect(seen.locator(".state-icon")).toHaveCSS("color", text3);
    await expect(seen.locator(".label")).toHaveCSS("color", text2);
    await expect(seen.locator(".state-label")).toHaveCSS("color", text3);
    await both.screenshot({ path: `target/e2e/seen-waiting-you-${theme}.png` });
  }
  // The seen one is not pending: the bell counts the permission and the two unseen 🟠 only.
  await expect(page.getByRole("button", { name: "3 pending: notifications" })).toBeVisible();
});
