import { afterEach, beforeAll, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ChangedFile, Changes, ReviewComment } from "../protocol";
import { apply } from "../reduce";
import {
  initialState,
  placesOf,
  select,
  setOpenFile,
  setPanelView,
  setRightPanel,
  useHive,
} from "../store";
import { transport } from "../transport";
import { MOCK_NOISE, MOCK_REPOS } from "../transport/mock";
import { forgetViewPlaces } from "./panelPlace";
import * as RightPanelModule from "./RightPanel";
import { goToUnseen, RightPanel, unseenAhead } from "./RightPanel";
import { TerminalArea } from "./TerminalArea";

// 37.14: the Diff's reading order. The path order's tests are `RightPanel.test.tsx`'s.

beforeAll(() => {
  // happy-dom has no layout: give the tree its CSS size so the virtualizer shows rows.
  for (const [key, size] of [
    ["clientHeight", 600],
    ["clientWidth", 380],
  ] as const) {
    const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, key)?.get;
    Object.defineProperty(HTMLElement.prototype, key, {
      configurable: true,
      get(this: HTMLElement) {
        return this.classList.contains("files-tree") ? size : original?.call(this);
      },
    });
  }
});

const [shop, api] = MOCK_REPOS;
const checkout = shop.worktrees[2];
const at = checkout.path;
const s = () => useHive.getState();

const changes = (files: ChangedFile[]): Changes => {
  const sum = (key: "added" | "removed") => files.reduce((n, f) => n + (f[key] ?? 0), 0);
  const counts = { added: sum("added"), removed: sum("removed") };
  return { path: at, base: "head", branch: null, base_error: null, files, ...counts, error: null };
};
/** The noisy worktree's changes with the files `seen` marked. */
const noise = (...seen: string[]) =>
  MOCK_NOISE.map((f) => (seen.includes(f.path) ? { ...f, seen: "seen" as const } : f));
const send = (files: ChangedFile[], more: Partial<Changes> = {}) =>
  act(() => apply({ type: "changes", ...changes(files), ...more }));

beforeEach(() => {
  spyOn(transport, "listChanges").mockImplementation(async () => {});
  spyOn(transport, "listComments").mockImplementation(async () => {});
  apply({ type: "projects", projects: [shop, api] });
  setPanelView("changes");
  setRightPanel("files");
  select(checkout.id);
  render(
    <>
      <RightPanel />
      <TerminalArea />
    </>,
  );
});
afterEach(() => {
  mock.restore();
  cleanup();
  forgetViewPlaces();
  useHive.setState(initialState, true);
});

const rows = () => screen.queryAllByRole("treeitem").map((r) => r.textContent);
const tree = () => screen.getByRole("tree", { name: "Files" });
const active = () =>
  document.getElementById(tree().getAttribute("aria-activedescendant") ?? "")?.textContent;
const key = (k: string) => fireEvent.keyDown(tree(), { key: k });
const group = (name: string) =>
  screen
    .getAllByRole("treeitem")
    .find((r) => r.dataset.group && r.querySelector(".name")?.textContent === name) as HTMLElement;
const count = () => document.querySelector(".files-seen-count")?.textContent;
const order = () => screen.getByRole("button", { name: "Reading order" });

test("the files show in groups, what holds nothing to read folded with its count", () => {
  send(noise());
  expect(rows()).toEqual([
    "Code2",
    "src+48−2",
    "Tests1",
    "src+30",
    "Docs and settings2",
    "docs+12−3",
    "package.json+2−1M",
    "Generated2+508−394",
    "Renamed only1",
  ]);
  // Its count has its unit for a screen reader.
  const said = (name: string) => within(group(name)).getByRole("img", { name: /file/ }).title;
  expect([said("Generated"), said("Renamed only")]).toEqual(["2 files", "1 file"]);
  const open = (name: string) => group(name).getAttribute("aria-expanded");
  expect(["Code", "Tests", "Docs and settings"].map(open)).toEqual(["true", "true", "true"]);
  expect(["Generated", "Renamed only"].map(open)).toEqual(["false", "false"]);
  // Every changed file is in the summary; the folded ones are not among those to see.
  expect(document.querySelector(".files-summary")?.textContent).toBe("8 files changed+600−400HEAD");
  expect(count()).toBe("0 of 5 seen");
  // Each group's tree is below its row, for a screen reader too.
  const levels = () => screen.getAllByRole("treeitem").map((r) => r.getAttribute("aria-level"));
  expect(levels()).toEqual(["1", "2", "1", "2", "1", "2", "2", "1", "1"]);

  // By path: the list of before, every file counted; the choice is the button's.
  expect(order().getAttribute("aria-pressed")).toBe("true");
  expect(order().title).toContain("list by path instead");
  fireEvent.click(order());
  expect(order().getAttribute("aria-pressed")).toBe("false");
  expect(order().title).toContain("list code first");
  expect(rows()).toEqual(["docs+12−3", "src+174−16", "bun.lock+412−380M", "package.json+2−1M"]);
  expect(levels()).toEqual(["1", "1", "1", "1"]);
  expect(count()).toBe("0 of 8 seen");
  fireEvent.click(order());
  expect(s().fileOrder).toBe("reading");
  expect(rows()).toHaveLength(9);
});

test("a folded group opens from the keyboard, and its folders are its own", () => {
  send(noise());
  for (let i = 0; i < 7; i++) key("ArrowDown");
  expect(active()).toBe("Generated2+508−394");
  key("ArrowLeft");
  expect(rows()).toHaveLength(9);
  key("ArrowRight");
  // Open, its lines are its rows'.
  expect(active()).toBe("Generated2");
  expect(rows().slice(7)).toEqual([
    "Generated2",
    "src+96−14",
    "bun.lock+412−380M",
    "Renamed only1",
  ]);
  // The same folder of two groups opens apart.
  key("ArrowDown");
  key("Enter");
  expect(rows().slice(7, 11)).toEqual(["Generated2", "src", "api+96−14", "bun.lock+412−380M"]);
  expect(rows()[1]).toBe("src+48−2");
  key("ArrowUp");
  key("ArrowLeft");
  expect(rows()).toHaveLength(9);
  key("Enter");
  expect(rows()).toHaveLength(12);
  key(" ");
  expect(rows()).toHaveLength(9);
  // A click does the same, and opens no file.
  fireEvent.click(group("Code"));
  expect(rows().slice(0, 2)).toEqual(["Code2+48−2", "Tests1"]);
  expect(s().openFile).toBeNull();
  // Only what is not as it starts is kept between runs.
  expect(placesOf(s()).collapsed).toEqual({
    [`changes:${at}//generated/src`]: false,
    [`group:${at}/code`]: true,
  });
});

test("a folded group says the comments on its files; an open one leaves them to its rows", () => {
  const comment = (id: number, on: string, resolved = false) =>
    ({ id, file: on, from: 1, to: 1, body: "b", code: [], resolved }) as unknown as ReviewComment;
  send(noise());
  const said = () => screen.queryAllByRole("img", { name: /comment/ }).map((c) => c.title);
  expect(said()).toEqual([]);
  const comments = [
    comment(1, "bun.lock"),
    comment(2, "src/api/client.ts"),
    comment(3, "src/api/client.ts", true),
    comment(4, "src/checkout/money.ts"),
    comment(5, "src/checkout/shipping.ts"),
  ];
  act(() => apply({ type: "comments", path: at, comments }));
  expect(said()).toEqual(["2 comments", "1 comment"]);
  expect(within(group("Generated")).getByRole("img", { name: "2 comments" }).textContent).toBe("2");
  fireEvent.click(group("Generated"));
  expect(said()).toEqual(["1 comment"]);
  // By path nothing is folded away.
  fireEvent.click(order());
  expect(said()).toEqual([]);
});

test("a group's eye marks what of it is not seen in one request, then unmarks it all", () => {
  const marked = spyOn(transport, "markSeen").mockImplementation(async () => {});
  const code = ["src/checkout/CheckoutSummary.tsx", "src/checkout/shipping.ts"];
  send(noise(code[0] as string));
  const eye = () => screen.getByRole("button", { name: "Seen: the group Code" });
  expect([eye().getAttribute("aria-pressed"), eye().title, eye().tabIndex]).toEqual([
    "false",
    "Mark the group as seen",
    -1,
  ]);
  fireEvent.click(eye());
  expect(marked.mock.calls).toEqual([[at, "head", [code[1]], true]]);
  // The eye only marks: the group stays open.
  expect(group("Code").getAttribute("aria-expanded")).toBe("true");
  send(noise(...code));
  expect(count()).toBe("2 of 5 seen");
  expect([eye().getAttribute("aria-pressed"), eye().title]).toEqual([
    "true",
    "Mark the group as not seen",
  ]);
  fireEvent.click(eye());
  expect(marked).toHaveBeenLastCalledWith(at, "head", code, false);
  // A folder has no eye to press.
  expect(screen.getAllByRole("treeitem")[1]?.querySelector(".seen-mark")).toBeNull();
});

test("Unseen only keeps the folded groups in sight, and says when nothing is left to read", () => {
  const every = MOCK_NOISE.map((f) => f.path);
  const noisy = ["bun.lock", "src/api/client.ts", "src/checkout/money.ts"];
  const filter = () => screen.getByRole("button", { name: "Unseen only" });
  const hint = () => document.querySelector(".files-tree .hint")?.textContent;
  send(noise(...every.filter((path) => !noisy.includes(path)), "bun.lock"));
  expect(count()).toBe("5 of 5 seen");
  expect(hint()).toBeUndefined();
  fireEvent.click(filter());
  expect(rows()).toEqual(["Generated1+96−14", "Renamed only1"]);
  expect(hint()).toBe("Every file to read is seen.");
  send(noise(...every));
  expect(rows()).toEqual([]);
  expect(hint()).toBe("Every changed file is seen.");
  send(noise(...every.slice(1)));
  expect(hint()).toBe("Every file to read is seen.");
  send(noise());
  expect(hint()).toBeUndefined();
  // Only files with nothing to read: no "0 of 0".
  send(noise().filter((f) => noisy.includes(f.path)));
  expect(count()).toBeUndefined();
  expect(rows()).toEqual(["Generated2+508−394", "Renamed only1"]);
});

test("Next unseen file goes through the files to read in the list's order, then around", () => {
  expect(unseenAhead(s())).toBe(false);
  act(goToUnseen);
  expect(s().openFile).toBeNull();
  const open = () => s().openFile?.path;
  const next = () => {
    act(goToUnseen);
    return open();
  };
  send(noise("docs/checkout.md"));
  expect(unseenAhead(s())).toBe(true);
  expect(next()).toBe("src/checkout/CheckoutSummary.tsx");
  // As its diff, its row shown (its folders opened) and the active one.
  expect(s().editing).toBe(false);
  expect(active()).toBe("CheckoutSummary.tsx+6−2M");
  expect(s().movedRow).toBeNull();
  expect(next()).toBe("src/checkout/shipping.ts");
  expect(next()).toBe("src/checkout/shipping.test.ts");
  // The seen one is passed over, and the folded groups are not gone into.
  expect(next()).toBe("package.json");
  expect(next()).toBe("src/checkout/CheckoutSummary.tsx");
  // From a file of a folded group, or with no file shown: from the start.
  act(() => setOpenFile({ worktree: at, path: "bun.lock" }));
  expect(next()).toBe("src/checkout/CheckoutSummary.tsx");
  act(() => useHive.setState({ fileShown: false }));
  expect(next()).toBe("src/checkout/CheckoutSummary.tsx");
  // A group folded by hand opens for the file gone to.
  fireEvent.click(group("Tests"));
  expect(group("Tests").getAttribute("aria-expanded")).toBe("false");
  next();
  next();
  expect(group("Tests").getAttribute("aria-expanded")).toBe("true");

  // By path every file counts, folders first as the tree shows them.
  act(() => useHive.setState({ fileOrder: "path", openFile: null }));
  const all: (string | undefined)[] = [];
  for (let i = 0; i < 7; i++) all.push(next());
  expect(all).toEqual([
    "src/api/client.ts",
    "src/checkout/CheckoutSummary.tsx",
    "src/checkout/money.ts",
    "src/checkout/shipping.test.ts",
    "src/checkout/shipping.ts",
    "bun.lock",
    "package.json",
  ]);
  // Nothing left: it stays.
  send(noise(...MOCK_NOISE.map((f) => f.path)));
  expect(unseenAhead(s())).toBe(false);
  expect(next()).toBe("package.json");
});

test("other people's counts are of the files to read, by path of all (29.17)", () => {
  const seenBy = [
    { name: "ana", count: 1, noise: 1 },
    { name: "bob", count: 4, noise: 1 },
  ];
  send(noise(), { seen_by: seenBy });
  act(() => setOpenFile({ worktree: at, path: "package.json" }));
  const chips = () => screen.queryAllByRole("img", { name: /saw/ }).map((c) => c.title);
  expect(chips()).toEqual(["bob saw 3 of 5"]);
  fireEvent.click(order());
  expect(chips()).toEqual(["ana saw 1 of 8", "bob saw 4 of 8"]);
});

test("5,000 changed files draw only the rows in view", () => {
  const kinds = ["tests", "docs", "generated", undefined] as const;
  const files = Array.from({ length: 5000 }, (_, i): ChangedFile => {
    const kind = kinds[i % 4];
    const path = `f${String(i).padStart(4, "0")}`;
    return { ...(MOCK_NOISE[1] as ChangedFile), path, class: kind };
  });
  send(files);
  expect(count()).toBe("0 of 3750 seen");
  expect(rows().length).toBeLessThan(60);
  expect(rows()[0]).toBe("Code1250");
});

test("a group's menu is the tree's own: it is no folder to rename or delete", () => {
  send(noise());
  fireEvent.contextMenu(group("Generated"));
  expect(s().fileMenu).toMatchObject({ worktree: at, folder: "", path: null });
  key("Delete");
  expect(s().modal).toBeNull();
});

test("moving among the groups neither rebuilds nor walks their trees", () => {
  send(noise());
  const build = spyOn(RightPanelModule, "fileTree");
  const walk = spyOn(RightPanelModule, "fileRows");
  const calls = () => [build.mock.calls.length, walk.mock.calls.length];
  key("ArrowDown");
  key("ArrowUp");
  expect(calls()).toEqual([0, 0]);
  // Folding one builds nothing and walks only what stays open.
  key("ArrowLeft");
  expect(calls()).toEqual([0, 2]);
  // The same listing again builds nothing (19.13).
  send(noise());
  expect(calls()).toEqual([0, 2]);
  // Another worktree's group or comments walk nothing.
  act(() =>
    useHive.setState((now) => ({ collapsed: { ...now.collapsed, "group:/elsewhere/code": true } })),
  );
  act(() => apply({ type: "comments", path: "/elsewhere", comments: [] }));
  expect(calls()).toEqual([0, 2]);
});

test("each worktree keeps its active row and scroll among the groups", () => {
  send(noise());
  const scroller = () => document.querySelector(".files-tree") as HTMLElement;
  for (let i = 0; i < 7; i++) key("ArrowDown");
  expect(active()).toBe("Generated2+508−394");
  scroller().scrollTop = 40;
  fireEvent.scroll(scroller());
  // Another worktree starts on its first group, at the top.
  const other = shop.worktrees[1];
  act(() => apply({ type: "changes", ...changes(noise().slice(4, 5)), path: other.path }));
  act(() => select(other.id));
  expect([active(), scroller().scrollTop]).toEqual(["Code1", 0]);
  act(() => select(checkout.id));
  expect([active(), scroller().scrollTop]).toEqual(["Generated2+508−394", 40]);
  // The group gone: the same place in the list.
  send(noise().filter((f) => f.class !== "generated"));
  expect(active()).toBe("Renamed only1");
});
