import { afterEach, expect, spyOn, test } from "bun:test";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { notice } from "../../test/notice";
import type { OpenPull, PullDetail, PullThread } from "../pulls";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { MOCK_THREADS } from "../transport/mockPulls";
import { PullThreads } from "./PullThreads";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const wt = "/w";
const threads = MOCK_THREADS[12] as PullThread[];
const open = (patch: Partial<OpenPull>): OpenPull => ({
  project: "/r",
  number: 12,
  detail: null,
  error: null,
  threads: null,
  ...patch,
});
const found = (list: PullThread[], more = 0) =>
  open({ threads: { threads: list, more, error: null } });
const section = () => screen.getByRole("region");
const items = () => [...section().querySelectorAll<HTMLElement>(".pull-thread")];
/** An agent of the worktree, in terminal 1. */
const withAgent = () =>
  useHive.setState({
    tabs: [{ id: 1, cwd: wt }],
    agents: { a: { id: "a", terminal: 1, project: wt, worktree: wt, cwd: wt } },
  });

test("the threads show by file and line; the resolved and outdated ones are folded and say so", () => {
  render(<PullThreads open={found(threads)} worktree={wt} />);
  expect(section().getAttribute("aria-label")).toBe("Review threads (4)");
  expect(items().map((li) => li.querySelector("summary")?.textContent)).toEqual([
    "login.ts:12–14src/auth",
    "README.md",
    "login.ts:40src/authRemoved lines · Outdated",
    "login.ts:12–14src/authResolved",
  ]);
  expect(items().map((li) => li.querySelector("details")?.open)).toEqual([
    true,
    true,
    false,
    false,
  ]);
  expect(items().map((li) => li.dataset.done)).toEqual([undefined, undefined, "true", "true"]);
  const [first, readme] = items() as [HTMLElement, HTMLElement];
  expect(first.querySelector("summary")?.title).toBe("src/auth/login.ts:12–14");
  expect(first.querySelector("b")?.textContent).toBe("octo-reviewer");
  expect(first.querySelector("pre")?.textContent).toContain('redirect("/")');
  expect(within(first).getByText("2 more replies on GitHub")).toBeTruthy();
  fireEvent.click(within(first).getByRole("button", { name: /^Open on GitHub: src\/auth/ }));
  expect(notice()).toContain("#discussion_r3");
  // One with no link of its own.
  expect(within(readme).queryByRole("button", { name: /^Open/ })).toBeNull();
  expect(readme.querySelectorAll(".pull-note")).toHaveLength(2);
});

test("a thread goes to an agent of the pull request's worktree, by a click", () => {
  // Never sent, so that no wait for its answer outlives the test.
  const ask = spyOn(transport, "quoteForAgent").mockRejectedValue("not connected");
  const [first] = threads as [PullThread];
  const view = render(<PullThreads open={found([first])} worktree={null} />);
  const send = () =>
    screen.getByRole<HTMLButtonElement>("button", {
      name: "Paste into agent: src/auth/login.ts:12–14",
    });
  // Its branch is in no worktree, then no agent runs there.
  expect([send().disabled, send().title]).toEqual([true, "No worktree is on its branch"]);
  view.rerender(<PullThreads open={found([first])} worktree={wt} />);
  expect([send().disabled, send().title]).toEqual([true, "No agent in this worktree"]);
  // A fork's branch may be in a worktree Hive made for it, so it says what it does not know.
  const summary = { fork: true } as PullDetail["summary"];
  const fork = { ...found([first]), detail: { summary } as PullDetail };
  view.rerender(<PullThreads open={fork} worktree={null} />);
  expect([send().disabled, send().title]).toEqual([
    true,
    "From a fork: Hive does not know which worktree has its branch",
  ]);
  withAgent();
  view.rerender(<PullThreads open={found([first])} worktree={wt} />);
  expect(send().disabled).toBe(false);
  fireEvent.click(send());
  const quote = { kind: "review_thread", pull: 12, thread: first };
  expect(ask.mock.calls).toEqual([[expect.any(Number), quote, 1]] as never);
  ask.mockRestore();
});

test("a teammate reads the threads and sends none", () => {
  const you = { name: "bob", role: "collaborator" } as never;
  useHive.setState({
    host: "alice",
    links: { alice: { state: "connected", since: 0, owner: "alice", shared: true, you } },
  });
  render(<PullThreads open={found(threads)} worktree={wt} />);
  expect(items()).toHaveLength(4);
  expect(screen.queryByRole("button", { name: /^Paste into agent/ })).toBeNull();
});

test("loading, none, more than are shown, and why there are none", () => {
  const view = render(<PullThreads open={open({})} worktree={wt} />);
  expect(section().getAttribute("aria-label")).toBe("Review threads");
  expect(section().textContent).toBe("Review threadsLoading…");
  view.rerender(<PullThreads open={found([])} worktree={wt} />);
  expect(section().textContent).toBe("Review threads 0None");
  view.rerender(<PullThreads open={found([], 3)} worktree={wt} />);
  expect(section().textContent).toBe("Review threads 03 more on GitHub");
  const [one] = threads as [PullThread];
  const odd = { ...one, more: 1, comments: [{ id: "c", author: "x", body: "y", at: "bad" }] };
  view.rerender(<PullThreads open={found([odd])} worktree={wt} />);
  expect(screen.getByText("1 more reply on GitHub")).toBeTruthy();
  expect(section().querySelector(".pull-note")?.textContent).toBe("xy");
  const error = "gh api graphql failed: HTTP 502";
  view.rerender(
    <PullThreads open={open({ threads: { threads: [], more: 0, error } })} worktree={wt} />,
  );
  expect(screen.getByRole("alert").textContent).toBe(`Cannot load the review threads: ${error}`);
  expect(screen.queryByText("None")).toBeNull();
});
