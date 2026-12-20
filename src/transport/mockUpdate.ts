import type { AgentState, ServiceMessage } from "../protocol";

// The app side's updates (4.19, 33.17) for the fake service: `?mock=update` offers version
// 9.9.9. A check downloads it in steps (`update_downloading`) then offers it (`update_ready`);
// "Update now" restarts at once, "Update when they finish" waits for the agents mid-turn and the
// unsaved edits (33.18), and counts down first (`update_waiting`), and "Not now" stops the wait. The restart reloads the
// page as the updated version: its `welcome` says 9.9.9, its first connection is told
// `update_installed`, and nothing more is offered.

/** The version `?mock=update` offers. */
export const MOCK_RELEASE = "9.9.9";
/** How long each step of the fake download takes, in milliseconds. */
export const DOWNLOAD_STEP_MS = 500;
/** One second of the fake countdown, in milliseconds: shorter than a real one. */
export const MOCK_TICK_MS = 200;
/** The countdown's seconds, as the app side's (`update::COUNTDOWN`). */
export const COUNTDOWN = 10;
/** Where the page remembers, across the fake restart's reload, that it updated. */
const UPDATED = "hive.mock.updated";
/** Whether the page reloaded by the fake restart is still to be told it updated. */
const TOLD = "hive.mock.updated.told";

/** The states an update waits for (33.17): mid-turn, as `AgentState::writes`. */
const MID_TURN = new Set<AgentState>([
  "working",
  "with_subagents",
  "waiting_permission",
  "waiting_plan",
  "waiting_answer",
]);

/** How many of `states` are mid-turn. */
export const midTurn = (states: Iterable<AgentState>) =>
  [...states].filter((state) => MID_TURN.has(state)).length;

/** The fake restart: the page reloads as the updated version. */
function reload(): void {
  sessionStorage.setItem(UPDATED, MOCK_RELEASE);
  sessionStorage.setItem(TOLD, "1");
  location.reload();
}

export type MockUpdatesOptions = {
  /** The fake restart; reloads the page as the updated version when left out. */
  restart?: () => void;
  /** Where the fake restart left its mark; the page's `sessionStorage` when left out. */
  storage?: Pick<Storage, "getItem" | "removeItem">;
};

export type MockUpdates = {
  /** The version the fake service's `welcome` says: 9.9.9 once updated, else "mock". */
  version: string;
  check(manual: boolean): void;
  install(whenIdle: boolean): void;
  cancel(): void;
  /** The agents' states changed: a wait for them looks again. */
  changed(): void;
  /** How many open files have unsaved edits (33.18): a wait looks again. */
  unsaved(count: number): void;
  /** The page connected: after the fake restart, the first is told `update_installed`. */
  connected(): void;
};

/**
 * The fake app side's updates: `offer` (`?mock=update`) offers `MOCK_RELEASE` until the page
 * restarted on it; `send` gives the UI a message, `mid` counts the agents mid-turn.
 */
export function mockUpdates(
  offer: boolean,
  send: (message: ServiceMessage) => void,
  mid: () => number,
  options: MockUpdatesOptions = {},
): MockUpdates {
  const { restart = reload, storage = sessionStorage } = options;
  const updated = storage.getItem(UPDATED) === MOCK_RELEASE;
  const version = MOCK_RELEASE;
  let phase: "none" | "downloading" | "ready" | "waiting" = "none";
  let shown: ServiceMessage | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let unsaved = 0;
  const show = (message: ServiceMessage) => {
    shown = message;
    send(message);
  };
  const waiting = (agents: number, seconds: number | null): ServiceMessage => ({
    type: "update_waiting",
    version,
    agents,
    unsaved,
    seconds,
  });
  const download = (steps: (number | null)[]) => {
    const [percent, ...rest] = steps;
    if (percent === undefined) {
      phase = "ready";
      return show({ type: "update_ready", version });
    }
    show({ type: "update_downloading", version, percent });
    setTimeout(() => download(rest), DOWNLOAD_STEP_MS);
  };
  /** What was last shown while waiting ("agents unsaved"); "" once something else was shown. */
  let holdShown = "";
  const countDown = (seconds: number) => {
    show(waiting(0, seconds));
    if (seconds > 0) {
      timer = setTimeout(() => countDown(seconds - 1), MOCK_TICK_MS);
      return;
    }
    phase = "none";
    restart();
  };
  /** Waiting: for the agents mid-turn and the unsaved edits, or counting down once none is. */
  const look = () => {
    if (phase !== "waiting") return;
    const agents = mid();
    if (agents === 0 && unsaved === 0) {
      if (timer === undefined) {
        holdShown = "";
        countDown(COUNTDOWN);
      }
      return;
    }
    clearTimeout(timer);
    timer = undefined;
    if (`${agents} ${unsaved}` !== holdShown) {
      holdShown = `${agents} ${unsaved}`;
      show(waiting(agents, null));
    }
  };
  return {
    version: updated ? MOCK_RELEASE : "mock",
    check(manual) {
      if (phase === "downloading") return;
      if (shown && phase !== "none") return send(shown);
      if (offer && !updated) {
        phase = "downloading";
        return download([null, 42, 100]);
      }
      if (manual) send({ type: "update_checked", error: null });
    },
    install(whenIdle) {
      if (phase !== "ready" && phase !== "waiting") {
        return send({ type: "update_failed", error: "no update to install" });
      }
      if (!whenIdle) {
        clearTimeout(timer);
        phase = "none";
        return restart();
      }
      phase = "waiting";
      holdShown = "";
      look();
    },
    cancel() {
      if (phase !== "waiting") return;
      clearTimeout(timer);
      timer = undefined;
      phase = "ready";
      show({ type: "update_ready", version });
    },
    changed: look,
    unsaved(count) {
      unsaved = count;
      look();
    },
    connected() {
      if (storage.getItem(TOLD) === null) return;
      storage.removeItem(TOLD);
      send({ type: "update_installed", version });
    },
  };
}
