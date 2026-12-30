import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { transport } from "../transport";
import { PreviewFrame } from "./PreviewFrame";

beforeEach(() => {
  spyOn(document, "hasFocus").mockReturnValue(true);
  spyOn(transport, "sincePress").mockResolvedValue(60_000);
});
afterEach(() => {
  cleanup();
  spyOn(document, "hasFocus").mockRestore();
  spyOn(transport, "sincePress").mockRestore();
});

const preview = (src: string, pointing = false) => (
  <>
    <input aria-label="Hive" />
    <PreviewFrame title="Page" src={src} pointing={pointing} />
  </>
);
const page = () => screen.queryByTitle("Page");
/** The user types in Hive, and the page takes the focus. */
async function steal() {
  fireEvent.keyDown(document.activeElement as Element, { key: "a" });
  page()?.focus();
  window.dispatchEvent(new Event("blur"));
  await act(() => new Promise((done) => setTimeout(done, 5)));
}

test("a page that takes the keyboard twice is closed, and the user can load it again", async () => {
  render(preview("http://localhost:20000/"));
  const field = screen.getByLabelText("Hive");
  field.focus();
  await steal();
  expect(page()).toBeTruthy();
  expect(document.activeElement).toBe(field);
  await steal();
  expect(page()).toBeNull();
  expect(screen.getByRole("alert").textContent).toBe(
    "This page kept taking the keyboard, so Hive closed it.",
  );
  expect(document.activeElement).toBe(field);
  fireEvent.click(screen.getByRole("button", { name: "Load it again" }));
  expect(page()?.getAttribute("src")).toBe("http://localhost:20000/");
  // Guarded again.
  field.focus();
  await steal();
  expect(document.activeElement).toBe(field);
  await steal();
  expect(page()).toBeNull();
});

test("a page the user is in keeps the keyboard as its file is saved; not as the pointing ends", async () => {
  const { rerender } = render(preview("hive-file://localhost/t/a?v=1"));
  page()?.focus();
  // Mounted before the page had it: the user gave it, by a press the app tells of.
  spyOn(transport, "sincePress").mockResolvedValue(0);
  await new Promise((done) => setTimeout(done, 80));
  window.dispatchEvent(new Event("blur"));
  await act(() => new Promise((done) => setTimeout(done, 5)));
  const frame = page();
  expect(document.activeElement).toBe(frame);
  spyOn(transport, "sincePress").mockResolvedValue(60_000);
  rerender(preview("hive-file://localhost/t/a?v=2"));
  expect(page()).toBe(frame);
  expect(document.activeElement).toBe(frame);
  window.dispatchEvent(new Event("blur"));
  await act(() => new Promise((done) => setTimeout(done, 5)));
  expect(document.activeElement).toBe(frame);
  rerender(preview("hive-file://localhost/t/a?v=2", true));
  rerender(preview("hive-file://localhost/t/a?v=2"));
  expect(document.activeElement).not.toBe(frame);
});

test("another address shows, and so does the page while its elements are pointed at", async () => {
  const { rerender } = render(preview("http://localhost:20000/"));
  screen.getByLabelText("Hive").focus();
  await steal();
  await steal();
  expect(page()).toBeNull();
  rerender(preview("http://localhost:20000/", true));
  expect(page()).toBeTruthy();
  // The layer's guard is the one then.
  await steal();
  expect(document.activeElement).toBe(page());
  rerender(preview("http://localhost:20001/"));
  expect(page()?.getAttribute("src")).toBe("http://localhost:20001/");
});
