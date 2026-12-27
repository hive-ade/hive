import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// 31.2h: a plugin's views on the mock (`&views=on`, the plugin `docker` of
// `src/transport/mockViews.ts`, as the service checks and sends them): its panel view in the
// rail, its tab view opened by a command, its status item, and actions that render it again.

async function open(page: Page) {
  await page.goto("/?views=on");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).first().click();
}

const panel = (page: Page) => page.getByRole("complementary", { name: "Side panel" });

test("a plugin's panel opens from the rail and its actions render it again", async ({ page }) => {
  await open(page);
  await panel(page).getByRole("tab", { name: "Containers" }).click();
  const view = panel(page).getByRole("region", { name: "Containers" });
  const compose = view.getByRole("region", { name: "Compose: fix-login" });
  await expect(compose).toBeVisible();
  await expect(compose.getByRole("listitem")).toHaveCount(3);
  await expect(view.getByRole("columnheader", { name: "Port" })).toBeVisible();
  await expect(view.getByRole("link", { name: "docs" })).toHaveAttribute(
    "href",
    "https://docs.docker.com/compose/",
  );
  await expect(view.getByRole("progressbar", { name: "Pulling images" })).toBeVisible();
  await expect(view.getByText("No volumes")).toBeVisible();
  await expectNoAxeViolations(page, [".right-panel"]);
  // An action: the worker starts, and the view says so.
  await view.getByRole("button", { name: "Start worker" }).click();
  await expect(view.getByText("start: worker")).toBeVisible();
  await expect(view.getByRole("button", { name: "Stop worker" })).toBeVisible();
  // One that fails says why in the view, until it renders again.
  // A danger button asks first.
  await view.getByRole("button", { name: "Remove stopped" }).click();
  const confirm = page.getByRole("dialog", { name: "Remove stopped?" });
  await confirm.getByRole("button", { name: "Remove stopped" }).click();
  await expect(view.getByRole("alert")).toHaveText("Docker: docker compose rm: permission denied");
  await view.getByRole("button", { name: "Pull images" }).click();
  await expect(view.getByText("Pulled 3 images")).toBeVisible();
  await expect(view.getByRole("alert")).toHaveCount(0);
});

test("a plugin's status item shows its count and runs its command", async ({ page }) => {
  await open(page);
  const bar = page.locator("footer.statusbar");
  const item = bar.getByRole("button", { name: "2 up" });
  await expect(item).toBeVisible();
  await expect(item).toHaveAttribute("title", /click to restart them/);
  await item.click();
  await expect(bar.getByRole("button", { name: "3 up" })).toBeVisible();
});

test("a command opens a plugin's tab view, which closes as a tab", async ({ page }) => {
  await open(page);
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox", { name: /Search commands/ }).fill("Docker: Show logs");
  await palette.getByRole("option", { name: /Docker: Show logs/ }).click();
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" });
  const logs = tabs.getByRole("tab", { name: "Logs" });
  await expect(logs).toHaveAttribute("aria-selected", "true");
  const pane = page.locator(".plugin-tab-pane");
  await expect(pane.getByRole("region", { name: "web" })).toContainText("listening on :8080");
  await expectNoAxeViolations(page, [".plugin-tab-pane"]);
  await tabs.getByRole("button", { name: "Close Docker: Logs" }).click();
  await expect(logs).toHaveCount(0);
  await expect(pane).toHaveCount(0);
});

test("a plugin's longest labels wrap inside their buttons at the panel's least width", async ({
  page,
}) => {
  await page.addInitScript(() =>
    localStorage.setItem("hive.widths", JSON.stringify({ panelWidth: 280 })),
  );
  await open(page);
  await panel(page).getByRole("tab", { name: "Containers" }).click();
  const view = panel(page).locator(".plugin-view");
  await expect(view.locator(".plugin-button")).toHaveCount(3);
  const spilled = await view.evaluate((node) => {
    const right = node.getBoundingClientRect().right;
    const buttons = [...node.querySelectorAll<HTMLElement>("button")];
    for (const [i, button] of buttons.entries())
      button.textContent =
        i % 2 ? "x".repeat(48) : "Remove every stopped container of this project!!";
    return buttons.filter(
      (b) =>
        b.getBoundingClientRect().right > right ||
        b.scrollWidth > b.clientWidth ||
        b.scrollHeight > b.clientHeight,
    ).length;
  });
  expect(spilled).toBe(0);
});
