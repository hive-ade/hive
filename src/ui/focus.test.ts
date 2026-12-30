import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/react";
import { focusHolder } from "./focus";

afterEach(() => {
  fireEvent.keyDown(window, { key: "a" });
  document.body.replaceChildren();
});

test("what has the focus holds it; with none, the button just pressed, until a key or another press", () => {
  document.body.innerHTML = "<input /><button><b>fix-login</b></button><p>text</p>";
  const [input, button, label, text] = ["input", "button", "b", "p"].map(
    (name) => document.querySelector(name) as HTMLElement,
  );
  expect(focusHolder()).toBeNull();
  // WebKit: the press is on the row's label, and nothing has the focus after it.
  fireEvent.pointerDown(label as HTMLElement);
  expect(focusHolder()).toBe(button as HTMLElement);
  input?.focus();
  expect(focusHolder()).toBe(input as HTMLElement);
  input?.blur();
  expect(focusHolder()).toBe(button as HTMLElement);
  // A press on what takes no focus, or on nothing at all.
  fireEvent.pointerDown(text as HTMLElement);
  expect(focusHolder()).toBeNull();
  fireEvent.pointerDown(button as HTMLElement);
  fireEvent.pointerDown(document);
  expect(focusHolder()).toBeNull();
  // A key: the press is no longer what opens anything.
  fireEvent.pointerDown(button as HTMLElement);
  fireEvent.keyDown(document.body, { key: "n" });
  expect(focusHolder()).toBeNull();
  // Gone since.
  fireEvent.pointerDown(button as HTMLElement);
  button?.remove();
  expect(focusHolder()).toBeNull();
});
