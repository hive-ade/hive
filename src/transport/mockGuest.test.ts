import { afterEach, expect, test } from "bun:test";
import { NOWHERE } from "../presence";
import type { HostMessage, ShareRole } from "../protocol";
import { initialState, useHive } from "../store";
import { MOCK_OWNER, mockAlertFor } from "./mock";
import {
  guestMay,
  MOCK_ALICE_COMMENT,
  mockAlice,
  mockAlicePlaces,
  mockPresence,
  requestType,
} from "./mockGuest";
import { createHostsTransport, MOCK_HOST, MOCK_SHARED_REPO, MOCK_TEAMMATE } from "./mockHosts";

// `?mock=guest` (29.13c): alice's Hive on gpu-box, joined from the start, serving this user as
// a teammate of the role asked.

const ALICE = `${MOCK_TEAMMATE}@${MOCK_HOST}`;

const settle = async () => {
  for (let i = 0; i < 10; i++) await new Promise((resolve) => setTimeout(resolve, 0));
};

afterEach(() => useHive.setState(initialState, true));

/** The hosts' fake with alice's Hive joined as `role`, shown. */
async function joined(role: ShareRole) {
  const got: HostMessage[] = [];
  const transport = await createHostsTransport(null, 1, role, true);
  await transport.connect((m) => got.push(m));
  await settle();
  useHive.setState({ host: ALICE });
  return { transport, got };
}

const refusals = (got: HostMessage[]) =>
  got.flatMap((m) => (m.type === "not_allowed" ? [[m.host, m.request]] : []));

test("a request's type is its method's name in snake case", () => {
  expect(requestType("saveFile")).toBe("save_file");
  expect(requestType("createIssueWorktree")).toBe("create_issue_worktree");
  expect(requestType("push")).toBe("push");
});

test("the fake's role table: a Viewer reads, a Collaborator changes, the owner's own is hers", () => {
  expect(["listProjects", "addComment", "openFile"].map((m) => guestMay("viewer", m))).toEqual([
    true,
    true,
    true,
  ]);
  expect(["saveFile", "openTerminal", "commit"].map((m) => guestMay("viewer", m))).toEqual([
    false,
    false,
    false,
  ]);
  expect(["saveFile", "openTerminal", "commit"].map((m) => guestMay("collaborator", m))).toEqual([
    true,
    true,
    true,
  ]);
  for (const role of ["viewer", "collaborator"] as const) {
    expect(
      ["push", "createPull", "deleteSession", "addProject", "codeOpen"].map((m) =>
        guestMay(role, m),
      ),
    ).toEqual([false, false, false, false, false]);
  }
});

test("alice's Hive links with who it takes this user for, and serves her shared repository", async () => {
  const { got } = await joined("viewer");
  const links = got.filter((m) => m.type === "host_link" && m.host === ALICE);
  expect(links.at(-1)).toEqual({
    type: "host_link",
    host: ALICE,
    owner: MOCK_TEAMMATE,
    state: "connected",
    shared: true,
    you: { name: MOCK_OWNER, display: "Dev", role: "viewer" },
  });
  const projects = got.find((m) => m.type === "projects" && m.host === ALICE);
  expect(projects?.type === "projects" && projects.projects.map((p) => p.id)).toEqual([
    MOCK_SHARED_REPO,
  ]);
  // Only what the app side passes: never its welcome or settings.
  const types = got.filter((m) => m.host === ALICE).map((m) => m.type);
  expect(types).not.toContain("welcome");
  expect(types).not.toContain("settings");
  // Her comment is hers.
  const comments = got.find((m) => m.type === "comments" && m.host === ALICE);
  expect(comments?.type === "comments" && comments.comments.map((c) => [c.body, c.author])).toEqual(
    [[MOCK_ALICE_COMMENT, MOCK_TEAMMATE]],
  );
});

test("a Viewer's change is refused with not_allowed; a read is served", async () => {
  const { transport, got } = await joined("viewer");
  got.length = 0;
  await transport.saveFile(MOCK_SHARED_REPO, "README.md", "x", null);
  await transport.push(MOCK_SHARED_REPO, "main", { remote: "origin", merge: "main" });
  const run = { workflow: "CI", run: 1, branch: "b", event: "push", url: "" };
  const quote = { kind: "job_log" as const, job: "t", ...run, log: "x" };
  await transport.quoteForAgent(1, quote, 1);
  await transport.showQuote(2, quote);
  await expect(transport.openTerminal(MOCK_SHARED_REPO, 80, 24, () => {})).rejects.toThrow(
    "Not allowed",
  );
  // As 29.13b's service: its scripts are a Collaborator's; `view` and the Viewer's own seen
  // marks (29.17) are served.
  await transport.listScripts(MOCK_SHARED_REPO);
  await transport.markSeen(MOCK_SHARED_REPO, "head", ["README.md"], true);
  await transport.setView(null, true, true, NOWHERE);
  await transport.listProjects();
  await settle();
  expect(refusals(got)).toEqual([
    [ALICE, "save_file"],
    [ALICE, "push"],
    [ALICE, "quote_for_agent"],
    [ALICE, "show_quote"],
    [ALICE, "open_terminal"],
    [ALICE, "list_scripts"],
  ]);
  expect(got.some((m) => m.type === "changes" && m.host === ALICE)).toBe(true);
  expect(got.some((m) => m.type === "projects" && m.host === ALICE)).toBe(true);
});

test("what §3 never shows a teammate is refused to every role", async () => {
  for (const role of ["viewer", "collaborator"] as const) {
    const { transport, got } = await joined(role);
    got.length = 0;
    // A resume opens as an account the service picks (32.8q): the owner's alone.
    const resume = { id: "s", fork: false, cwd: MOCK_SHARED_REPO };
    await expect(transport.resumeSession(resume, 80, 24, () => {})).rejects.toThrow("Not allowed");
    await transport.listClaudeLogins(ALICE);
    await transport.listGhAccounts(null);
    await transport.getGhIdentity(null, { host: "github.com", login: "alice" });
    await transport.getSharing(ALICE);
    await transport.setSharing(ALICE, { on: false, group: "", spaces: [], people: [] });
    await settle();
    expect(refusals(got).map(([, request]) => request)).toEqual([
      "resume_session",
      "list_claude_logins",
      "list_gh_accounts",
      "get_gh_identity",
      "get_sharing",
      "set_sharing",
    ]);
    expect(got.some((m) => m.type === "claude_logins" || m.type === "gh_accounts")).toBe(false);
  }
});

test("a teammate comments as themself, and edits and deletes only their own (29.17)", async () => {
  const { transport, got } = await joined("viewer");
  await transport.listComments(MOCK_SHARED_REPO);
  await settle();
  got.length = 0;
  const errors = () =>
    got.flatMap((m) => (m.type === "error" && m.host === ALICE ? [m.message] : []));
  await transport.deleteComment(MOCK_SHARED_REPO, 1);
  await transport.editComment(MOCK_SHARED_REPO, 1, "hers, mine now");
  await settle();
  expect(errors()).toEqual([
    "Cannot delete the comment: only its author or the owner may delete it",
    "Cannot edit the comment: only its author may edit it",
  ]);
  await transport.addComment(MOCK_SHARED_REPO, "README.md", 1, 1, "mine");
  await settle();
  const last = () => {
    const all = got.filter((m) => m.type === "comments" && m.host === ALICE);
    const m = all.at(-1);
    return m?.type === "comments"
      ? m.comments.map((c) => [c.body, c.author, !!c.can_edit, !!c.can_delete])
      : [];
  };
  expect(last()).toEqual([
    [MOCK_ALICE_COMMENT, MOCK_TEAMMATE, false, false],
    ["mine", MOCK_OWNER, true, true],
  ]);
  await transport.editComment(MOCK_SHARED_REPO, 2, "mine, edited");
  await settle();
  expect(last()[1]).toEqual(["mine, edited", MOCK_OWNER, true, true]);
  await transport.deleteComment(MOCK_SHARED_REPO, 2);
  await settle();
  expect(last()).toEqual([[MOCK_ALICE_COMMENT, MOCK_TEAMMATE, false, false]]);
  expect(refusals(got)).toEqual([]);
});

test("a Collaborator's terminal runs there; alice's Hive drops this app past a cap and relinks", async () => {
  const { transport, got } = await joined("collaborator");
  const id = await transport.openTerminal(MOCK_SHARED_REPO, 80, 24, () => {});
  await settle();
  expect(got.some((m) => m.type === "terminal_opened" && m.host === ALICE)).toBe(true);
  got.length = 0;
  await transport.writeTerminal(id, "limit-link\r");
  await settle();
  const states = () => got.flatMap((m) => (m.type === "host_link" && m.host === ALICE ? [m] : []));
  expect(states().at(-1)).toEqual({
    type: "host_link",
    host: ALICE,
    owner: MOCK_TEAMMATE,
    state: "reconnecting",
    reason: `${MOCK_TEAMMATE}'s Hive on ${MOCK_HOST} dropped this app: it left more than 1024 messages unread.`,
    retry_secs: 30,
    kind: "limit",
  });
  // Down: nothing of it comes; dropped again, nothing more.
  got.length = 0;
  await transport.writeTerminal(id, "limit-link\r");
  await transport.listProjects();
  await settle();
  expect(got.filter((m) => m.host === ALICE)).toEqual([]);
  await transport.reconnectHost(ALICE);
  await settle();
  expect(states().map((m) => m.state)).toEqual(["connecting", "connected"]);
  // Its comment stays one.
  await transport.listComments(MOCK_SHARED_REPO);
  await settle();
  const comments = got.filter((m) => m.type === "comments" && m.host === ALICE).at(-1);
  expect(comments?.type === "comments" && comments.comments).toHaveLength(1);
});

test("alice's Hive lists her shared terminals, watched on her Hive and unwatched there", async () => {
  const { transport, got } = await joined("viewer");
  const listed = got.find((m) => m.type === "terminals" && m.host === ALICE);
  if (listed?.type !== "terminals") throw new Error("no terminals from alice's Hive");
  const [first] = listed.terminals;
  if (!first) throw new Error("no shared terminal");
  expect(first.worktree?.startsWith(MOCK_SHARED_REPO)).toBe(true);
  let printed = "";
  const id = await transport.watchTerminal(first.id, first.cwd, (bytes) => {
    printed += new TextDecoder().decode(bytes);
  });
  await settle();
  expect(printed).not.toBe("");
  await transport.unwatchTerminal(id);
  // Unwatched there: gone.
  await expect(transport.attachTerminal(id, () => {})).rejects.toThrow("no such terminal");
  // Asked of this Mac (null), it is this Mac's service's to answer: its own shared terminal.
  let here = "";
  const local = await transport.watchTerminal(
    first.id,
    first.cwd,
    (b) => {
      here += new TextDecoder().decode(b);
    },
    null,
  );
  await settle();
  expect(local).not.toBe(id);
  expect(here).not.toBe("");
  await transport.unwatchTerminal(local);
  await transport.unwatchTerminal(9999);
});

test("alice is somewhere in her Hive, and goes from place to place (29.15)", async () => {
  const { got } = await joined("viewer");
  const where = () =>
    got.flatMap((m) =>
      m.type === "presence" && m.host === ALICE
        ? m.people.map((p) => [p.name, p.worktree, p.tab, p.line])
        : [],
    );
  const places = mockAlicePlaces(MOCK_SHARED_REPO).map((p) => [
    MOCK_TEAMMATE,
    p.worktree,
    p.tab,
    p.line,
  ]);
  expect(where()).toEqual([places[0]]);
  for (let i = 1; i <= places.length; i++) {
    mockPresence.next();
    await settle();
  }
  // Round again after the last.
  expect(where()).toEqual([...places, places[0]]);
  expect(mockAlice("alice", { worktree: null, tab: null, line: null })).toMatchObject({
    display: "Alice Liddell",
    focused: true,
    away: false,
    reconnecting: false,
  });
});

test("alice's comment names this user: their mention comes at each join and is read once (29.17)", async () => {
  const { transport, got } = await joined("viewer");
  const mentions = () =>
    got.flatMap((m) => (m.type === "mentions" && m.host === ALICE ? [m.items] : []));
  const [first] = mentions();
  expect(first?.map((m) => [m.by, m.file, m.line, m.read])).toEqual([
    [MOCK_TEAMMATE, "README.md", 1, false],
  ]);
  got.length = 0;
  await transport.readMention("1", ALICE);
  await settle();
  expect(mentions().map((items) => items[0]?.read)).toEqual([true]);
  // Read already, or another id: nothing more.
  await transport.readMention("1", ALICE);
  await transport.readMention("9", ALICE);
  await settle();
  expect(mentions()).toHaveLength(1);
  // This Mac's service and the remote's have none to read: nothing comes.
  got.length = 0;
  await transport.readMention("1", null);
  await transport.readMention("1", MOCK_HOST);
  await settle();
  expect(got.filter((m) => m.type === "mentions")).toEqual([]);
});

test("a restore is undone on the host it was made on; not on another's Hive (37.13)", async () => {
  const { transport, got } = await joined("collaborator");
  got.length = 0;
  for (const host of [ALICE, MOCK_HOST, null]) await transport.undoRestore("/nope", 1, host);
  await settle();
  const answers = got.filter((m) => m.type === "restored" || m.type === "not_allowed");
  expect(answers.map((m) => [m.host ?? null, m.type]).sort()).toEqual(
    [
      [ALICE, "not_allowed"],
      [MOCK_HOST, "restored"],
      [null, "restored"],
    ].sort(),
  );
});

test("an agent is kept pending on the host it runs on (36.9)", async () => {
  const { transport, got } = await joined("viewer");
  got.length = 0;
  for (const host of [ALICE, MOCK_HOST, null]) {
    await transport.markAgent("gone", { kind: "keep" }, host);
  }
  await settle();
  const errors = got.filter((m) => m.type === "error");
  expect(errors.map((m) => m.host ?? null).sort()).toEqual([ALICE, MOCK_HOST, null].sort());
});

test("a joined Hive's spaces are not a teammate's to silence, whatever their role (36.15)", async () => {
  for (const role of ["viewer", "collaborator"] as const) {
    const { transport, got } = await joined(role);
    useHive.setState({ host: ALICE });
    got.length = 0;
    await transport.silenceSpace("default", { until_ms: null, except_actions: true });
    await settle();
    expect(refusals(got)).toHaveLength(1);
    expect(got.some((m) => m.type === "silences")).toBe(false);
  }
});

test("what this app is alerted for reaches alice's Hive, or the remote's, for every role (29.16)", async () => {
  const { transport, got } = await joined("viewer");
  await transport.alertFor(true, ALICE);
  expect(mockAlertFor.every).toBe(true);
  await transport.alertFor(false, MOCK_HOST);
  expect(mockAlertFor.every).toBe(false);
  await settle();
  expect(refusals(got)).toEqual([]);
});

test("what moved in alice's changes is hers to ask: a teammate's request is refused (37.16)", async () => {
  const { transport, got } = await joined("collaborator");
  got.length = 0;
  await transport.getMoved("/home/alice/projects/shop", "a.ts", "head");
  await settle();
  expect(refusals(got)).toEqual([[ALICE, "get_moved"]]);
  expect(got.filter((m) => m.type === "moved")).toEqual([]);
});

test("alice's prompts, notes and processes are hers: a teammate's request is refused (36.12)", async () => {
  const { transport, got } = await joined("collaborator");
  got.length = 0;
  await transport.getResumeCard("s", ALICE);
  await transport.setNote({ kind: "session", id: "s" }, "x", ALICE);
  await transport.setPrompt("1", "a", ALICE);
  await transport.closePrompt("1", null, ALICE);
  await transport.watchTimeline("s", null, ALICE);
  await transport.unwatchTimeline(ALICE);
  await transport.watchResources(ALICE);
  await transport.unwatchResources(ALICE);
  await transport.endProcess(7, 8, ALICE);
  await settle();
  expect(refusals(got)).toEqual([
    [ALICE, "get_resume_card"],
    [ALICE, "set_note"],
    [ALICE, "set_prompt"],
    [ALICE, "close_prompt"],
    [ALICE, "watch_timeline"],
    [ALICE, "unwatch_timeline"],
    [ALICE, "watch_resources"],
    [ALICE, "unwatch_resources"],
    [ALICE, "end_process"],
  ]);
  const hers = ["resume_card", "notes", "timeline", "resources", "process_ended"];
  expect(got.filter((m) => hers.includes(m.type))).toEqual([]);
});
