import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 38.21d: the editor's line under a file's header (`docs/spike/plugins-languages.md` §7): Rust's
// server offered once, installed, asked about; the palette's command; what a remote host and a
// teammate see. The fake service has no rust-analyzer but the one of its store.

const OFFER = "Rust can show definitions, references and errors here.";
const QUESTION =
  "Rust's server can run this project's code and any program, as you. Allow it in shop?";
const FIX_LOGIN = "/home/user/projects/shop/.claude/worktrees/fix-login";

/** Selects fix-login and creates `name` at its root: open as editable text. */
async function rustFile(page: Page, name = "main.rs"): Promise<Locator> {
  const files = page.getByRole("region", { name: "Files" });
  await files.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "New file…" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill(name);
  await page.keyboard.press("Enter");
  const view = page.getByRole("region", { name, exact: true });
  await expect(view.locator(".cm-content")).toBeVisible();
  return view;
}

const select = (page: Page, name = "fix-login") =>
  page.getByRole("navigation", { name: "Projects" }).getByRole("button", { name }).click();

/** The new file has the room of the smallest window: the side panel's view went aside (38.15). */
async function panelAside(page: Page) {
  await expect(page.getByRole("region", { name: "Files" })).toBeHidden();
}

/** Shows `message` as the service sends it. */
const say = (page: Page, message: Record<string, unknown>) =>
  page.evaluate(async (message) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    onMessage(message);
  }, message);

/**
 * Counts, from now on, the page's requests `ask` and the answers the store keeps in `kept`. The
 * function returned waits until each has its own: React's development mode mounts a view twice, so
 * it asks twice, and the second answer would come over what a test says after the first.
 */
async function answersTo(page: Page, ask: "codeOpen" | "listCodeLanguages", kept: string) {
  await page.evaluate(
    async ([ask, kept]) => {
      const [store, from] = ["/src/store.ts", "/src/transport/index.ts"];
      const { useHive } = await import(/* @vite-ignore */ store);
      const { transport } = await import(/* @vite-ignore */ from);
      const count = { asked: 0, answered: 0 };
      (window as unknown as { count: typeof count }).count = count;
      const asks = transport[ask];
      transport[ask] = (...args: unknown[]) => {
        count.asked += 1;
        return asks(...args);
      };
      useHive.subscribe((s: Record<string, unknown>, before: Record<string, unknown>) => {
        if (s[kept] !== before[kept]) count.answered += 1;
      });
    },
    [ask, kept] as const,
  );
  const left = () =>
    page.evaluate(() => {
      const { count } = window as unknown as { count: { asked: number; answered: number } };
      return count.asked === 0 ? "nothing asked" : count.asked - count.answered;
    });
  return () => expect.poll(left).toBe(0);
}

for (const theme of ["one-dark", "one-light"]) {
  test(`a language's server is offered, installed, asked about and allowed, by keyboard (${theme})`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 640, height: 500 });
    await page.goto("/");
    await pickTheme(page, theme);
    await select(page);
    const view = await rustFile(page);
    await panelAside(page);
    const line = view.locator(".code-status");
    const status = line.getByRole("status");
    await expect(status).toHaveText(OFFER);
    // It took no focus, and nothing is cut at the smallest window.
    await expect(line.locator(":focus")).toHaveCount(0);
    const fits = () => line.evaluate((e) => e.scrollWidth <= e.clientWidth);
    expect(await fits()).toBe(true);
    await expectNoAxeViolations(page, [".code-status"]);

    const install = line.getByRole("button", { name: "Install, 14.6 MB" });
    await install.focus();
    await page.keyboard.press("Enter");
    await expect(status).toHaveText("Installing Rust");
    await expect(line.locator(".code-status-text")).toHaveText(
      /^Installing Rust: \d+\.\d of 14\.6 MB$/,
    );
    await expectNoAxeViolations(page, [".code-status"]);
    // The button pressed is gone: the file has the focus.
    await expect(view.locator(".cm-content")).toBeFocused();
    // Installing allows nothing.
    await expect(status).toHaveText(QUESTION);
    expect(await fits()).toBe(true);
    await line.getByRole("button", { name: "Allow", exact: true }).focus();
    await page.keyboard.press("Enter");
    await expect(line).toBeHidden();
    await expect(view.locator(".cm-content")).toBeFocused();
  });

  test(`every other state fits the smallest window and passes axe (${theme})`, async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 500 });
    await page.goto("/");
    await pickTheme(page, theme);
    await select(page);
    const answered = await answersTo(page, "codeOpen", "codeStatus");
    const line = (await rustFile(page)).locator(".code-status");
    await panelAside(page);
    await expect(line.getByRole("status")).toHaveText(OFFER);
    await answered();
    const server = { kind: "server", plugin: "rust", size: 14_628_291, report: true };
    const long = "a-project-with-a-name-as-long-as-the-service-ever-shows-one-64-ch…";
    const states: [string, string, unknown, string[]][] = [
      [
        "ask",
        `Nothing limits Python's server on this Mac: it can read your files and run programs there, as you. Allow it in ${long}?`,
        null,
        ["Allow", "Don't allow"],
      ],
      [
        "ask",
        `macOS could not limit Python's server. Allow it in ${long}?`,
        { kind: "unconfined" },
        ["Allow", "Don't allow", "Restart", "Show log"],
      ],
      [
        "failed",
        "The download is not the file Hive's list names. It was deleted.",
        server,
        ["Try again", "Report it", "Open Plugins"],
      ],
      ["damaged", "Rust's files are damaged", server, ["Install again"]],
      [
        "needs_tool",
        "Rust needs cargo, which is not on your PATH.",
        { kind: "tool", name: "Rust", url: "https://www.rust-lang.org/tools/install" },
        ["How to install Rust", "Check again"],
      ],
      [
        "command",
        "No Go server: gopls not found on PATH",
        { kind: "command", command: "go install golang.org/x/tools/gopls@latest" },
        ["Copy", "Check again"],
      ],
    ];
    for (const [state, message, help, buttons] of states) {
      const of = { worktree: FIX_LOGIN, project: "/home/user/projects/shop", language: "rust" };
      await say(page, {
        type: "code_status",
        ...of,
        path: null,
        state,
        message,
        progress: null,
        help,
      });
      await expect(line).toHaveAttribute("data-state", state);
      await expect(line.getByRole("status")).toHaveText(message);
      await expect(line.getByRole("button")).toHaveText(buttons);
      expect(await line.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
      await expectNoAxeViolations(page, [".code-status"]);
    }
    await expect(line.locator("code")).toHaveText("go install golang.org/x/tools/gopls@latest");
  });
}

for (const theme of ["one-dark", "one-light"]) {
  test(`errors hidden for an older TypeScript are shown when asked, by keyboard (${theme})`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 640, height: 500 });
    await page.goto("/");
    await pickTheme(page, theme);
    await select(page);
    const view = await rustFile(page, "legacy.ts");
    await panelAside(page);
    const line = view.locator(".code-status");
    await line.getByRole("button", { name: "Allow", exact: true }).click();
    await expect(line.getByRole("status")).toHaveText(
      "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.",
    );
    await expect(line.getByRole("button")).toHaveText(["Show errors"]);
    // The line took no focus, says all of it in the smallest window, and nothing is marked.
    await expect(line.locator(":focus")).toHaveCount(0);
    expect(await line.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
    await expectNoAxeViolations(page, [".code-status"]);
    await line.getByRole("button", { name: "Show errors" }).focus();
    await page.keyboard.press("Enter");
    await expect(line).toBeHidden();
    await expect(view.locator(".cm-content")).toBeFocused();
    // Another file of the project shows its own.
    await page.keyboard.press(`${mod}+Shift+B`);
    const other = await rustFile(page, "legacy-too.ts");
    await expect(other.locator(".code-status")).toBeHidden();
  });

  test(`Settings says which server is limited to the project (${theme})`, async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 500 });
    await page.goto("/");
    await pickTheme(page, theme);
    const answered = await answersTo(page, "listCodeLanguages", "codeLanguages");
    await page.keyboard.press(`${mod}+,`);
    const dialog = page.getByRole("dialog", { name: "Settings" });
    await dialog.getByRole("button", { name: "Plugins", exact: true }).click();
    const section = dialog.getByRole("region", { name: "Language servers in your projects" });
    await expect(section.getByText("Not asked yet").first()).toBeVisible();
    await answered();
    const language = { language: "typescript", name: "TypeScript", allowed: null, before: false };
    await say(page, {
      type: "code_languages",
      available: [],
      projects: [
        {
          id: "/home/user/projects/shop",
          name: "shop",
          refused: false,
          languages: [{ ...language, limited: true }],
        },
      ],
    });
    await expect(section).toContainText("TypeScript: Hive's own server starts without asking.");
    await section.locator("summary").click();
    await expect(section.locator(".code-answer")).toContainText("Limited to the project");
    expect(await section.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
    await expectNoAxeViolations(page, [".code-projects"]);
  });
}

// What is seen before any key or scroll: both answers, or a user could be shown "Allow" alone.
for (const [width, height] of [
  [720, 450],
  [640, 500],
  [1000, 450],
]) {
  test(`a question shows both answers beside a panel view the user opened, at ${width}×${height} (38.16)`, async ({
    page,
  }) => {
    await page.goto("/");
    await select(page);
    const view = await rustFile(page);
    const line = view.locator(".code-status");
    await line.getByRole("button", { name: "Install, 14.6 MB" }).click();
    await expect(line.getByRole("status")).toHaveText(QUESTION);
    await page.setViewportSize({ width, height });
    await page.getByRole("tab", { name: "References" }).click();
    await expect(page.getByRole("region", { name: "References" })).toBeVisible();
    // The panes keep to the window: the rail, at its edge, is whole.
    await expect(page.getByRole("tablist", { name: "Panel" })).toBeInViewport({ ratio: 1 });
    expect((await line.boundingBox())?.width).toBeGreaterThanOrEqual(150);
    for (const name of ["Allow", "Don't allow"]) {
      const button = line.getByRole("button", { name, exact: true });
      await expect(button).toBeInViewport({ ratio: 1 });
      // Nothing over it.
      await button.click({ trial: true });
    }
    // The question itself starts in view, and the file keeps some room under it.
    expect(await line.evaluate((e) => [e.scrollTop, e.scrollWidth <= e.clientWidth])).toEqual([
      0,
      true,
    ]);
    await expect(view.locator(".cm-editor")).toBeInViewport();
  });
}

test("Not now ends the offer for good; Cancel stops a download; the palette installs later", async ({
  page,
}) => {
  await page.goto("/");
  await select(page);
  const view = await rustFile(page);
  const line = view.locator(".code-status");
  await line.getByRole("button", { name: "Not now" }).click();
  await expect(line).toBeHidden();
  // The way back is said, its line being gone (38.15).
  await expect(page.locator(".toast")).toHaveText("Install it later from the palette");
  const other = (await rustFile(page, "lib.rs")).locator(".code-status");
  await expect(other).toBeHidden();

  // From the palette, over a terminal: a toast says it started, and how it ended.
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("install language support");
  await page.getByRole("option", { name: /Install language support: Rust/ }).click();
  // The file is in view: its line says it, and no toast but the one of "Not now", which may last.
  await expect(other.getByRole("status")).toHaveText("Installing Rust");
  const later = "Install it later from the palette";
  await expect(page.locator(".toast").filter({ hasNotText: later })).toHaveCount(0);
  await other.getByRole("button", { name: "Cancel" }).click();
  await expect(other).toBeHidden();

  await page.getByRole("button", { name: "Close file lib.rs", exact: true }).click();
  await page.keyboard.press(`${mod}+Shift+P`);
  await palette.getByRole("combobox").fill("install language support");
  await page.getByRole("option", { name: /Install language support: Rust/ }).click();
  await expect(page.locator(".toasts")).toContainText("Installing Rust, 14.6 MB");
  await expect(page.locator(".toasts")).toContainText("Installed rust-analyzer 2026-12-21");
  // Installed: no longer in the palette.
  await page.keyboard.press(`${mod}+Shift+P`);
  await palette.getByRole("combobox").fill("install language support");
  await expect(page.getByRole("option", { name: /Install language support/ })).toHaveCount(0);
});

test("a remote host's file is offered nothing to install", async ({ page }) => {
  await page.goto("/?mock=remote");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box" }).click();
  await select(page, "train-run");
  const line = (await rustFile(page)).locator(".code-status");
  await expect(line.getByRole("status")).toHaveText(
    "No Rust server: rust-analyzer not found on PATH",
  );
  await expect(line.getByRole("button")).toHaveText(["Install a server"]);
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("install language support");
  await expect(page.getByRole("option", { name: /Install language support/ })).toHaveCount(0);
});

test("a teammate sees no line and is asked nothing", async ({ page }) => {
  await page.goto("/?mock=guest&role=collaborator");
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
  const projects = page.getByRole("navigation", { name: "Projects" });
  await projects.getByRole("button", { name: "redesign", exact: true }).click();
  const view = await rustFile(page);
  await view.locator(".cm-content").click();
  await expect(view.locator(".code-status")).toBeHidden();
  await expect(page.locator(".toast")).toHaveCount(0);
});
