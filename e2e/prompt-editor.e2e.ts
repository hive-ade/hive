import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mac, mod } from "./host";
import { pickTheme } from "./theme";

// 38.11: Claude's Ctrl+G opens the prompt in a tab beside its terminal (the mock's `edit-prompt`,
// which then prints what Claude reads back). Hive writes nothing in the terminal.

const input = (page: Page) => page.locator(".terminal-pane:visible textarea");
const editor = (page: Page) => page.getByRole("textbox", { name: "Prompt" });
const promptTab = (page: Page) => page.getByRole("tab", { name: /^Prompt: / });

async function run(page: Page, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

/** The page with a terminal of `fix-login` where Claude just opened its prompt, "Fix the". */
async function opened(page: Page, theme = "one-dark") {
  await page.goto("/");
  await pickTheme(page, theme);
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(input(page)).toBeFocused();
  await run(page, "claude");
  await expect(tree.locator(".tree-row.agent")).toHaveCount(1);
  await run(page, "edit-prompt Fix the");
  await expect(editor(page)).toBeFocused();
}

/** What the terminal prints, whichever renderer draws it. */
const printed = (page: Page) =>
  page.evaluate(async () => {
    const [terminals, store] = ["/src/terminals.ts", "/src/store.ts"];
    const { terminal } = await import(/* @vite-ignore */ terminals);
    const { useHive } = await import(/* @vite-ignore */ store);
    const buffer = terminal(useHive.getState().tabs[0].id).buffer.active;
    const lines = Array.from({ length: buffer.length }, (_, i) =>
      buffer.getLine(i)?.translateToString(true),
    );
    return lines.join("\n");
  });

/** From now on, the text last sent to Claude's file. */
async function savedPrompt(page: Page) {
  const sent = await page.evaluateHandle(async () => {
    const path = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ path);
    const last = { text: "" };
    const { setPrompt } = transport;
    transport.setPrompt = async (prompt: string, text: string, host: string | null) => {
      await setPrompt.call(transport, prompt, text, host);
      last.text = text;
    };
    return last;
  });
  return () => sent.evaluate((last) => last.text);
}

for (const theme of ["one-dark", "one-light"]) {
  test(`the prompt is typed in its tab, and Claude and the keyboard get it back (${theme})`, async ({
    page,
  }) => {
    await opened(page, theme);
    await expect(promptTab(page)).toHaveAttribute("aria-selected", "true");
    // Right after its agent's terminal.
    await expect(page.locator(".tabs .tab").nth(1)).toContainText("Prompt: ");
    await expect(page.getByText(/^Close this tab.* to give the text back/)).toBeVisible();
    await expectNoAxeViolations(page, [".file-view"]);
    await page.keyboard.type(" login");
    await page.keyboard.press("Enter");
    await page.keyboard.type("and test it");
    await expect(editor(page)).toHaveText("Fix the loginand test it");
    if (mac) await page.keyboard.press(`${mod}+w`);
    else await page.getByRole("button", { name: "Done" }).click();
    await expect(promptTab(page)).toHaveCount(0);
    await expect(input(page)).toBeFocused();
    await expect.poll(() => printed(page)).toContain("claude got: Fix the login\nand test it");
  });
}

test("changes can be given up, and a prompt left for its terminal keeps its text", async ({
  page,
}) => {
  await opened(page);
  await page.keyboard.type(" typed");
  await page.locator(".tabs .tab").first().getByRole("tab").click();
  await expect(input(page)).toBeFocused();
  await promptTab(page).click();
  await expect(editor(page)).toHaveText("Fix the typed");
  await expect(editor(page)).toBeFocused();
  await page.getByRole("button", { name: "Discard changes" }).click();
  await expect(input(page)).toBeFocused();
  await expect.poll(() => printed(page)).toMatch(/claude got: Fix the\n/);
});

test("once Claude no longer waits the tab says so and keeps the text", async ({ page }) => {
  await opened(page);
  const saved = await savedPrompt(page);
  await page.keyboard.type(" typed");
  // Saved while typing, with nothing pressed.
  await expect.poll(saved).toBe("Fix the typed");
  await page.locator(".tabs .tab").first().getByRole("tab").click();
  await expect(input(page)).toBeFocused();
  await run(page, "end-prompt");
  await expect.poll(() => printed(page)).toContain("the file has: Fix the typed");
  await promptTab(page).click();
  await expect(page.getByText(/^Claude is not waiting for this prompt/)).toBeVisible();
  await expect(editor(page)).toHaveText("Fix the typed");
  await expectNoAxeViolations(page, [".conflict-banner"]);
  await page.getByRole("button", { name: /^Close prompt to/ }).click();
  await expect(promptTab(page)).toHaveCount(0);
  await expect(input(page)).toBeFocused();
});
