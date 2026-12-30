import { REMOTE_TYPES } from "../hosts";
import type {
  Guest,
  HostLink,
  HostMessage,
  Mention,
  PresencePerson,
  ReviewComment,
  ServiceMessage,
  ShareRole,
} from "../protocol";
import type { Transport } from ".";

// A Hive joined as a teammate (29.13c), for `?mock=remote` and `?mock=guest`: alice's Hive on
// gpu-box, shared with this user. Its fake service stands in for the owner's shared service:
// it welcomes this user with `you` and `shared`, and refuses with `not_allowed` what the role
// may not ask, as the service's role table does (29.13b, spike §3). The app only hides those.

/** Who alice's Hive takes this user for (29.13c): this Mac's login, as alice's list names it. */
export const mockGuest = (name: string, role: ShareRole): Guest => ({
  name,
  display: "Dev",
  role,
});

/**
 * The review comment alice left on her worktree (29.13c): only she, its author and the owner,
 * edits or deletes it (29.17).
 */
export const MOCK_ALICE_COMMENT = "Keep the header sticky";

/**
 * Where alice goes in her Hive (29.15), one place after another (`mockPresence.next`): a file
 * at its first line, further down it, the same file of another worktree, then a terminal there.
 * Places in `repo`'s worktrees, as `presence` names them.
 */
export function mockAlicePlaces(repo: string): Pick<PresencePerson, "worktree" | "tab" | "line">[] {
  const redesign = `${repo}/.claude/worktrees/redesign`;
  const server = { kind: "file", path: "src/server.ts" } as const;
  return [
    { worktree: repo, tab: server, line: 1 },
    { worktree: repo, tab: server, line: 200 },
    { worktree: redesign, tab: { kind: "file", path: "README.md" }, line: 1 },
    { worktree: redesign, tab: { kind: "terminal" }, line: null },
  ];
}

/** Alice in presence at `place`: her app, focused. */
export const mockAlice = (
  owner: string,
  place: Pick<PresencePerson, "worktree" | "tab" | "line">,
): PresencePerson => ({
  name: owner,
  display: "Alice Liddell",
  app: "alice-laptop",
  color: 6,
  ...place,
  focused: true,
  away: false,
  reconnecting: false,
});

/**
 * Moves alice to her next place (29.15) in the Hive joined last, for the e2e (a click or a key
 * would stop a follow); nothing before one is joined.
 */
export const mockPresence = { next: () => {} };

/** The requests that change things (spike §3, rows 3 to 6): refused to a Viewer. */
const CHANGES = [
  "openTerminal",
  "listScripts",
  "validateWorktreeName",
  "planBringBack",
  "createWorktree",
  "createIssueWorktree",
  "removeWorktree",
  "renameWorktree",
  "createReview",
  "bringBack",
  "discardReview",
  "stageFiles",
  "commit",
  "saveFile",
  "createFile",
  "renameFile",
  "moveFile",
  "deleteFile",
  "createFolder",
  "editTable",
] as const satisfies readonly (keyof Transport)[];

/**
 * The owner's own requests (spike §3, rows 7 and 8, D29.4, D29.9), and what §3 never shows a
 * teammate (Claude logins, `gh` accounts, Settings → Sharing): refused to every teammate.
 */
const OWNERS = [
  "listClaudeLogins",
  "listWorkflows",
  "getPushTarget",
  "listHunks",
  "applyHunk",
  "listDirs",
  "locateSession",
  "listGhAccounts",
  "getGhIdentity",
  "getSharing",
  "setSharing",
  "addProject",
  "removeProject",
  "initGit",
  "createProject",
  "createDir",
  "createSpace",
  "updateSpace",
  "deleteSpace",
  "silenceSpace",
  "switchGhAccount",
  "actOnPull",
  "quoteForAgent",
  "showQuote",
  "createPull",
  "runWorkflow",
  "push",
  "actOnRun",
  "deleteSession",
  "moveSession",
  // Its terminal opens as an account the service picks (32.8q), an owner's choice (§3).
  "resumeSession",
  // Their prompts and notes (36.12).
  "getMoved",
  "getResumeCard",
  // What they used (37.10).
  "getUsageHistory",
  "setNote",
  // Claude's prompts open in Hive (38.11).
  "setPrompt",
  "closePrompt",
  // The turn history and its restores (37.13).
  "listTurns",
  "planRestore",
  "restore",
  "undoRestore",
  // Their archived worktrees, and what the others take on disk (38.13).
  "planArchive",
  "archiveWorktree",
  "listArchives",
  "planArchiveRestore",
  "restoreArchive",
  "deleteArchive",
  "measureWorktrees",
  // What their agents did (37.8).
  "watchTimeline",
  "unwatchTimeline",
  // Their language servers (30.2a, 38.21d).
  "codeOpen",
  "codeEdit",
  "codeClose",
  "trustProject",
  // Their processes (37.7).
  "watchResources",
  "unwatchResources",
  "endProcess",
] as const satisfies readonly (keyof Transport)[];

/** A request's type on the wire, from its method's name: `saveFile` is `save_file`. */
export const requestType = (method: string) =>
  method.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

/** Whether `role` may ask `method` of the Hive it joined, as the fake's role table says. */
export function guestMay(role: ShareRole, method: string): boolean {
  if ((OWNERS as readonly string[]).includes(method)) return false;
  return role === "collaborator" || !(CHANGES as readonly string[]).includes(method);
}

/** How alice's Hive is reached: what the hosts' fake gives it. */
export type GuestLinks = {
  /** Sends a message to the UI, a link's state or the joined Hive's own. */
  send: (message: HostMessage) => void;
  /** This Mac's login: who alice's list names. */
  login: string;
  role: ShareRole;
  /** Whose Hive it is, and the repository of hers that holds her comment. */
  owner: string;
  repo: string;
};

/**
 * Alice's Hive as `service` serves it, once joined under the link's name `host`: linked, it
 * passes on what the app side passes (`REMOTE_TYPES`), with alice's own comments named hers.
 */
export function guestHive(service: Transport, links: GuestLinks) {
  let host: string | null = null;
  let up = false;
  let seeded = false;
  /** The comments this user wrote, by worktree and id: theirs to edit and delete (29.17). */
  const mine = new Set<string>();
  /** Each worktree's comments as the service last sent them. */
  const known = new Map<string, ReviewComment[]>();
  const later = (message: HostMessage) => setTimeout(() => links.send(message), 0);
  /** Alice's comment names this user (29.17): their one mention, sent after each join. */
  let mention: Mention | null = null;
  const sendMentions = () => {
    if (mention) later({ type: "mentions", items: [mention], host } as HostMessage);
  };
  const status = (link: HostLink) =>
    later({ type: "host_link", host, owner: links.owner, ...link } as HostMessage);
  const author = (path: string, c: ReviewComment) =>
    mine.has(`${path}\n${c.id}`) ? links.login : links.owner;
  // Where alice is (29.15): her places, one after another.
  const places = mockAlicePlaces(links.repo);
  let place = 0;
  const presence = () => {
    const people = [mockAlice(links.owner, places[place % places.length] as (typeof places)[0])];
    later({ type: "presence", people, host } as HostMessage);
  };
  const fromService = (message: ServiceMessage) => {
    if (!up || host === null) return;
    if (message.type === "welcome") {
      const you = mockGuest(links.login, links.role);
      status({ state: "connected", shared: true, you });
      mockPresence.next = () => {
        place += 1;
        presence();
      };
      presence();
      // After its welcome, as the service sends them (29.17).
      return sendMentions();
    }
    if (!(REMOTE_TYPES as readonly string[]).includes(message.type)) return;
    if (message.type === "comments") {
      known.set(message.path, message.comments);
      const comments = message.comments.map((c) => {
        const own = mine.has(`${message.path}\n${c.id}`);
        return { ...c, author: author(message.path, c), can_edit: own, can_delete: own };
      });
      return links.send({ ...message, comments, host });
    }
    links.send({ ...message, host });
  };
  const refuse = (method: string) => {
    later({ type: "not_allowed", request: requestType(method), host } as HostMessage);
  };
  return {
    /** The link's name while joined, else null. */
    host: () => host,
    /** Joins it as `name`: it links and welcomes this user. */
    async join(name: string) {
      host = name;
      up = true;
      status({ state: "connecting" });
      // Alice's own comment on her worktree, there before this user came, naming them.
      const at = { worktree: links.repo, comment: 1, file: "README.md", line: 1 };
      mention ??= { id: "1", ...at, by: links.owner, ms: Date.now(), read: false };
      await service.connect(fromService);
      if (!seeded) {
        seeded = true;
        await service.addComment(links.repo, "README.md", 1, 1, MOCK_ALICE_COMMENT);
      }
    },
    /** Alice's Hive drops this app past one of its caps (D29.10): it tries again, with why. */
    drop() {
      if (!up) return;
      up = false;
      const reason = `${links.owner}'s Hive on ${host?.slice(links.owner.length + 1)} dropped this app: it left more than 1024 messages unread.`;
      status({ state: "reconnecting", reason, retry_secs: 30, kind: "limit" });
    },
    /** Reconnect: a dropped link joins again. */
    async reconnect() {
      if (!up && host !== null) await this.join(host);
    },
    /** Asks `method` of alice's Hive, or answers `not_allowed` as its service would. */
    ask(method: keyof Transport, args: unknown[]): Promise<void> {
      if (!guestMay(links.role, method)) return Promise.resolve(refuse(method));
      // Their own mention, read (29.17): alice's Hive keeps it so and says so.
      if (method === "readMention") {
        if (mention && mention.id === args[0] && !mention.read) {
          mention = { ...mention, read: true };
          sendMentions();
        }
        return Promise.resolve();
      }
      // Someone else's comment: its author's to edit, its author's or the owner's to delete.
      if (method === "editComment" || method === "deleteComment") {
        const [path, id] = args as [string, number];
        if (!mine.has(`${path}\n${id}`)) {
          const message =
            method === "editComment"
              ? "Cannot edit the comment: only its author may edit it"
              : "Cannot delete the comment: only its author or the owner may delete it";
          later({ type: "error", message, host } as HostMessage);
          return Promise.resolve();
        }
      }
      if (method === "addComment") {
        const path = args[0] as string;
        const next = Math.max(0, ...(known.get(path) ?? []).map((c) => c.id)) + 1;
        mine.add(`${path}\n${next}`);
      }
      return (service[method] as (...args: unknown[]) => Promise<void>)(...args);
    },
    /** Resumes a session there (32.8q): the owner's alone, so refused. */
    async resumeSession(): Promise<number> {
      refuse("resumeSession");
      throw new Error("Not allowed");
    },
    /** Opens a terminal there: a Collaborator's, as the owner; a Viewer is refused. */
    async openTerminal(...args: Parameters<Transport["openTerminal"]>) {
      if (!guestMay(links.role, "openTerminal")) {
        refuse("openTerminal");
        throw new Error("Not allowed");
      }
      return service.openTerminal(...args);
    },
  };
}
