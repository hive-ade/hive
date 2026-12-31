import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { App } from "../App";
import { apply } from "../reduce";
import { ask, initialState, showHost, useHive } from "../store";
import { askDiscard } from "./ConfirmDialog";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const dialog = (name: string) => screen.queryByRole("dialog", { name }) as HTMLDialogElement;
const button = (name: string) => screen.getByRole("button", { name });

function asking() {
  const run = mock(() => {});
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  act(() => askDiscard("TODO.md", run));
  return run;
}

test("the question shows in the app, Cancel focused, with no key hints", () => {
  const native = spyOn(window, "confirm");
  asking();
  const asked = dialog("Discard changes?");
  expect(asked.open).toBe(true);
  expect(asked.textContent).toContain("Your unsaved changes to TODO.md will be lost.");
  expect(document.activeElement).toBe(button("Cancel"));
  // Enter is Cancel's here: the action names no key.
  expect([...asked.querySelectorAll(".key-cap")].map((k) => k.parentElement)).toEqual([
    button("Cancel"),
  ]);
  expect(native).not.toHaveBeenCalled();
  native.mockRestore();
});

test("every question's action is the primary's plain ink, no red, and opens on Cancel (36.1)", () => {
  asking();
  expect(button("Discard").className).toBe("primary");
  expect(document.activeElement).toBe(button("Cancel"));
  act(() => ask({ title: "Delete?", text: "t", action: "Delete", run: () => {} }));
  expect(button("Delete").className).toBe("primary");
  expect(document.activeElement).toBe(button("Cancel"));
});

test("a question that only asks to go on opens on its action, kept from the Enter that asked", () => {
  const run = mock(() => {});
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  act(() => ask({ title: "Commit?", text: "t", action: "Commit", goOn: true, run }));
  expect(document.activeElement).toBe(button("Commit"));
  // Each key that answers is named: Esc cancels, Enter commits.
  const keys = [...dialog("Commit?").querySelectorAll(".key-cap")].map((k) => k.parentElement);
  expect(keys).toEqual([button("Cancel"), button("Commit")]);
  // The key that asked, still held.
  expect(fireEvent.keyDown(button("Commit"), { key: "Enter", repeat: true })).toBe(false);
  fireEvent.click(button("Commit"));
  expect(run).toHaveBeenCalledTimes(1);
});

test("the action runs once and closes the dialog", () => {
  const run = asking();
  fireEvent.click(button("Discard"));
  expect(run).toHaveBeenCalledTimes(1);
  expect(dialog("Discard changes?")).toBeNull();
  expect(useHive.getState().modal).toBeNull();
});

test("the action may ask again", () => {
  asking();
  const second = mock(() => {});
  act(() =>
    ask({
      title: "First?",
      text: "",
      action: "Go",
      run: () => ask({ title: "Second?", text: "", action: "Go", run: second }),
    }),
  );
  fireEvent.click(button("Go"));
  expect(dialog("Second?").open).toBe(true);
  fireEvent.click(button("Go"));
  expect(second).toHaveBeenCalledTimes(1);
});

test("Cancel and Esc run nothing", () => {
  const run = asking();
  fireEvent.click(button("Cancel"));
  expect(dialog("Discard changes?")).toBeNull();
  act(() => askDiscard("TODO.md", run));
  act(() => dialog("Discard changes?").close());
  expect(dialog("Discard changes?")).toBeNull();
  expect(run).not.toHaveBeenCalled();
});

test("a question asked on one host never acts on another (26.18 review)", () => {
  const run = asking();
  // Showing another host (a notification's click) closes it.
  act(() => apply({ type: "host_link", host: "gpu-box", state: "connected" }));
  act(() => showHost("gpu-box"));
  expect(useHive.getState()).toMatchObject({ modal: null, question: null });
  expect(dialog("Discard changes?")).toBeNull();
  // Asked there, it knows its host; shown here, it does nothing.
  act(() => askDiscard("TODO.md", run));
  expect(useHive.getState().question?.host).toBe("gpu-box");
  act(() => useHive.setState({ host: null }));
  fireEvent.click(button("Discard"));
  expect(run).not.toHaveBeenCalled();
  expect(dialog("Discard changes?")).toBeNull();
});
