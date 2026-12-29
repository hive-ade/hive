import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { CodeProject } from "../protocol";
import { apply } from "../reduce";
import { DEFAULT_SETTINGS, initialState, useHive } from "../store";
import { transport } from "../transport";
import { answersText, CodeProjects } from "./CodeProjects";

afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

type Told = boolean | "before" | "limited" | null;

const told = (told: Told) => ({
  allowed: typeof told === "string" ? null : told,
  before: told === "before",
  limited: told === "limited",
});

const project = (rust: Told, go: Told, refused = false): CodeProject => ({
  id: "/p/shop",
  name: "shop",
  refused,
  languages: [
    { language: "rust", name: "Rust", ...told(rust) },
    { language: "go", name: "Go", ...told(go) },
  ],
});

test("a project's answers in a few words", () => {
  expect(answersText(project(null, null))).toBe("Not asked yet");
  expect(answersText(project(true, null))).toBe("Allowed: Rust");
  expect(answersText(project(true, true))).toBe("Allowed: Rust, Go");
  expect(answersText(project(false, true))).toBe("Allowed: Go · Not allowed: Rust");
  expect(answersText(project("before", "before"))).toBe(
    "Allowed for a server of your own: Rust, Go",
  );
  expect(answersText(project("limited", null))).toBe("Limited to the project: Rust");
  expect(answersText(project(false, false, true))).toBe("No language allowed");
});

test("each project's languages are allowed or not, one never asked about too", () => {
  const list = spyOn(transport, "listCodeLanguages").mockImplementation(async () => {});
  const trust = spyOn(transport, "trustProject").mockImplementation(async () => {});
  render(<CodeProjects />);
  expect(screen.getByText("Loading projects…")).toBeTruthy();
  expect(list).toHaveBeenCalledTimes(1);
  const tell = (...projects: CodeProject[]) =>
    act(() => apply({ type: "code_languages", available: [], projects }));
  tell();
  expect(screen.getByText("No projects yet.")).toBeTruthy();
  tell(project(null, false));
  const button = (name: string) => screen.getByRole("button", { name });
  const states = () =>
    [...document.querySelectorAll(".code-answer .code-project-state")].map((e) => e.textContent);
  expect(screen.getByText("Not allowed: Go")).toBeTruthy();
  expect(states()).toEqual(["Not asked yet", "Not allowed"]);
  fireEvent.click(button("Allow Rust in shop"));
  fireEvent.click(button("Don't allow Rust in shop"));
  fireEvent.click(button("Allow Go in shop"));
  // The answer it has: nothing to send, and the button still takes the focus.
  expect(button("Don't allow Go in shop").getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(button("Don't allow Go in shop"));
  fireEvent.click(button("Don't allow any in shop"));
  // The old answer for the whole project is no answer of the language's: Allow is there to press.
  tell(project("before", null));
  expect(states()).toEqual(["Allowed for a server of your own", "Not asked yet"]);
  expect(button("Allow Rust in shop").getAttribute("aria-disabled")).toBe("false");
  fireEvent.click(button("Allow Rust in shop"));
  tell(project(false, false, true));
  expect(states()).toEqual(["Not allowed", "Not allowed"]);
  fireEvent.click(button("Ask for each language in shop"));
  expect(trust.mock.calls).toEqual([
    ["/p/shop", "rust", true, null],
    ["/p/shop", "rust", false, null],
    ["/p/shop", "go", true, null],
    ["/p/shop", null, false, null],
    ["/p/shop", "rust", true, null],
    ["/p/shop", null, true, null],
  ]);
  // Asked for again once the settings changed, the editor's answer too.
  act(() => useHive.setState({ settings: { ...DEFAULT_SETTINGS, projects: {} } }));
  expect(list).toHaveBeenCalledTimes(2);
  expect(within(screen.getByRole("region")).getAllByRole("listitem")).toHaveLength(3);
});

// 38.21c, §6.5: a server Hive limits by itself is not one that can run any program.
test("a language Hive runs in its sandbox says so, once allowed as any other", () => {
  spyOn(transport, "listCodeLanguages").mockImplementation(async () => {});
  render(<CodeProjects />);
  const tell = (...projects: CodeProject[]) =>
    act(() => apply({ type: "code_languages", available: [], projects }));
  const state = () => document.querySelector(".code-answer .code-project-state")?.textContent;
  const limits = () => screen.queryByText(/macOS stops it from reading your other files/);
  tell(project(null, null));
  expect(limits()).toBeNull();
  tell(project("limited", null), { ...project("limited", null), id: "/p/site" });
  expect(limits()?.textContent).toStartWith("Rust: Hive's own server starts without asking.");
  expect(state()).toBe("Limited to the project");
  const answers = project("limited", true).languages.map((l) => ({ ...l, limited: true }));
  tell({ ...project(null, null), languages: answers });
  // The old answer is about a server of the user's own: Hive's stays limited (38.21c).
  const before = project("before", "before").languages;
  const old = "Allowed for a server of your own";
  tell({ ...project(null, null), languages: before.map((l) => ({ ...l, limited: true })) });
  expect(state()).toBe(`${old}; Hive's is limited to the project`);
  expect(screen.getByText(`${old}; Hive's is limited to the project: Rust, Go`)).toBeTruthy();
  tell({ ...project(null, null), languages: answers });
  expect(limits()?.textContent).toStartWith("Rust and Go: ");
  expect(screen.getByText("Allowed: Go · Limited to the project: Rust")).toBeTruthy();
});
