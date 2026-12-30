import { mod } from "../host";
import { pickTheme } from "../theme";
import { type Locator, type Page, expect as plainExpect, type Shot, state, test } from "./shots";

// Other areas' specs run at the same time on the same machine: a state that is reached is worth
// the wait.
const expect = plainExpect.configure({ timeout: 20_000 });
test.describe.configure({ timeout: 180_000 });

// The inventory's "Tabs, terminals and splits" (33.4): the tab bar, the terminals and their
// panes, the splits and what is dragged onto them, the terminal's search bar and menus.

const AREA = "terminals";

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const tabs = (page: Page) => page.getByRole("tablist", { name: "Open terminals and files" });
/** The tab bar: the tabs' strip, as wide as the terminals. */
const bar = (page: Page) => page.locator(".terminals > .bar");
const area = (page: Page) => page.getByRole("region", { name: "Terminals" });
const tab = (page: Page, i: number) => tabs(page).locator(".tab").nth(i);
const plus = (page: Page) => page.getByTitle("New terminal or file");

/** The text of terminal `id`'s buffer, read from the page's own terminal manager. */
function screen(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const buffer = terminal(id).buffer.active;
    const lines: string[] = [];
    for (let y = 0; y < buffer.length; y++) lines.push(buffer.getLine(y).translateToString(true));
    return lines.join("\n").trimEnd();
  }, id);
}

/** Selects `worktree` in the tree. */
const select = (page: Page, worktree: string) =>
  tree(page).getByRole("button", { name: worktree, exact: true }).first().click();

/** Opens terminal `id` (the next one) in the selected worktree from the "+" menu. */
async function terminal(page: Page, id: number) {
  await plus(page).click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect.poll(() => screen(page, id)).toContain("mock$");
  await cells(page);
}

/** fix-login selected, with terminals 1 to `count` open. */
async function terminals(page: Page, count = 1) {
  await select(page, "fix-login");
  for (let id = 1; id <= count; id++) await terminal(page, id);
}

/** Types `line` in the focused terminal and runs it. */
async function run(page: Page, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

/** Writes `text` into terminal `id`, as its program's output would arrive. */
const print = (page: Page, id: number, text: string) =>
  page.evaluate(
    async ({ id, text }) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      await new Promise<void>((resolve) => terminal(id).write(text, resolve));
    },
    { id, text },
  );

/**
 * Sends the app what the service would say: agent `id` runs in terminal `channel`, in `state`;
 * `seen` is a "waiting for you" the user has already looked at (not pending: its icon is muted).
 */
function agent(page: Page, id: string, channel: number, state: string, seen = false) {
  return page.evaluate(
    async ({ id, channel, state, seen }) => {
      const [reduce, mock] = ["/src/reduce.ts", "/src/transport/mock.ts"];
      const { apply } = await import(/* @vite-ignore */ reduce);
      const { agentStatus } = await import(/* @vite-ignore */ mock);
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
      const status = agentStatus(state);
      apply({
        type: "agent_state",
        id,
        ...status,
        pending: seen ? false : status.pending,
        subagents: [],
      });
    },
    { id, channel, state, seen },
  );
}

/** Opens `path` of the selected worktree as a kept tab (a double click on its row, 11.1). */
const openFile = (page: Page, path: string, keep = true) =>
  page.evaluate(
    async ({ path, keep }) => {
      const url = "/src/store.ts";
      const { keepFile, setOpenFile, useHive } = await import(/* @vite-ignore */ url);
      const file = { worktree: useHive.getState().selection, path };
      setOpenFile(file, true);
      if (keep) keepFile(file);
    },
    { path, keep },
  );

/** The pointer away from everything that shows a hover: the status bar's empty middle. */
const park = (page: Page) => page.mouse.move(700, (page.viewportSize()?.height ?? 900) - 10);

/** A short window: a terminal with a few lines needs no more, and its picture shows them larger. */
const short = (page: Page) => page.setViewportSize({ width: 1440, height: 420 });

/** The smallest one: a terminal a few lines high, for a picture of its cursor or its font. */
const tiny = (page: Page) => page.setViewportSize({ width: 1100, height: 220 });

/** The middle of `target`. */
async function middle(target: Locator): Promise<[number, number]> {
  const box = await target.boundingBox();
  if (!box) throw new Error("not shown");
  return [box.x + box.width / 2, box.y + box.height / 2];
}

/**
 * The keyboard's focus on `target`, with its ring: WebKit's Tab skips buttons and a focus from a
 * script after the mouse shows no ring, so the focus is asked for as the keyboard's
 * (`focusVisible`).
 */
async function focus(target: Locator) {
  await target.evaluate((el: HTMLElement) => el.focus({ focusVisible: true } as FocusOptions));
  await expect(target).toBeFocused();
  expect(await target.evaluate((el) => el.matches(":focus-visible"))).toBe(true);
}

/**
 * Every terminal shown has Hive Mono's cells. Run as a terminal opens, before anything a later
 * change of its size would undo (a selection), and again before each picture.
 */
async function cells(page: Page) {
  // On WebKit a terminal now and then measures its cells before the bundled font applies (rows
  // 18 px high at the default 13 px, where Hive Mono's are 20) and keeps them: a step of the font's size and back (⌘=, ⌘0) measures again.
  const offCells = () =>
    page.evaluate(async () => {
      const url = "/src/terminals.ts";
      const { terminal, zoomTerminals } = await import(/* @vite-ignore */ url);
      let off = 0;
      for (const pane of document.querySelectorAll<HTMLElement>(".terminal-pane:not([hidden])")) {
        const term = terminal(Number(pane.dataset.terminal));
        if (!term?.element || term.options.fontSize !== 13) continue;
        if (term._core._renderService.dimensions.css.cell.height !== 20) off++;
      }
      if (off > 0) {
        await Promise.all(
          ["13px", "bold 13px"].map((f) => document.fonts.load(`${f} "Hive Mono"`)),
        );
        zoomTerminals(1);
        zoomTerminals(0);
      }
      return off;
    });
  await expect.poll(offCells).toBe(0);
}

/**
 * xterm's own scrollbar shows once a terminal has scrollback and stays until the pointer has
 * been over the pane and left it: whether a picture has it would depend on where the pointer
 * happened to be. Before a picture each shown terminal is told the pointer left, so the
 * scrollbar is away (its fade is ended by the screenshot); the pictures of the scrollbar itself
 * are taken with the pointer over it.
 */
async function calm(page: Page) {
  const shownBars = () =>
    page.evaluate(() => {
      const bars = document.querySelectorAll(".terminal-pane .scrollbar.vertical:not(.invisible)");
      for (const bar of bars) bar.parentElement?.dispatchEvent(new MouseEvent("mouseleave"));
      return bars.length;
    });
  await expect.poll(shownBars).toBe(0);
  // Every terminal shown draws with WebGL, as in the app: one fallen back to xterm's DOM
  // renderer (a lost context) has other metrics, and its picture would not compare.
  const onDom = () =>
    page.evaluate(
      () =>
        [...document.querySelectorAll(".terminal-pane:not([hidden])")].filter(
          (pane) => pane.querySelector(".xterm") && !pane.querySelector("canvas"),
        ).length,
    );
  await expect.poll(onDom).toBe(0);
  await cells(page);
  // Its glyphs too: the ones xterm drew into its atlas before the bundled faces applied (the
  // fallback font's, thinner) are drawn again.
  await page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const faces = [
      '13px "Hive Mono"',
      'bold 13px "Hive Mono"',
      '13px "Symbols Nerd Font"',
      '13px "Twemoji"',
    ];
    await Promise.all(faces.map((face) => document.fonts.load(face, "a🦀")));
    for (const pane of document.querySelectorAll<HTMLElement>(".terminal-pane:not([hidden])")) {
      const term = terminal(Number(pane.dataset.terminal));
      if (term?.element) term.clearTextureAtlas();
    }
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  });
}

/** What a state of this area gets: the page, `shot` (terminals calmed first), and the plain one. */
type Reach = (page: Page, shot: Shot, plain: Shot) => Promise<void>;

/**
 * A state of this area (`state`), its pictures taken once xterm's scrollbars are away. `hosts`:
 * on the mock's remote hosts (`?mock=remote`, `?mock=guest`), where the harness cannot wait for
 * the status bar's "connected" (it says "N hosts" there): the theme is picked here once the
 * hosts are in.
 */
function scene(title: string, url: string, reach: Reach, hosts = false) {
  state(
    AREA,
    title,
    url,
    async (page, plain, theme) => {
      if (hosts) {
        await expect(page.locator(".hosts-item")).toHaveText(/^\d+ hosts?$/);
        await pickTheme(page, theme.id);
      }
      const shot: Shot = async (name, target, pad) => {
        await calm(page);
        await plain(name, target, pad);
      };
      await reach(page, shot, plain);
    },
    { connected: !hosts },
  );
}

/** A state on the mock's remote hosts. */
const hosted = (title: string, url: string, reach: Reach) => scene(title, url, reach, true);

// ---------------------------------------------------------------------------------------------
// The empty area
// ---------------------------------------------------------------------------------------------

scene("no project: the empty state", "/?mock=empty", async (page, shot) => {
  await expect(page.getByRole("heading", { name: "No project open" })).toBeVisible();
  await shot("empty-no-project", area(page), 0);
  // Its primary button with the keyboard's focus.
  await focus(page.getByRole("button", { name: /^Add project/ }));
  await shot("empty-no-project-focus", page.locator(".empty-state-content"), 24);
});

scene("projects, nothing selected: an empty bar", "/", async (page, shot) => {
  await expect(plus(page)).toBeDisabled();
  await shot("empty-no-selection", area(page), 0);
  await shot("tabbar-plus-disabled", bar(page), 0);
});

scene("a worktree without terminals", "/", async (page, shot) => {
  await select(page, "fix-login");
  await expect(page.getByText("No terminal in fix-login")).toBeVisible();
  await park(page);
  await shot("empty-no-terminal", area(page), 0);
  await plus(page).hover();
  await shot("tabbar-plus-hover", bar(page), 0);
  await park(page);
  await focus(plus(page));
  await shot("tabbar-plus-focus", bar(page), 0);
  // The "+" menu, opened from the keyboard: its first item focused.
  await page.keyboard.press("ArrowDown");
  const menu = page.getByRole("menu", { name: "New tab" });
  await expect(menu).toBeVisible();
  await shot("tabbar-new-tab-menu", menu, 40);
  await menu.getByRole("menuitem", { name: "New file…" }).hover();
  await shot("tabbar-new-tab-menu-hover", menu, 40);
});

hosted(
  "a Viewer's worktree without terminals: nothing to open",
  "/?mock=guest",
  async (page, shot) => {
    await page.getByRole("combobox", { name: "Space" }).click();
    await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
    await tree(page).getByRole("button", { name: "redesign", exact: true }).click();
    await expect(page.getByText("No terminal in redesign")).toBeVisible();
    await expect(plus(page)).toHaveCount(0);
    await park(page);
    await shot("empty-no-terminal-viewer", area(page), 0);
  },
);

// ---------------------------------------------------------------------------------------------
// The tab bar
// ---------------------------------------------------------------------------------------------

scene("tabs: one, two, hover, focus, the close button", "/", async (page, shot) => {
  await terminals(page, 1);
  await park(page);
  await shot("tabbar-one-terminal", bar(page), 0);
  await terminal(page, 2);
  await park(page);
  await shot("tabbar-active-inactive", bar(page), 0);
  // The inactive tab under the pointer: its hover and its ×.
  await tab(page, 0).locator(".tab-label").hover();
  await shot("tabbar-tab-hover", bar(page), 0);
  await tab(page, 0).locator(".tab-close").hover();
  await shot("tabbar-close-hover", bar(page), 0);
  await park(page);
  // The keyboard's focus on a tab's label, then on its ×.
  await focus(tab(page, 0).getByRole("tab"));
  await shot("tabbar-tab-focus", bar(page), 0);
  await focus(tab(page, 0).locator(".tab-close"));
  await shot("tabbar-close-focus", bar(page), 0);
});

/** Every agent state, in the order of its urgency (`URGENCY` in the mock). */
const STATES = [
  "waiting_permission",
  "waiting_plan",
  "waiting_answer",
  "error",
  "waiting_you",
  "working",
  "with_subagents",
  "idle",
  "ended",
];

scene("tabs: an agent's state on its tab, each state", "/", async (page, shot) => {
  // Wide enough for ten tabs side by side.
  await page.setViewportSize({ width: 2400, height: 600 });
  await terminals(page, STATES.length + 1);
  for (const [i, state] of STATES.entries()) await agent(page, `agent-${i}`, i + 1, state);
  // The last one: a "waiting for you" already seen, its icon muted.
  await agent(page, "agent-seen", STATES.length + 1, "waiting_you", true);
  await expect(tabs(page).locator(".tab .state-icon")).toHaveCount(STATES.length + 1);
  await park(page);
  await shot("tabbar-agent-states", bar(page), 0);
});

scene("tabs: a chat's title, short and very long", "/", async (page, shot) => {
  await terminals(page, 3);
  await tab(page, 0).click();
  await run(page, "claude");
  await run(page, "title Fix the login redirect");
  await tab(page, 1).click();
  await run(page, "claude");
  await run(
    page,
    "title Investigate why the session cookie is dropped after the OAuth callback on Safari and write a regression test for it",
  );
  await expect(tabs(page).locator(".tab-name[data-agent]")).toHaveCount(2);
  await expect(tab(page, 1)).toContainText("regression test");
  await park(page);
  await shot("tabbar-chat-titles", bar(page), 0);
});

scene("tabs: a badge, a program's progress, exited", "/", async (page, shot) => {
  // Wide enough for the six tabs side by side.
  await page.setViewportSize({ width: 1900, height: 700 });
  await terminals(page, 6);
  const lines = [
    "hive badge deploy",
    "progress normal 40",
    "progress error 70",
    "progress paused 55",
    "progress indeterminate",
    "exit",
  ];
  for (const [i, line] of lines.entries()) {
    await tab(page, i).click();
    await run(page, line);
  }
  await expect(tabs(page).locator(".label-badge")).toHaveText("deploy");
  await expect(tabs(page).getByRole("progressbar")).toHaveCount(4);
  await expect(tabs(page).getByText("exited")).toBeVisible();
  await tab(page, 0).click();
  await park(page);
  await shot("tabbar-badges", bar(page), 0);
  // The exited terminal itself: its buffer stays until its tab is closed.
  await tab(page, 5).click();
  await park(page);
  await shot("terminal-exited", area(page), 0);
});

scene("tabs: more than fit, at the start and at the end", "/", async (page, shot) => {
  await terminals(page, 12);
  await tabs(page).evaluate((el) => {
    el.scrollLeft = 0;
  });
  await park(page);
  await shot("tabbar-many-start", bar(page), 0);
  await tabs(page).evaluate((el) => {
    el.scrollLeft = el.scrollWidth;
  });
  await shot("tabbar-many-end", bar(page), 0);
});

/** The editor of the file pane `name`, once its text is in. */
async function fileShown(page: Page, name: string) {
  const content = page.getByRole("region", { name }).locator(".cm-content");
  await expect(content).not.toBeEmpty();
  return content;
}

scene("tabs: files, a preview, unsaved edits", "/", async (page, shot) => {
  await terminals(page, 1);
  await openFile(page, "package.json");
  await fileShown(page, "package.json");
  await openFile(page, "README.md");
  const readme = await fileShown(page, "README.md");
  // A single click's tab: a preview, its name in italics, replaced by the next file opened.
  await openFile(page, "tsconfig.json", false);
  await fileShown(page, "tsconfig.json");
  await expect(tabs(page).locator(".tab-name[data-preview]")).toHaveCount(1);
  await park(page);
  await shot("tabbar-file-tabs", bar(page), 0);
  // Unsaved edits: a dot in the ×'s place.
  await tabs(page)
    .getByRole("tab", { name: /^README\.md/ })
    .click();
  await readme.click();
  await page.keyboard.type("mine ");
  const dirty = tabs(page).locator(".tab-close[data-dirty]");
  await expect(dirty).toHaveCount(1);
  await park(page);
  await shot("tabbar-file-dirty", bar(page), 0);
  // Under the pointer the dot is the × again; on an inactive tab the dot shows without a hover.
  await dirty.hover();
  await shot("tabbar-file-dirty-hover", bar(page), 0);
  await tab(page, 0).click();
  await park(page);
  await shot("tabbar-file-dirty-inactive", bar(page), 0);
  // A file tab's menu.
  await tabs(page)
    .getByRole("tab", { name: /^README\.md/ })
    .click({ button: "right" });
  const menu = page.getByRole("menu", { name: "File" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("menu-file-tab", menu, 40);
});

scene("tabs: pinned, and a pinned tab's menu", "/", async (page, shot) => {
  await terminals(page, 2);
  await openFile(page, "README.md");
  const readme = await fileShown(page, "README.md");
  await openFile(page, "package.json");
  await fileShown(page, "package.json");
  const pin = async (i: number) => {
    await tab(page, i).getByRole("tab").click({ button: "right" });
    await page.getByRole("menuitem", { name: "Pin tab" }).click();
  };
  await pin(0);
  await pin(2);
  await expect(tabs(page).locator(".tab[data-pinned]")).toHaveCount(2);
  await park(page);
  await shot("tabbar-pinned", bar(page), 0);
  // A pinned file with unsaved edits: the dot in the pin's place.
  await tab(page, 2).getByRole("tab").click();
  await readme.click();
  await page.keyboard.type("mine ");
  await expect(tabs(page).locator(".tab-pin .dirty")).toHaveCount(1);
  await park(page);
  await shot("tabbar-pinned-dirty", bar(page), 0);
  await tab(page, 2).locator(".tab-pin").hover();
  await shot("tabbar-pinned-hover", bar(page), 0);
  // Its menu: "Unpin tab", and a Close that says why it is off.
  await tab(page, 0).getByRole("tab").click({ button: "right" });
  const menu = page.getByRole("menu", { name: "Terminal" });
  await expect(menu.getByText("Unpin to close")).toBeVisible();
  await park(page);
  await shot("menu-tab-pinned", menu, 40);
  // ⌘W on the pinned tab: it stays, and a toast says why. A confirmation fades out by itself
  // after 4 s, and a screenshot ends every animation: its fade is taken away, so the picture
  // shows the toast as it is until then.
  await page.addStyleTag({ content: '.toast[data-kind="info"] { animation: none !important; }' });
  await page.keyboard.press("Escape");
  await tab(page, 0).getByRole("tab").click();
  await page.keyboard.press(`${mod}+w`);
  const toasts = page.getByRole("status", { name: "Messages" });
  await expect(toasts).toContainText("is pinned. Unpin it to close it.");
  await park(page);
  await shot("toast-pinned-close", toasts.locator(".toast").first(), 16);
});

/** The terminals shown, left to right, as the store has them. */
const shown = (page: Page) =>
  page.evaluate(async () => {
    const [store, tabs] = ["/src/store.ts", "/src/tabs.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { shownTerminals } = await import(/* @vite-ignore */ tabs);
    return shownTerminals(useHive.getState()) as number[];
  });

/** Splits the focused terminal, or ends its split (the key, as the menu's "Split right"). */
const split = (page: Page) => page.keyboard.press(`${mod}+Shift+D`);

scene("tabs: split pairs in the bar, and a paired tab's menu", "/", async (page, shot) => {
  await terminals(page, 5);
  // Two pairs, 1 with 2 and 3 with 4, and a tab alone.
  await tab(page, 0).click();
  await split(page);
  await tab(page, 2).click();
  await split(page);
  await expect.poll(() => shown(page)).toEqual([3, 4]);
  await park(page);
  // The pair shown (its right tab focused) beside a hidden pair.
  await shot("tabbar-pairs", bar(page), 0);
  await tab(page, 2).click();
  await expect.poll(() => shown(page)).toEqual([3, 4]);
  await park(page);
  await shot("tabbar-pairs-left-focused", bar(page), 0);
  await tab(page, 4).click();
  await expect.poll(() => shown(page)).toEqual([5]);
  await park(page);
  await shot("tabbar-pairs-hidden", bar(page), 0);
  await tab(page, 0).locator(".tab-label").hover();
  await shot("tabbar-pairs-hover", bar(page), 0);
  // A paired tab's menu: Unsplit, "Replace with" and its submenu, Swap sides.
  await tab(page, 2).getByRole("tab").click({ button: "right" });
  const menu = page.getByRole("menu", { name: "Terminal" });
  await expect(menu.getByRole("menuitem", { name: "Unsplit" })).toBeVisible();
  await park(page);
  await shot("menu-tab-paired", menu, 40);
  await menu.getByRole("menuitem", { name: "Replace with" }).click();
  const sub = page.getByRole("menu", { name: "Replace with" });
  await expect(sub).toBeVisible();
  await park(page);
  await shot("menu-tab-replace-with", page.locator(".context-menu").first(), 200);
});

scene("tabs: a terminal tab's menu, alone in its worktree", "/", async (page, shot) => {
  await terminals(page, 1);
  await tab(page, 0).getByRole("tab").click({ button: "right" });
  const menu = page.getByRole("menu", { name: "Terminal" });
  await expect(menu.getByRole("menuitem", { name: "Split right" })).toBeVisible();
  await park(page);
  await shot("menu-tab-terminal", menu, 40);
  await menu.getByRole("menuitem", { name: "Close terminal" }).hover();
  await shot("menu-tab-terminal-hover", menu, 40);
  await page.keyboard.press("Escape");
  // In a pair with no other tab in the worktree: "Replace with" is off.
  await split(page);
  await expect.poll(() => shown(page)).toEqual([1, 2]);
  await tab(page, 0).getByRole("tab").click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Replace with" })).toBeDisabled();
  await park(page);
  await shot("menu-tab-replace-disabled", menu, 40);
});

scene("tabs: the menu's account note, with two Claude accounts in use", "/", async (page, shot) => {
  await terminals(page, 1);
  // A second account and a space on it, put into the store as the service's `settings` and
  // `spaces` would say: the mock's spaces all use the default account.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const s = useHive.getState();
    const dir = "/home/mock/.hive/accounts/work";
    const accounts = [...s.settings.claude.accounts, { name: "Work", config_dir: dir }];
    const first = s.spaces[0];
    const work = { ...first, id: "work", name: "Work", env: { ...first.env, claude_account: dir } };
    useHive.setState({
      settings: { ...s.settings, claude: { ...s.settings.claude, accounts } },
      spaces: [...s.spaces, work],
    });
  });
  await tab(page, 0).getByRole("tab").click({ button: "right" });
  const menu = page.getByRole("menu", { name: "Terminal" });
  await expect(menu.locator(".menu-note")).toContainText("Claude account:");
  await park(page);
  await shot("menu-tab-account-note", menu, 40);
});

scene("tabs: a tab being dragged along the bar", "/", async (page, shot) => {
  await select(page, "fix-login");
  await openFile(page, "README.md");
  await fileShown(page, "README.md");
  await openFile(page, "package.json");
  await fileShown(page, "package.json");
  await terminal(page, 1);
  const named = (name: string) => tabs(page).locator(".tab", { hasText: name });
  // Picked up by its label, the tab is dimmed; over another tab's left half, the accent line
  // is on that tab's left edge.
  await page.mouse.move(...(await middle(named("fix-login").locator(".tab-name"))));
  await page.mouse.down();
  const over = await named("package.json").boundingBox();
  if (!over) throw new Error("no tab");
  await page.mouse.move(over.x + 12, over.y + 17, { steps: 4 });
  await page.mouse.move(over.x + 12, over.y + 17);
  await expect(tabs(page).locator(".tab[data-dragging]")).toHaveCount(1);
  await expect(tabs(page).locator(".tab[data-drop]")).toHaveCount(1);
  await shot("tabbar-drag-before", bar(page), 0);
  // Over the first tab's left half: the line at the bar's start.
  const first = await named("README.md").boundingBox();
  if (!first) throw new Error("no tab");
  await page.mouse.move(first.x + 12, first.y + 17, { steps: 4 });
  await page.mouse.move(first.x + 12, first.y + 17);
  await expect(named("README.md")).toHaveAttribute("data-drop", "before");
  await shot("tabbar-drag-first", bar(page), 0);
  await page.mouse.up();
});

scene("tabs: a plugin's tab view", "/?views=on", async (page, shot) => {
  await terminals(page, 1);
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox", { name: /Search commands/ }).fill("Docker: Show logs");
  await palette.getByRole("option", { name: /Docker: Show logs/ }).click();
  const logs = tabs(page).getByRole("tab", { name: "Logs" });
  await expect(logs).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".plugin-tab-pane")).toContainText("listening on :8080");
  await park(page);
  await shot("tabbar-plugin-tab", bar(page), 0);
  await shot("plugin-tab-pane", area(page), 0);
});

hosted("tabs: a teammate's mark on the tab they have open", "/?mock=guest", async (page, shot) => {
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
  await expect(tree(page).getByRole("button", { name: "web", exact: true })).toBeVisible();
  // Following alice opens her file: its tab carries her chip.
  const people = page.getByRole("list", { name: "People here" });
  await people.getByRole("button", { name: /^Follow Alice Liddell/ }).click();
  const file = page.getByRole("tab", { name: /server\.ts/ });
  await expect(file).toHaveAttribute("aria-selected", "true");
  await expect(file.getByRole("img", { name: "Alice Liddell is here" })).toBeVisible();
  await park(page);
  await shot("tabbar-presence", bar(page), 0);
});

// ---------------------------------------------------------------------------------------------
// Terminals
// ---------------------------------------------------------------------------------------------

/** The pane of the terminal shown (the focused one in a split). */
const pane = (page: Page, id: number) => page.locator(`.terminal-pane[data-terminal="${id}"]`);

/** Runs `use` on terminal `id` in the page (an xterm `Terminal`), by its source text. */
const withTerminal = (page: Page, id: number, use: string) =>
  page.evaluate(
    async ({ id, use }) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      return new Function("term", use)(terminal(id)) as unknown;
    },
    { id, use },
  );

/** Changes the settings as Settings does (`saveSettings`), by the source text of the change. */
const setting = (page: Page, change: string) =>
  page.evaluate(async (change) => {
    const url = "/src/shell/SettingsDialog.tsx";
    const { saveSettings } = await import(/* @vite-ignore */ url);
    saveSettings(new Function("s", change) as (s: unknown) => void);
  }, change);

scene("a terminal: the window, its prompt, output and shell marks", "/", async (page, shot) => {
  await terminals(page, 1);
  await run(page, "echo one");
  await expect.poll(() => screen(page, 1)).toContain("echo one\nmock$");
  await park(page);
  // The whole window with a terminal: the layout every other picture is a part of.
  await shot("terminal-window");
  // Each prompt's mark: grey while its command runs or has no result, green done, red failed.
  await short(page);
  await run(page, "false");
  await run(page, "true");
  await expect(page.locator('.shell-mark[data-status="failed"]')).toHaveCount(1);
  await expect(page.locator('.shell-mark[data-status="ok"]')).toHaveCount(2);
  await shot("terminal-shell-marks", area(page), 0);
});

/** SGR samples: the 16 ANSI colours as text and as backgrounds, and the text styles. */
const ANSI = [
  "\r\n",
  ...[30, 90].map(
    (base) =>
      `${Array.from({ length: 8 }, (_, i) => `\x1b[${base + i}m color${base === 30 ? i : i + 8} \x1b[0m`).join("")}\r\n`,
  ),
  ...[40, 100].map(
    (base) =>
      `${Array.from({ length: 8 }, (_, i) => `\x1b[${base + i}m        \x1b[0m`).join("")}\r\n`,
  ),
  "\x1b[1mbold\x1b[0m \x1b[2mdim\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munderline\x1b[0m ",
  "\x1b[7minverse\x1b[0m \x1b[9mstrikethrough\x1b[0m \x1b[1;3mbold italic\x1b[0m\r\n",
  "ligatures: => != === <= >= -> |> ::   symbols:     ✓ ✗\r\n",
  "box: ╭──────────╮ │ ✻ ● ◆ │ ╰──────────╯  wide: 日本語 한국어 😀\r\n",
].join("");

scene("a terminal: the theme's colours and text styles", "/", async (page, shot) => {
  await short(page);
  await terminals(page, 1);
  await print(page, 1, ANSI);
  await expect.poll(() => screen(page, 1)).toContain("ligatures");
  await park(page);
  await shot("terminal-ansi-colours", area(page), 0);
});

scene("a terminal: a link a program printed", "/", async (page, shot) => {
  await tiny(page);
  await terminals(page, 1);
  // An OSC 8 hyperlink, as `ls --hyperlink` or a build tool prints one.
  await print(
    page,
    1,
    "see \x1b]8;;https://example.com/docs\x07the documentation\x1b]8;;\x07 for more\r\n",
  );
  await expect.poll(() => screen(page, 1)).toContain("the documentation");
  await park(page);
  await shot("terminal-link", pane(page, 1));
  // Under the pointer.
  const box = await pane(page, 1).locator(".xterm-screen").boundingBox();
  if (!box) throw new Error("no screen");
  await page.mouse.move(box.x + 7 * 16, box.y + 10);
  await page.mouse.move(box.x + 7 * 17, box.y + 10);
  await shot("terminal-link-hover", pane(page, 1));
});

scene("a terminal: Claude Code's interface", "/", async (page, shot) => {
  await terminals(page, 1);
  // The mock's recording (`?mock=load` replays it at its own pace), written here frame by frame:
  // up to a frame of the first turn (the welcome box, the prompt, the answer, the spinner and
  // the to-do list), then to its end (an edit's diff).
  const replay = (from: number, to: number) =>
    page.evaluate(
      async ({ from, to }) => {
        const [terminals, replay] = ["/src/terminals.ts", "/src/transport/replay.ts"];
        const { terminal } = await import(/* @vite-ignore */ terminals);
        const { claudeRecording } = await import(/* @vite-ignore */ replay);
        const events = (claudeRecording() as { data: string }[]).slice(from, to);
        const text = events.map((e) => e.data).join("");
        await new Promise<void>((resolve) => terminal(1).write(text, resolve));
      },
      { from, to },
    );
  await replay(0, 101);
  await expect.poll(() => screen(page, 1)).toContain("Running…");
  await park(page);
  await shot("terminal-claude-code", area(page), 0);
  await replay(101, 1000);
  await expect.poll(() => screen(page, 1)).toContain("Replay complete");
  await shot("terminal-claude-code-diff", area(page), 0);
});

scene("a terminal: a selection, focused and not", "/", async (page, shot) => {
  await short(page);
  await terminals(page, 1);
  await run(page, "echo the quick brown fox");
  await run(page, "echo jumps over the lazy dog");
  await expect.poll(() => screen(page, 1)).toContain("lazy dog\nmock$");
  // From the middle of the second line to the middle of the fourth.
  await withTerminal(page, 1, "term.select(10, 1, 150)");
  await park(page);
  await shot("terminal-selection", area(page), 0);
  // The focus elsewhere (the tab's label): the selection stays, the cursor is hollow.
  await tab(page, 0).getByRole("tab").focus();
  await shot("terminal-selection-unfocused", area(page), 0);
  expect(await withTerminal(page, 1, "return term.hasSelection()")).toBe(true);
});

scene("a terminal: the cursor's shapes", "/", async (page, shot) => {
  await tiny(page);
  await terminals(page, 1);
  await page.keyboard.type("echo cursor");
  await expect.poll(() => screen(page, 1)).toContain("mock$ echo cursor");
  await park(page);
  await shot("terminal-cursor-block", pane(page, 1));
  // Without the focus: an outline.
  await tab(page, 0).getByRole("tab").focus();
  await shot("terminal-cursor-unfocused", pane(page, 1));
  await pane(page, 1).click();
  await park(page);
  for (const style of ["bar", "underline"]) {
    await setting(page, `s.terminal.cursor_style = "${style}"`);
    await expect
      .poll(() =>
        page.evaluate(async () => {
          const url = "/src/terminals.ts";
          const { terminal } = await import(/* @vite-ignore */ url);
          return terminal(1).options.cursorStyle as string;
        }),
      )
      .toBe(style);
    await shot(`terminal-cursor-${style}`, pane(page, 1));
  }
});

scene("a terminal: the scrollback and its scrollbar", "/", async (page, shot, plain) => {
  await short(page);
  await terminals(page, 1);
  const lines = Array.from({ length: 300 }, (_, i) => `output line ${i}`);
  await print(page, 1, `\r\n${lines.join("\r\n")}\r\n`);
  await expect.poll(() => screen(page, 1)).toContain("output line 299");
  await park(page);
  // The pointer elsewhere: no scrollbar.
  await shot("terminal-scrollback", area(page), 0);
  // The pointer over the pane: xterm's scrollbar, at the bottom, then scrolled up.
  const box = await pane(page, 1).boundingBox();
  if (!box) throw new Error("no pane");
  const bars = pane(page, 1).locator(".scrollbar.vertical.visible");
  await page.mouse.move(box.x + 300, box.y + box.height / 2);
  await expect(bars).toHaveCount(1);
  await plain("terminal-scrollbar", area(page), 0);
  await withTerminal(page, 1, "term.scrollLines(-120)");
  await page.mouse.move(box.x + 310, box.y + box.height / 2);
  await expect(bars).toHaveCount(1);
  await plain("terminal-scrollbar-middle", area(page), 0);
  // The pointer over its thumb.
  const thumb = await pane(page, 1).locator(".scrollbar.vertical .slider").boundingBox();
  if (!thumb) throw new Error("no thumb");
  await page.mouse.move(thumb.x + thumb.width / 2, thumb.y + thumb.height / 2);
  await plain("terminal-scrollbar-hover", area(page), 0);
});

scene("a terminal: the font, bigger and smaller", "/", async (page, shot) => {
  await tiny(page);
  await terminals(page, 1);
  await run(page, "echo the quick brown fox");
  await expect.poll(() => screen(page, 1)).toContain("fox\nmock$");
  const zoom = (step: number) =>
    page.evaluate(async (step) => {
      const url = "/src/terminals.ts";
      const { terminal, zoomTerminals } = await import(/* @vite-ignore */ url);
      zoomTerminals(step);
      return terminal(1).options.fontSize as number;
    }, step);
  await park(page);
  // ⌘= four times (13 → 17 px), then ⌘- back down to 10 px.
  await shot("terminal-font-default", pane(page, 1));
  let size = 0;
  for (let i = 0; i < 4; i++) size = await zoom(1);
  expect(size).toBe(17);
  await shot("terminal-font-bigger", pane(page, 1));
  for (let i = 0; i < 7; i++) size = await zoom(-1);
  expect(size).toBe(10);
  await shot("terminal-font-smaller", pane(page, 1));
});

scene("a terminal's own menu", "/", async (page, shot) => {
  await terminals(page, 1);
  await run(page, "echo one");
  await expect.poll(() => screen(page, 1)).toContain("echo one\nmock$");
  const menu = page.getByRole("menu", { name: "Terminal" });
  const at = { position: { x: 200, y: 200 } };
  // Nothing selected: Copy is off.
  await pane(page, 1).click({ button: "right", ...at });
  await expect(menu.getByRole("menuitem", { name: /^Copy/ })).toBeDisabled();
  await park(page);
  await shot("menu-terminal", menu, 40);
  await page.keyboard.press("Escape");
  // With a selection, and in a pair: Copy, and the pair's items.
  await split(page);
  await expect.poll(() => shown(page)).toEqual([1, 2]);
  await withTerminal(page, 1, "term.select(0, 1, 8)");
  await pane(page, 1).click({ button: "right", ...at });
  await expect(menu.getByRole("menuitem", { name: /^Copy/ })).toBeEnabled();
  await expect(menu.getByRole("menuitem", { name: /^Unsplit/ })).toBeVisible();
  await park(page);
  await shot("menu-terminal-selection-pair", menu, 40);
});

// ---------------------------------------------------------------------------------------------
// A shared service's terminals (watched, driven) and a remote host's
// ---------------------------------------------------------------------------------------------

/** Watches alice's first shared terminal from the sidebar (`?mock=shared`); its pane. */
async function watch(page: Page) {
  await tree(page)
    .getByRole("button", { name: /^Terminal \d+ alice$/ })
    .first()
    .click();
  const watched = page.locator(".terminal-pane:not([hidden])");
  await expect(watched.locator(".watched-label")).toHaveText("120×40 · Alice");
  await expect(page.getByRole("tab", { name: /Alice is typing/ })).toBeVisible();
  return watched;
}

scene("a shared terminal: watched, asked for, driven", "/?mock=shared", async (page, shot) => {
  await page.setViewportSize({ width: 1440, height: 560 });
  const watched = await watch(page);
  await park(page);
  // Read-only, at its driver's size, scaled to the pane: its label in the corner, and on its
  // tab who types.
  await shot("shared-watched", area(page), 0);
  await shot("tabbar-driving", bar(page), 0);
  // A key says who drives it.
  await watched.click();
  await page.keyboard.type("x");
  const note = watched.getByRole("status", { name: "Who drives" });
  await expect(note).toContainText("Alice is driving");
  await park(page);
  await shot("shared-drive-note", area(page), 0);
  await focus(note.getByRole("button", { name: "Ask to drive" }));
  await shot("shared-drive-note-focus", note, 24);
  // Handed over: this app drives it and may give it back; then Bob asks for it.
  await note.getByRole("button", { name: "Ask to drive" }).click();
  await expect(note).toContainText("You are driving");
  const ask = watched.getByRole("status", { name: "Asked to drive" });
  await expect(ask).toContainText("Bob asks to drive");
  await park(page);
  await shot("shared-driving-asked", area(page), 0);
  // Handed to Bob: read-only again, his name on the tab.
  await ask.getByRole("button", { name: "Hand over" }).click();
  await expect(page.getByRole("tab", { name: /bob is typing/ })).toBeVisible();
  await park(page);
  await shot("shared-handed-over", area(page), 0);
});

scene("a terminal of one's own that a teammate drives", "/?mock=shared", async (page, shot) => {
  await short(page);
  await terminals(page, 1);
  await run(page, "echo mine");
  await expect.poll(() => screen(page, 1)).toContain("echo mine\nmock$");
  // Handed to Bob, as "Hand over" does when he asks (the mock's service asks only for a
  // watched terminal, so the request is sent from here).
  await page.evaluate(async () => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    await transport.handOver(1, "bob", "bobs-mac");
  });
  await expect(page.getByRole("tab", { name: /bob is typing/ })).toBeVisible();
  await pane(page, 1).click();
  await page.keyboard.type("x");
  const note = pane(page, 1).getByRole("status", { name: "Who drives" });
  await expect(note.getByRole("button", { name: "Take back" })).toBeVisible();
  await park(page);
  await shot("shared-own-driven", area(page), 0);
});

hosted("a remote host's terminal, and its host down", "/?mock=remote", async (page, shot) => {
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  const first = tree(page).locator(".tree-row.worktree").first().getByRole("button").first();
  await first.click();
  await terminal(page, 1);
  await run(page, "echo up");
  await expect.poll(() => screen(page, 1)).toContain("echo up\nmock$");
  await park(page);
  await shot("remote-terminal", area(page), 0);
  // Files of this Mac dropped on it (the app side's `files_dropped`, here `dropFiles` called
  // as the app calls it): refused with a toast.
  const [x, y] = await middle(pane(page, 1));
  await page.evaluate(
    async ({ x, y }) => {
      const url = "/src/terminals.ts";
      const { dropFiles } = await import(/* @vite-ignore */ url);
      dropFiles("/Users/you/a.png ", x, y);
    },
    { x, y },
  );
  const toasts = page.getByRole("status", { name: "Messages" });
  await expect(toasts).toContainText("cannot be dropped into a terminal on gpu-box");
  await shot("toast-remote-drop", toasts.locator(".toast").first(), 16);
  // Its link drops: the terminal keeps its buffer under "Reconnecting to gpu-box…".
  await run(page, "drop-link");
  const overlay = page.locator(".host-overlay").filter({ hasText: "Reconnecting to gpu-box…" });
  await expect(overlay.first()).toBeVisible();
  await park(page);
  await shot("remote-host-down", area(page), 0);
});

// ---------------------------------------------------------------------------------------------
// The terminal's search bar
// ---------------------------------------------------------------------------------------------

/** The search key: ⌘F on macOS; elsewhere Ctrl+F is the shell's, so Ctrl+Shift+F (#35). */
const FIND = mod === "Meta" ? "Meta+F" : "Control+Shift+F";

/**
 * The search field's caret blinks, so a picture would have it or not by chance (the harness
 * asks for the caret as it is): it is hidden, and the field's ring says where the focus is.
 */
const stillCaret = (page: Page) =>
  page.addStyleTag({ content: ".terminal-search input { caret-color: transparent !important; }" });

scene("the terminal's search bar", "/", async (page, shot) => {
  await short(page);
  await stillCaret(page);
  await terminals(page, 1);
  const lines = Array.from({ length: 40 }, (_, i) => `output line ${i} of the build`);
  await print(page, 1, `\r\nbuild started: needle-42\r\n${lines.join("\r\n")}\r\n`);
  await expect.poll(() => screen(page, 1)).toContain("output line 39");
  await page.keyboard.press(FIND);
  const search = page.getByRole("search", { name: "Search the terminal" });
  const field = search.getByRole("textbox", { name: "Search the terminal" });
  await expect(field).toBeFocused();
  await park(page);
  // Empty: its field focused, next and previous off.
  await shot("search-empty", area(page), 0);
  // Matches: the current one outlined, the others tinted, "12 of 12" (the newest first).
  await field.fill("line 3");
  await expect(search).toContainText("11 of 11");
  await shot("search-matches", area(page), 0);
  await field.press("Enter");
  await expect(search).toContainText("10 of 11");
  await shot("search-matches-older", area(page), 0);
  // Its buttons: under the pointer, with the keyboard's focus, and "Match case" on.
  await search.getByRole("button", { name: "Next match" }).hover();
  await shot("search-button-hover", search, 16);
  await park(page);
  await focus(search.getByRole("button", { name: "Previous match" }));
  await shot("search-button-focus", search, 16);
  await search.getByRole("button", { name: "Match case" }).click();
  await expect(search.getByRole("button", { name: "Match case" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await park(page);
  await field.focus();
  await shot("search-match-case", search, 16);
  // Nothing found.
  await field.fill("LINE 3");
  await expect(search).toContainText("No results");
  await shot("search-no-results", area(page), 0);
});

scene(
  "the terminal's search bar: past the count's limit, and in a split",
  "/",
  async (page, shot) => {
    await short(page);
    await stillCaret(page);
    await terminals(page, 1);
    const lines = Array.from({ length: 1100 }, (_, i) => `row ${i}`);
    await print(page, 1, `\r\n${lines.join("\r\n")}\r\n`);
    await expect.poll(() => screen(page, 1)).toContain("row 1099");
    await page.keyboard.press(FIND);
    const search = page.getByRole("search", { name: "Search the terminal" });
    await search.getByRole("textbox").fill("row");
    await expect(search).toContainText("1000+");
    await park(page);
    await shot("search-limit", search, 16);
    await search.getByRole("textbox").press("Escape");
    // In a split it sits in the pane it searches.
    await split(page);
    await expect.poll(() => shown(page)).toEqual([1, 2]);
    await pane(page, 1).click();
    await page.keyboard.press(FIND);
    await search.getByRole("textbox").fill("row 109");
    await expect(search).toContainText("11 of 11");
    await park(page);
    await shot("search-in-split", area(page), 0);
  },
);

// ---------------------------------------------------------------------------------------------
// Splits
// ---------------------------------------------------------------------------------------------

const divider = (page: Page) => page.getByRole("separator", { name: "Resize the split terminals" });

scene("a split: two terminals, the focus, the divider", "/", async (page, shot) => {
  await terminals(page, 1);
  await run(page, "echo left");
  await split(page);
  await expect.poll(() => shown(page)).toEqual([1, 2]);
  await expect.poll(() => screen(page, 2)).toContain("mock$");
  await run(page, "echo right");
  await expect.poll(() => screen(page, 2)).toContain("echo right\nmock$");
  await park(page);
  // The new pane on the right has the focus: its cursor is filled, its tab is the active one.
  await shot("split-terminals", area(page), 0);
  await pane(page, 1).click();
  await park(page);
  await shot("split-terminals-left-focused", area(page), 0);
  // The whole window with a split.
  await shot("split-window");
  // The divider: under the pointer, with the keyboard's focus, and dragged to a third.
  const box = await divider(page).boundingBox();
  if (!box) throw new Error("no divider");
  await page.mouse.move(box.x + box.width / 2, box.y + 120);
  await shot("split-divider-hover", area(page), 0);
  await park(page);
  await focus(divider(page));
  await shot("split-divider-focus", area(page), 0);
  await page.mouse.move(box.x + box.width / 2, box.y + 120);
  await page.mouse.down();
  await page.mouse.move(box.x - 140, box.y + 120, { steps: 5 });
  await expect(page.locator("body")).toHaveAttribute("data-resizing", "split");
  await shot("split-divider-dragging", area(page), 0);
  await page.mouse.up();
  await park(page);
  await pane(page, 1).click();
  await park(page);
  await shot("split-resized", area(page), 0);
});

scene("a split: the pane whose agent needs you", "/", async (page, shot) => {
  await short(page);
  await terminals(page, 1);
  await split(page);
  await expect.poll(() => shown(page)).toEqual([1, 2]);
  await expect.poll(() => screen(page, 2)).toContain("mock$");
  // Waiting for permission on the left, an error on the right: each outlined in its colour.
  await agent(page, "a", 1, "waiting_permission");
  await agent(page, "b", 2, "error");
  await expect(pane(page, 1)).toHaveAttribute("data-attention", "waiting_permission");
  await expect(pane(page, 2)).toHaveAttribute("data-attention", "error");
  await park(page);
  await shot("split-attention", area(page), 0);
  // The other pending states: a plan to approve and a question, outlined as a permission.
  await agent(page, "a", 1, "waiting_plan");
  await agent(page, "b", 2, "waiting_answer");
  await expect(pane(page, 2)).toHaveAttribute("data-attention", "waiting_answer");
  await shot("split-attention-plan-answer", area(page), 0);
});

/** What the terminal area shows, left to right: terminals by id, files by path, from the store. */
const panes = (page: Page) =>
  page.evaluate(async () => {
    const [store, tabs] = ["/src/store.ts", "/src/tabs.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { shownPanes } = await import(/* @vite-ignore */ tabs);
    return shownPanes(useHive.getState()).map((p: number | string) =>
      typeof p === "number" ? p : p.split("\n")[1],
    );
  });

scene(
  "a split: a tab dragged onto a pane, a file beside a terminal, two files",
  "/",
  async (page, shot) => {
    await terminals(page, 2);
    await openFile(page, "README.md");
    await fileShown(page, "README.md");
    await openFile(page, "package.json");
    await fileShown(page, "package.json");
    const readme = tabs(page).getByRole("tab", { name: /^README\.md/ });
    const pkg = tabs(page).getByRole("tab", { name: /^package\.json/ });
    // A terminal alone: a tab dragged over its left half, then its right half, lights the half
    // it would take.
    await tab(page, 0).click();
    await expect.poll(() => panes(page)).toEqual([1]);
    const host = await page.locator(".terminal-host").boundingBox();
    if (!host) throw new Error("no terminals");
    await page.mouse.move(...(await middle(readme)));
    await page.mouse.down();
    await page.mouse.move(host.x + 80, host.y + 200, { steps: 5 });
    await page.mouse.move(host.x + 80, host.y + 200);
    await expect(page.locator('.pane-drop[data-side="left"]')).toBeVisible();
    await shot("split-drop-left", area(page), 0);
    await page.mouse.move(host.x + host.width - 80, host.y + 200, { steps: 5 });
    await page.mouse.move(host.x + host.width - 80, host.y + 200);
    await expect(page.locator('.pane-drop[data-side="right"]')).toBeVisible();
    await shot("split-drop-right", area(page), 0);
    // Dropped there: the terminal on the left, the file on the right, with its own header.
    await page.mouse.up();
    await expect.poll(() => panes(page)).toEqual([1, "README.md"]);
    await pane(page, 1).click();
    await park(page);
    await shot("split-terminal-file", area(page), 0);
    // The file's pane focused.
    await page.getByRole("region", { name: "README.md" }).locator(".cm-content").click();
    await park(page);
    await shot("split-terminal-file-focused", area(page), 0);
    // Swapped: the file on the left.
    await readme.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Swap sides" }).click();
    await expect.poll(() => panes(page)).toEqual(["README.md", 1]);
    await park(page);
    await shot("split-file-terminal", area(page), 0);
    // Two files side by side: the terminal replaced through its menu.
    await pane(page, 1).click({ button: "right", position: { x: 100, y: 200 } });
    await page.getByRole("menuitem", { name: "Replace with" }).click();
    const sub = page.getByRole("menu", { name: "Replace with" });
    await expect(sub).toBeVisible();
    await park(page);
    await shot("menu-terminal-replace-with", page.locator(".context-menu").first(), 220);
    await sub.getByRole("menuitem", { name: "package.json" }).click();
    await expect.poll(() => panes(page)).toEqual(["README.md", "package.json"]);
    await expect(pkg).toBeVisible();
    await park(page);
    await shot("split-two-files", area(page), 0);
    await shot("tabbar-pair-files", bar(page), 0);
  },
);

// ---------------------------------------------------------------------------------------------
// Narrow windows
// ---------------------------------------------------------------------------------------------

scene("the smallest window (640 × 500), and half a 13-inch screen", "/", async (page, shot) => {
  await terminals(page, 4);
  await run(page, "echo narrow");
  await expect.poll(() => screen(page, 4)).toContain("echo narrow\nmock$");
  await page.setViewportSize({ width: 700, height: 800 });
  await park(page);
  await shot("narrow-700");
  await page.setViewportSize({ width: 640, height: 500 });
  await park(page);
  await shot("narrow-640");
  // The side panel's view closed (its rail stays): the terminals get the room; then split.
  await page.keyboard.press(`${mod}+Shift+B`);
  await expect(page.locator(".terminal-pane:visible")).toHaveCount(1);
  await park(page);
  await shot("narrow-640-panel-closed");
  await withTerminal(page, 4, "term.focus()");
  await split(page);
  await expect(page.locator(".terminal-pane:visible")).toHaveCount(2);
  await park(page);
  expect(await withTerminal(page, 4, "return term.hasSelection()")).toBe(false);
  await shot("narrow-640-split");
});
