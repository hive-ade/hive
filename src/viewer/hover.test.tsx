import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { EditorState } from "@codemirror/state";
import { EditorView, type TooltipView } from "@codemirror/view";
import { act } from "@testing-library/react";
import { onMessage } from "../connect";
import { transport } from "../transport";
import { type HoverFile, hoverAnswered, hoverInfo, hoverSource } from "./hover";

let view: EditorView | null = null;
afterEach(() => {
  mock.restore();
  view?.destroy();
  view = null;
  document.body.innerHTML = "";
});

const file: HoverFile = { worktree: "/w", path: "a.ts", on: null, seq: () => 3 };

function editor(doc: string) {
  view = new EditorView({
    parent: document.body,
    state: EditorState.create({ doc, extensions: [hoverInfo(file)] }),
  });
  return view;
}

/** Every hover asked of the service, and a source for `file` on the host `on`. */
function asking() {
  const hover = spyOn(transport, "hover").mockImplementation(async () => {});
  const asked = hover.mock.calls;
  return { asked, source: (on: string | null = null) => hoverSource({ ...file, on }) };
}

/** The id of the last hover asked. */
const id = (asked: unknown[][]) => asked.at(-1)?.[0] as number;

/** The text of the tooltip `shown` would draw, its React root unmounted after. */
async function drawn(shown: Awaited<ReturnType<ReturnType<typeof hoverSource>>>, v: EditorView) {
  let created: TooltipView | undefined;
  act(() => {
    created = shown?.create(v) as TooltipView;
  });
  const dom = created?.dom as HTMLElement;
  return {
    dom,
    close: () =>
      act(async () => {
        created?.destroy?.();
        await Promise.resolve();
      }),
  };
}

test("over a name, the service's Markdown shows on its range, sanitised (30.4a)", async () => {
  const v = editor("let total = 1;");
  const { asked, source } = asking();
  const tooltip = source()(v, 5);
  expect(asked).toEqual([[id(asked), "/w", "a.ts", 3, 5, null]]);
  const markdown = "**total**: number\n\n<img src=x onerror=alert(1)><script>bad()</script>";
  hoverAnswered({ id: id(asked), markdown, range: { from: 4, to: 9 } });
  const shown = await tooltip;
  expect(shown).toMatchObject({ pos: 4, end: 9, above: true });
  const { dom, close } = await drawn(shown, v);
  expect(dom.className).toBe("hover-info");
  expect(dom.querySelector("strong")?.textContent).toBe("total");
  expect(dom.querySelector("script, img, [onerror]")).toBeNull();
  expect(dom.textContent).not.toContain("bad()");
  await close();
});

test("without a range, the word under the pointer is the place", async () => {
  const v = editor("call(arg)");
  const { asked, source } = asking();
  const tooltip = source()(v, 6);
  hoverAnswered({ id: id(asked), markdown: "x", range: null });
  expect(await tooltip).toMatchObject({ pos: 5, end: 8 });
});

test("a range outside the text is not taken: the word is the place", async () => {
  const v = editor("call(arg)");
  const { asked, source } = asking();
  const outside = [
    { from: 0, to: 4294967295 },
    { from: 20, to: 22 },
    { from: 6, to: 5 },
    { from: -1, to: 2 },
  ];
  for (const range of outside) {
    const tooltip = source()(v, 6);
    hoverAnswered({ id: id(asked), markdown: "x", range });
    expect(await tooltip).toMatchObject({ pos: 5, end: 8 });
  }
  // The whole text, or an empty range at its end, is within it.
  const whole = source()(v, 6);
  hoverAnswered({ id: id(asked), markdown: "x", range: { from: 0, to: 9 } });
  expect(await whole).toMatchObject({ pos: 0, end: 9 });
  const end = source()(v, 6);
  hoverAnswered({ id: id(asked), markdown: "x", range: { from: 9, to: 9 } });
  expect(await end).toMatchObject({ pos: 9, end: 9 });
});

test("nothing over no word, for an empty answer, a stale one, or a text that changed", async () => {
  const v = editor("a  b");
  const { asked, source } = asking();
  expect(await source()(v, 2)).toBeNull();
  expect(asked).toEqual([]);
  // No server: the service answers with nothing.
  const empty = source()(v, 0);
  hoverAnswered({ id: id(asked), markdown: "", range: null });
  expect(await empty).toBeNull();
  // A newer hover ends the older; the older's late answer is dropped.
  const older = source()(v, 0);
  const olderId = id(asked);
  const newer = source()(v, 3);
  expect(id(asked)).not.toBe(olderId);
  expect(await older).toBeNull();
  hoverAnswered({ id: olderId, markdown: "late", range: null });
  hoverAnswered({ id: id(asked), markdown: "b", range: null });
  expect(await newer).toMatchObject({ pos: 3, end: 4 });
  // An answer with nothing waiting is dropped too.
  hoverAnswered({ id: id(asked), markdown: "again", range: null });
  // Typed in while it was asked: its offsets are another text's.
  const typed = source()(v, 0);
  v.dispatch({ changes: { from: 0, insert: "z" } });
  hoverAnswered({ id: id(asked), markdown: "a", range: null });
  expect(await typed).toBeNull();
});

test("only the host a hover was asked of answers it", async () => {
  const v = editor("word");
  const { asked, source } = asking();
  const tooltip = source("gpu-box")(v, 1);
  expect(asked.at(-1)?.[5]).toBe("gpu-box");
  const remote = id(asked);
  // This Mac's service, then another host: dropped.
  hoverAnswered({ id: remote, markdown: "local", range: null });
  hoverAnswered({ id: remote, markdown: "other", range: null, host: "build-02" });
  hoverAnswered({ id: remote, markdown: "remote", range: null, host: "gpu-box" });
  const { dom, close } = await drawn(await tooltip, v);
  expect(dom.textContent).toBe("remote");
  await close();
  // A file of this Mac's takes no remote's answer.
  const local = source()(v, 1);
  hoverAnswered({ id: id(asked), markdown: "remote", range: null, host: "gpu-box" });
  hoverAnswered({ id: id(asked), markdown: "", range: null });
  expect(await local).toBeNull();
});

test("a hover_info from the service reaches the hover waiting for it", async () => {
  const v = editor("word");
  const { asked, source } = asking();
  const tooltip = source()(v, 1);
  onMessage({ type: "hover_info", id: id(asked), markdown: "w", range: null });
  expect(await tooltip).toMatchObject({ pos: 0, end: 4 });
});
