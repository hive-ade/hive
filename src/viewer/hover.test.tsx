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

const file: HoverFile = { worktree: "/w", path: "a.ts", on: "gpu-box", seq: () => 3 };

function editor(doc: string) {
  view = new EditorView({
    parent: document.body,
    state: EditorState.create({ doc, extensions: [hoverInfo(file)] }),
  });
  return view;
}

/** A source for `file` whose asks to the service are recorded as `[id, at]`. */
function asking() {
  const asked: [number, number][] = [];
  const hover = spyOn(transport, "hover").mockImplementation(
    async (id, worktree, path, seq, at, on) => {
      expect([worktree, path, seq, on]).toEqual(["/w", "a.ts", 3, "gpu-box"]);
      asked.push([id, at]);
    },
  );
  return { asked, source: hoverSource(file), hover };
}

const id = (asked: [number, number][]) => asked.at(-1)?.[0] as number;

test("over a name, the service's Markdown shows on its range, sanitised (30.4a)", async () => {
  const v = editor("let total = 1;");
  const { asked, source } = asking();
  const tooltip = source(v, 5);
  expect(asked.at(-1)?.[1]).toBe(5);
  const markdown = "**total**: number\n\n<img src=x onerror=alert(1)><script>bad()</script>";
  hoverAnswered({ id: id(asked), markdown, range: { from: 4, to: 9 } });
  const shown = await tooltip;
  expect(shown).toMatchObject({ pos: 4, end: 9, above: true });
  let created: TooltipView | undefined;
  act(() => {
    created = shown?.create(v) as TooltipView;
  });
  const dom = created?.dom as HTMLElement;
  expect(dom.className).toBe("hover-info");
  expect(dom.querySelector("strong")?.textContent).toBe("total");
  expect(dom.querySelector("script, img, [onerror]")).toBeNull();
  expect(dom.textContent).not.toContain("bad()");
  await act(async () => {
    created?.destroy?.();
    await Promise.resolve();
  });
});

test("without a range, the word under the pointer is the place", async () => {
  const v = editor("call(arg)");
  const { asked, source } = asking();
  const tooltip = source(v, 6);
  hoverAnswered({ id: id(asked), markdown: "x", range: null });
  expect(await tooltip).toMatchObject({ pos: 5, end: 8 });
});

test("nothing over no word, for an empty answer, a stale one, or a text that changed", async () => {
  const v = editor("a  b");
  const { asked, source } = asking();
  expect(await source(v, 2)).toBeNull();
  expect(asked).toEqual([]);
  // No server: the service answers with nothing.
  const empty = source(v, 0);
  hoverAnswered({ id: id(asked), markdown: "", range: null });
  expect(await empty).toBeNull();
  // A newer hover ends the older; the older's late answer is dropped.
  const older = source(v, 0);
  const olderId = id(asked);
  const newer = source(v, 3);
  expect(await older).toBeNull();
  hoverAnswered({ id: olderId, markdown: "late", range: null });
  hoverAnswered({ id: id(asked), markdown: "b", range: null });
  expect(await newer).toMatchObject({ pos: 3, end: 4 });
  // An answer with nothing waiting is dropped too.
  hoverAnswered({ id: id(asked), markdown: "again", range: null });
  // Typed in while it was asked: its offsets are another text's.
  const typed = source(v, 0);
  v.dispatch({ changes: { from: 0, insert: "z" } });
  hoverAnswered({ id: id(asked), markdown: "a", range: null });
  expect(await typed).toBeNull();
});

test("a hover_info from the service reaches the hover waiting for it", async () => {
  const v = editor("word");
  const { asked, source } = asking();
  const tooltip = source(v, 1);
  onMessage({ type: "hover_info", id: id(asked), markdown: "w", range: null });
  expect(await tooltip).toMatchObject({ pos: 0, end: 4 });
});
