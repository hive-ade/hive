import { afterEach, expect, mock, spyOn, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { StrictMode, useState } from "react";
import { apply } from "../reduce";
import { initialState, openModal, showHost, useHive } from "../store";
import { keyText } from "../window";
import { CANCEL, Dialog, Fact, SUBMIT, showModal, useUnfolded, useWaiting } from "./Dialog";

// R32.4.2: one dialog shell. It opens as a native modal, focuses what it is told (Cancel for a
// destructive one, again after a refusal), keeps Esc from closing while busy, and closes
// through its Cancel and Esc alike, and as React takes it away.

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

test("Cancel and Esc each close it, through openModal(null) by default", () => {
  const shown = () => (
    <Dialog>
      <Dialog.Header>Push</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
      </Dialog.Footer>
    </Dialog>
  );
  for (const close of [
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
  fireEvent.click(button("Cancel"));
  fireEvent(dialog(), new Event("close"));
  expect(onClose).toHaveBeenCalledTimes(2);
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

test("busy: Esc does not close it, and Cancel, its only button that does, is off", () => {
  render(<Busy />);
  expect(document.querySelector("header button")).toBeNull();
  expect(button("Cancel").disabled).toBe(false);
  fireEvent.click(button("Go"));
  expect(esc().defaultPrevented).toBe(true);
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
        <button type="button" className="primary" onClick={() => setRefusal("busy")}>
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

// 36.1: closed by its submit, its Cancel or the service's answer, React takes the dialog out of
// the page: the focus goes back where it was, not to the page.
test("a dialog taken away gives the focus back to what had it, however it closes", () => {
  const shown = (open: boolean) => (
    <StrictMode>
      <button type="button">Opener</button>
      {open && (
        <Dialog focus="input">
          <Dialog.Header>Rename</Dialog.Header>
          <input aria-label="Name" />
        </Dialog>
      )}
    </StrictMode>
  );
  const { rerender } = render(shown(false));
  button("Opener").focus();
  rerender(shown(true));
  expect(document.activeElement).toBe(screen.getByLabelText("Name"));
  // The page's own close is no "close" of the user's: nothing asks to close what is open since.
  act(() => openModal("push"));
  rerender(shown(false));
  expect(document.activeElement).toBe(button("Opener"));
  expect(useHive.getState().modal).toBe("push");
});

test("one dialog in another's place gives the focus back to what opened the first", () => {
  const shown = (title: string | null) => (
    <>
      <button type="button">Opener</button>
      {title && (
        <Dialog key={title} focus="button">
          <Dialog.Header>{title}</Dialog.Header>
          <Dialog.Cancel />
        </Dialog>
      )}
    </>
  );
  const { rerender } = render(shown(null));
  button("Opener").focus();
  rerender(shown("Edit space"));
  rerender(shown("Switch gh's active account?"));
  rerender(shown("Edit space"));
  expect(dialog().contains(document.activeElement)).toBe(true);
  rerender(shown(null));
  expect(document.activeElement).toBe(button("Opener"));
});

test("the header says what it is about, the foot what will exist, and each button its key", () => {
  render(
    <Dialog onSubmit={() => {}}>
      <Dialog.Header subject="shop">New worktree</Dialog.Header>
      <Dialog.Footer
        line={
          <>
            <Fact name="folder">.claude/worktrees/fix-cart/</Fact>
            <Fact name="branch" note="(from main)">
              worktree-fix-cart
            </Fact>
          </>
        }
      >
        <Dialog.Cancel />
        <Dialog.Submit disabled>Create worktree</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>,
  );
  // The subject is not the dialog's name, nor a key its buttons'.
  expect(screen.getByRole("dialog", { name: "New worktree" })).toBeDefined();
  expect(dialog().querySelector("header")?.textContent).toBe("New worktreeshop");
  const line = dialog().querySelector("footer > .fact");
  expect(line?.textContent).toBe(
    "folder .claude/worktrees/fix-cart/branch worktree-fix-cart (from main)",
  );
  expect(line?.querySelectorAll("b")[1]?.title).toBe("worktree-fix-cart");
  expect(button("Cancel").querySelector(".key-cap")?.getAttribute("data-key")).toBe(keyText("Esc"));
  const submit = button("Create worktree");
  expect([submit.type, submit.disabled]).toEqual(["submit", true]);
  expect(submit.querySelector(".key-cap")?.getAttribute("data-key")).toBe(keyText("Enter"));
});

test("a dialog opened on Cancel names no key on its action: Enter there cancels", () => {
  render(
    <Dialog destructive onSubmit={() => {}}>
      <Dialog.Header>Delete worktree</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
        <Dialog.Submit>Delete</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>,
  );
  expect(button("Delete").querySelector(".key-cap")).toBeNull();
  expect(button("Cancel").querySelector(".key-cap")).not.toBeNull();
});

/** A dialog that waits for the service's answer before it can go on. */
function Asking({ ready, focus }: { ready: boolean; focus?: string }) {
  return (
    <Dialog onSubmit={() => {}} focus={focus}>
      <Dialog.Header>Push</Dialog.Header>
      <Dialog.Footer>
        <Dialog.Cancel />
        <Dialog.Submit disabled={!ready}>Push</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

test("one opened on its submit gets the focus there once it can be pressed (36.1)", () => {
  const { rerender } = render(<Asking ready={false} focus={SUBMIT} />);
  // The browser puts the focus on the first button that can have it.
  button("Cancel").focus();
  rerender(<Asking ready focus={SUBMIT} />);
  expect(document.activeElement).toBe(button("Push"));
  // Only then: moved back by the person, it stays when the request ran and was refused.
  button("Cancel").focus();
  rerender(<Asking ready={false} focus={SUBMIT} />);
  rerender(<Asking ready focus={SUBMIT} />);
  expect(document.activeElement).toBe(button("Cancel"));
  cleanup();
  // One opened elsewhere leaves the focus where the user has it.
  const other = render(<Asking ready={false} />);
  button("Cancel").focus();
  other.rerender(<Asking ready />);
  expect(document.activeElement).toBe(button("Cancel"));
});

/** A row that unfolds. */
function Row({ open }: { open: boolean }) {
  return <div ref={useUnfolded<HTMLDivElement>(open)}>row</div>;
}

test("a row is brought into view as it unfolds, and only then (38.24)", () => {
  const scrolled = spyOn(HTMLElement.prototype, "scrollIntoView").mockReturnValue();
  const { rerender } = render(<Row open={false} />);
  expect(scrolled).not.toHaveBeenCalled();
  rerender(<Row open />);
  expect(scrolled.mock.calls).toEqual([[{ block: "nearest" }]]);
  expect(scrolled.mock.contexts).toEqual([screen.getByText("row")]);
  // Drawn again (a new sample), or folded: the list stays where it was scrolled to.
  rerender(<Row open />);
  rerender(<Row open={false} />);
  expect(scrolled).toHaveBeenCalledTimes(1);
  // Unfolded again: again.
  rerender(<Row open />);
  expect(scrolled).toHaveBeenCalledTimes(2);
  scrolled.mockRestore();
});

test("a dialog closed gives the focus back, even to a button on again only right after (38.15)", async () => {
  const opener = document.createElement("button");
  const node = document.createElement("dialog");
  node.innerHTML = "<button>Push</button>";
  document.body.append(opener, node);
  const opened = () => {
    opener.disabled = false;
    opener.focus();
    return showModal("button")(node) as () => void;
  };
  // Off while the request runs, as Push… is: a browser gives it no focus then.
  const focus = opener.focus.bind(opener);
  opener.focus = () => {
    if (!opener.disabled) focus();
  };
  let close = opened();
  opener.disabled = true;
  close();
  (document.activeElement as HTMLElement).blur();
  opener.disabled = false;
  await Promise.resolve();
  expect(document.activeElement).toBe(opener);
  // What took the focus as the dialog closed keeps it.
  const other = document.createElement("input");
  document.body.append(other);
  close = opened();
  close();
  other.focus();
  await Promise.resolve();
  expect(document.activeElement).toBe(other);
  for (const el of [opener, node, other]) el.remove();
});

// 38.15: an archived or deleted worktree's row goes with its dialog.
test("the focus goes to the place shown when what opened the dialog is gone", async () => {
  const shown = (step: "before" | "open" | "gone" | "closed") => (
    <>
      <div className="tree-row">
        <button type="button" className="row-main" aria-current={step !== "before"}>
          main
        </button>
      </div>
      {step !== "gone" && <button type="button">Opener</button>}
      {step === "open" && (
        <Dialog>
          <Dialog.Header>Archive worktree</Dialog.Header>
          <Dialog.Cancel />
        </Dialog>
      )}
    </>
  );
  const { rerender } = render(shown("before"));
  button("Opener").focus();
  rerender(shown("open"));
  rerender(shown("gone"));
  await waitFor(() => expect(document.activeElement).toBe(button("main")));
  // What opened it is still there: it has the focus, not the place.
  rerender(shown("closed"));
  button("Opener").focus();
  rerender(shown("open"));
  rerender(shown("closed"));
  await Promise.resolve();
  expect(document.activeElement).toBe(button("Opener"));
  // Pressed with the pointer in WebKit, which gives a button no focus (38.16): it gets it, closed
  // by the user (Esc) or not.
  for (const byUser of [false, true]) {
    button("Opener").blur();
    fireEvent.pointerDown(button("Opener"));
    rerender(shown("open"));
    if (byUser) {
      dialog().close();
      expect(document.activeElement).toBe(document.body);
    }
    rerender(shown("closed"));
    await Promise.resolve();
    expect(document.activeElement).toBe(button("Opener"));
  }
  // Nothing had it: nothing gets it.
  fireEvent.keyDown(button("Opener"), { key: "n" });
  button("Opener").blur();
  rerender(shown("open"));
  rerender(shown("gone"));
  await Promise.resolve();
  expect(document.activeElement).toBe(document.body);
});

// 38.15: the ways a request ends without its answer, on a remote host.
test("a dialog stops waiting when the role is refused its request or the host's link ends", () => {
  const link = (state: "connected" | "reconnecting") =>
    apply(
      state === "connected"
        ? { type: "host_link", host: "box", state }
        : { type: "host_link", host: "box", state, reason: "gone", retry_secs: 1 },
    );
  apply({ type: "welcome", version: "0.1.0", distro: null });
  link("connected");
  showHost("box");
  const send = mock(() => Promise.resolve());
  const { result, unmount } = renderHook(() => useWaiting((s) => s.addProjectError));
  const state = () => [result.current.waiting, result.current.lost];
  const wait = () => act(() => result.current.wait("add_project", send));
  wait();
  wait();
  expect(send).toHaveBeenCalledTimes(1);
  // Another request refused, or this one by another service, is no answer to it.
  act(() => apply({ type: "not_allowed", request: "list_dirs", host: "box" }));
  act(() => apply({ type: "not_allowed", request: "add_project" }));
  act(() => apply({ type: "host_link", host: "other", state: "connecting" }));
  expect(state()).toEqual([true, false]);
  act(() => apply({ type: "not_allowed", request: "add_project", host: "box" }));
  expect(state()).toEqual([false, false]);
  // Asked again, an old refusal is not this one's; the link's end leaves the answer unknown.
  wait();
  expect(state()).toEqual([true, false]);
  act(() => {
    link("reconnecting");
    link("connected");
  });
  expect(state()).toEqual([false, true]);
  wait();
  expect(state()).toEqual([true, false]);
  unmount();
  link("reconnecting");
});

test("a dialog whose request cannot be sent waits for nothing", async () => {
  const { result } = renderHook(() => useWaiting((s) => s.addProjectError));
  act(() => result.current.wait("add_project", () => Promise.reject("no link")));
  expect(result.current.waiting).toBe(true);
  await waitFor(() => expect(result.current.waiting).toBe(false));
  expect(result.current.lost).toBe(false);
});
