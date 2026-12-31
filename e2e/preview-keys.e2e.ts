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
for (const type of ["focus", "blur"])
  addEventListener(type, () => console.log("HAS " + JSON.stringify([document.title, type === "focus"])));
const take = () => {
  window.focus();
  document.activeElement.blur();
  document.getElementById("one").focus();
};
</script>`;
/** How each page takes the keyboard, from when the test tells it to (`arm`). */
const THIEVES = {
  "once each time": "onmessage = take;",
  "on a timer": `onmessage = () => setInterval(() => { if (!document.hasFocus()) take(); }, 250);`,
  "as soon as it loses it": `onmessage = () => {
    addEventListener("blur", () => { take(); setTimeout(take); });
    take();
  };`,
  "a second at a time, giving it back": `onmessage = () => setInterval(() => {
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
  onmessage = () => port2.postMessage(0);`,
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
  const has = new Map<string, boolean>();
  page.on("console", (m) => {
    if (m.text().startsWith("HAS ")) {
      const [title, focused] = JSON.parse(m.text().slice(4)) as [string, boolean];
      has.set(title, focused);
    }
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
    const turns: string[] = [];
    const times: number[] = [];
    Object.assign(w, { turns, times });
    const turn = (e: Event) => {
      if (e.target !== window) {
        if (e.type === "focus") turns.push((e.target as HTMLElement).tagName);
      } else if (e.type === "blur") turns.push("taken");
      times[turns.length - 1] ??= performance.now();
    };
    addEventListener("blur", turn, true);
    addEventListener("focus", turn, true);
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
  const written = () => page.evaluate(() => (window as unknown as { written: string }).written);
  /** What reached the terminal, and the page titled `title`, since it was last asked. */
  const typed = async (title = "") => {
    // What a page is given is told a moment later, in Chromium from another process.
    await page.waitForTimeout(250);
    const typed = { terminal: await written(), page: got.get(title) ?? "" };
    await page.evaluate(() => Object.assign(window, { written: "" }));
    got.delete(title);
    return typed;
  };
  /** They got these keys, waited for, and no others. */
  const gets = async (keys: { terminal?: string; page: string }, title = "") => {
    await expect
      .poll(async () => ({ terminal: await written(), page: got.get(title) ?? "" }))
      .toMatchObject(keys);
    expect(await typed(title)).toMatchObject(keys);
  };
  /** Forgets who got the focus until now. */
  const forget = () =>
    page.evaluate(() => {
      const w = window as unknown as { turns: string[]; times: number[] };
      w.turns.length = w.times.length = 0;
    });
  /** Who got the focus since, waited for: "taken", by a page, or what of Hive's (a tag name). */
  const turns = (...who: string[]) =>
    expect
      .poll(() => page.evaluate(() => (window as unknown as { turns: string[] }).turns))
      .toEqual(who);
  /** The page titled `title` knows it has not the keyboard: the browser's keys are Hive's. */
  const lost = (title = "") => expect.poll(() => has.get(title)).toBe(false);
  return {
    typed,
    gets,
    forget,
    turns,
    lost,
    /**
     * The page, told to take the keyboard from `focused` (a tag name; none, nothing of Hive's)
     * while the user types there, takes it twice, is sent back each time, and is closed. How many
     * keys it gets meanwhile (of `keys`, typed through it) is up to the machine; it gets none after.
     */
    robbed: async (focused: string[], within = page.locator("body"), keys = "") => {
      await page.keyboard.press("a");
      await typed();
      await forget();
      await arm(page);
      await page.keyboard.type(keys, { delay: 40 });
      await expect(within.getByText(CLOSED)).toBeVisible();
      await turns("taken", ...focused, "taken", ...focused);
    },
  };
}

/** Not with `Frame.evaluate`, which Chromium takes for the user's own use of the page. */
const arm = (page: Page) =>
  page.evaluate(() => {
    for (let i = 0; i < window.frames.length; i++) window.frames[i]?.postMessage("arm", "*");
  });

const CLOSED = "This page kept taking the keyboard";
const terminal = (page: Page) => page.locator(".terminal-pane:visible textarea");
const frames = (page: Page) => page.locator(".scripts-preview iframe");
const dev = (page: Page) => page.frameLocator(".scripts-preview iframe");
const closed = (page: Page) => page.getByText(CLOSED);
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
    const { gets, typed, forget, turns, lost, robbed } = await start(page, thief(script));
    await clickIn(page, "#one");
    await page.keyboard.type("mine", { delay: 20 });
    await gets({ terminal: "", page: "mine" });

    // Loaded again it may take it as before, though the user has not clicked in it.
    for (const again of [false, true]) {
      if (again) await page.getByRole("button", { name: "Load it again" }).click();
      await expect(dev(page).locator("#one")).toBeVisible();
      await terminal(page).click();
      if (how === "once each time") {
        await page.keyboard.press("a");
        await typed();
        for (const time of [1, 2]) {
          await forget();
          await arm(page);
          await turns("taken", "TEXTAREA");
          if (time === 1) await lost();
          else await expect(closed(page)).toBeVisible();
          await page.keyboard.type(LINE, { delay: 20 });
          await gets({ terminal: LINE, page: "" });
        }
      } else await robbed(["TEXTAREA"]);
      await expect(frames(page)).toHaveCount(0);
      await expect(terminal(page)).toBeFocused();
      await typed();
      await page.keyboard.type(LINE, { delay: 20 });
      await gets({ terminal: LINE, page: "" });
    }
  });
}

test("a page that takes the keyboard as the pointer crosses it does not keep it", async ({
  page,
}) => {
  const { gets, typed, forget, turns, lost } = await start(
    page,
    thief("addEventListener('mousemove', () => { if (!document.hasFocus()) take(); });"),
  );
  await clickIn(page, "#one");
  await terminal(page).click();
  await typed();
  await forget();
  const box = await dev(page).locator("#words").boundingBox();
  if (!box) throw new Error("no page");
  const cross = async (by: number) => {
    await forget();
    await page.mouse.move(box.x + by, box.y + by);
    await turns("taken", "TEXTAREA");
  };
  await cross(20);
  await lost();
  await page.keyboard.type(LINE, { delay: 20 });
  await gets({ terminal: LINE, page: "" });
  // It keeps trying: the first time nothing had been typed for a while.
  await cross(25);
  await lost();
  await cross(30);
  await expect(closed(page)).toBeVisible();
});

for (const app of [true, false]) {
  test(`the user's own use of a page works${app ? "" : ", when the app cannot tell of a press"}`, async ({
    page,
  }) => {
    const { typed, gets } = await start(page, PAGE, app);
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
    await gets({ terminal: "", page: "k" });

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
    await gets({ terminal: "pwd", page: "" });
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
  const { gets, typed, robbed } = await start(page, thief(THIEVES["on a timer"]), false);
  await clickIn(page, "#one");
  await terminal(page).click();
  await robbed(["TEXTAREA"]);
  await typed();
  await page.keyboard.type(LINE, { delay: 20 });
  await gets({ terminal: LINE, page: "" });
});

test("a dialog over the preview keeps what is typed in it", async ({ page }) => {
  const { typed, robbed } = await start(page, thief(THIEVES["on a timer"]));
  await clickIn(page, "#one");
  await terminal(page).click();
  await page.keyboard.press("ControlOrMeta+Shift+P");
  const search = page.locator("input[role=combobox]");
  await expect(search).toBeFocused();
  await robbed(["INPUT"]);
  await expect(search).toBeFocused();
  await typed();
  await page.keyboard.type(LINE, { delay: 20 });
  await expect(search).toHaveValue(`a${LINE}`);
  expect(await typed()).toEqual({ terminal: "", page: "" });
});

test("left with nothing focused in Hive, the page does not get the keys either", async ({
  page,
}) => {
  const { typed, robbed } = await start(page, thief(THIEVES["on a timer"]));
  await clickIn(page, "#one");
  await page.evaluate(() => {
    const field = document.createElement("input");
    field.id = "gone";
    field.style.cssText = "position:fixed;left:0;bottom:0;z-index:9";
    document.body.append(field);
  });
  await page.locator("#gone").click();
  await page.evaluate(() => document.getElementById("gone")?.remove());
  await robbed([]);
  await typed();
  await page.keyboard.type(LINE, { delay: 20 });
  expect((await typed()).page).toBe("");
});

test("pointing at an element first, then the terminal: one guard follows the other", async ({
  page,
}) => {
  const { robbed } = await start(page, thief(THIEVES["on a timer"]));
  await clickIn(page, "#one");
  await page.getByRole("button", { name: "Point at an element" }).click();
  const layer = page.getByRole("button", { name: "Point at an element of the page" });
  await expect(layer).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(layer).toHaveCount(0);
  await terminal(page).click();
  await robbed(["TEXTAREA"]);
});

test("of two previews only the page that takes the keyboard is closed: an HTML file's", async ({
  page,
}) => {
  const { typed, gets, robbed } = await start(page, `<title>dev</title>${PAGE}`);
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
  await gets({ page: "k" }, "file");
  // The other page is given them by a click, which is no theft; then Hive is.
  await clickIn(page, "#one");
  await page.waitForTimeout(100);
  const search = page.getByRole("button", { name: "Reload the preview" });
  await search.focus();
  await robbed(["BUTTON"], view);
  await expect(search).toBeFocused();
  await typed("file");
  await page.keyboard.type("kkkk", { delay: 20 });
  expect((await typed("file")).page).toBe("");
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
      const send = page.getByRole("button", { name: "Paste into agent" }).last();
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
  const { typed, gets } = await start(page, thief(busy));
  for (let i = 0; i < 3; i++) {
    await terminal(page).click();
    await clickIn(page, "#one");
    await page.waitForTimeout(1800);
    await typed();
    await page.keyboard.press("k");
    await gets({ terminal: "", page: "k" });
  }
});

test("a page loaded again that focuses a field is not closed while nothing is typed", async ({
  page,
}) => {
  const field = `setTimeout(() => document.getElementById("two").focus());
    window.again = () => setTimeout(() => location.reload(), 700);`;
  const { typed, gets } = await start(page, thief(field));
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
  await gets({ terminal: "safe", page: "" });
  await expect(closed(page)).toHaveCount(0);
});

test("a right click, a double click and a list give a page the keyboard, a dialog closing too", async ({
  page,
}) => {
  const list = `<select id="list" style="display:block;height:40px"><option>a</option><option>b</option></select>`;
  const { typed, gets } = await start(page, PAGE + list);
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
    await gets({ terminal: "", page: "k" });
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
  const { typed, gets } = await start(page, PAGE);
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
    await gets({ terminal: "", page: "mine" });
  }
  await expect(closed(page)).toHaveCount(0);
});

// How long a page has the keyboard at a time, by the clock of Hive's page: the median of six, as a
// busy machine may be late once, and a guard that is slow is so each time. Measured on a slowed
// Mac: at most 12 ms with nothing typed, so that under 100 ms a quick typist loses a key at most;
// Chromium puts Hive's timers off while there are keys to handle, up to 155 ms.
for (const [when, keys, most] of [
  ["at once", "", 100],
  ["soon while the user types, and no key is lost but one the browser drops", LINE, 300],
] as const) {
  test(`a page that takes the keyboard is sent back ${when}`, async ({ page }) => {
    const { typed, robbed } = await start(page, thief(THIEVES["on a timer"]));
    // The app is asked, as the pointer lies over the page, and answers as fast as it does.
    await page.evaluate(async () => {
      const url = "/src/transport/index.ts";
      (await import(url)).transport.sincePress = async () => 60_000;
    });
    await clickIn(page, "#one");
    const spans: number[] = [];
    for (let load = 0; load < 3; load++) {
      if (load > 0) await page.getByRole("button", { name: "Load it again" }).click();
      await expect(dev(page).locator("#one")).toBeVisible();
      await terminal(page).click();
      const box = await frames(page).boundingBox();
      if (!box) throw new Error("no page");
      await page.mouse.move(box.x + 60, box.y + 200);
      await robbed(["TEXTAREA"], undefined, keys);
      const got = await typed();
      // One for each theft at most: the one typed as the focus moves, which WebKit gives nobody.
      const lost = keys.length - got.terminal.length - got.page.length;
      expect(lost).toBeLessThanOrEqual(2);
      const times = await page.evaluate(() => (window as unknown as { times: number[] }).times);
      const [taken = 0, back = 0, again = 0, last = 0] = times;
      spans.push(back - taken, last - again);
    }
    const [, , , median] = spans.sort((a, b) => a - b);
    expect(median, spans.join(" ")).toBeLessThan(most);
  });
}
