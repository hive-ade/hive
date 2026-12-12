import { afterEach, expect, mock, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { initialState, openModal, useHive } from "../store";
import { CANCEL, Dialog, showModal } from "./Dialog";

// R32.4.2: one dialog shell. It opens as a native modal, focuses what it is told (Cancel for a
// destructive one, again after a refusal), keeps Esc from closing while busy, and closes
// through its header's button, its Cancel and Esc alike.

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const dialog = () => screen.getByRole("dialog") as HTMLDialogElement;
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const esc = () => {
  const event = new Event("cancel", { cancelable: true });
  fireEvent(dialog(), event);
  return event;
};

test("showModal opens a dialog once and focuses the selector, or leaves the focus as is", () => {
  const node = document.createElement("dialog");
  node.innerHTML = "<input name=a><button>b</button>";
  document.body.append(node);
  showModal("button")(node);
  expect(node.open).toBe(true);
  expect(document.activeElement).toBe(node.querySelector("button"));
  // Already open: neither opened again nor refocused.
  node.querySelector("input")?.focus();
  showModal("button")(node);
  expect(document.activeElement).toBe(node.querySelector("input"));
  node.close();
  (document.activeElement as HTMLElement | null)?.blur();
  showModal()(node);
  expect(node.open).toBe(true);
  expect(document.activeElement).not.toBe(node.querySelector("button"));
  // React's detach call: nothing to open.
  showModal("button")(null);
  node.remove();
});

test("a dialog is a modal labelled by its header, with the body and footer inside its form", () => {
  const submit = mock(() => {});
  render(
    <Dialog className="extra" onSubmit={submit} focus="input">
      <Dialog.Header>Rename</Dialog.Header>
      <Dialog.Body className="wide">
        <input name="name" />
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="submit" className="primary">
          Rename
        </button>
      </Dialog.Footer>
    </Dialog>,
  );
  const d = dialog();
  expect(d.open).toBe(true);
  expect(d.className).toBe("dialog extra");
  expect(screen.getByRole("dialog", { name: "Rename" })).toBe(d);
  expect(document.activeElement).toBe(d.querySelector("input"));
  const form = d.querySelector(":scope > form");
  expect([...(form?.children ?? [])].map((c) => c.tagName)).toEqual(["HEADER", "DIV", "FOOTER"]);
  expect(d.querySelector(".dialog-body")?.className).toBe("dialog-body wide");
  expect(button("Cancel").className).toBe("secondary");
  expect(button("Cancel").matches(CANCEL)).toBe(true);
  expect(button("Cancel").type).toBe("button");
  // The page never submits: false is a default prevented.
  expect(fireEvent.submit(form as HTMLFormElement)).toBe(false);
  expect(submit).toHaveBeenCalledTimes(1);
});

test("without onSubmit there is no form: header, body and footer are the dialog's own", () => {
  render(
    <Dialog>
      <Dialog.Header>Log</Dialog.Header>
      <Dialog.Body>text</Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
    </Dialog>,
  );
  expect(dialog().className).toBe("dialog");
  expect([...dialog().children].map((c) => c.tagName)).toEqual(["HEADER", "DIV", "FOOTER"]);
  expect(dialog().querySelector(".dialog-body")?.className).toBe("dialog-body");
  expect(button("Close").matches(CANCEL)).toBe(true);
});

test("the header's button, Cancel and Esc each close it, through openModal(null) by default", () => {
  const shown = () => (
    <Dialog>
      <Dialog.Header>Push</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
      </Dialog.Footer>
    </Dialog>
  );
  for (const close of [
    () => fireEvent.click(screen.getByTitle("Close (Esc)")),
    () => fireEvent.click(button("Cancel")),
    () => {
      expect(esc().defaultPrevented).toBe(false);
      fireEvent(dialog(), new Event("close"));
    },
  ]) {
    act(() => openModal("push"));
    render(shown());
    close();
    expect(useHive.getState().modal).toBeNull();
    cleanup();
  }
});

test("its own onClose replaces openModal(null)", () => {
  const onClose = mock(() => {});
  act(() => openModal("push"));
  render(
    <Dialog onClose={onClose}>
      <Dialog.Header>Push</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
      </Dialog.Footer>
    </Dialog>,
  );
  fireEvent.click(screen.getByTitle("Close (Esc)"));
  fireEvent.click(button("Cancel"));
  fireEvent(dialog(), new Event("close"));
  expect(onClose).toHaveBeenCalledTimes(3);
  expect(useHive.getState().modal).toBe("push");
});

/** A dialog whose Go button sets it busy. */
function Busy() {
  const [busy, setBusy] = useState(false);
  return (
    <Dialog busy={busy}>
      <Dialog.Header>Uninstall</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="button" onClick={() => setBusy(true)}>
          Go
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

test("busy: Esc does not close it, its header has no close button and Cancel is off", () => {
  render(<Busy />);
  expect(screen.getByTitle("Close (Esc)")).toBeDefined();
  expect(button("Cancel").disabled).toBe(false);
  fireEvent.click(button("Go"));
  expect(esc().defaultPrevented).toBe(true);
  expect(screen.queryByTitle("Close (Esc)")).toBeNull();
  expect(button("Cancel").disabled).toBe(true);
});

/** A destructive dialog whose button gets refused. */
function Delete() {
  const [refusal, setRefusal] = useState<string | null>(null);
  return (
    <Dialog destructive refusal={refusal}>
      <Dialog.Header>Delete</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="button" className="primary danger" onClick={() => setRefusal("busy")}>
          {refusal ? "Delete anyway" : "Delete"}
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

test("a destructive dialog opens on Cancel, and goes back to it on a refusal", () => {
  render(<Delete />);
  expect(document.activeElement).toBe(button("Cancel"));
  button("Delete").focus();
  fireEvent.click(button("Delete"));
  expect(document.activeElement).toBe(button("Cancel"));
  // A later render with the same refusal leaves the focus where the user put it.
  button("Delete anyway").focus();
  fireEvent.click(button("Delete anyway"));
  expect(document.activeElement).toBe(button("Delete anyway"));
});

test("a destructive dialog with no Cancel (its last step) focuses nothing of its own", () => {
  render(
    <Dialog destructive>
      <Dialog.Header>Done</Dialog.Header>
      <Dialog.Footer>
        <button type="button">Quit</button>
      </Dialog.Footer>
    </Dialog>,
  );
  expect(dialog().open).toBe(true);
  expect(document.activeElement).not.toBe(button("Quit"));
});
