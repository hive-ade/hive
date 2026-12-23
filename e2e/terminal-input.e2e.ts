import { expect, type Page, test } from "@playwright/test";

// 29.7: what is typed into a terminal reaches its PTY once (the mock records each write): plain
// text, dead-key accents as macOS' WebKit sends them (an accent the next key does not combine
// with, the apostrophe of "don't", was sent twice and its key lost), an IME composition; again
// after the host's link drops and the terminal is attached again, and in a split. The dead keys'
// handling is macOS' (WebKit's events there), so the pages say Mac on every host, and Hive's
// command key is Cmd.
test.use({
  userAgent:
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
});

/** What terminal `id` was sent, every write joined, as the mock recorded it. */
function sent(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/transport/mock.ts";
    const { MOCK_INPUT } = await import(/* @vite-ignore */ url);
    return (MOCK_INPUT.get(id) ?? []).join("");
  }, id);
}

/** The id of the terminal that has the keyboard. */
async function focused(page: Page): Promise<number> {
  const id = await page.evaluate(
    () => document.activeElement?.closest<HTMLElement>(".terminal-pane")?.dataset.terminal,
  );
  return Number(id);
}

/**
 * A dead key then `next`, as a WKWebView sends them with a Brazilian layout (traced in one):
 * the accent's composition is committed before the next key's keydown, which is the composing
 * one (229) when the two combine (´a → á), else the dead key's own code (`code`) with both
 * characters as its key ("'t"), followed by the next key's keypress and text unless taken.
 * Each native event in its own task, as WebKit sends them.
 */
function deadKey(
  page: Page,
  accent: string,
  code: number,
  next: string,
  combined = "",
  late = false,
) {
  return page.evaluate(
    async ({ accent, code, next, combined, late }) => {
      const area = document.activeElement as HTMLTextAreaElement;
      const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
      const composition = (type: string, data: string) =>
        area.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
      const input = (inputType: string, data: string | null) =>
        area.dispatchEvent(
          new InputEvent("input", { inputType, data, bubbles: true, composed: true }),
        );
      const key = (type: string, key: string, keyCode: number, extra: object = {}) => {
        const event = new KeyboardEvent(type, { key, bubbles: true, cancelable: true });
        for (const [name, value] of Object.entries({ keyCode, which: keyCode, ...extra })) {
          Object.defineProperty(event, name, { value });
        }
        area.dispatchEvent(event);
        return event;
      };
      const before = area.value;
      composition("compositionstart", "");
      composition("compositionupdate", accent);
      area.value = before + accent;
      input("insertCompositionText", accent);
      key("keydown", "Dead", 229, { isComposing: true });
      await tick();
      key("keyup", accent, code, { isComposing: true });
      await tick();
      area.value = before;
      input("deleteCompositionText", null);
      area.value = before + (combined || accent);
      input("insertFromComposition", combined || accent);
      composition("compositionend", combined || accent);
      // `late`: xterm sends the composition before the next key comes (a task later).
      if (late) await tick();
      if (combined) key("keydown", combined, 229);
      else if (!key("keydown", accent + next, code).defaultPrevented) {
        const charCode = accent.charCodeAt(0);
        if (!key("keypress", accent + next, charCode, { charCode }).defaultPrevented) {
          area.value += next;
          input("insertText", next);
        }
      }
      await tick();
      key("keyup", next, next.toUpperCase().charCodeAt(0));
      await tick();
    },
    { accent, code, next, combined, late },
  );
}

/** An IME's composition (Japanese): its text grows, then it is committed as a whole. */
function compose(page: Page, steps: string[]) {
  return page.evaluate((steps) => {
    const area = document.activeElement as HTMLTextAreaElement;
    const before = area.value;
    const event = (type: string, data: string) =>
      area.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
    event("compositionstart", "");
    for (const step of steps) {
      area.value = before + step;
      event("compositionupdate", step);
    }
    event("compositionend", steps.at(-1) ?? "");
  }, steps);
}

/** Types plain text, accents (combined and not) and a composition into the focused terminal. */
async function typeAll(page: Page) {
  await page.keyboard.type("hi ");
  await deadKey(page, "'", 222, "a", "á");
  await deadKey(page, "˜", 192, "a", "ã");
  await page.keyboard.type(" don");
  await deadKey(page, "'", 222, "t");
  await deadKey(page, '"', 222, "x");
  await compose(page, ["に", "にほ", "日本"]);
  await expect
    .poll(async () => page.evaluate(() => document.activeElement?.tagName))
    .toBe("TEXTAREA");
}

const TYPED = `hi áã don't"x日本`;

test("each key typed reaches the PTY once: text, accents, a composition; after a reattach and in a split", async ({
  page,
}) => {
  await page.goto("/?mock=remote");
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm-helper-textarea")).toBeFocused();
  const first = await focused(page);

  await typeAll(page);
  await expect.poll(() => sent(page, first)).toBe(TYPED);

  // The host's link drops and comes back: the terminal is attached again and redrawn.
  await page.keyboard.type("\r");
  await page.keyboard.type("drop-link\r");
  const item = page.locator(".hosts-item");
  // Down and still reconnecting: the dot its popover row shows (34.1).
  await expect(item).toHaveAttribute("data-status", "reconnecting");
  await item.click();
  await page
    .getByRole("dialog", { name: "Hosts" })
    .getByRole("button", { name: "Reconnect gpu-box" })
    .click();
  await expect(item).toHaveAttribute("data-status", "connected");
  await page.keyboard.press("Escape");
  await page.locator(".terminal-pane:not([hidden]) .xterm-screen").click();
  const before = await sent(page, first);
  await typeAll(page);
  await expect.poll(() => sent(page, first)).toBe(before + TYPED);

  // Split beside a new terminal, which takes the keys; the first gets nothing more.
  await page.keyboard.press("Meta+Shift+D");
  await expect(page.locator(".terminal-pane:not([hidden])")).toHaveCount(2);
  const second = await focused(page);
  expect(second).not.toBe(first);
  await typeAll(page);
  await expect.poll(() => sent(page, second)).toBe(TYPED);
  expect(await sent(page, first)).toBe(before + TYPED);
});

/**
 * Holds `letter` until macOS' accent menu is up, as a WKWebView sends it (traced in one, 29.20):
 * its keydown (and keypress unless taken), its repeats as composing keydowns (229), its keyup;
 * then picks `picked` by a number key (a plain input, a task after its keydown) or, with
 * `arrows`, by the arrows and Return (a composition of each letter shown). Each native event in
 * its own task.
 */
function holdKey(page: Page, letter: string, picked: string, arrows: string[] = []) {
  return page.evaluate(
    async ({ letter, picked, arrows }) => {
      const area = document.activeElement as HTMLTextAreaElement;
      const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
      const key = (type: string, key: string, keyCode: number, extra: object = {}) => {
        const event = new KeyboardEvent(type, { key, bubbles: true, cancelable: true });
        for (const [name, value] of Object.entries({ keyCode, which: keyCode, ...extra })) {
          Object.defineProperty(event, name, { value });
        }
        area.dispatchEvent(event);
        return event;
      };
      const composition = (type: string, data: string) =>
        area.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
      const code = letter.toUpperCase().charCodeAt(0);
      if (!key("keydown", letter, code).defaultPrevented) {
        key("keypress", letter, code, { charCode: letter.charCodeAt(0) });
      }
      await tick();
      for (let i = 0; i < 3; i++) {
        key("keydown", letter, 229);
        await tick();
      }
      key("keyup", letter, code);
      await tick();
      if (!arrows.length) {
        key("keydown", "2", 229);
        await tick();
        area.value += picked;
        area.dispatchEvent(
          new InputEvent("input", {
            inputType: "insertText",
            data: picked,
            bubbles: true,
            composed: true,
          }),
        );
        key("keyup", "2", 50);
      } else {
        const before = area.value;
        composition("compositionstart", "");
        for (const shown of arrows) {
          composition("compositionupdate", shown);
          area.value = before + shown;
          key("keydown", "ArrowRight", 229, { isComposing: true });
          await tick();
        }
        composition("compositionend", picked);
        key("keydown", "Enter", 229);
      }
      await tick();
      await tick();
    },
    { letter, picked, arrows },
  );
}

test("a letter picked from macOS' press-and-hold menu replaces the held one in the PTY (29.20)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm-helper-textarea")).toBeFocused();
  const id = await focused(page);

  await page.keyboard.type("n");
  // Picked by its number, then with the arrows and Return: a Backspace erases the held a.
  await holdKey(page, "a", "ã");
  await page.keyboard.type("o ");
  await holdKey(page, "e", "é", ["è", "é"]);
  await expect.poll(() => sent(page, id)).toBe("na\x7fão e\x7fé");
});

test("the dead ~ before a key it does not combine with reaches the PTY as ~, a pasted ˜ as it is (29.22)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm-helper-textarea")).toBeFocused();
  const id = await focused(page);

  // ~ then /, the key before and after xterm sent the layout's ˜; ~ then a stays ã.
  await page.keyboard.type("cd ");
  await deadKey(page, "˜", 192, "/");
  await deadKey(page, "˜", 192, "/", "", true);
  await deadKey(page, "˜", 192, "a", "ã");
  await expect.poll(() => sent(page, id)).toBe("cd ~/~/ã");
  // A ˜ pasted is left alone.
  await page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    terminal(id).paste("˜");
  }, id);
  await expect.poll(() => sent(page, id)).toBe("cd ~/~/ã˜");
});

test("every dead key's accent keeps the key after it, ^ as ^, and a held ~ goes before a paste (29.23)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm-helper-textarea")).toBeFocused();
  const id = await focused(page);

  // The Brazilian layout's ^ commits ˆ (U+02C6, a modifier letter): ^ then / was ˆˆ; it types ^,
  // as the dead ~ types ~ (29.22). The key before and after xterm sent the ˆ; ¨ and ` then / too;
  // ^ then a stays â.
  await deadKey(page, "ˆ", 222, "/");
  await deadKey(page, "ˆ", 222, "/", "", true);
  await deadKey(page, "¨", 54, "/");
  await deadKey(page, "`", 222, "/");
  await deadKey(page, "ˆ", 222, "a", "â");
  await expect.poll(() => sent(page, id)).toBe("^/^/¨/`/â");
  // The dead ~ xterm sent, then a paste before any key: the layout's ˜ first, then the paste,
  // whose ˆ is left as it is.
  await page.evaluate(async () => {
    const area = document.activeElement as HTMLTextAreaElement;
    const composition = (type: string, data: string) =>
      area.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
    composition("compositionstart", "");
    composition("compositionupdate", "˜");
    area.value += "˜";
    composition("compositionend", "˜");
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  await page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    terminal(id).paste("xˆ");
  }, id);
  await expect.poll(() => sent(page, id)).toBe("^/^/¨/`/â˜xˆ");
});

// Q17: a program that does not read its input (`sleep` in the mock) holds at most 4 MiB of it;
// a paste past that is refused, and a toast says so, never a silent loss.
test("a paste past what a program left unread is refused with a toast (Q17)", async ({ page }) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm-helper-textarea")).toBeFocused();
  const id = await focused(page);
  await page.keyboard.type("sleep\r");
  const toasts = page.getByRole("status", { name: "Messages" });
  // Under the cap: taken, no toast.
  await page.keyboard.type("ls");
  await expect.poll(() => sent(page, id)).toBe("sleep\rls");
  await expect(toasts).not.toContainText("Not sent to the terminal");
  // A paste of 4 MiB more: refused, and said.
  await page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    terminal(id).paste("x".repeat(4 * 1024 * 1024));
  }, id);
  await expect(toasts).toContainText(
    "Not sent to the terminal: its program has not read the 4 MiB of input already waiting for it",
  );
  expect(await sent(page, id)).toBe("sleep\rls");
  // More than 4 MiB at once: refused whole, never half sent (32.8p).
  await page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    terminal(id).paste("x".repeat(4 * 1024 * 1024 + 1));
  }, id);
  await expect(toasts).toContainText(
    "Not sent to the terminal: more than 4 MiB at once, more than its input holds",
  );
  expect(await sent(page, id)).toBe("sleep\rls");
});
