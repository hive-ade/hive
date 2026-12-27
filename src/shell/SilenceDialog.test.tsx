import { afterEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { App } from "../App";
import type { ServiceMessage, Silence, Space } from "../protocol";
import { apply } from "../reduce";
import { initialState, openModal, useHive } from "../store";
import { transport } from "../transport";

// 36.15: a space silenced from the switcher's list, for how long and what still alerts.

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const NO_ENV = { git_name: null, git_email: null, gh_account: null, claude_account: null };
const home: Space = { id: "default", name: "Home", projects: [], env: NO_ENV };

function show() {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "spaces", spaces: [home], current: "default" });
  });
}
const silences = (spaces: Record<string, Silence>, host?: string) =>
  act(() => apply({ type: "silences", spaces, ...(host ? { host } : {}) } as ServiceMessage));

const ON: Silence = { until_ms: null, except_actions: true };
const picker = () => screen.getByRole("combobox", { name: "Space" });
const pick = (name: string) => {
  fireEvent.mouseDown(picker());
  fireEvent.click(screen.getByRole("option", { name }));
};
const dialog = () => screen.queryByRole("dialog", { name: "Silence Home" });
const except = () =>
  screen.getByRole("checkbox", {
    name: "Still alert for permissions and errors",
  }) as HTMLInputElement;

test("the current space is silenced for an hour, what asks for an action let through", () => {
  const ask = spyOn(transport, "silenceSpace").mockResolvedValue();
  show();
  pick("Silence this space…");
  expect(dialog()).not.toBeNull();
  expect(except().checked).toBe(true);
  const before = Date.now();
  fireEvent.click(screen.getByRole("button", { name: "Silence" }));
  const [id, silence] = ask.mock.calls[0] ?? [];
  expect([id, silence?.except_actions]).toEqual(["default", true]);
  expect(silence?.until_ms).toBeGreaterThanOrEqual(before + 3_600_000);
  // Open until the service answers it: not at another change, before or after it was asked.
  silences({ work: { until_ms: null, except_actions: true } });
  silences({ default: { until_ms: null, except_actions: true } });
  expect(dialog()).not.toBeNull();
  // Refused, it says why.
  act(() => apply({ type: "space_failed", message: "That space is no longer there" }));
  expect(screen.getByRole("alert").textContent).toBe("That space is no longer there");
  silences({ default: silence as Silence });
  expect(dialog()).toBeNull();
  expect(useHive.getState().spaceError).toBeNull();
  ask.mockRestore();
});

test("silenced until turned on again, nothing let through; then turned on from the list", () => {
  const ask = spyOn(transport, "silenceSpace").mockResolvedValue();
  show();
  pick("Silence this space…");
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Silence it" }));
  fireEvent.click(screen.getByRole("option", { name: "Until turned on again" }));
  fireEvent.click(except());
  fireEvent.click(screen.getByRole("button", { name: "Silence" }));
  const silence = { until_ms: null, except_actions: false };
  expect(ask).toHaveBeenLastCalledWith("default", silence);
  silences({ default: silence });
  // The trigger says it, whole for a screen reader.
  const said = document.getElementById(picker().getAttribute("aria-describedby") as string);
  expect(said?.textContent).toBe("Silenced until turned on again");
  expect(picker().querySelector(".space-silenced svg")).not.toBeNull();
  // Changed: what it lets through is as it was.
  pick("Change silence…");
  expect(except().checked).toBe(false);
  act(() => useHive.setState({ modal: null }));
  pick("Turn alerts on again");
  expect(ask).toHaveBeenLastCalledWith("default", null);
  silences({});
  expect(picker().getAttribute("aria-describedby")).toBeNull();
  fireEvent.mouseDown(picker());
  expect(screen.queryByRole("option", { name: "Turn alerts on again" })).toBeNull();
  ask.mockRestore();
});

test("the list says which spaces are silenced and until when, another host's too", () => {
  show();
  act(() => {
    apply({ type: "host_link", host: "gpu", state: "connected" } as ServiceMessage);
    apply({ type: "spaces", spaces: [home], current: "default", host: "gpu" } as ServiceMessage);
  });
  const at = new Date();
  at.setHours(23, 59, 0, 0);
  silences({ default: { until_ms: at.getTime(), except_actions: true } }, "gpu");
  expect(picker().querySelector(".space-silenced")).toBeNull();
  fireEvent.mouseDown(picker());
  expect(screen.getByRole("option", { name: "Home" })).toBeDefined();
  const row = screen.getByRole("option", { name: "Home · gpu silenced until 23:59" });
  expect(row.querySelector(".space-silenced")?.textContent).toBe(" silenced until 23:59");
});

test("a joined Hive's spaces are its owner's to silence; without a space there is no dialog", () => {
  show();
  act(() =>
    apply({ type: "host_link", host: "ana", owner: "ana", state: "connected" } as ServiceMessage),
  );
  act(() => {
    apply({ type: "spaces", spaces: [home], current: "default", host: "ana" } as ServiceMessage);
    useHive.setState({ host: "ana", spaces: [home], currentSpace: "default" });
  });
  fireEvent.mouseDown(picker());
  expect(screen.queryByRole("option", { name: "Silence this space…" })).toBeNull();
  act(() => {
    useHive.setState({ spaces: null, currentSpace: null });
    openModal("silence-space");
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("changing only what still alerts keeps the time the silence ends at", () => {
  const ask = spyOn(transport, "silenceSpace").mockResolvedValue();
  show();
  const at = new Date();
  at.setHours(23, 59, 0, 0);
  const until_ms = at.getTime();
  silences({ default: { until_ms, except_actions: true } });
  pick("Change silence…");
  const how = () => screen.getByRole("combobox", { name: "Silence it" }).textContent;
  expect(how()).toBe("As it is (until 23:59)");
  fireEvent.click(except());
  fireEvent.click(screen.getByRole("button", { name: "Silence" }));
  expect(ask).toHaveBeenLastCalledWith("default", { until_ms, except_actions: false });
  // One with no end starts as that.
  const on = { until_ms: null, except_actions: false };
  act(() => useHive.setState({ modal: null }));
  silences({ default: on });
  pick("Change silence…");
  expect(how()).toBe("Until turned on again");
  fireEvent.click(except());
  fireEvent.click(screen.getByRole("button", { name: "Silence" }));
  expect(ask).toHaveBeenLastCalledWith("default", { until_ms: null, except_actions: true });
  ask.mockRestore();
});

test("another change leaves the dialog open, nothing asked yet", () => {
  show();
  pick("Silence this space…");
  silences({});
  silences({ work: { until_ms: null, except_actions: true } });
  expect(dialog()).not.toBeNull();
  // Closed and opened again, the answer to what was asked before closes nothing.
  act(() => useHive.setState({ silencing: { id: "default", silence: { ...ON } } }));
  act(() => openModal("silence-space"));
  silences({ default: { ...ON } });
  expect(dialog()).not.toBeNull();
});

test("it silences the space it opened on, whichever is current since", () => {
  const ask = spyOn(transport, "silenceSpace").mockResolvedValue();
  show();
  pick("Silence this space…");
  const work: Space = { ...home, id: "w", name: "Work" };
  act(() => apply({ type: "spaces", spaces: [home, work], current: "w" }));
  expect(dialog()).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Silence" }));
  expect(ask.mock.calls[0]?.[0]).toBe("default");
  ask.mockRestore();
});
