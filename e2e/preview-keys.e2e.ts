import { readFileSync } from "node:fs";
import { expect, type Page, test } from "@playwright/test";

// 38.25: a previewed page keeps the keyboard only when the user gave it, by a click in it or
// with Tab. These pages focus themselves once they were clicked in, which is when a browser lets
// them, and tell of each key they get.

const DEV = "http://localhost:20000";
/** The CSP of an HTML file's page (`scheme::policy`), as in html-preview.e2e.ts. */
const scheme = readFileSync(new URL("../src-tauri/src/scheme.rs", import.meta.url), "utf8");
const policy = scheme.match(/const HTML_POLICY_WINDOWS: &str =\s*"([^"]+)";/)?.[1] ?? "";

const PAGE = `<!doctype html><style>body{margin:0;height:3000px} input,a,p{display:block;margin:0;height:40px;width:150px}</style>
<input id="one"><input id="two"><a href="/next">Next</a><p id="words">Words</p><script>
const tell = (e) => console.log("KEY " + JSON.stringify([document.title, e.key]));
addEventListener("keydown", tell, true);
const take = () => {
  window.focus();
  document.activeElement.blur();
  document.getElementById("one").focus();
};
</script>`;
/** How each page takes the keyboard again. */
const THIEVES = {
  "on a timer": "setInterval(() => { if (!document.hasFocus()) take(); }, 250);",
  "as soon as it loses it": `addEventListener("blur", () => { take(); setTimeout(take); });`,
  "a second at a time, giving it back": `setInterval(() => {
    if (document.hasFocus()) return;
    take();
    const start = performance.now();
    while (performance.now() - start < 300);
    parent.focus();
  }, 500);`,
  "in a loop that never lets Hive rest": `const { port1, port2 } = new MessageChannel();
  port1.onmessage = () => {
    parent.focus();
    take();
    const start = performance.now();
    while (performance.now() - start < 3);
    port2.postMessage(0);
  };
  addEventListener("keydown", (e) => {
    if (e.key === "e") setTimeout(() => port2.postMessage(0), 500);
  });`,
};
const thief = (how: string) => `${PAGE}<script>${how}</script>`;

/**
 * The app on fix-login with a terminal, and the dev server's preview showing `html`. `app`: it
 * says when the mouse was pressed, as on macOS; the fake one cannot tell, as on Windows.
 */
async function start(page: Page, html: string, app = true) {
  await page.route(`${DEV}/**`, (route) =>
    route.fulfill({ contentType: "text/html; charset=utf-8", body: html }),
  );
  // The app's side: answered from outside the page, as the system's clock is asked there.
  await page.route("**/now", (route) => route.fulfill({ body: String(Date.now()) }));
  await page.addInitScript(() => {
    const pressed = () => top?.postMessage({ pressed: Date.now() }, "*");
    addEventListener("mousedown", pressed, true);
  });
  const got = new Map<string, string>();
  page.on("console", (m) => {
    if (!m.text().startsWith("KEY ")) return;
    const [title, key] = JSON.parse(m.text().slice(4)) as [string, string];
    got.set(title, (got.get(title) ?? "") + key);
  });
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(terminal(page)).toBeFocused();
  await page.evaluate(async (app) => {
    const [stores, transports] = ["/src/store.ts", "/src/transport/index.ts"];
    const { setPanelView, setRightPanel } = await import(stores);
    const { transport } = await import(transports);
    const w = window as unknown as { written: string };
    w.written = "";
    let at = Number.NEGATIVE_INFINITY;
    addEventListener("message", (e) => {
      if (e.data?.pressed) at = e.data.pressed;
    });
    const write = transport.writeTerminal.bind(transport);
    transport.writeTerminal = (id: number, data: string) => {
      w.written += data;
      return write(id, data);
    };
    if (app)
      transport.sincePress = async () => {
        const now = await (await fetch("/now")).text();
        return Number(now) - at;
      };
    setPanelView("scripts");
    setRightPanel("files");
  }, app);
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("button", { name: "Preview", exact: true }).click();
  await expect(dev(page).locator("#one")).toBeVisible();
  return {
    /**
     * What reached the terminal, and the page titled `title`, since it was last asked. `keys`: how
     * many the page should have, waited for, as a busy machine tells of them later still.
     */
    typed: async (title = "", keys = 0) => {
      const until = Date.now() + 2000;
      while ((got.get(title) ?? "").length < keys && Date.now() < until)
        await page.waitForTimeout(50);
      // What a page is given is told a moment later, in Chromium from another process.
      await page.waitForTimeout(250);
      const terminal = await page.evaluate(() => {
        const w = window as unknown as { written: string };
        const written = w.written;
        w.written = "";
        return written;
      });
      const typed = { terminal, page: got.get(title) ?? "" };
      got.delete(title);
      return typed;
    },
  };
}

const terminal = (page: Page) => page.locator(".terminal-pane:visible textarea");
const frames = (page: Page) => page.locator(".scripts-preview iframe");
const dev = (page: Page) => page.frameLocator(".scripts-preview iframe");
const closed = (page: Page) => page.getByText("This page kept taking the keyboard");
/** A click by its place: Playwright's own on an element scrolls and waits on the page. */
async function clickIn(page: Page, selector: string, frame = dev(page)) {
  const box = await frame.locator(selector).boundingBox();
  if (!box) throw new Error(`${selector} is not shown`);
  // No hand clicks in two places closer than this.
  await page.waitForTimeout(300);
  await page.mouse.click(box.x + 20, box.y + 20);
}
const LINE = "the quick brown fox jumps over the lazy dog";

for (const [how, script] of Object.entries(THIEVES)) {
  test(`a page that takes the keyboard ${how} is closed, and the terminal gets what is typed`, async ({
    page,
  }) => {
    const { typed } = await start(page, thief(script));
    await clickIn(page, "#one");
    await page.keyboard.type("mine", { delay: 20 });
    expect(await typed("", 4)).toEqual({ terminal: "", page: "mine" });

    await terminal(page).click();
    await page.keyboard.type(LINE, { delay: 40 });
    await expect(closed(page)).toBeVisible();
    await expect(frames(page)).toHaveCount(0);
    await expect(terminal(page)).toBeFocused();
    const got = await typed();
    // The page has few of the keys, and few are lost while neither has the focus.
    expect(got.terminal.length + got.page.length).toBeGreaterThanOrEqual(LINE.length - 4);
    expect(got.page.length).toBeLessThanOrEqual(4);

    // Loaded again it is a page the user has not clicked in: WebKit lets it take nothing.
    // Chromium lets it once, and is told of it from another process, a few keys later; one that
    // gives the focus back, though it has none, loses Hive a key or two there.
    await page.getByRole("button", { name: "Load it again" }).click();
    await expect(dev(page).locator("#one")).toBeVisible();
    await terminal(page).click();
    await page.keyboard.type(LINE, { delay: 20 });
    const again = await typed();
    if (test.info().project.name === "webkit") {
      expect(again).toEqual({ terminal: LINE, page: "" });
    } else {
      expect(again.page.length).toBeLessThanOrEqual(8);
      expect(again.terminal.length + again.page.length).toBeGreaterThanOrEqual(LINE.length - 4);
    }
  });
}

test("a page that takes the keyboard as the pointer crosses it does not keep it", async ({
  page,
}) => {
  const { typed } = await start(
    page,
    thief("addEventListener('mousemove', () => { if (!document.hasFocus()) take(); });"),
  );
  await clickIn(page, "#one");
  await terminal(page).click();
  await typed();
  const box = await dev(page).locator("#words").boundingBox();
  if (!box) throw new Error("no page");
  await page.mouse.move(box.x + 20, box.y + 20);
  await expect(terminal(page)).toBeFocused();
  await page.keyboard.type(LINE, { delay: 20 });
  expect(await typed()).toEqual({ terminal: LINE, page: "" });
  // It keeps trying: the first time nothing had been typed for a while.
  await page.mouse.move(box.x + 25, box.y + 25);
  await expect(terminal(page)).toBeFocused();
  await page.waitForTimeout(100);
  await page.mouse.move(box.x + 30, box.y + 30);
  await expect(closed(page)).toBeVisible();
});

for (const app of [true, false]) {
  test(`the user's own use of a page works${app ? "" : ", when the app cannot tell of a press"}`, async ({
    page,
  }) => {
    const { typed } = await start(page, PAGE, app);
    // Straight from typing in the terminal.
    await terminal(page).click();
    await page.keyboard.type("ls", { delay: 20 });
    await clickIn(page, "#one");
    await page.waitForTimeout(100);
    await page.keyboard.type("one", { delay: 20 });
    await page.keyboard.press("Tab");
    await page.keyboard.type("two", { delay: 20 });
    await expect(dev(page).locator("#one")).toHaveValue("one");
    await expect(dev(page).locator("#two")).toHaveValue("two");
    expect((await typed()).terminal).toBe("ls");
    // Words, not a field: the keys are the page's all the same.
    await terminal(page).click();
    await clickIn(page, "#words");
    await page.waitForTimeout(100);
    await page.keyboard.press("k");
    expect(await typed()).toEqual({ terminal: "", page: "k" });

    // The wheel scrolls it and leaves the keys in the terminal.
    await terminal(page).click();
    const box = await frames(page).boundingBox();
    if (!box) throw new Error("no page");
    await page.mouse.move(box.x + 60, box.y + 200);
    await page.mouse.wheel(0, 200);
    await expect
      .poll(async () => (await dev(page).locator("#one").boundingBox())?.y ?? 0)
      .toBeLessThan(box.y - 100);
    await page.keyboard.type("pwd", { delay: 20 });
    expect(await typed()).toEqual({ terminal: "pwd", page: "" });
    await page.mouse.wheel(0, -400);
    await expect
      .poll(async () => (await dev(page).locator("#one").boundingBox())?.y ?? 0)
      .toBeGreaterThanOrEqual(box.y - 1);

    // A link.
    await clickIn(page, "a");
    await expect.poll(() => page.frames().some((f) => f.url() === `${DEV}/next`)).toBe(true);
    // With the keyboard alone: Tab goes into the page.
    await page.getByRole("button", { name: "Reload the preview" }).focus();
    await expect(dev(page).locator("#one")).toBeVisible();
    await typed();
    for (let i = 0; i < 3; i++) {
      await page.keyboard.press("Tab");
      if (await page.evaluate(() => document.activeElement?.tagName === "IFRAME")) break;
    }
    await page.waitForTimeout(100);
    await page.keyboard.press("j");
    expect((await typed()).page).toContain("j");
    await expect(closed(page)).toHaveCount(0);
  });
}

test("where the app cannot tell of a press, a page not under the pointer is closed", async ({
  page,
}) => {
  const { typed } = await start(page, thief(THIEVES["on a timer"]), false);
  await clickIn(page, "#one");
  await terminal(page).click();
  await typed();
  await page.keyboard.type(LINE, { delay: 40 });
  await expect(closed(page)).toBeVisible();
  expect((await typed()).page.length).toBeLessThanOrEqual(4);
});

test("a dialog over the preview keeps what is typed in it", async ({ page }) => {
  const { typed } = await start(page, thief(THIEVES["on a timer"]));
  await clickIn(page, "#one");
  await terminal(page).click();
  await typed();
  await page.keyboard.press("ControlOrMeta+Shift+P");
  const search = page.locator("input[role=combobox]");
  await expect(search).toBeFocused();
  await page.keyboard.type(LINE, { delay: 40 });
  await expect(closed(page)).toHaveCount(1);
  await expect(search).toBeFocused();
  const got = await typed();
  expect(got.page.length).toBeLessThanOrEqual(4);
  expect((await search.inputValue()).length).toBe(LINE.length - got.page.length);
});

test("left with nothing focused in Hive, the page does not get the keys either", async ({
  page,
}) => {
  const { typed } = await start(page, thief(THIEVES["on a timer"]));
  await clickIn(page, "#one");
  await page.evaluate(() => {
    const field = document.createElement("input");
    field.id = "gone";
    field.style.cssText = "position:fixed;left:0;bottom:0;z-index:9";
    document.body.append(field);
  });
  await page.locator("#gone").click();
  await page.evaluate(() => document.getElementById("gone")?.remove());
  await typed();
  await page.keyboard.type(LINE, { delay: 40 });
  await expect(closed(page)).toBeVisible();
  expect((await typed()).page.length).toBeLessThanOrEqual(4);
});

test("pointing at an element first, then the terminal: one guard follows the other", async ({
  page,
}) => {
  await start(page, thief("window.arm = () => setInterval(take, 250);"));
  await clickIn(page, "#one");
  await page.getByRole("button", { name: "Point at an element" }).click();
  const layer = page.getByRole("button", { name: "Point at an element of the page" });
  await expect(layer).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(layer).toHaveCount(0);
  await terminal(page).click();
  await page
    .frames()
    .find((f) => f.url().startsWith(DEV))
    ?.evaluate(() => (window as unknown as { arm: () => void }).arm());
  await page.keyboard.type(LINE, { delay: 40 });
  await expect(closed(page)).toBeVisible();
});

test("of two previews only the page that takes the keyboard is closed: an HTML file's", async ({
  page,
}) => {
  const { typed } = await start(page, `<title>dev</title>${PAGE}`);
  await page.route("http://hive-file.localhost/mock/**", (route) =>
    route.fulfill({
      body: `<title>file</title>${thief(THIEVES["on a timer"])}`,
      contentType: "text/html; charset=utf-8",
      headers: { "Content-Security-Policy": policy },
    }),
  );
  await terminal(page).click();
  await page.keyboard.type("touch page.html");
  await page.keyboard.press("Enter");
  const tabs = page.getByRole("complementary", { name: "Side panel" });
  await tabs.getByRole("tab", { name: "Files" }).click();
  await page.getByRole("treeitem", { name: "page.html" }).click();
  await tabs.getByRole("tab", { name: "Scripts" }).click();
  await expect(dev(page).locator("#one")).toBeVisible();
  const view = page.getByRole("region", { name: "page.html" });
  await view.getByRole("button", { name: "Preview the page" }).click();
  await expect(view.frameLocator("iframe").locator("#one")).toBeVisible();
  await clickIn(page, "#one", view.frameLocator("iframe"));
  await page.waitForTimeout(100);
  await page.keyboard.press("k");
  expect((await typed("file", 1)).page).toBe("k");
  // The other page is given them by a click, which is no theft; then Hive is.
  await clickIn(page, "#one");
  await page.waitForTimeout(100);
  const search = page.getByRole("button", { name: "Reload the preview" });
  await search.focus();
  await typed("file");
  await page.keyboard.type("kkkkkkkkkkkkkkkkkkkk", { delay: 60 });
  await expect(view.getByText("This page kept taking the keyboard")).toBeVisible();
  await expect(search).toBeFocused();
  expect((await typed("file")).page.length).toBeLessThanOrEqual(4);
  await expect(dev(page).locator("#one")).toBeVisible();
});

/** Points at the page and gives back the layer and the button that starts and ends it. */
async function pointAt(page: Page) {
  const button = page.getByRole("button", { name: "Point at an element", exact: true });
  await button.click();
  const layer = page.getByRole("button", { name: "Point at an element of the page" });
  await expect(layer).toBeFocused();
  return { button, layer };
}

for (const by of ["its button", "Send"]) {
  test(`a page that takes the keyboard as its frame grows does not get it when ${by} ends the pointing`, async ({
    page,
  }) => {
    const { typed } = await start(page, thief("addEventListener('resize', take);"));
    if (by === "Send") {
      await page.keyboard.press("Escape");
      await terminal(page).click();
      await page.keyboard.type("claude");
      await page.keyboard.press("Enter");
      await expect(page.locator(".tree-row.agent")).toHaveCount(1);
      await page.evaluate(async () => {
        const url = "/src/terminals.ts";
        (await import(url)).terminal(1).write("\x1b[?2004h");
      });
    }
    await clickIn(page, "#one");
    await terminal(page).click();
    const { button, layer } = await pointAt(page);
    if (by === "Send") {
      await layer.click();
      const send = page.getByRole("button", { name: "Send to agent" }).last();
      await expect(send).toBeEnabled();
      await send.click();
    } else {
      await button.click();
    }
    await expect(layer).toHaveCount(0);
    await page.waitForTimeout(150);
    await typed();
    await page.keyboard.type("secret", { delay: 20 });
    expect((await typed()).page).toBe("");
  });
}

test("a page busy for a while after a click keeps the keyboard the click gave it", async ({
  page,
}) => {
  const busy = `addEventListener("mousedown", () => setTimeout(() => {
    const start = performance.now();
    while (performance.now() - start < 1500);
  }));`;
  const { typed } = await start(page, thief(busy));
  for (let i = 0; i < 3; i++) {
    await terminal(page).click();
    await clickIn(page, "#one");
    await page.waitForTimeout(1800);
    await typed();
    await page.keyboard.press("k");
    expect(await typed()).toEqual({ terminal: "", page: "k" });
  }
});

test("a page loaded again that focuses a field is not closed while nothing is typed", async ({
  page,
}) => {
  const field = `setTimeout(() => document.getElementById("two").focus());
    window.again = () => setTimeout(() => location.reload(), 700);`;
  const { typed } = await start(page, thief(field));
  await clickIn(page, "#one");
  for (let i = 0; i < 4; i++) {
    await page
      .frames()
      .find((f) => f.url().startsWith(DEV))
      ?.evaluate(() => (window as unknown as { again: () => void }).again());
    await terminal(page).click();
    await page.waitForTimeout(1500);
  }
  await typed();
  await page.keyboard.type("safe", { delay: 20 });
  expect(await typed()).toEqual({ terminal: "safe", page: "" });
  await expect(closed(page)).toHaveCount(0);
});

test("a right click, a double click and a list give a page the keyboard, a dialog closing too", async ({
  page,
}) => {
  const list = `<select id="list" style="display:block;height:40px"><option>a</option><option>b</option></select>`;
  const { typed } = await start(page, PAGE + list);
  const box = await dev(page).locator("#words").boundingBox();
  if (!box) throw new Error("no page");
  const at = [box.x + 20, box.y + 20] as const;
  const gives = async (use: () => Promise<void>) => {
    await terminal(page).click();
    await page.waitForTimeout(150);
    await use();
    await page.waitForTimeout(100);
    await typed();
    await page.keyboard.press("k");
    expect(await typed()).toEqual({ terminal: "", page: "k" });
  };
  await gives(() => page.mouse.dblclick(...at));
  // Its menu is the system's in the app; none shows here.
  await gives(() => page.mouse.click(...at, { button: "right" }));
  await gives(() => page.mouse.click(...at, { button: "middle" }));
  await gives(async () => {
    await clickIn(page, "#list");
    await page.keyboard.press("Escape");
  });
  // Settings, opened from the menu bar while the user is in the page.
  await clickIn(page, "#one");
  await page.waitForTimeout(100);
  for (let i = 0; i < 2; i++) {
    await page.evaluate(async () => {
      const url = "/src/store.ts";
      (await import(url)).openModal("settings");
    });
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await page.waitForTimeout(100);
    await typed();
    await page.keyboard.press("j");
    expect((await typed()).page).toBe("j");
  }
  await expect(closed(page)).toHaveCount(0);
});

test("a click in the page while a menu of Hive's is open gives it the keyboard", async ({
  page,
}) => {
  const { typed } = await start(page, PAGE);
  for (let i = 0; i < 3; i++) {
    await terminal(page).click();
    await page.locator(".terminal-pane:visible .xterm-screen").click({ button: "right" });
    const menu = page.getByRole("menu");
    await expect(menu).toBeVisible();
    await clickIn(page, "#one");
    await expect(menu).toHaveCount(0);
    await page.waitForTimeout(150);
    await typed();
    await page.keyboard.type("mine", { delay: 20 });
    expect(await typed()).toEqual({ terminal: "", page: "mine" });
  }
  await expect(closed(page)).toHaveCount(0);
});
