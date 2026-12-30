import { REMOTE_TYPES } from "../hosts";
import {
  type HostLink,
  type HostMessage,
  joinedName,
  type ServiceMessage,
  type Settings,
  type ShareRole,
  type Space,
} from "../protocol";
import { DEFAULT_SETTINGS, useHive } from "../store";
import type { Transport } from ".";
import { guestHive } from "./mockGuest";

// `?mock=remote` (26.18): the fake service of this Mac and a second one standing in for the
// remote host `gpu-box`, linked as the app side links one (26.17): its messages carry `host`,
// and only those the app side passes reach the UI (`REMOTE_TYPES`). A third one is alice's
// Hive on gpu-box, served to this user as a teammate once joined (29.13c, `mockGuest.ts`);
// `?mock=guest` starts with it joined.

/** The fake remote host's alias. */
export const MOCK_HOST = "gpu-box";

/** The remote host's repository, `models`, followed from the start in its "Default" space. */
export const MOCK_REMOTE_REPO = "/home/dev/models";

/** Why the fake link dropped (`drop-link` typed in a terminal). */
export const MOCK_DROP_REASON = "Connection to gpu-box closed by remote host.";

/**
 * The one teammate whose Hive the fake joins (29.12): joining `alice` on any host links and
 * serves her shared space (29.13c), with its shared terminals (29.14a); anyone else's refuses
 * the user, who is not on their list.
 */
export const MOCK_TEAMMATE = "alice";

/** The repository alice shares (29.13c, 29.14's shared terminals run in it). */
export const MOCK_SHARED_REPO = `/home/${MOCK_TEAMMATE}/web`;

/** The name of the `i`-th fake host after gpu-box (27.8, `&hosts=<n>`): `build-02` and on. */
export const mockHostName = (i: number) => `build-${String(i).padStart(2, "0")}`;

/**
 * The link of the `i`-th fake host (27.8): connected, but every few one reconnecting, of
 * another version, or refused, so that many hosts show every state.
 */
export function mockLink(i: number): HostLink {
  if (i % 7 === 3) {
    const reason = `Connection to ${mockHostName(i)} closed by remote host.`;
    return { state: "reconnecting", reason, retry_secs: 30 };
  }
  if (i % 11 === 5) {
    const versions = { version: "0.29.0", app_version: "0.30.0", terminals: 2 };
    return { state: "disconnected", reason: "version", kind: "version", ...versions };
  }
  if (i % 13 === 8) {
    return { state: "disconnected", reason: "Permission denied (publickey).", kind: "auth" };
  }
  return { state: "connected" };
}

/** The spaces of the `i`-th fake host: "Default", and "Work" on every third one. */
export function mockSpaces(i: number): Space[] {
  const env = { git_name: null, git_email: null, gh_account: null, claude_account: null };
  const names = i % 3 === 0 ? ["Default", "Work"] : ["Default"];
  return names.map((name) => ({ id: name.toLowerCase(), name, projects: [], env }));
}

/**
 * The requests that go to the shown host's service (`HiveState.host`), as the app side routes
 * them by their `host` (`src/transport/tauri.ts`); every other one is this Mac's.
 */
const HOSTED = [
  "listProjects",
  "addProject",
  "removeProject",
  "initGit",
  "createProject",
  "createDir",
  "createSpace",
  "updateSpace",
  "deleteSpace",
  "selectSpace",
  "silenceSpace",
  "listGhAccounts",
  "switchGhAccount",
  "getGhIdentity",
  "listPulls",
  "openPull",
  "quoteForAgent",
  "showQuote",
  "actOnPull",
  "createPull",
  "listWorkflows",
  "runWorkflow",
  "stageFiles",
  "listHunks",
  "applyHunk",
  "commit",
  "getPushTarget",
  "push",
  "listRuns",
  "openRun",
  "openJobLog",
  "actOnRun",
  "listDirs",
  "listBranches",
  "validateWorktreeName",
  "createWorktree",
  "createIssueWorktree",
  "removeWorktree",
  "renameWorktree",
  "createReview",
  "planBringBack",
  "bringBack",
  "discardReview",
  "watchWorktree",
  "unwatchWorktree",
  "expandIgnored",
  "setView",
  "listChanges",
  "listTurns",
  "planRestore",
  "restore",
  "planArchive",
  "archiveWorktree",
  "listArchives",
  "planArchiveRestore",
  "restoreArchive",
  "deleteArchive",
  "measureWorktrees",
  "stopMeasuring",
  "markSeen",
  "listComments",
  "addComment",
  "resolveComment",
  "deleteComment",
  "editComment",
  "listScripts",
  "listSessions",
  "locateSession",
  "deleteSession",
  "whoWrote",
  "getMoved",
  "listSessionFiles",
  "getUsageHistory",
  "moveSession",
  "searchFiles",
  "openFile",
  "openTable",
  "editTable",
  "saveFile",
  "createFile",
  "renameFile",
  "moveFile",
  "deleteFile",
  "createFolder",
  "openInEditor",
  "restartCodeServer",
  "showCodeErrors",
  "getCodeLog",
] as const satisfies readonly (keyof Transport)[];

/** A terminal's requests: they go to the service that opened it. */
const TERMINAL = [
  "attachTerminal",
  "writeTerminal",
  "resizeTerminal",
  "closeTerminal",
  "holdTerminal",
  "undoClose",
  "ackTerminal",
  // Who drives it (29.14b): asked of the service it runs on.
  "handOver",
  "takeBack",
  "askToDrive",
  // Its folder and its worktree's files (36.19).
  "findPaths",
] as const satisfies readonly (keyof Transport)[];

/**
 * This Mac's fake service and `gpu-box`'s. Typed in any terminal, `drop-link` drops the link
 * (`reconnecting`, until Reconnect) and `stop-link` stops it (`disconnected`, a network failure).
 * With `count` above 1 (27.8), fake hosts `build-02` and on up to `count`, each linked in its
 * `mockLink` state with its `mockSpaces`, serving nothing else; Reconnect or a restart links one.
 * Alice's Hive, once joined, takes this user for a `role` (29.13c); with `joinedFirst` it is joined
 * from the start (`?mock=guest`). Typed in any terminal, `limit-link` makes it drop this app
 * past one of its caps.
 */
export async function createHostsTransport(
  cast: string | null = null,
  count = 1,
  role: ShareRole = "viewer",
  joinedFirst = false,
): Promise<Transport> {
  // Loaded as `index.ts` loads it: the fake service stays a chunk of its own (9.24).
  const { createMockTransport, mockProject, MOCK_OWNER } = await import("./mock");
  const repos = [mockProject(MOCK_REMOTE_REPO, "models", ["train-run"])];
  const ids = { last: 0 };
  let send: (message: HostMessage) => void = () => {};
  let up = false;
  /** The hosts the local settings list, linked or tried (26.17: `Remotes::sync`). */
  let hosts: string[] = [];
  const onLine = (line: string) => {
    if (line === "drop-link" && up) drop("reconnecting");
    if (line === "stop-link" && up) drop("disconnected");
    if (line === "limit-link") guest.drop();
    if (line === "no-claude") {
      // Claude Code gone from gpu-box (27.11): its service says so when asked, as now.
      remoteOptions.claude = false;
      void remote.listClaudeLogins();
    }
  };
  /** The fake hosts after gpu-box, by name, with their link and spaces. */
  const seeded = new Map<string, { link: HostLink; spaces: Space[] }>();
  for (let i = 2; i <= count; i++) {
    seeded.set(mockHostName(i), { link: mockLink(i), spaces: mockSpaces(i) });
  }
  const settings: Settings = {
    ...DEFAULT_SETTINGS,
    remote: {
      hosts: [MOCK_HOST, ...seeded.keys()],
      keep_minutes: 1440,
      joined: joinedFirst ? [{ alias: MOCK_HOST, owner: MOCK_TEAMMATE }] : [],
    },
  };
  const local = createMockTransport(null, cast, { ids, settings, onLine });
  const remoteOptions = { ids, repos, onLine, claude: true, shareable: true, remote: true };
  const remote = createMockTransport(null, null, remoteOptions);
  // Alice's Hive (29.13c): her `web`, served to this user as `role`.
  const shared = [mockProject(MOCK_SHARED_REPO, "web", ["redesign"])];
  // It lists her shared terminals, to watch from the sidebar (29.14a).
  const guestService = createMockTransport("shared", null, { ids, onLine, repos: shared });
  const guest = guestHive(guestService, {
    send: (message) => send(message),
    login: MOCK_OWNER,
    role,
    owner: MOCK_TEAMMATE,
    repo: MOCK_SHARED_REPO,
  });
  /** Alice's Hive's terminals, by id (a Collaborator's). */
  const guestIds = new Set<number>();
  /** The remote's terminals, by id. */
  const remoteIds = new Set<number>();
  const later = (message: HostMessage) => setTimeout(() => send(message), 0);
  const status = (host: string, link: HostLink) =>
    later({ type: "host_link", host, ...link } as HostMessage);
  const fromRemote = (message: ServiceMessage) => {
    if (!up) return;
    if (message.type === "welcome") return status(MOCK_HOST, { state: "connected" });
    if (message.type === "terminal_exited") remoteIds.delete(message.channel);
    if ((REMOTE_TYPES as readonly string[]).includes(message.type)) {
      send({ ...message, host: MOCK_HOST });
    }
  };
  const connectRemote = async (again: boolean) => {
    up = true;
    status(MOCK_HOST, { state: "connecting" });
    await remote.connect(fromRemote);
    // Its kept terminals are attached again (26.16) and redrawn.
    if (again) {
      for (const channel of remoteIds)
        later({ type: "terminal_reattached", channel, host: MOCK_HOST });
    }
  };
  const drop = (state: "reconnecting" | "disconnected") => {
    up = false;
    status(
      MOCK_HOST,
      state === "reconnecting"
        ? { state, reason: MOCK_DROP_REASON, retry_secs: 30 }
        : { state, reason: MOCK_DROP_REASON, kind: "network" },
    );
  };
  /** Follows the hosts of the local settings: a new one is linked, one gone is removed. */
  const follow = (next: string[]) => {
    for (const host of hosts.filter((h) => !next.includes(h))) {
      if (host === MOCK_HOST) {
        up = false;
        for (const channel of remoteIds) {
          later({ type: "terminal_exited", channel, code: null, host: MOCK_HOST });
        }
        remoteIds.clear();
      }
      status(host, { state: "removed" });
    }
    for (const host of next.filter((h) => !hosts.includes(h))) {
      const fake = seeded.get(host);
      if (host === MOCK_HOST) void connectRemote(false);
      else if (fake) {
        status(host, fake.link);
        later({ type: "spaces", spaces: fake.spaces, current: "default", host });
      } else if (joined.has(host)) {
        joinHive(host, joined.get(host) as string);
      } else {
        status(host, { state: "connecting" });
        const reason = `ssh: Could not resolve hostname ${host}: nodename nor servname provided, or not known`;
        status(host, { state: "disconnected", reason, kind: "network" });
      }
    }
    hosts = next;
  };
  /** The Hives joined (29.12), by their link's name, with their owner. */
  let joined = new Map<string, string>();
  /** Links the Hive `owner` shares on `host` as `hive bridge --join` would (29.12). */
  const joinHive = (host: string, owner: string) => {
    const of = (link: HostLink) =>
      later({ type: "host_link", host, owner, ...link } as HostMessage);
    if (owner === MOCK_TEAMMATE) return void guest.join(host);
    of({ state: "connecting" });
    const why = `${MOCK_OWNER}'s login is not on ${owner}'s Sharing list`;
    const reason = `${owner}'s Hive on ${host.slice(owner.length + 1)} refused you: ${why}`;
    of({ state: "disconnected", reason, kind: "denied" });
  };
  const shown = () => useHive.getState().host === MOCK_HOST;
  // A fake host after gpu-box serves nothing: its requests go nowhere.
  const nowhere = async () => {};
  const hosted = Object.fromEntries(
    HOSTED.map((name) => [
      name,
      (...args: unknown[]) => {
        const host = useHive.getState().host;
        if (host !== null && seeded.has(host)) return nowhere();
        if (host !== null && host === guest.host()) return guest.ask(name, args);
        return ((shown() ? remote : local)[name] as (...args: unknown[]) => Promise<void>)(...args);
      },
    ]),
  );
  /** Links fake host `host` again (Reconnect, or a restart of its service). */
  const relink = (host: string) => {
    const fake = seeded.get(host);
    if (!fake || !hosts.includes(host) || fake.link.state === "connected") return;
    fake.link = { state: "connected" };
    status(host, fake.link);
  };
  const terminal = Object.fromEntries(
    TERMINAL.map((name) => [
      name,
      (id: number, ...args: unknown[]) =>
        (
          (guestIds.has(id) ? guestService : remoteIds.has(id) ? remote : local)[name] as (
            ...args: unknown[]
          ) => Promise<void>
        )(id, ...args),
    ]),
  );
  /** A file's code intelligence goes to the host it was opened on (`on`), whichever is shown. */
  const codeOn =
    (
      name:
        | "codeOpen"
        | "codeEdit"
        | "codeClose"
        | "trustProject"
        | "hover"
        | "complete"
        | "resolveCompletion"
        | "findOccurrences"
        | "cancelQuery"
        | "outline"
        | "findReferences"
        | "findDefinition",
    ) =>
    async (...args: unknown[]) => {
      const on = args.at(-1) as string | null;
      if (on !== null && seeded.has(on)) return nowhere();
      if (on !== null && on === guest.host()) return guest.ask(name, args);
      const service = on === MOCK_HOST ? remote : local;
      return (service[name] as (...args: unknown[]) => Promise<void>)(...args);
    };
  return {
    ...local,
    ...hosted,
    ...terminal,
    codeOpen: codeOn("codeOpen"),
    codeEdit: codeOn("codeEdit"),
    codeClose: codeOn("codeClose"),
    trustProject: codeOn("trustProject"),
    findOccurrences: codeOn("findOccurrences"),
    cancelQuery: codeOn("cancelQuery"),
    hover: codeOn("hover"),
    complete: codeOn("complete"),
    resolveCompletion: codeOn("resolveCompletion"),
    outline: codeOn("outline"),
    findReferences: codeOn("findReferences"),
    findDefinition: codeOn("findDefinition"),
    async connect(onMessage) {
      send = onMessage;
      await local.connect((message) => {
        onMessage(message);
        if (message.type !== "settings") return;
        const remote = message.settings.remote;
        joined = new Map(remote.joined.map((j) => [joinedName(j), j.owner]));
        follow([...remote.hosts, ...joined.keys()]);
      });
    },
    // One of alice's shared terminals, watched on her Hive (29.14a); else this Mac's.
    async watchTerminal(shared, cwd, onData, host) {
      const there = host === undefined ? useHive.getState().host : host;
      if (there === null || there !== guest.host()) return local.watchTerminal(shared, cwd, onData);
      const id = await guestService.watchTerminal(shared, cwd, onData);
      guestIds.add(id);
      return id;
    },
    async unwatchTerminal(id) {
      return (guestIds.has(id) ? guestService : local).unwatchTerminal(id);
    },
    async alertFor(every, host) {
      if (host === guest.host()) return guest.ask("alertFor", [every, host]);
      return remote.alertFor(every, host);
    },
    async markAgent(id, mark, host) {
      if (host !== null && host === guest.host()) return guest.ask("markAgent", [id, mark, null]);
      return (host === MOCK_HOST ? remote : local).markAgent(id, mark, null);
    },
    // An agent's card and a note are of the host that runs or follows it (36.12).
    async getResumeCard(id, host) {
      if (host !== null && host === guest.host()) return guest.ask("getResumeCard", [id, null]);
      return (host === MOCK_HOST ? remote : local).getResumeCard(id, null);
    },
    // An agent's turns are of the host that runs it (37.8).
    async watchTimeline(id, turn, host) {
      if (host !== null && host === guest.host()) {
        return guest.ask("watchTimeline", [id, turn, null]);
      }
      return (host === MOCK_HOST ? remote : local).watchTimeline(id, turn, null);
    },
    async unwatchTimeline(host) {
      if (host !== null && host === guest.host()) return guest.ask("unwatchTimeline", [null]);
      return (host === MOCK_HOST ? remote : local).unwatchTimeline(null);
    },
    // The processes of the host that runs them (37.7).
    async watchResources(host) {
      if (host !== null && host === guest.host()) return guest.ask("watchResources", [null]);
      return (host === MOCK_HOST ? remote : local).watchResources(null);
    },
    async unwatchResources(host) {
      if (host !== null && host === guest.host()) return guest.ask("unwatchResources", [null]);
      return (host === MOCK_HOST ? remote : local).unwatchResources(null);
    },
    async endProcess(pid, started, host) {
      if (host !== null && host === guest.host()) {
        return guest.ask("endProcess", [pid, started, null]);
      }
      return (host === MOCK_HOST ? remote : local).endProcess(pid, started, null);
    },
    async setNote(target, text, host) {
      if (host !== null && host === guest.host()) return guest.ask("setNote", [target, text, null]);
      return (host === MOCK_HOST ? remote : local).setNote(target, text, null);
    },
    async setPrompt(prompt, content, host) {
      if (host !== null && host === guest.host())
        return guest.ask("setPrompt", [prompt, content, null]);
      return (host === MOCK_HOST ? remote : local).setPrompt(prompt, content, null);
    },
    async closePrompt(prompt, content, host) {
      if (host !== null && host === guest.host())
        return guest.ask("closePrompt", [prompt, content, null]);
      return (host === MOCK_HOST ? remote : local).closePrompt(prompt, content, null);
    },
    // An undo is of the host its restore was made on (37.13).
    async undoRestore(path, save, host) {
      if (host !== null && host === guest.host())
        return guest.ask("undoRestore", [path, save, null]);
      return (host === MOCK_HOST ? remote : local).undoRestore(path, save, null);
    },
    async readMention(id, host) {
      if (host !== null && host === guest.host()) return guest.ask("readMention", [id, null]);
      return (host === MOCK_HOST ? remote : local).readMention(id, null);
    },
    async openTerminal(cwd, cols, rows, onData, account, host) {
      const there = host === undefined ? useHive.getState().host : host;
      if (there !== null && there === guest.host()) {
        const id = await guest.openTerminal(cwd, cols, rows, onData, account);
        guestIds.add(id);
        return id;
      }
      const remoteHost = host === undefined ? shown() : host === MOCK_HOST;
      if (!remoteHost) return local.openTerminal(cwd, cols, rows, onData, account);
      const id = await remote.openTerminal(cwd, cols, rows, onData, account);
      remoteIds.add(id);
      return id;
    },
    // A session resumed on its own host (32.8q), as `openTerminal` opens there.
    async resumeSession(resume, cols, rows, onData, host) {
      const there = host === undefined ? useHive.getState().host : host;
      if (there !== null && there === guest.host()) return guest.resumeSession();
      if (there !== MOCK_HOST) return local.resumeSession(resume, cols, rows, onData);
      const id = await remote.resumeSession(resume, cols, rows, onData);
      remoteIds.add(id);
      return id;
    },
    // This Mac's accounts, or a host's own (27.11); a fake host after gpu-box answers none.
    async listClaudeLogins(host) {
      if (host !== undefined && host === guest.host()) return guest.ask("listClaudeLogins", [host]);
      if (host === undefined) return local.listClaudeLogins();
      if (host === MOCK_HOST) return remote.listClaudeLogins();
    },
    // A host's own Settings → Sharing (29.12): gpu-box's may be shared, this Mac's never is.
    async getSharing(host) {
      if (host === guest.host()) return guest.ask("getSharing", [host]);
      if (host === MOCK_HOST) return remote.getSharing(host);
      if (!seeded.has(host) && !joined.has(host)) return local.getSharing(host);
    },
    async setSharing(host, sharing) {
      if (host === guest.host()) return guest.ask("setSharing", [host, sharing]);
      if (host === MOCK_HOST) return remote.setSharing(host, sharing);
      if (!seeded.has(host) && !joined.has(host)) return local.setSharing(host, sharing);
    },
    async reconnectHost(host) {
      if (host === MOCK_HOST && !up && hosts.includes(host)) await connectRemote(true);
      if (host === guest.host()) await guest.reconnect();
      relink(host);
    },
    async restartRemote(host) {
      relink(host);
    },
    async byeHosts(byes) {
      if (!byes.some(([host, end]) => host === MOCK_HOST && end)) return;
      for (const channel of remoteIds) await remote.closeTerminal(channel);
    },
  } as Transport;
}
