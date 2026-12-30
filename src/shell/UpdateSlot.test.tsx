import { afterEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { notice, noticeKind } from "../../test/notice";
import { LINK_DOWN, unsent } from "../../test/unsent";
import { App } from "../App";
import { runMenuItem } from "../menu";
import { promptTyped } from "../prompts";
import type { ServiceMessage } from "../protocol";
import { apply } from "../reduce";
import { initialState, setEdit, setOpenFile, useHive } from "../store";
import { transport } from "../transport";
import { agentStatus } from "../transport/mock";
import { startEdit, toText } from "../viewer/buffer";

// 33.17: the title bar's update slot, from the download to the restart (T3's UI half).

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

/** The slot's text, or null when it shows nothing. */
const slot = () => document.querySelector(".update-status, .update-button")?.textContent ?? null;
const slotButton = () => document.querySelector<HTMLButtonElement>(".update-button");

function shown(...messages: ServiceMessage[]) {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    for (const m of messages) apply(m);
  });
}

const waiting = (agents: number, seconds: number | null, unsaved = 0): ServiceMessage => ({
  type: "update_waiting",
  version: "0.2.0",
  agents,
  unsaved,
  seconds,
});

test("the download shows its progress, then the button; a download that ends empties it", () => {
  shown({ type: "update_downloading", version: "0.2.0", percent: null });
  expect(slot()).toBe("Downloading v0.2.0…");
  act(() => apply({ type: "update_downloading", version: "0.2.0", percent: 42 }));
  expect(slot()).toBe("Downloading v0.2.0… 42%");
  // Text, not a button: nothing to click while it downloads.
  expect(slotButton()).toBeNull();
  act(() => apply({ type: "update_ready", version: "0.2.0" }));
  expect(slot()).toBe("Restart to update to v0.2.0");
  act(() => apply({ type: "update_cleared" }));
  expect(slot()).toBeNull();
});

test("a check from the menu says so until it answers", async () => {
  shown();
  const check = spyOn(transport, "checkUpdate").mockResolvedValue();
  act(() => runMenuItem("check-updates"));
  expect(check).toHaveBeenCalledWith(true);
  expect(slot()).toBe("Checking for updates…");
  act(() => apply({ type: "update_checked", error: null }));
  expect(slot()).toBeNull();
  expect(notice()).toBe("Hive is up to date");
  // A download answers it too.
  act(() => runMenuItem("check-updates"));
  act(() => apply({ type: "update_downloading", version: "0.2.0", percent: 0 }));
  expect(useHive.getState().updateChecking).toBe(false);
  act(() => apply({ type: "update_cleared" }));
  act(() => runMenuItem("check-updates"));
  act(() => apply({ type: "update_ready", version: "0.2.0" }));
  expect(useHive.getState().updateChecking).toBe(false);
  check.mockRestore();
  // Not sent: a toast says why, and nothing is checking.
  const restore = unsent("checkUpdate");
  act(() => runMenuItem("check-updates"));
  await waitFor(() => expect(useHive.getState().updateChecking).toBe(false));
  restore();
  expect(notice()).toBe(LINK_DOWN);
});

test("with agents mid-turn, the question's first answer waits for them", () => {
  const install = spyOn(transport, "installUpdate").mockResolvedValue();
  shown(
    { type: "agent_detected", channel: 1, id: "a", project: null, worktree: null, cwd: null },
    { type: "agent_state", id: "a", ...agentStatus("working"), subagents: [] },
    { type: "update_ready", version: "0.2.0" },
  );
  fireEvent.click(slotButton() as HTMLButtonElement);
  const dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(dialog.textContent).toContain(
    "Update when they finish: Hive restarts by itself once no agent is in the middle of a turn, after a 10-second countdown you can stop.",
  );
  const buttons = [...dialog.querySelectorAll("footer button")].map((b) => b.textContent);
  expect(buttons).toEqual(["Cancel", "Update now", "Update when they finish"]);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  fireEvent.click(screen.getByRole("button", { name: "Update when they finish" }));
  expect(install).toHaveBeenCalledWith(true);
  expect(screen.queryByRole("dialog")).toBeNull();
  // The app side says what it waits for.
  act(() => apply(waiting(1, null)));
  expect(slot()).toBe("Updating when 1 agent finishes");
  act(() => apply(waiting(3, null)));
  expect(slot()).toBe("Updating when 3 agents finish");
  install.mockRestore();
});

test("a click on the waiting slot updates now, or not yet", () => {
  const install = spyOn(transport, "installUpdate").mockResolvedValue();
  const cancel = spyOn(transport, "cancelUpdate").mockResolvedValue();
  shown(waiting(2, null));
  fireEvent.click(slotButton() as HTMLButtonElement);
  let dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(dialog.textContent).toContain(
    "Hive restarts to update to v0.2.0 once 2 agents finish their turn. Updating now ends every terminal and the agents in them.",
  );
  // Opens on "Close", which only closes: Enter neither restarts Hive nor calls the update off.
  expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Close" }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useHive.getState().update?.phase).toBe("waiting");
  fireEvent.click(slotButton() as HTMLButtonElement);
  fireEvent.click(screen.getByRole("button", { name: "Don't update yet" }));
  expect(cancel).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("dialog")).toBeNull();
  act(() => apply({ type: "update_ready", version: "0.2.0" }));
  expect(slot()).toBe("Restart to update to v0.2.0");

  act(() => apply(waiting(1, null)));
  fireEvent.click(slotButton() as HTMLButtonElement);
  dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(dialog.textContent).toContain("once 1 agent finishes its turn.");
  fireEvent.click(screen.getByRole("button", { name: "Update now" }));
  expect(install).toHaveBeenCalledWith();
  expect(slot()).toBe("Restarting…");
  expect(slotButton()?.disabled).toBe(true);
  install.mockRestore();
  cancel.mockRestore();
});

test("the countdown shows in the slot and a notice whose Not now stops it", () => {
  const cancel = spyOn(transport, "cancelUpdate").mockResolvedValue();
  shown(waiting(0, 10));
  expect(slot()).toBe("Restarting to update in 10 s");
  const toast = document.querySelector('.toast[data-kind="update"]');
  const shownText = () => toast?.querySelector(".toast-text");
  const readText = () => toast?.querySelector(".sr-only")?.textContent;
  expect(shownText()?.textContent).toBe("Restarting to update to v0.2.0 in 10 s");
  // A screen reader reads it once, as it starts: the seconds shown are hidden from it.
  expect(shownText()?.getAttribute("aria-hidden")).toBe("true");
  expect(readText()).toBe("Restarting to update to v0.2.0 in 10 seconds");
  expect(toast?.closest('[aria-live="polite"]')).not.toBeNull();
  act(() => apply(waiting(0, 9)));
  expect(slot()).toBe("Restarting to update in 9 s");
  expect(shownText()?.textContent).toBe("Restarting to update to v0.2.0 in 9 s");
  expect(readText()).toBe("Restarting to update to v0.2.0 in 10 seconds");
  // The notice takes no focus.
  expect(document.activeElement).toBe(document.body);
  // Another dialog stays open; the waiting one would close.
  act(() => useHive.setState({ modal: "settings" }));
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  expect(cancel).toHaveBeenCalledTimes(1);
  expect(useHive.getState().modal).toBe("settings");
  act(() => useHive.setState({ modal: null }));
  // The slot's dialog says when.
  fireEvent.click(slotButton() as HTMLButtonElement);
  const dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(dialog.textContent).toContain("Hive restarts to update to v0.2.0 in 9 s.");
  // The countdown over: restarting, which the notice says (and a screen reader reads).
  act(() => apply(waiting(0, 0)));
  expect(slot()).toBe("Restarting…");
  const restarting = document.querySelector('.toast[data-kind="update"]');
  expect(restarting?.textContent).toBe("Restarting to update to v0.2.0…");
  expect(restarting?.querySelector("[aria-hidden]")).toBeNull();
  expect(dialog.textContent).toContain("Hive restarts to update to v0.2.0 when you choose.");
  cancel.mockRestore();
});

test("a failure brings the button back; a wait or a stop that cannot be sent says why", async () => {
  shown(waiting(1, null));
  act(() => apply({ type: "update_failed", error: "signature mismatch" }));
  expect(slot()).toBe("Restart to update to v0.2.0");
  expect(notice()).toBe("Update failed: signature mismatch");
  let restore = unsent("installUpdate");
  act(() =>
    apply({
      type: "agent_detected",
      channel: 1,
      id: "a",
      project: null,
      worktree: null,
      cwd: null,
    }),
  );
  act(() => apply({ type: "agent_state", id: "a", ...agentStatus("working"), subagents: [] }));
  fireEvent.click(slotButton() as HTMLButtonElement);
  fireEvent.click(screen.getByRole("button", { name: "Update when they finish" }));
  await waitFor(() => expect(notice()).toBe(LINK_DOWN));
  restore();
  expect(slot()).toBe("Restart to update to v0.2.0");
  act(() => useHive.setState({ notices: [] }));
  restore = unsent("cancelUpdate");
  act(() => apply(waiting(0, 5)));
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  await waitFor(() => expect(notice()).toBe(LINK_DOWN));
  restore();
});

test("the app side's word that it restarted on an update is one notice", () => {
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.2.0", distro: null }));
  expect(notice()).toBeNull();
  act(() => apply({ type: "update_installed", version: "0.2.0" }));
  expect(notice()).toBe("Hive updated to v0.2.0");
  expect(noticeKind()).toBe("info");
});

test("a countdown seen first part way says the seconds it starts from", () => {
  shown(waiting(0, 4));
  const toast = document.querySelector('.toast[data-kind="update"]');
  expect(toast?.querySelector(".sr-only")?.textContent).toBe(
    "Restarting to update to v0.2.0 in 4 seconds",
  );
});

test("a wait for a prompt typed in says so, and its dialog names it (38.11)", () => {
  shown(waiting(0, null, 1));
  act(() => {
    apply({ type: "prompt_opened", channel: 7, prompt: "1", content: "" });
    promptTyped({ prompt: "1", host: null }, toText("typed"));
  });
  expect(slot()).toBe("Updating when 1 prompt is closed");
  fireEvent.click(slotButton() as HTMLButtonElement);
  const dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  const list = screen.getByRole("list", { name: "Prompts you typed in" });
  expect(list.textContent).toBe("Prompt to Terminal");
  act(() => {
    apply({ type: "prompt_opened", channel: 7, prompt: "2", content: "" });
    promptTyped({ prompt: "2", host: null }, toText("typed"));
    apply(waiting(1, null, 3));
  });
  expect(dialog.textContent).toContain(
    "once 1 agent finishes its turn and 1 file is saved and 2 prompts are closed.",
  );
});

test("a wait for unsaved edits says so, and its dialog names the files (33.18)", () => {
  shown(waiting(0, null, 2));
  expect(slot()).toBe("Updating when 2 files are saved");
  act(() => apply(waiting(1, null, 1)));
  expect(slot()).toBe("Updating when 1 agent finishes and 1 file is saved");
  act(() => {
    const file = {
      worktree: "/r",
      path: "notes.md",
      content: "on disk\n",
      base: null,
      version: "v1",
      binary: false,
      too_large: false,
      error: null,
      media: null,
    };
    setOpenFile(file, true);
    apply({ type: "file", ...file });
    const edit = startEdit(file);
    if (edit) setEdit({ ...edit, doc: toText("edited\n") });
  });
  fireEvent.click(slotButton() as HTMLButtonElement);
  const dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  expect(dialog.textContent).toContain(
    "Hive restarts to update to v0.2.0 once 1 agent finishes its turn and 1 file is saved.",
  );
  const list = screen.getByRole("list", { name: "Files with unsaved changes" });
  expect(list.textContent).toBe("notes.md");
  act(() => apply(waiting(2, null, 3)));
  expect(dialog.textContent).toContain("once 2 agents finish their turn and 3 files are saved.");
});
