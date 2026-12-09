import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// 31.2i: Settings → Plugins on the mock service (`src/transport/mockPlugins.ts`): the list with
// each plugin's switch, permissions and problems, the install dialog from a folder and from a
// Git URL, an update with what it asks more, and Remove.

async function plugins(page: Page) {
  await page.goto("/");
  await expect(page.getByRole("navigation", { name: "Projects" })).toBeVisible();
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Plugins" }).click();
  return dialog;
}

test("each plugin with its switch, permissions and problems; Remove asks first", async ({
  page,
}) => {
  const dialog = await plugins(page);
  const docker = dialog.getByRole("listitem", { name: "Docker" });
  await expect(
    docker.getByText("From https://github.com/hive-ade/example-docker at v1.0.0"),
  ).toBeVisible();
  const run = docker.getByRole("checkbox", { name: "Run docker" });
  const notify = docker.getByRole("checkbox", { name: "Show notifications" });
  await expect(run).toBeChecked();
  await expect(notify).not.toBeChecked();
  await notify.click();
  await expect(notify).toBeChecked();
  // Its code's log, asked when it opens (31.2f).
  await docker.getByText("Log", { exact: true }).click();
  await expect(docker.getByText("[warn] docker compose ps took 2.1 s")).toBeVisible();
  const on = docker.getByRole("checkbox", { name: "On", exact: true });
  await on.click();
  await expect(on).not.toBeChecked();
  const broken = dialog.getByRole("listitem", { name: "broken" });
  await expect(broken.getByText("hive-plugin.json: there is none")).toBeVisible();
  await expect(broken.getByRole("checkbox", { name: "On", exact: true })).toBeDisabled();
  await expectNoAxeViolations(page, [".settings"]);
  await broken.getByRole("button", { name: "Remove…" }).click();
  const confirm = page.getByRole("dialog", { name: "Remove plugin?" });
  await confirm.getByRole("button", { name: "Remove" }).click();
  // Back in Settings → Plugins, without it.
  await expect(page.getByRole("dialog", { name: "Settings" })).toBeVisible();
  await expect(dialog.getByRole("listitem", { name: "broken" })).toHaveCount(0);
});

test("install from a folder: the dialog names every permission; Cancel leaves nothing", async ({
  page,
}) => {
  const dialog = await plugins(page);
  await dialog.getByRole("button", { name: "Install from folder…" }).click();
  await dialog.getByLabel("Plugin folder").fill("/home/mock/plugins/prisma");
  await dialog.getByRole("button", { name: "Check…" }).click();
  const install = page.getByRole("dialog", { name: "Install prisma?" });
  await expect(install.getByText("Adds 1 grammar, 1 theme.")).toBeVisible();
  await expect(install.getByText("It asks for no permission.")).toBeVisible();
  await expectNoAxeViolations(page, [".plugin-install"]);
  await install.getByRole("button", { name: "Cancel" }).click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings.getByRole("listitem", { name: "prisma" })).toHaveCount(0);
  // Again, installed.
  await settings.getByRole("button", { name: "Install from folder…" }).click();
  await settings.getByLabel("Plugin folder").fill("/home/mock/plugins/prisma");
  await settings.getByRole("button", { name: "Check…" }).click();
  await page
    .getByRole("dialog", { name: "Install prisma?" })
    .getByRole("button", { name: "Install" })
    .click();
  await expect(settings.getByRole("listitem", { name: "prisma" })).toBeVisible();
  // A folder with a problem can only be closed.
  await settings.getByRole("button", { name: "Install from folder…" }).click();
  await settings.getByLabel("Plugin folder").fill("/home/mock/plugins/bad");
  await settings.getByRole("button", { name: "Check…" }).click();
  const bad = page.getByRole("dialog", { name: "Install bad?" });
  await expect(bad.getByRole("alert")).toContainText("grammars/prisma.json: there is none");
  await expect(bad.getByRole("button", { name: "Install" })).toHaveCount(0);
  await bad.getByRole("button", { name: "Close", exact: true }).click();
});

test("Git: a refused URL, then an update with the permission it adds", async ({ page }) => {
  const dialog = await plugins(page);
  await dialog.getByRole("button", { name: "Install from Git…" }).click();
  await dialog.getByLabel("Git URL").fill("http://example.com/plugin");
  await dialog.getByRole("button", { name: "Fetch…" }).click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "http://example.com/plugin: only https:// Git URLs are installed",
  );
  await dialog.getByRole("button", { name: "Check for updates" }).click();
  await dialog.getByRole("button", { name: "Update to v1.1.0…" }).click();
  const update = page.getByRole("dialog", { name: "Update Docker?" });
  await expect(update.getByText("It now also asks to:")).toBeVisible();
  await expect(update.getByText("Connect to hub.docker.com")).toBeVisible();
  await update.getByRole("button", { name: "Update" }).click();
  const docker = page
    .getByRole("dialog", { name: "Settings" })
    .getByRole("listitem", { name: "Docker" });
  await expect(docker.getByText("1.1.0", { exact: true })).toBeVisible();
  await expect(docker.getByRole("checkbox", { name: "Connect to hub.docker.com" })).toBeChecked();
});
