import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { CodeState } from "../protocol";
import { apply } from "../reduce";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { CodeStatusLine, statusText } from "./CodeStatus";

afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

const worktree = "/r";
const status = (state: CodeState, message: string | null = null, progress: string | null = null) =>
  ({ worktree, project: "/p", path: null, language: "rust", state, message, progress }) as const;

/** The service answers the file's `code_open`, then `state`. */
function shown(state: CodeState, message: string | null = null) {
  act(() => {
    apply({ type: "code_status", ...status("starting"), path: "a.rs" });
    apply({ type: "code_status", ...status(state, message) });
  });
}

test("the line's text says the state, or nothing when there is nothing to say", () => {
  expect(statusText(status("ready"))).toBeNull();
  expect(statusText(status("unsupported"))).toBeNull();
  expect(statusText(status("ask"))).toContain("build tools");
  expect(statusText(status("not_trusted"))).toBe("Not allowed for this project.");
  expect(statusText(status("indexing", "Rust: indexing…", "4/9"))).toBe("Rust: indexing… 4/9");
  expect(statusText(status("indexing"))).toBeNull();
  expect(statusText(status("missing", "No Rust server"))).toBe("No Rust server");
});

test("nothing shows before the answer, for a file with no server, or once ready", () => {
  const { container } = render(<CodeStatusLine worktree={worktree} path="a.rs" />);
  expect(container.textContent).toBe("");
  act(() => {
    apply({ type: "code_status", ...status("unsupported"), language: null, path: "a.rs" });
  });
  expect(container.textContent).toBe("");
  shown("ready");
  expect(container.textContent).toBe("");
  shown("missing", "No Rust server: rust-analyzer not found on PATH");
  expect(screen.getByRole("status").textContent).toContain("rust-analyzer not found");
  expect(screen.queryByRole("button")).toBeNull();
});

test("the trust question allows the project or not, and Allow again later", () => {
  const trust = spyOn(transport, "trustProject").mockImplementation(async () => {});
  render(<CodeStatusLine worktree={worktree} path="a.rs" />);
  shown("ask");
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  fireEvent.click(screen.getByRole("button", { name: "Allow" }));
  shown("not_trusted");
  expect(screen.queryByRole("button", { name: "Not now" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Allow" }));
  expect(trust.mock.calls).toEqual([
    ["/p", false],
    ["/p", true],
    ["/p", true],
  ]);
});

test("a stopped server restarts, and its log shows until closed", () => {
  const restart = spyOn(transport, "restartCodeServer").mockImplementation(async () => {});
  const getLog = spyOn(transport, "getCodeLog").mockImplementation(async () => {});
  render(<CodeStatusLine worktree={worktree} path="a.rs" />);
  shown("crashed", "Rust server crashed");
  fireEvent.click(screen.getByRole("button", { name: "Restart" }));
  fireEvent.click(screen.getByRole("button", { name: "Show log" }));
  expect(restart.mock.calls).toEqual([[worktree, "rust"]]);
  expect(getLog.mock.calls).toEqual([[worktree, "rust"]]);
  // Another server's log is not this one's.
  act(() => apply({ type: "code_log", worktree, language: "python", text: "x" }));
  expect(screen.queryByText("Server log")).toBeNull();
  act(() => apply({ type: "code_log", worktree, language: "rust", text: "" }));
  expect(screen.getByText("The server wrote nothing.")).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(useHive.getState().codeLog).toBeNull();
  shown("stopped", "Rust server stopped: used 3.1 GiB");
  act(() => apply({ type: "code_log", worktree, language: "rust", text: "panic" }));
  expect(screen.getByText("panic")).toBeDefined();
  fireEvent.click(screen.getByTitle("Close (Esc)"));
  expect(useHive.getState().codeLog).toBeNull();
});
