import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { EditorView } from "@codemirror/view";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ChangedFile, FileText } from "../protocol";
import { apply } from "../reduce";
import { initialState, previewOf, renderedShown, select, setOpenFile, useHive } from "../store";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { toText } from "../viewer/buffer";
import { RightPanel } from "./RightPanel";
import { TerminalArea } from "./TerminalArea";

// 38.22: an SVG's tab shows its text or, with Markdown's eye, its image.

afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

const [, api] = MOCK_REPOS;
const refactor = api.worktrees[1];
const PATH = "art/icon.svg";
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>\n';
const DISK = "hive-file://localhost/t/art/icon.svg?v=1-0";
const media = { mime: "image/svg+xml", token: "t", version: "1-0", url: DISK };

const answer = (content: string | null, patch: Partial<FileText> = {}) =>
  act(() =>
    apply({
      type: "file",
      worktree: refactor.path,
      path: PATH,
      content,
      base: content,
      version: "v",
      binary: false,
      too_large: false,
      error: null,
      media,
      ...patch,
    }),
  );

const change: ChangedFile = {
  path: PATH,
  status: "modified",
  old_path: null,
  staged: null,
  added: 1,
  removed: 1,
};

/** The SVG's tab, as Files opens it (`editing`) or the Diff tab does. */
function open(editing = true, files: ChangedFile[] = []) {
  spyOn(transport, "listChanges").mockImplementation(async () => {});
  apply({ type: "projects", projects: MOCK_REPOS });
  render(
    <>
      <RightPanel />
      <TerminalArea />
    </>,
  );
  act(() => select(refactor.id));
  const counts = { added: 1, removed: 1, base: "head", branch: null, base_error: null } as const;
  act(() => apply({ type: "changes", path: refactor.path, files, ...counts, error: null }));
  act(() => setOpenFile({ worktree: refactor.path, path: PATH }, editing));
}

const eye = () => screen.queryByRole("button", { name: "Show as an image" });
const pressed = () => eye()?.getAttribute("aria-pressed");
const body = () => document.querySelector(".file-view-body") as HTMLElement;
const editor = () => body().querySelector<HTMLElement>(".cm-editor");
const image = () => body().querySelector<HTMLImageElement>(".media-view img");
/** The text the image is made of. */
const drawn = () => {
  const [type, text] = (image()?.src ?? "").split(",");
  expect(type).toBe("data:image/svg+xml;charset=utf-8");
  expect(text).toStartWith("%EF%BB%BF");
  return decodeURIComponent(text as string).slice(1);
};

test("an SVG with a text and an image opens as its text; the eye shows the image and back", () => {
  open();
  answer(SVG);
  expect(pressed()).toBe("false");
  expect(eye()?.title).toBe("Show as an image (Ctrl+Shift+V)");
  expect(editor()?.querySelector(".cm-content")?.getAttribute("contenteditable")).toBe("true");
  expect(image()).toBeNull();

  fireEvent.click(eye() as HTMLElement);
  expect(pressed()).toBe("true");
  expect(eye()?.title).toBe("Show the text (Ctrl+Shift+V)");
  expect(editor()).toBeNull();
  expect(drawn()).toBe(SVG);
  expect(image()?.alt).toBe(PATH);
  // Only an `<img>`: nothing of it is in the page, so no script of it runs.
  expect(body().querySelector("svg, iframe, object, embed")).toBeNull();

  fireEvent.click(eye() as HTMLElement);
  expect(pressed()).toBe("false");
  expect(image()).toBeNull();
  expect(editor()).not.toBeNull();
});

test("the image is the text being edited; the cursor is kept, and Ctrl+S saves and shows the text", () => {
  open();
  answer(SVG);
  const view = () => EditorView.findFromDOM(editor() as HTMLElement) as EditorView;
  act(() =>
    view().dispatch({ changes: { from: 0, insert: "<!-- é# -->" }, selection: { anchor: 5 } }),
  );
  fireEvent.click(eye() as HTMLElement);
  expect(drawn()).toBe(`<!-- é# -->${SVG}`);
  fireEvent.click(eye() as HTMLElement);
  expect(view().state.selection.main.head).toBe(5);
  act(() => view().dispatch({ changes: { from: 5, insert: "x" } }));
  fireEvent.click(eye() as HTMLElement);
  expect(drawn()).toBe(`<!-- xé# -->${SVG}`);

  const save = spyOn(transport, "saveFile").mockResolvedValue();
  fireEvent.keyDown(window, { key: "s", ctrlKey: true });
  expect(save).toHaveBeenCalledWith(refactor.path, PATH, `<!-- xé# -->${SVG}`, "v");
  expect(pressed()).toBe("false");
  expect(editor()).not.toBeNull();
});

test("a change on disk redraws the image; under unsaved edits it shows the banner over it", () => {
  open();
  answer(SVG);
  fireEvent.click(eye() as HTMLElement);
  const next = SVG.replace('"4"', '"9"');
  answer(next, { version: "v2" });
  expect(drawn()).toBe(next);
  act(() => useHive.setState((s) => ({ edit: s.edit && { ...s.edit, doc: toText("<svg/>") } })));
  answer(SVG, { version: "v3" });
  expect(within(body()).getByRole("alert").textContent).toContain("Changed on disk.");
  expect(drawn()).toBe("<svg/>");
});

test("an SVG deleted on disk while its image shows says so, until it is back", () => {
  open(true, [{ ...change, status: "deleted" }]);
  answer(SVG);
  fireEvent.click(eye() as HTMLElement);
  answer(null, { base: SVG, media: null, version: null });
  expect(pressed()).toBe("true");
  expect(body().textContent).toBe("The file was deleted: there is no image to show.");
  // One gone with no base to compare with either.
  answer(null, { media: null, version: null, error: `${PATH} does not exist` });
  expect(body().textContent).toBe("The file was deleted: there is no image to show.");
  // Under unsaved edits its text is still there to draw, and "Keep mine" keeps it.
  answer(SVG);
  act(() => useHive.setState((s) => ({ edit: s.edit && { ...s.edit, doc: toText("<svg/>") } })));
  answer(null, { base: SVG, media: null, version: null });
  expect(body().textContent).toContain("Deleted on disk.");
  expect(drawn()).toBe("<svg/>");
  fireEvent.click(screen.getByRole("button", { name: "Keep mine" }));
  expect(body().textContent).toBe("");
  expect(drawn()).toBe("<svg/>");
});

test("a text being edited is drawn though the file on disk has none to show any more", () => {
  open();
  answer(SVG);
  act(() => useHive.setState((s) => ({ edit: s.edit && { ...s.edit, doc: toText("<svg/>") } })));
  fireEvent.click(eye() as HTMLElement);
  for (const patch of [{ too_large: true }, { binary: true }]) {
    answer(null, { base: null, version: "v2", ...patch });
    expect(pressed()).toBe("true");
    expect(drawn()).toBe("<svg/>");
    expect(body().textContent).toBe("");
  }
});

test("a changed SVG from the Diff tab shows its diff, and the eye its image", () => {
  open(false, [change]);
  answer(SVG, { base: "<svg/>\n" });
  expect(image()).toBeNull();
  expect(editor()?.classList.contains("cm-merge-b")).toBe(true);
  fireEvent.click(eye() as HTMLElement);
  expect(drawn()).toBe(SVG);
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  expect(pressed()).toBe("false");
  expect(editor()?.classList.contains("cm-merge-b")).toBe(false);
});

test("an SVG with no text to show has no eye: its image from the disk, or why not", () => {
  open(false);
  expect(pressed()).toBe("false");
  // Asked for before its text came: it is loading, then the image needs no eye.
  fireEvent.click(eye() as HTMLElement);
  expect(body().textContent).toBe("Loading…");
  const none = { base: null };
  for (const patch of [{ too_large: true }, { binary: true }]) {
    answer(null, { ...none, ...patch });
    expect(eye()).toBeNull();
    expect(renderedShown(useHive.getState())).toBe(false);
    expect(image()?.getAttribute("src")).toBe(DISK);
  }
  // A text over the limit in its base alone still says so of the whole answer.
  answer(SVG, { too_large: true });
  expect(eye()).toBeNull();
  expect(image()?.getAttribute("src")).toBe(DISK);
  answer(null, { ...none, media: null, error: `${PATH} does not exist` });
  expect(eye()).toBeNull();
  expect(body().textContent).toBe(`${PATH} does not exist`);
  // Its text back, as the eye left it.
  answer(SVG);
  expect(pressed()).toBe("true");
  expect(drawn()).toBe(SVG);
});

test("an SVG's preview is by its name, whatever the case; another file's answer says nothing of it", () => {
  const of = (path: string) => {
    act(() => useHive.setState({ openFile: { worktree: refactor.path, path }, file: null }));
    return previewOf(useHive.getState());
  };
  expect(previewOf(useHive.getState())).toBeNull();
  expect([of("a.SVG"), of("b.svg"), of("a.svg.ts"), of("svg"), of("README.md")]).toEqual([
    "svg",
    "svg",
    null,
    null,
    "markdown",
  ]);
  open();
  answer(null, { path: "other.svg", binary: true });
  expect(previewOf(useHive.getState())).toBe("svg");
});

test("a Viewer of a teammate's Hive sees a remote file's image, from the text alone", () => {
  open();
  const you = { name: "bob", display: "Bob", role: "viewer" } as const;
  const host = "alice@gpu";
  act(() =>
    useHive.setState({
      host,
      links: { [host]: { state: "connected", since: 0, owner: "alice", you } },
    }),
  );
  const file = { worktree: refactor.path, path: PATH, content: SVG, base: SVG, version: "v" };
  const flags = { binary: false, too_large: false, error: null, media: null };
  act(() => apply({ type: "file", ...file, ...flags, host }));
  fireEvent.click(eye() as HTMLElement);
  expect(drawn()).toBe(SVG);
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
});
