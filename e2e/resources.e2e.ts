import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// CPU and memory per agent (37.7): what the terminals take of the machine, and what closed ones
// left running, on the mock service.

const dialog = (page: Page) => page.getByRole("dialog", { name: "CPU and memory" });
const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });

/** An agent in a terminal of fix-login. */
async function agent(page: Page) {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab");
  await expect(tabs).toHaveCount(1);
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
}

async function fromPalette(page: Page) {
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("cpu and memory");
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toBeVisible();
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`an agent's terminal is measured and unfolds by the keyboard (${theme})`, async ({
    page,
  }) => {
    await agent(page);
    await pickTheme(page, theme);
    await fromPalette(page);
    const open = dialog(page).getByRole("table", { name: "Open terminals" });
    const row = open.getByRole("row").nth(1);
    // Never a false 0: words first, then a number.
    await expect(row).toContainText("measuring");
    await expect(row).toContainText("87%");
    await expect(row).toContainText("1.7 GB");
    const toggle = row.getByRole("button");
    await toggle.focus();
    await page.keyboard.press("Enter");
    await expect(open.getByRole("row")).toHaveCount(6);
    // It stays unfolded, and the keyboard on it, over the next samples.
    await page.waitForTimeout(2500);
    await expect(open.getByRole("row")).toHaveCount(6);
    await expect(toggle).toBeFocused();
    await expectNoAxeViolations(page, [".resources"]);
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
  });
}

test("a process left behind is ended after a confirmation that opens on Cancel", async ({
  page,
}) => {
  await page.goto("/");
  await expect(tree(page).getByRole("button", { name: "fix-login", exact: true })).toBeVisible();
  await fromPalette(page);
  await expect(dialog(page)).toContainText("No terminal is open.");
  const left = dialog(page).getByRole("table", { name: "Left behind by closed terminals" });
  await expect(left.getByRole("row")).toHaveCount(3);
  const end = (name: string) => left.getByRole("button", { name });
  const question = page.getByRole("dialog", { name: "End node vite?" });
  // By the keyboard: WebKit gives a clicked button no focus.
  await end("End node vite (process 4201)…").focus();
  await page.keyboard.press("Enter");
  await expect(question).toContainText("node vite (process 4201)…");
  await expect(question).toContainText(
    "It may have been started on purpose, and other programs may be using it.",
  );
  await expect(question).toContainText("What it started may stop with it: esbuild.");
  await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
  // Enter cancels.
  await page.keyboard.press("Enter");
  await expect(question).toHaveCount(0);
  await expect(end("End node vite (process 4201)…")).toBeFocused();
  await page.keyboard.press("Enter");
  await question.getByRole("button", { name: "End" }).click();
  await expect(left.getByRole("row")).toHaveCount(2);
  await expect(dialog(page).getByRole("button", { name: "Close" })).toBeFocused();
  // One the system does not let end says why, and stays.
  await end("End postgres (process 4207)").click();
  await page
    .getByRole("dialog", { name: "End postgres?" })
    .getByRole("button", { name: "End" })
    .click();
  await expect(left.getByRole("alert")).toContainText("Not ended: The system refused");
  await expectNoAxeViolations(page, [".resources"]);
});

test("a focused row that moves keeps the focus; a clicked one leaves none to Close", async ({
  page,
}) => {
  await page.goto("/");
  await expect(tree(page).getByRole("button", { name: "fix-login", exact: true })).toBeVisible();
  await fromPalette(page);
  const left = dialog(page).getByRole("table", { name: "Left behind by closed terminals" });
  const close = dialog(page).getByRole("button", { name: "Close" });
  const end = left.getByRole("button", { name: "End postgres (process 4207)" });
  /** The rows the other way round, as when one uses more. */
  const turn = () =>
    page.evaluate(async () => {
      const url = "/src/store.ts";
      const { useHive } = await import(/* @vite-ignore */ url);
      useHive.setState((s: { resources: { sent: { left: object[] } } }) => {
        const sent = { ...s.resources.sent, left: [...s.resources.sent.left].reverse() };
        return { resources: { ...s.resources, sent } };
      });
    });
  await expect(left.getByRole("row").nth(1)).toContainText("node vite");
  await end.focus();
  await turn();
  await expect(left.getByRole("row").nth(1)).toContainText("postgres");
  await expect(end).toBeFocused();
  // The next sample turns them back.
  await expect(left.getByRole("row").nth(1)).toContainText("node vite");
  await expect(end).toBeFocused();
  // Clicked and cancelled: WebKit gives a clicked button no focus, and Close takes none either.
  await end.click();
  const question = page.getByRole("dialog", { name: "End postgres?" });
  await question.getByRole("button", { name: "Cancel" }).click();
  await expect(question).toHaveCount(0);
  await turn();
  await expect(left.getByRole("row").nth(1)).toContainText("node vite");
  await expect(close).not.toBeFocused();
});

test("an agent's menu opens it on its terminal; long names and a small window cut nothing off", async ({
  page,
}) => {
  await agent(page);
  await tree(page).locator(".tree-row.agent .row-main").click({ button: "right" });
  await page.getByRole("menuitem", { name: "CPU and memory…" }).click();
  await expect(dialog(page).getByRole("button", { expanded: true })).toHaveCount(1);
  // Many terminals with the longest names, one unfolded.
  await page.setViewportSize({ width: 640, height: 500 });
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const long = "a-very-long-name-without-a-single-space-".repeat(8);
    const process = { pid: 99999, started: 1, name: long.slice(0, 64), cpu: 12000, memory: 2e12 };
    const terminals = Array.from({ length: 30 }, (_, i) => ({
      id: 100 + i,
      cwd: `/${long}`,
      worktree: null,
      opener: long.slice(0, 40),
      agent: { id: `long-${i}`, title: long },
      cpu: null,
      memory: 2e12,
      processes: [process],
      more: 4,
    }));
    const left = [{ ...process, cwd: `/${long}`, worktree: null, below: [], below_more: 0 }];
    const sent = { available: true, memory: "resident", terminals, left, left_more: 3 };
    useHive.setState((s: { resources: object }) => ({
      resources: { ...s.resources, sent, ending: { "99999 1": long } },
    }));
  });
  const body = dialog(page).locator(".dialog-body");
  const overflow = await body.evaluate((el) => [
    el.scrollWidth - el.clientWidth,
    el.scrollHeight > el.clientHeight,
  ]);
  expect(overflow).toEqual([0, true]);
  // Grown, it glides up to its place.
  const inside = async () => {
    const box = await dialog(page).boundingBox();
    return box && box.x >= 0 && box.x + box.width <= 640 && box.y + box.height <= 500;
  };
  await expect.poll(inside).toBe(true);
  await expect(dialog(page).getByRole("button", { name: "Close" })).toBeInViewport();
});
