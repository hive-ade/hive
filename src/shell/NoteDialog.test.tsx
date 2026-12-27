import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { App } from "../App";
import { apply } from "../reduce";
import { initialState, openModal, openNote, useHive } from "../store";
import { transport } from "../transport";

afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

const field = () => screen.getByRole("textbox") as HTMLInputElement;
const save = () => act(() => fireEvent.click(screen.getByRole("button", { name: "Save" })));
const type = (value: string) => act(() => fireEvent.change(field(), { target: { value } }));

test("the dialog writes, changes and deletes the note on a worktree or a session", () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  render(<App />);
  const tree = { kind: "worktree", path: "/r" } as const;
  act(() => openNote(tree, "fix-login"));
  expect(screen.getByRole("dialog", { name: "Worktree note" }).textContent).toContain("fix-login");
  expect(document.activeElement).toBe(field());
  expect(field().value).toBe("");
  type("for the demo");
  save();
  expect(set.mock.calls).toEqual([[tree, "for the demo", null]]);
  expect(screen.queryByRole("dialog")).toBeNull();

  const session = { kind: "session", id: "s" } as const;
  act(() => apply({ type: "notes", items: [{ target: session, text: "test it" }] }));
  act(() => openNote(session, "Fix the login"));
  expect(screen.getByRole("dialog", { name: "Session note" }).textContent).toContain(
    "Fix the login",
  );
  expect(field().value).toBe("test it");
  // Unchanged: nothing to save.
  type("test it ");
  save();
  expect(set).toHaveBeenCalledTimes(1);
  act(() => openNote(session, "Fix the login"));
  type("");
  save();
  expect(set.mock.calls.at(-1)).toEqual([session, "", null]);
});

test("a note another app changed meanwhile is not written over by an old, unchanged one", () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  render(<App />);
  const target = { kind: "worktree", path: "/r" } as const;
  act(() => apply({ type: "notes", items: [{ target, text: "mine" }] }));
  act(() => openNote(target, "r"));
  act(() => apply({ type: "notes", items: [{ target, text: "newer" }] }));
  expect(field().value).toBe("mine");
  save();
  expect(set).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a note on a remote space's worktree is its host's", () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  render(<App />);
  const target = { kind: "worktree", path: "/r" } as const;
  act(() => {
    apply({ type: "notes", items: [{ target, text: "there" }], host: "gpu" });
    useHive.setState({ noteDialog: { target, host: "gpu", name: "r" } });
    openModal("note");
  });
  expect(field().value).toBe("there");
  type("here");
  save();
  expect(set.mock.calls).toEqual([[target, "here", "gpu"]]);
});

test("with nothing to edit there is no dialog", () => {
  render(<App />);
  act(() => openModal("note"));
  expect(screen.queryByRole("dialog")).toBeNull();
});
