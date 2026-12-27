import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { RestorePlan } from "../protocol";
import { apply } from "../reduce";
import { askRestore } from "../restore";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { RestoreDialog } from "./RestoreDialog";

afterEach(() => {
  cleanup();
  mock.restore();
  useHive.setState(initialState, true);
});

const FROM = { turn: { session: "s", n: 1 } };

function open(file: string | null = null) {
  const planned = spyOn(transport, "planRestore").mockResolvedValue();
  const restored = spyOn(transport, "restore").mockResolvedValue();
  render(<RestoreDialog />);
  act(() => askRestore("/w", FROM, file));
  return { planned, restored };
}
const plan = (over: Partial<RestorePlan> = {}) =>
  act(() =>
    apply({
      type: "restore_plan",
      path: "/w",
      from: FROM,
      file: null,
      files: [],
      kept: [],
      token: "t",
      error: null,
      ...over,
    }),
  );
const submit = () => screen.getByRole("button", { name: /^Restor/ }) as HTMLButtonElement;
const said = () => screen.getByRole("status").textContent;
const text = () => screen.getByRole("dialog").textContent ?? "";

test("everything the restore changes, and what it leaves with why, is listed before it runs", () => {
  const { planned, restored } = open();
  expect(planned.mock.calls).toEqual([["/w", FROM, null]]);
  expect(screen.getByRole("heading", { level: 2 }).textContent).toContain("Restore the worktree?");
  expect(text()).toContain("Its files go back to what they were when that turn started.");
  expect(said()).toBe("Looking at what changes…");
  expect(submit().disabled).toBe(true);
  // Destructive: it opens on Cancel.
  expect(document.activeElement?.textContent).toBe("Cancel");
  plan({
    files: [
      { path: "a.ts", change: "write" },
      { path: "new.ts", change: "delete" },
      { path: "old.ts", change: "bring_back" },
    ],
    kept: [{ path: "big.bin", why: "it is too large" }],
  });
  const list = (name: string) =>
    within(screen.getByRole("region", { name }))
      .getAllByRole("listitem")
      .map((i) => i.textContent);
  expect(list("Written over")).toEqual(["a.ts"]);
  expect(list("Deleted")).toEqual(["new.ts"]);
  expect(list("Brought back")).toEqual(["old.ts"]);
  expect(list("Left as they are")).toEqual(["big.binit is too large"]);
  expect(text()).toContain("Files git ignores, and repositories inside this one, are neither");
  expect(said()).toBe("This changes 3 files, and 1 that differ or may differ stay:");
  expect(submit().textContent).toContain("Restore 3 files");
  fireEvent.click(submit());
  expect(restored.mock.calls).toEqual([["/w", FROM, null, "t"]]);
  expect(submit().textContent).toContain("Restoring…");
  expect(submit().disabled).toBe(true);
});

test("a refused restore says why and lists what changes again", () => {
  const { planned } = open("a.ts");
  expect(screen.getByRole("heading", { level: 2 }).textContent).toContain("Restore this file?");
  expect(text()).toContain("a.ts goes back to what it was when that turn started.");
  plan({ file: "a.ts", files: [{ path: "a.ts", change: "write" }] });
  fireEvent.click(submit());
  const nothing = { files: 0, save: null, undone: false };
  act(() => apply({ type: "restored", path: "/w", ...nothing, error: "the worktree changed" }));
  expect(screen.getByRole("alert").textContent).toBe("the worktree changed");
  expect(planned).toHaveBeenCalledTimes(2);
  expect(submit().disabled).toBe(true);
  // The new list is refused for the same: it is said once.
  plan({ file: "a.ts", error: "the worktree changed" });
  expect(screen.getAllByRole("alert").map((a) => a.textContent)).toEqual(["the worktree changed"]);
  plan({ file: "a.ts", error: "an agent works" });
  expect(screen.getAllByRole("alert").length).toBe(2);
});

test("a turn whose files were kept late says that its first edit may stay", () => {
  open();
  expect(text()).not.toContain("begun to edit");
  const turn = { session: "s", n: 1, title: "t", prompt: null, started_ms: 1, files: null };
  const turns = [{ ...turn, late: true }];
  act(() => apply({ type: "turns", path: "/w", turns, saves: [], error: null }));
  expect(text()).toContain("this turn had begun to edit: its first edit may be in them");
});

test("a plan that failed, is empty or can restore nothing says so; closing forgets it", () => {
  open();
  plan({ error: "a merge is in progress" });
  expect(screen.getByRole("alert").textContent).toBe("a merge is in progress");
  expect(said()).toBe("");
  expect([submit().disabled, submit().textContent?.startsWith("Restore")]).toEqual([true, true]);
  plan();
  // Never that nothing changed: it does not look at everything.
  expect(said()).toBe("There is no file to restore.");
  plan({ files: [{ path: "x", change: "write" }] });
  expect(said()).toBe("This changes 1 file:");
  plan({ kept: [{ path: "x", why: "w" }] });
  expect(said()).toBe("Nothing here can be restored: these stay as they are.");
  fireEvent.click(screen.getByRole("button", { name: /Cancel/ }));
  expect([useHive.getState().modal, useHive.getState().restoreAsked]).toEqual([null, null]);
});
