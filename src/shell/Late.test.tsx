import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { markdownPart, part } from "../parts";
import { Late, Markdown } from "./Late";

// 38.26: what shows in the place of a part whose code is on its way, or did not come.

afterEach(() => {
  mock.restore();
  cleanup();
});

/** A part whose loads wait: `come` or `fail` answers the last one. */
function late() {
  let come = (_: { label: string }) => {};
  let fail = () => {};
  const editor = part(
    "the editor",
    () =>
      new Promise<{ label: string }>((yes, no) => {
        come = yes;
        fail = () => no(new Error("chunk failed"));
      }),
  );
  return {
    editor,
    come: () => act(async () => come({ label: "the code" })),
    fail: () => act(async () => fail()),
  };
}

test("“Loading…” until the part comes, then the part; there already, no “Loading…” at all", async () => {
  const { editor, come } = late();
  const shown = mock((code: { label: string }) => <p>{code.label}</p>);
  const { container, unmount } = render(<Late part={editor}>{shown}</Late>);
  expect(container.textContent).toBe("Loading…");
  expect(shown).not.toHaveBeenCalled();
  await come();
  expect(container.textContent).toBe("the code");
  unmount();
  // The first render has it.
  const again = render(<Late part={editor}>{shown}</Late>);
  expect(again.container.textContent).toBe("the code");
});

test("one that takes the keyboard holds it while it loads", async () => {
  const { editor, come } = late();
  const { container } = render(
    <>
      <input />
      <Late part={editor} takesFocus>
        {(code) => <p>{code.label}</p>}
      </Late>
    </>,
  );
  expect(document.activeElement?.textContent).toBe("Loading…");
  await come();
  expect(container.textContent).toBe("the code");
});

test("one that does not leaves the focus where it is", () => {
  const { editor } = late();
  const input = document.body.appendChild(document.createElement("input"));
  input.focus();
  render(<Late part={editor}>{(code) => <p>{code.label}</p>}</Late>);
  expect(document.activeElement).toBe(input);
  input.remove();
});

test("one that cannot be loaded says so, and “Try again” loads it", async () => {
  const { editor, come, fail } = late();
  const onRetried = mock(() => {});
  render(
    <Late part={editor} onRetried={onRetried}>
      {(code) => <p>{code.label}</p>}
    </Late>,
  );
  await fail();
  expect(screen.getByRole("alert").textContent).toBe("Hive could not load the editor.Try again");
  const button = screen.getByRole("button", { name: "Try again" });
  button.focus();
  fireEvent.click(button);
  await fail();
  // The same button, with the focus still, and other words, so a screen reader says them.
  expect(document.activeElement).toBe(button);
  expect(screen.getByRole("alert").textContent).toBe(
    "Hive still could not load the editor (tried 2 times). Opening Hive again may help.Try again",
  );
  expect(onRetried).not.toHaveBeenCalled();
  fireEvent.click(button);
  await come();
  expect(screen.getByText("the code")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(onRetried).toHaveBeenCalledTimes(1);
});

test("one that failed in the background is tried again as it is needed, and moves no focus", async () => {
  const { editor, come, fail } = late();
  // Twice: its button was not pressed, so the first message is still "could not".
  for (let i = 0; i < 2; i++) {
    void editor.load();
    await fail();
  }
  const onRetried = mock(() => {});
  const { container } = render(
    <Late part={editor} onRetried={onRetried}>
      {(code) => <p>{code.label}</p>}
    </Late>,
  );
  expect(screen.getByRole("alert").textContent).toStartWith("Hive could not load the editor.");
  await come();
  expect(container.textContent).toBe("the code");
  expect(onRetried).not.toHaveBeenCalled();
});

test("Markdown shows once its code came", () => {
  const { container, rerender } = render(<Markdown text="**bold**" />);
  expect(container.querySelector("strong")?.textContent).toBe("bold");
  const none = { code: null, failed: false };
  spyOn(markdownPart, "state").mockReturnValue(none);
  rerender(<Markdown text="*other*" />);
  expect(container.textContent).toBe("Loading…");
});
