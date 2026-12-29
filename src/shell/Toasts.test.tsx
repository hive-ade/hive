import { afterEach, beforeEach, expect, jest, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { initialState, showNotice, useHive } from "../store";
import { transport } from "../transport";
import { INFO_MS, Toasts } from "./Toasts";

// What an earlier file left (a notice its late timer showed) is not these tests' own.
beforeEach(() => useHive.setState(initialState, true));

afterEach(() => {
  cleanup();
  jest.useRealTimers();
  useHive.setState(initialState, true);
});

const texts = () => [...document.querySelectorAll(".toast-text")].map((t) => t.textContent);

test("the region is a polite live region, there before anything shows", () => {
  render(<Toasts />);
  const region = screen.getByRole("status", { name: "Messages" });
  expect([region.getAttribute("aria-live"), region.childElementCount]).toEqual(["polite", 0]);
});

test("a confirmation fades after INFO_MS; an error stays until its × is clicked", () => {
  jest.useFakeTimers();
  render(<Toasts />);
  act(() => {
    showNotice("error", "Cannot copy the path", "denied");
    showNotice("info", "Copied", "/w");
  });
  expect(texts()).toEqual(["Cannot copy the path: denied", "Copied /w"]);
  const kinds = [...screen.getByRole("status", { name: "Messages" }).children].map((t) =>
    t.getAttribute("data-kind"),
  );
  expect(kinds).toEqual(["error", "info"]);
  // The fade (styles.css) ends when the timer does: the toast carries the same life.
  const info = screen.getByText("Copied").closest(".toast") as HTMLElement;
  expect(info.style.getPropertyValue("--toast-life")).toBe(`${INFO_MS}ms`);
  act(() => jest.advanceTimersByTime(INFO_MS - 1));
  expect(texts()).toEqual(["Cannot copy the path: denied", "Copied /w"]);
  act(() => jest.advanceTimersByTime(1));
  expect(texts()).toEqual(["Cannot copy the path: denied"]);
  act(() => jest.advanceTimersByTime(60_000));
  expect(texts()).toEqual(["Cannot copy the path: denied"]);
  const toast = screen.getByText("Cannot copy the path").closest(".toast") as HTMLElement;
  fireEvent.click(within(toast).getByRole("button", { name: "Dismiss" }));
  expect(texts()).toEqual([]);
});

test("a confirmation dismissed early leaves no timer behind; the newest 3 show", () => {
  jest.useFakeTimers();
  render(<Toasts />);
  act(() => showNotice("info", "Copied a"));
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(jest.getTimerCount()).toBe(0);
  act(() => {
    for (const t of ["1", "2", "3", "4"]) showNotice("error", t);
  });
  expect(texts()).toEqual(["2", "3", "4"]);
});

test("the last restore offers its undo until it is done or dismissed, saying what went wrong", () => {
  const undo = spyOn(transport, "undoRestore").mockResolvedValue();
  render(<Toasts />);
  const last = {
    host: null,
    path: "/w",
    save: 4,
    files: 3,
    error: null,
    undoing: false,
    failed: null,
  };
  const button = () => screen.getByRole("button", { name: "Undo" });
  const wrong = () => document.querySelector(".toast")?.getAttribute("data-kind");
  act(() => useHive.setState({ undoRestore: last }));
  expect([texts(), wrong()]).toEqual([["Restored 3 files"], null]);
  expect(button().getAttribute("aria-disabled")).toBe("false");
  fireEvent.click(button());
  fireEvent.click(button());
  expect(undo.mock.calls).toEqual([["/w", 4, null]]);
  expect(texts()).toEqual(["Undoing the restore…"]);
  expect(button().getAttribute("aria-disabled")).toBe("true");
  const failed = "Cannot undo the restore: an agent works";
  act(() => useHive.setState({ undoRestore: { ...last, error: "disk full", failed } }));
  expect([texts(), wrong()]).toEqual([[failed], "error"]);
  act(() => useHive.setState({ undoRestore: { ...last, error: "disk full" } }));
  expect(texts()).toEqual(["The restore stopped: disk full"]);
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(texts()).toEqual([]);
  expect(undo).toHaveBeenCalledTimes(1);
  undo.mockRestore();
});
