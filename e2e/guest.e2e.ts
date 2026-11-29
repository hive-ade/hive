import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";

// 29.13c: a teammate's app on alice's Hive (`?mock=guest`, joined on the mock's gpu-box): it
// says who alice's Hive takes the user for, hides what the role may not do, shows a request the
// service refused (`not_allowed`) and a drop past one of its caps (`limit`), in both themes.

// Where the axe checks look: what 29.13c added (the status bar's line, the toasts, the hosts'
// popover rows). Not the `.connection-state` texts in `--text-3`, below AA since stage 6 (see
// `sharing.e2e.ts`).
const AXE_GUEST = [".statusbar .joined-as", ".toasts"];

/** Opens alice's Hive as `role` in `theme`, her space shown. */
async function joined(page: Page, role: "viewer" | "collaborator", theme: string) {
  await page.goto(`/?mock=guest${role === "collaborator" ? "&role=collaborator" : ""}`);
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await page.evaluate((t) => {
    document.documentElement.dataset.theme = t;
  }, theme);
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "web", exact: true })).toBeVisible();
  return tree;
}

for (const theme of ["one-dark", "one-light"]) {
  test(`a Viewer sees alice's Hive, changes nothing, and is told what was refused (${theme})`, async ({
    page,
  }) => {
    const tree = await joined(page, "viewer", theme);
    const bar = page.getByRole("contentinfo");
    await expect(bar.getByText("Dev · Viewer on alice's Hive")).toBeVisible();
    // Nothing that changes her Hive: no project, chat or terminal to add, no space to edit.
    await expect(tree.getByTitle(/Add project/)).toHaveCount(0);
    // (Shown on hover only: counted, not seen.)
    await expect(tree.locator(".new-chat")).toHaveCount(0);
    await tree.getByRole("button", { name: "redesign" }).click({ button: "right" });
    await expect(page.getByRole("menuitem")).toHaveText(["Copy path"]);
    await page.keyboard.press("Escape");
    await tree.getByRole("button", { name: "main", exact: true }).click();
    await expect(page.getByTitle("New terminal or file")).toHaveCount(0);
    await page.getByRole("combobox", { name: "Space" }).click();
    await expect(page.getByRole("option", { name: "Edit space…" })).toHaveCount(0);
    await page.keyboard.press("Escape");
    // Alice's comment shows; deleting it is hers (29.13b): no Delete offered.
    const panel = page.getByRole("complementary", { name: "Side panel" });
    await panel
      .getByRole("tablist", { name: "Panel" })
      .getByRole("tab", { name: "Comments" })
      .click();
    const open = panel.getByRole("region", { name: "Open" });
    await expect(open.locator(".comment-body")).toHaveText(["Keep the header sticky"]);
    await expect(open.getByRole("button", { name: "Delete comment" })).toHaveCount(0);
    // Nothing the app asked by itself was refused: no toast yet.
    await expect(page.locator(".toast")).toHaveCount(0);
    // A request the app would send all the same (from an app menu, say): her Hive refuses,
    // and the app says so.
    await page.evaluate(async () => {
      const url = "/src/transport/index.ts";
      const { transport } = await import(/* @vite-ignore */ url);
      await transport.deleteComment("/home/alice/web", 1);
    });
    await expect(page.locator(".toast-text", { hasText: "delete_comment" })).toHaveText(
      /alice@gpu-box: Your role \(Viewer\) does not allow delete_comment/,
    );
    await expect(open.locator(".comment-body")).toHaveText(["Keep the header sticky"]);
    await page.screenshot({ path: `target/e2e/guest-viewer-${theme}.png` });
    await expectNoAxeViolations(page, AXE_GUEST);
  });

  test(`a Collaborator opens a terminal there, pushes nothing, and sees a drop past a cap (${theme})`, async ({
    page,
  }) => {
    const tree = await joined(page, "collaborator", theme);
    const bar = page.getByRole("contentinfo");
    await expect(bar.getByText("Dev · Collaborator on alice's Hive")).toBeVisible();
    await expect(tree.locator('.new-chat[aria-label="New chat in redesign"]')).toHaveCount(1);
    await tree.getByRole("button", { name: "redesign" }).click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "New terminal here" })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Push…" })).toHaveCount(0);
    await page.getByRole("menuitem", { name: "New terminal here" }).click();
    await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
    await expect(page.locator(".toast")).toHaveCount(0);
    // Alice's Hive drops this app past one of its caps: a toast says why while it retries.
    await page.keyboard.type("limit-link");
    await page.keyboard.press("Enter");
    await expect(page.locator(".toast-text", { hasText: "dropped this app" })).toHaveText(
      /alice@gpu-box: alice's Hive on gpu-box dropped this app: it left more than 1024 messages unread\. Reconnecting…/,
    );
    await expect(page.locator(".hosts-item")).toHaveText("1 of 2 hosts down");
    await page.locator(".hosts-item").click();
    const row = page.locator(".hosts-popover-row", { hasText: "alice@gpu-box" });
    await expect(row).toContainText("dropped, reconnecting since");
    await page.screenshot({ path: `target/e2e/guest-dropped-${theme}.png` });
    await expectNoAxeViolations(page, [...AXE_GUEST, ".hosts-popover button"]);
    await row.getByRole("button", { name: "Reconnect alice@gpu-box" }).click();
    await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  });
}
