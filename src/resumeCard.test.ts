import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { agentKey } from "./hosts";
import type { AgentState, AgentStatus, HostMessage } from "./protocol";
import { apply } from "./reduce";
import {
  AWAY_MS,
  cardAgent,
  closeCard,
  expandCard,
  followReturns,
  inDialog,
  toggleCard,
} from "./resumeCard";
import { recentItems } from "./shell/Palette";
import { goToPlace, nextPending } from "./shortcuts";
import {
  activateTab,
  addTab,
  initialState,
  setFocused,
  setOpenFile,
  setVisible,
  useHive,
} from "./store";
import { transport as realTransport } from "./transport";

let time = 0;
let asked: [string, string | null][] = [];
let stop = () => {};
const transport = {
  ...realTransport,
  getResumeCard: async (id: string, host: string | null) => void asked.push([id, host]),
};

beforeEach(() => {
  useHive.setState({ ...initialState, focused: true, visible: true }, true);
  time = 1_000;
  asked = [];
});
afterEach(() => stop());

const DETECTED = { type: "agent_detected", cwd: "/r", project: null, worktree: null } as const;

/** Agent `id` detected in the new terminal `channel` (of `host`), whose tab is shown. */
function agent(id: string, channel: number, host?: string): void {
  addTab(channel, "/r", host);
  apply({ ...DETECTED, channel, id: agentKey(host, id), ...(host ? { host } : {}) });
}

const state = (id: string, state: AgentState, channel = 1) =>
  apply({
    type: "agent_state",
    channel,
    id,
    state,
    activity: null,
    subagents: [],
    since_ms: 0,
  } as unknown as HostMessage);

const show = (id: number, host?: string) =>
  activateTab({ id, cwd: "/r", ...(host ? { host } : {}) });
const cards = () => Object.keys(useHive.getState().resumeCards);
const follow = () => {
  stop = followReturns(transport, () => time);
};

test("a card opens folded once its terminal is back in view after ten minutes", () => {
  agent("a", 1);
  agent("b", 2);
  follow();
  // Never left: none, however long it is looked at.
  time += AWAY_MS * 2;
  show(1);
  // `b` left now; `a` has been out of view since it was first known.
  expect(cards()).toEqual(["a"]);
  expect(useHive.getState().resumeCards.a).toEqual({ expanded: false, asked: false, turn: null });
  expect(asked).toEqual([["a", null]]);
  closeCard("a");
  expect(cards()).toEqual([]);
  // Back to `b` a moment too soon, then to `a`, right on time.
  time += AWAY_MS - 1;
  show(2);
  expect(cards()).toEqual([]);
  time += 1;
  show(1);
  expect(cards()).toEqual([]);
  show(2);
  time += AWAY_MS;
  show(1);
  expect(cards()).toEqual(["a"]);
});

test("it opens however its user comes back: F8, a place, the switcher (36.14, 36.16)", () => {
  agent("a", 1);
  agent("b", 2);
  state("a", "error");
  const status = useHive.getState().agentStates.a as AgentStatus;
  useHive.setState({
    agentStates: { a: { ...status, pending: true, urgency: 6 } },
    agentVisits: ["b", "a"],
    agentPlaces: { 3: { agent: "a", terminal: 1 } },
  });
  follow();
  const ways = [nextPending, () => goToPlace(3), () => recentItems(useHive.getState())[0]?.run()];
  for (const comes of ways) {
    show(2);
    time += AWAY_MS;
    comes();
    expect(useHive.getState().activeTab).toBe(1);
    expect(cards()).toEqual(["a"]);
    closeCard("a");
    // Leaving `a` starts its next absence; `b`'s own card is no part of this.
    show(2);
    closeCard("b");
  }
});

test("a window without the focus, or hidden, is not in view", () => {
  agent("a", 1);
  follow();
  setFocused(false);
  time += AWAY_MS;
  setFocused(true);
  expect(cards()).toEqual(["a"]);
  closeCard("a");
  setVisible(false);
  // What happens meanwhile does not count as seen.
  time += AWAY_MS - 1;
  state("a", "working");
  time += 1;
  setVisible(true);
  expect(cards()).toEqual(["a"]);
});

test("no card over a dialog, nor for a teammate", () => {
  agent("a", 1);
  follow();
  for (const dialog of ["waiting_permission", "waiting_plan", "waiting_answer"] as const) {
    expect(inDialog(dialog)).toBe(true);
    state("a", dialog);
    setFocused(false);
    time += AWAY_MS;
    setFocused(true);
    expect(cards()).toEqual([]);
  }
  expect(asked).toEqual([]);
  expect(inDialog("waiting_you")).toBe(false);
  expect(inDialog(undefined)).toBe(false);
  // Out of view when it is answered: the card waits for the user, however soon they are back.
  setFocused(false);
  state("a", "working");
  expect(cards()).toEqual([]);
  setFocused(true);
  expect(cards()).toEqual(["a"]);
  expect(asked).toEqual([["a", null]]);
  closeCard("a");
  // Once only.
  state("a", "waiting_you");
  expect(cards()).toEqual([]);
  // Answered in view: at once.
  state("a", "waiting_plan");
  setFocused(false);
  time += AWAY_MS;
  setFocused(true);
  expect(cards()).toEqual([]);
  state("a", "working");
  expect(cards()).toEqual(["a"]);
  closeCard("a");
  asked = [];

  const link = { state: "connected", owner: "alice", you: { name: "bob", role: "collaborator" } };
  useHive.setState({ links: { hers: { ...link, since: 0 } } as never });
  agent("c", 5, "hers");
  show(5, "hers");
  setFocused(false);
  time += AWAY_MS;
  setFocused(true);
  expect(cards()).toEqual([]);
  expect(cardAgent(useHive.getState())).toBeNull();
  expect(asked).toEqual([]);
});

test("a remote space's agent is asked of its own host, by its own id", () => {
  useHive.setState({ links: { gpu: { state: "connected", since: 0 } } as never });
  agent("c", 5, "gpu");
  show(5, "gpu");
  follow();
  setFocused(false);
  time += AWAY_MS;
  setFocused(true);
  expect(cards()).toEqual(["gpu c"]);
  expect(asked).toEqual([["c", "gpu"]]);
  const turn = { prompt: "p", answer: null, files: null };
  apply({ type: "resume_card", id: "gpu c", ...turn, host: "gpu" });
  expect(useHive.getState().resumeCards["gpu c"]?.turn).toEqual(turn);
});

test("a host's link back reads its open cards again, which could not be read while it was down", () => {
  const link = (state: string) =>
    useHive.setState({ links: { gpu: { state, since: 0 } } as never });
  link("connected");
  agent("c", 5, "gpu");
  show(5, "gpu");
  agent("a", 1);
  follow();
  setFocused(false);
  link("reconnecting");
  time += AWAY_MS;
  setFocused(true);
  expect(cards()).toEqual(["gpu c"]);
  expect(asked).toHaveLength(1);
  link("connected");
  expect(asked).toEqual([
    ["c", "gpu"],
    ["c", "gpu"],
  ]);
  // Connected all along, or closed: nothing more is asked.
  link("connected");
  closeCard("gpu c");
  link("reconnecting");
  link("connected");
  expect(asked).toHaveLength(2);
});

test("an open card is read again when the turn ends, and goes with its agent", () => {
  agent("a", 1);
  follow();
  state("a", "working");
  state("a", "waiting_you");
  // No card: nothing to read.
  expect(asked).toEqual([]);
  toggleCard(transport);
  expect(asked).toEqual([["a", null]]);
  state("a", "with_subagents");
  state("a", "working");
  expect(asked).toHaveLength(1);
  state("a", "waiting_you");
  expect(asked).toHaveLength(2);
  state("a", "idle");
  expect(asked).toHaveLength(2);
  apply({ type: "agent_removed", channel: 1, id: "a" });
  expect(cards()).toEqual([]);
  // The same session again is a new agent, known from now.
  time += AWAY_MS;
  agent("a", 1);
  expect(cards()).toEqual([]);
});

test("an answer that comes once the card is closed changes nothing", () => {
  agent("a", 1);
  apply({ type: "resume_card", id: "a", prompt: "p", answer: "x", files: null });
  expect(cards()).toEqual([]);
  expandCard("a", true);
  expect(cards()).toEqual([]);
});

test("the command opens the whole card, unfolds one, and closes it", () => {
  expect(toggleCard(transport)).toBeNull();
  agent("a", 1);
  expect(cardAgent(useHive.getState())?.id).toBe("a");
  expect(toggleCard(transport)).toBe("opened");
  const whole = { expanded: true, asked: true, turn: null };
  expect(useHive.getState().resumeCards.a).toEqual(whole);
  const turn = { prompt: "p", answer: "x", files: null };
  apply({ type: "resume_card", id: "a", ...turn });
  expandCard("a", false);
  // What it already knew stays while it is read again.
  expect(toggleCard(transport)).toBe("opened");
  expect(useHive.getState().resumeCards.a).toEqual({ ...whole, turn });
  expect(toggleCard(transport)).toBe("closed");
  expect(cards()).toEqual([]);
  // Never over a dialog, and it says why.
  state("a", "waiting_plan");
  expect(toggleCard(transport)).toBeNull();
  expect(cards()).toEqual([]);
  const { notices } = useHive.getState();
  expect(notices.map((n) => n.text)).toEqual([
    "The agent is asking you something: answer it first",
  ]);
  // Another terminal, or a file, over it: no agent to show it for.
  addTab(9, "/r");
  expect(cardAgent(useHive.getState())).toBeNull();
  show(1);
  setOpenFile({ worktree: "/r", path: "a.ts" });
  expect(cardAgent(useHive.getState())).toBeNull();
});

test("a service that cannot be asked leaves the card without its turn", async () => {
  agent("a", 1);
  const down = spyOn(realTransport, "getResumeCard").mockRejectedValue("not connected");
  expect(toggleCard()).toBe("opened");
  await Promise.resolve();
  expect(down).toHaveBeenCalledWith("a", null);
  expect(useHive.getState().resumeCards.a?.turn).toBeNull();
  expect(useHive.getState().notices).toEqual([]);
  down.mockRestore();
});
