import { pickTheme } from "../theme";
import { expect, type Locator, type Page, type Shot, state, test } from "./shots";

// The design inventory of the sidebar, the title bar and the status bar (33.1, for 33.3's pass):
// every state of `Sidebar.tsx`, `SpaceSwitcher.tsx`, `Hosts.tsx`, `TitleBar.tsx`, `StatusBar.tsx`
// and `Presence.tsx` the mock reaches, on macOS' layout (`chrome-linux.inv.ts` has the other).

const AREA = "chrome";

// One wall clock for every run, so the times the rows count ("42s", "1m", "resets 17:00") are
// the same in every picture; timers still run.
const NOW = new Date("2026-12-19T15:00:00-03:00").getTime();
test.beforeEach(async ({ page }) => {
  await page.clock.setFixedTime(new Date(NOW));
});

const sidebar = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const titlebar = (page: Page) => page.locator("header.titlebar");
const statusbar = (page: Page) => page.locator("footer.statusbar");
const worktree = (page: Page, name: string) =>
  sidebar(page).locator(".tree-row.worktree", { hasText: name });
const project = (page: Page, name: string) =>
  sidebar(page).locator(".tree-row.project", { hasText: name });

/** The tree's rows alone, without the empty part under them. */
const list = (page: Page) => sidebar(page).locator(".sidebar-tree > ul");

/** The pointer where nothing reacts to it: the middle of the terminals' area. */
const park = (page: Page) => page.mouse.move(660, 520);

/**
 * The keyboard's focus on `target`, with its ring: WebKit's Tab skips buttons, so a key first
 * (the focus ring follows the keyboard), then the focus itself.
 */
async function ring(page: Page, target: Locator) {
  await park(page);
  await page.keyboard.press("Shift");
  await target.focus();
}

/** Service messages as the app takes them (`connect.ts`): the alerts and the store follow. */
async function send(page: Page, ...messages: object[]) {
  await page.evaluate(async (messages) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    for (const message of messages) onMessage(message);
  }, messages);
}

/** Alerts as `notify` leaves them in the bell's inbox (`store.ts` `addToInbox`), oldest first. */
async function addToInbox(page: Page, ...items: object[]) {
  await page.evaluate(async (items) => {
    const url = "/src/store.ts";
    const { addToInbox } = await import(/* @vite-ignore */ url);
    for (const item of items) addToInbox(item);
  }, items);
}

/** Changes the store directly, for what no service message of the mock sets. */
async function patch(page: Page, part: object) {
  await page.evaluate(async (part) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState(part);
  }, part);
}

/** A terminal in the worktree `name`, as the tab bar's "+" opens one; the keyboard is in it. */
async function terminalIn(page: Page, name: string) {
  await sidebar(page).getByRole("button", { name, exact: true }).first().click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".xterm-helper-textarea").last()).toBeFocused();
}

/** Types `line` and Enter into the focused terminal. */
async function type(page: Page, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

/** A fake agent in a new terminal of `name`, moved to `agentState` when given. */
async function agentIn(page: Page, name: string, agentState?: string) {
  const agents = sidebar(page).locator(".tree-row.agent");
  const count = await agents.count();
  await terminalIn(page, name);
  await type(page, "claude");
  await expect(agents).toHaveCount(count + 1);
  if (agentState) await moveTo(page, agentState);
}

/** Moves the agent of the focused terminal to `agentState`, once its row says so. */
async function moveTo(page: Page, agentState: string) {
  await type(page, `state ${agentState}`);
  await expect(
    sidebar(page).locator(`.tree-row.agent[data-selected=true] [data-state=${agentState}]`).first(),
  ).toBeVisible();
}

/** Shows the space `name` ("Default · gpu-box") from the switcher. */
async function pickSpace(page: Page, name: string) {
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name, exact: true }).click();
}

const worktreeOf = (path: string, name: string, status: object | null = null) => ({
  id: path,
  name,
  path,
  branch: name,
  main: name === "main",
  claude: name !== "main",
  status,
});
const health = (
  ahead: number,
  behind: number,
  changes: number,
  added: number,
  removed: number,
) => ({
  ahead,
  behind,
  changes,
  added,
  removed,
  merged: false,
});

// ---------------------------------------------------------------------------------------------
// The sidebar's header and the tree
// ---------------------------------------------------------------------------------------------

state(AREA, "the window and the sidebar as they start", "/", async (page, shot) => {
  await park(page);
  await shot("window-default");
  await shot("sidebar-default", sidebar(page), 0);
  await shot("sidebar-header", sidebar(page).locator(".bar"), 6);
});

state(AREA, "the sidebar header's buttons hovered and focused", "/", async (page, shot) => {
  const header = sidebar(page).locator(".bar");
  await page.getByTitle("Refresh worktrees").hover();
  await shot("sidebar-header-refresh-hover", header, 6);
  await page.getByTitle(/^Add project/).hover();
  await shot("sidebar-header-add-hover", header, 6);
  await page.getByRole("combobox", { name: "Space" }).hover();
  await shot("sidebar-header-space-hover", header, 6);
  await park(page);
  // The keyboard's focus ring on each of the three.
  await ring(page, page.getByRole("combobox", { name: "Space" }));
  await shot("sidebar-header-space-focus", header, 6);
  await ring(page, page.getByTitle("Refresh worktrees"));
  await shot("sidebar-header-refresh-focus", header, 6);
  await ring(page, page.getByTitle(/^Add project/));
  await shot("sidebar-header-add-focus", header, 6);
});

state(AREA, "tree rows selected, hovered and focused", "/", async (page, shot) => {
  const tree = list(page);
  await project(page, "shop").getByRole("button", { name: "shop", exact: true }).click();
  await park(page);
  await shot("tree-project-selected", tree, 0);
  await worktree(page, "fix-login").locator(".row-main").click();
  await park(page);
  await shot("tree-worktree-selected", tree, 0);
  // Hovered: the row's tint and the worktree's "new chat" plus.
  await worktree(page, "feat-checkout").locator(".row-main").hover();
  await shot("tree-worktree-hover", tree, 0);
  await worktree(page, "feat-checkout").locator(".new-chat").hover();
  await shot("tree-new-chat-hover", tree, 0);
  await project(page, "api").locator(".row-main").hover();
  await shot("tree-project-hover", tree, 0);
  await project(page, "api").locator(".chevron").hover();
  await shot("tree-chevron-hover", tree, 0);
  await park(page);
  // The keyboard: ↓ from the selected worktree moves the focus ring.
  await ring(page, worktree(page, "fix-login").locator(".row-main"));
  await page.keyboard.press("ArrowDown");
  await shot("tree-worktree-focus", tree, 0);
  await page.keyboard.press("ArrowDown");
  await shot("tree-project-focus", tree, 0);
  await ring(page, page.getByRole("button", { name: "Collapse api" }));
  await shot("tree-chevron-focus", tree, 0);
  // The row's "+" shows while the keyboard is in the row.
  await ring(page, worktree(page, "refactor-auth").locator(".row-main"));
  await worktree(page, "refactor-auth").locator(".new-chat").focus();
  await shot("tree-new-chat-focus", tree, 0);
});

state(AREA, "projects collapsed", "/", async (page, shot) => {
  await page.getByRole("button", { name: "Collapse shop" }).click();
  await park(page);
  await shot("tree-project-collapsed", list(page), 0);
  await page.getByRole("button", { name: "Collapse api" }).click();
  await park(page);
  await shot("tree-all-collapsed", list(page), 0);
});

state(AREA, "no projects", "/?mock=empty", async (page, shot) => {
  await park(page);
  await shot("window-empty");
  await shot("tree-empty", sidebar(page), 0);
});

/**
 * A state of a page with remote hosts (`?mock=remote`, `?mock=guest`): its status bar never says
 * "connected" (one item sums up every link), which is what the harness waits for, so the page is
 * opened as one without a service and themed here once the links are in.
 */
function remote(title: string, url: string, reach: (page: Page, shot: Shot) => Promise<void>) {
  state(
    AREA,
    title,
    url,
    async (page, shot, theme) => {
      await expect(page.locator(".hosts-item")).toHaveAttribute("data-status", /.+/);
      await expect(sidebar(page).getByRole("button", { name: "fix-login" })).toBeVisible();
      await pickTheme(page, theme.id);
      await reach(page, shot);
    },
    { connected: false },
  );
}

/** Shows `projects` in the Default space, as the service's `projects` and `spaces` would. */
async function setProjects(page: Page, projects: { id: string }[]) {
  const env = { git_name: null, git_email: null, gh_account: null, claude_account: null };
  const ids = projects.map((p) => p.id);
  await send(
    page,
    { type: "projects", projects },
    {
      type: "spaces",
      spaces: [{ id: "default", name: "Default", projects: ids, env }],
      current: "default",
    },
  );
}

const repo = (name: string, worktrees: object[], extra: object = {}) => {
  const path = `/home/user/projects/${name}`;
  return { id: path, name, path, worktrees, error: null, group: false, parent: null, ...extra };
};

state(AREA, "every worktree badge and health mark", "/", async (page, shot) => {
  const at = "/home/user/projects/badges";
  const wt = (name: string, status: object | null, extra: object = {}) => ({
    ...worktreeOf(name === "main" ? at : `${at}/.claude/worktrees/${name}`, name, status),
    ...extra,
  });
  const merged = { ...health(0, 0, 0, 0, 0), merged: true };
  const worktrees = [
    wt("main", health(0, 0, 0, 0, 0)),
    wt("ahead", health(3, 0, 0, 0, 0)),
    wt("behind", health(0, 12, 0, 0, 0)),
    wt("lines", health(3, 1, 2, 4, 1)),
    wt("big", health(128, 342, 96, 12840, 9310)),
    wt("files", health(0, 0, 2, 0, 0)),
    wt("merged", merged),
    wt("unknown", null),
    wt("pr-open", health(1, 0, 0, 0, 0)),
    wt("pr-draft", health(2, 0, 1, 10, 2)),
    wt("pr-merged", merged),
    wt("pr-closed", health(4, 9, 0, 0, 0)),
    wt("review-main", health(2, 0, 0, 0, 0), { review_of: at }),
  ];
  const pull = (number: number, name: string, pullState: string) => ({
    number,
    title: name,
    url: `https://github.com/user/badges/pull/${number}`,
    state: pullState,
    branch: name,
    base: "main",
    author: "mock-work",
    review: null,
    checks: null,
    updated_at: "2026-09-27T09:00:00Z",
    worktree: `${at}/.claude/worktrees/${name}`,
  });
  const run = (id: number, name: string, check: string, status: string) => ({
    id,
    number: id - 200,
    workflow: "CI",
    title: name,
    branch: name,
    event: "pull_request",
    state: check,
    status,
    url: `https://github.com/user/badges/actions/runs/${id}`,
    created_at: "2026-09-27T09:00:00Z",
    started_at: "2026-09-27T09:00:05Z",
    updated_at: "2026-09-27T09:04:35Z",
    worktree: `${at}/.claude/worktrees/${name}`,
  });
  await setProjects(page, [repo("badges", worktrees)]);
  // The app asks the fake service for the new project's pull requests and runs; ours come after
  // its answer, so they are sent until they stay.
  await expect(async () => {
    await send(
      page,
      {
        type: "pulls",
        project: at,
        repo: null,
        mine: [
          pull(12, "pr-open", "open"),
          pull(9, "pr-draft", "draft"),
          pull(5, "pr-merged", "merged"),
          pull(7, "pr-closed", "closed"),
        ],
        review: [],
        fetched_ms: 0,
        error: null,
      },
      {
        type: "runs",
        project: at,
        branch: null,
        runs: [
          run(301, "pr-open", "passing", "success"),
          run(302, "pr-draft", "running", "in_progress"),
          run(303, "pr-merged", "skipped", "cancelled"),
          run(304, "pr-closed", "failing", "failure"),
        ],
        fetched_ms: 0,
        error: null,
      },
    );
    await expect(sidebar(page).locator(".pull-badge")).toHaveCount(4, { timeout: 500 });
    await expect(sidebar(page).locator(".run-badge")).toHaveCount(4, { timeout: 500 });
  }).toPass();
  await park(page);
  await shot("tree-badges", list(page), 0);
  await sidebar(page).locator(".pull-badge").first().hover();
  await shot("tree-badge-pull-hover", worktree(page, "pr-open"), 4);
  // At the sidebar's narrowest and widest (200 and 440 px).
  await patch(page, { sidebarWidth: 200 });
  await park(page);
  await shot("tree-badges-narrow", list(page), 0);
  await patch(page, { sidebarWidth: 440 });
  await shot("tree-badges-wide", list(page), 0);
});

state(AREA, "long names, short names and a project that failed", "/", async (page, shot) => {
  const long = "a-project-with-a-very-long-name-that-does-not-fit-the-sidebar";
  const at = `/home/user/projects/${long}`;
  const branch = "feature/a-very-long-branch-name-that-goes-on-and-on-and-on";
  await setProjects(page, [
    repo(long, [
      worktreeOf(at, "main", health(0, 0, 0, 0, 0)),
      worktreeOf(`${at}/.claude/worktrees/long`, branch, health(3, 1, 2, 4, 1)),
      worktreeOf(`${at}/.claude/worktrees/long-clean`, `${branch}-clean`, null),
    ]),
    repo("x", [worktreeOf("/home/user/projects/x", "m", health(0, 0, 0, 0, 0))]),
    repo("プロジェクト", [worktreeOf("/home/user/projects/プロジェクト", "ブランチ-修正", null)]),
    repo("broken", [], {
      error:
        "cannot list the worktrees of /home/user/projects/broken: fatal: not a git repository (or any of the parent directories): .git",
    }),
  ]);
  await expect(project(page, "broken")).toBeVisible();
  await park(page);
  await shot("tree-long-names", list(page), 0);
  await patch(page, { sidebarWidth: 200 });
  await shot("tree-long-names-narrow", list(page), 0);
});

state(AREA, "many projects scroll", "/", async (page, shot) => {
  const projects = Array.from({ length: 30 }, (_, i) => {
    const name = `service-${String(i + 1).padStart(2, "0")}`;
    const at = `/home/user/projects/${name}`;
    return repo(name, [
      worktreeOf(at, "main", health(0, 0, 0, 0, 0)),
      worktreeOf(`${at}/.claude/worktrees/fix`, "fix", health(i % 4, i % 3, i % 5, i * 3, i)),
    ]);
  });
  await setProjects(page, projects);
  await expect(project(page, "service-30")).toHaveCount(1);
  await park(page);
  await shot("tree-many-projects", sidebar(page), 0);
  // Scrolled: the header stays, the scrollbar shows where.
  await sidebar(page)
    .locator(".sidebar-tree")
    .evaluate((el) => {
      el.scrollTop = 600;
    });
  await sidebar(page).locator(".sidebar-tree").hover();
  await shot("tree-many-projects-scrolled", sidebar(page), 0);
});

state(AREA, "a group, a folder project and a review worktree", "/", async (page, shot) => {
  const add = async (folder: string) => {
    await page.getByTitle(/^Add project/).click();
    const dialog = page.getByRole("dialog", { name: "Add project" });
    const field = dialog.getByLabel("Folder", { exact: true });
    await field.fill(folder);
    await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
    await field.press("Enter");
    await expect(dialog).toHaveCount(0);
  };
  await add("/home/user/work");
  await expect(sidebar(page).getByRole("button", { name: "backend", exact: true })).toBeVisible();
  await add("/home/user/projects/notes");
  await expect(sidebar(page).getByRole("button", { name: "notes", exact: true })).toBeVisible();
  // A review of shop's main (27.4), under it.
  await sidebar(page).getByRole("button", { name: "main", exact: true }).first().click({
    button: "right",
  });
  await page.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Create review" }).click();
  await expect(sidebar(page).locator(".review-badge")).toBeVisible();
  await park(page);
  await shot("tree-group-folder-review", list(page), 0);
  // The group's own "+" (a chat in its folder), on hover.
  await project(page, "work").locator(".row-main").hover();
  await shot("tree-group-hover", project(page, "work"), 4);
});

state(AREA, "the tree's context menus", "/", async (page, shot) => {
  const menu = page.getByRole("menu");
  await project(page, "shop").locator(".row-main").click({ button: "right" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("tree-menu-project", menu, 40);
  await page.keyboard.press("Escape");
  await worktree(page, "fix-login").locator(".row-main").click({ button: "right" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("tree-menu-worktree", menu, 40);
  await page.keyboard.press("Escape");
  await sidebar(page).getByRole("button", { name: "main", exact: true }).first().click({
    button: "right",
  });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("tree-menu-main-worktree", menu, 40);
});

// ---------------------------------------------------------------------------------------------
// Agents, subagents and background commands
// ---------------------------------------------------------------------------------------------

state(AREA, "agents in every state of the mock", "/?mock=states", async (page, shot) => {
  await expect(sidebar(page).locator(".tree-row.agent")).toHaveCount(7);
  await park(page);
  await shot("window-states");
  await shot("tree-states", list(page), 0);
  await patch(page, { sidebarWidth: 200 });
  await shot("tree-states-narrow", list(page), 0);
  await patch(page, { sidebarWidth: 440 });
  await shot("tree-states-wide", list(page), 0);
  await patch(page, { sidebarWidth: 264 });
  // Collapsed, a node shows the most urgent state inside.
  await page.getByRole("button", { name: "Collapse fix-login" }).click();
  await page.getByRole("button", { name: "Collapse refactor-auth" }).click();
  await park(page);
  await shot("tree-states-worktrees-collapsed", list(page), 0);
  await page.getByRole("button", { name: "Collapse shop" }).click();
  await page.getByRole("button", { name: "Collapse api" }).click();
  await park(page);
  await shot("tree-states-projects-collapsed", list(page), 0);
});

state(
  AREA,
  "the states the mock's agents lack, and a seen one",
  "/?mock=states",
  async (page, shot) => {
    await expect(sidebar(page).locator(".tree-row.agent")).toHaveCount(7);
    const status = (id: string, agentState: string, urgency: number, extra: object = {}) => ({
      type: "agent_state",
      id,
      state: agentState,
      urgency,
      pending: true,
      interrupted: false,
      alert: null,
      notify: false,
      subagents: [],
      activity: null,
      since_ms: NOW - 60_000,
      ...extra,
    });
    // api's agents: waiting for plan approval, for an answer, an unseen and a seen "waiting for
    // you" (15.6), as the service would send them.
    await send(
      page,
      status("mock-state-4", "waiting_plan", 7),
      status("mock-state-5", "waiting_answer", 6),
      status("mock-state-6", "waiting_you", 4),
      status("mock-state-7", "waiting_you", 4, { pending: false }),
    );
    await expect(sidebar(page).locator(".state-icon[data-state=waiting_plan]")).toHaveCount(1);
    await park(page);
    await shot("tree-states-more", list(page).locator("> li").nth(1), 0);
  },
);

state(
  AREA,
  "an agent row selected, hovered, focused, named and badged",
  "/",
  async (page, shot) => {
    await agentIn(page, "fix-login");
    await type(page, "title Fix the login redirect on Safari");
    await type(page, "hive badge api");
    await expect(sidebar(page).locator(".tree-row.agent .label-badge")).toHaveText("api");
    await agentIn(page, "fix-login", "waiting_permission");
    const agents = sidebar(page).locator(".tree-row.agent");
    await expect(agents.first()).toContainText("Fix the login redirect");
    await expect(agents.first().locator(".label-badge")).toHaveText("api");
    const node = worktree(page, "fix-login").locator("xpath=..");
    await park(page);
    // The second agent's terminal shows: its row is the selected one.
    await shot("tree-agent-selected", node, 0);
    await agents.first().hover();
    await shot("tree-agent-hover", node, 0);
    await ring(page, agents.first().locator(".row-main"));
    await shot("tree-agent-focus", node, 0);
    // Dragged over its neighbour: the line where it would land (8.2).
    await agents.first().evaluate((from) => {
      const data = new DataTransfer();
      from.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer: data }));
      (window as { dragged?: DataTransfer }).dragged = data;
    });
    const over = (after: boolean) =>
      agents.nth(1).evaluate((to, after) => {
        const box = to.getBoundingClientRect();
        const dataTransfer = (window as { dragged?: DataTransfer }).dragged;
        const clientY = after ? box.bottom - 2 : box.top + 2;
        to.dispatchEvent(
          new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer, clientY }),
        );
      }, after);
    await over(true);
    await expect(agents.nth(1)).toHaveAttribute("data-drop", "after");
    await shot("tree-agent-drop-after", node, 0);
    await over(false);
    await expect(agents.nth(1)).toHaveAttribute("data-drop", "before");
    await shot("tree-agent-drop-before", node, 0);
  },
);

state(AREA, "an agent's background commands", "/?mock=states", async (page, shot) => {
  await expect(sidebar(page).locator(".tree-row.agent")).toHaveCount(7);
  // refactor-auth's working agent with a subagent and background commands (28.8), as the service
  // sends them: the mock's typed `bg-start` loses the state's time.
  const command = (id: string, text: string, extra: object = {}) => ({
    id,
    kind: "shell",
    command: text,
    description: null,
    by: null,
    since_ms: NOW - 75_000,
    ...extra,
  });
  const ended = (status: string, exit: number | null, alert = "quiet") => ({
    ended: { status, exit, ms: NOW - 2_000, alert },
  });
  const working = (background: object[]) => ({
    type: "agent_state",
    id: "mock-state-6",
    state: "working",
    urgency: 2,
    pending: false,
    interrupted: false,
    alert: null,
    notify: false,
    activity: "Run the API tests",
    since_ms: NOW - 9 * 60_000,
    subagents: [
      {
        id: "s1",
        agent_type: "Explore",
        teammate_name: null,
        state: "working",
        worktree: null,
        activity: "Reading src/api/routes.ts",
        since_ms: NOW - 42_000,
      },
    ],
    background,
  });
  const long = "cargo test --workspace --locked -- --nocapture --test-threads 1";
  await send(
    page,
    working([
      command("b1", "npm run dev", { description: "Start the dev server" }),
      command("b2", "make build"),
      command("b3", long, { by: "s1" }),
      command("b4", "tail -f log/api.log", { kind: "monitor", by: "gone" }),
      command("b5", "", { kind: "monitor" }),
    ]),
  );
  const lines = sidebar(page).locator(".background-line");
  await expect(lines).toHaveCount(5);
  const node = worktree(page, "refactor-auth").locator("xpath=..");
  await park(page);
  await shot("tree-background-running", node, 0);
  await send(
    page,
    working([
      command("b1", "npm run dev", ended("completed", 0)),
      command("b2", "make build", ended("completed", 3, "failed")),
      command("b3", long, ended("failed", null, "failed")),
      command("b4", "tail -f log/api.log", { kind: "monitor", ...ended("stopped", null) }),
      command("b5", "sleep 600", ended("unknown", null)),
    ]),
  );
  await expect(lines.nth(4).locator(".subagent-time")).toHaveText("ended");
  await shot("tree-background-ended", node, 0);
});

// ---------------------------------------------------------------------------------------------
// The sidebar's edge
// ---------------------------------------------------------------------------------------------

state(AREA, "the sidebar's resize handle and its widths", "/?mock=states", async (page, shot) => {
  await expect(sidebar(page).locator(".tree-row.agent")).toHaveCount(7);
  const handle = page.getByRole("separator", { name: "Resize the sidebar" });
  // The edge's whole height: its line starts below the sidebar's bar (36.7).
  await handle.hover();
  await shot("sidebar-resize-hover", handle, 24);
  await ring(page, handle);
  await shot("sidebar-resize-focus", handle, 24);
  await handle.blur();
  await patch(page, { sidebarWidth: 200 });
  await park(page);
  await shot("window-sidebar-narrowest");
  await patch(page, { sidebarWidth: 440 });
  await shot("window-sidebar-widest");
});

// ---------------------------------------------------------------------------------------------
// The space switcher
// ---------------------------------------------------------------------------------------------

const switcher = (page: Page) => page.getByRole("combobox", { name: "Space" });
const spaces = (page: Page) => page.locator(".space-list");

/** A space made through the switcher's "New space…" on this Mac. */
async function newSpace(page: Page, name: string) {
  await switcher(page).click();
  await page.getByRole("option", { name: "New space…" }).click();
  const dialog = page.getByRole("dialog", { name: "New space" });
  await dialog.getByLabel("Name", { exact: true }).fill(name);
  await dialog.getByRole("button", { name: /^Create/ }).click();
  await expect(dialog).toHaveCount(0);
}

state(AREA, "the space switcher on this Mac", "/", async (page, shot) => {
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await park(page);
  await shot("switcher-one-space", spaces(page), 40);
  await page.keyboard.press("ArrowDown");
  await shot("switcher-action-active", spaces(page), 40);
  await page.keyboard.press("Escape");
  // More spaces, one with a long name: the trigger and the list at 264 px.
  await newSpace(page, "Work");
  await newSpace(page, "Client: a space with a very long name that does not fit");
  await expect(switcher(page)).toContainText("Client");
  await park(page);
  await shot("switcher-trigger-long-name", sidebar(page).locator(".bar"), 6);
  await shot("tree-empty-space", sidebar(page), 0);
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await shot("switcher-spaces", spaces(page), 40);
  await page.getByRole("option", { name: "Work", exact: true }).hover();
  await shot("switcher-space-hover", spaces(page), 40);
});

remote("the space switcher with a remote host", "/?mock=remote", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await park(page);
  await shot("switcher-remote", spaces(page), 40);
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  await expect(sidebar(page).getByRole("button", { name: "models", exact: true })).toBeVisible();
  await park(page);
  // A remote space: the trigger names its host, the tree is the host's.
  await shot("window-remote-space");
  await shot("sidebar-remote-space", sidebar(page), 0);
  await switcher(page).click();
  await shot("switcher-remote-shown", spaces(page), 40);
});

remote("the switcher with 3 hosts, one down", "/?mock=remote&hosts=3", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("1 of 3 hosts down");
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await park(page);
  await shot("switcher-3-hosts", spaces(page), 40);
});

remote("the switcher with 50 hosts", "/?mock=remote&hosts=50", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("15 of 50 hosts down");
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await park(page);
  // Many hosts: a filter, the shown host's section open, the others collapsed.
  await shot("switcher-50-hosts", spaces(page), 40);
  await spaces(page).locator(".space-host", { hasText: "build-06" }).click();
  await spaces(page).locator(".space-host", { hasText: "build-03" }).click();
  await spaces(page).locator(".space-host", { hasText: "build-05" }).click();
  await park(page);
  await shot("switcher-50-hosts-opened", spaces(page), 40);
  const filter = page.getByRole("combobox", { name: "Filter spaces" });
  await filter.fill("work");
  await shot("switcher-50-hosts-filter", spaces(page), 40);
  await filter.fill("nothing-like-this");
  await shot("switcher-50-hosts-no-match", spaces(page), 40);
});

remote("a host with a long name and a long reason", "/?mock=remote", async (page, shot) => {
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  const host = "visus-vps-production-eu";
  await send(
    page,
    {
      type: "host_link",
      host,
      state: "disconnected",
      reason: "version",
      kind: "version",
      version: "0.34.0",
      app_version: "0.35.0",
      terminals: 0,
    },
    { type: "host_link", host: "render-farm-01", state: "installing", cpu: "x86_64" },
    { type: "host_link", host: "staging", state: "connecting" },
  );
  await patch(page, { sidebarWidth: 200 });
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await park(page);
  await shot("switcher-long-host", spaces(page), 40);
});

// ---------------------------------------------------------------------------------------------
// Remote hosts: the status bar's item, its popover, a host that is down
// ---------------------------------------------------------------------------------------------

const hostsItem = (page: Page) => page.locator(".hosts-item");
const popover = (page: Page) => page.getByRole("dialog", { name: "Hosts" });

remote("the hosts item and its popover with one host", "/?mock=remote", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("1 host");
  await park(page);
  await shot("statusbar-hosts-1", statusbar(page), 0);
  await hostsItem(page).hover();
  await shot("statusbar-hosts-hover", statusbar(page).locator('[data-slot="statusbar.left"]'), 6);
  await hostsItem(page).click();
  await expect(popover(page)).toBeVisible();
  await park(page);
  await shot("hosts-popover-1", popover(page), 40);
  await popover(page).getByRole("button", { name: "Hosts settings…" }).hover();
  await shot("hosts-popover-settings-hover", popover(page), 40);
});

remote(
  "a host down: the note, the dimmed tree, the overlay",
  "/?mock=remote",
  async (page, shot) => {
    await expect(hostsItem(page)).toHaveText("1 host");
    await pickSpace(page, "Default · gpu-box");
    await terminalIn(page, "main");
    await type(page, "echo up");
    await type(page, "drop-link");
    await expect(page.locator(".host-down")).toBeVisible();
    await expect(hostsItem(page)).toHaveText("1 host down");
    await park(page);
    await shot("window-host-down");
    await shot("sidebar-host-down", sidebar(page), 0);
    await shot("statusbar-hosts-down", statusbar(page), 0);
    await page.locator(".host-down").getByRole("button", { name: "Reconnect" }).hover();
    await shot("sidebar-host-down-hover", page.locator(".host-down"), 8);
    await switcher(page).click();
    await expect(spaces(page)).toBeVisible();
    await park(page);
    await shot("switcher-host-down", spaces(page), 40);
    await page.keyboard.press("Escape");
    await hostsItem(page).click();
    await expect(popover(page)).toContainText("reconnecting since");
    await park(page);
    await shot("hosts-popover-down", popover(page), 40);
    await popover(page).getByRole("button", { name: "Reconnect gpu-box" }).hover();
    await shot("hosts-popover-reconnect-hover", popover(page), 40);
  },
);

remote("a host stopped by a network failure", "/?mock=remote", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("1 host");
  await terminalIn(page, "main");
  await type(page, "stop-link");
  await expect(hostsItem(page)).toHaveText("1 host down");
  await hostsItem(page).click();
  await expect(popover(page)).toBeVisible();
  await park(page);
  await shot("hosts-popover-disconnected", popover(page), 40);
});

remote("the hosts item and popover with 3 hosts", "/?mock=remote&hosts=3", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("1 of 3 hosts down");
  await park(page);
  await shot("statusbar-hosts-3", statusbar(page), 0);
  await hostsItem(page).click();
  await expect(popover(page)).toBeVisible();
  await park(page);
  await shot("hosts-popover-3", popover(page), 40);
});

remote("the hosts popover with 50 hosts", "/?mock=remote&hosts=50", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("15 of 50 hosts down");
  await park(page);
  await shot("statusbar-hosts-50", statusbar(page), 0);
  await hostsItem(page).click();
  await expect(popover(page)).toBeVisible();
  await park(page);
  await shot("hosts-popover-50", popover(page), 40);
  const filter = popover(page).getByRole("searchbox", { name: "Filter hosts" });
  await filter.fill("build-1");
  await shot("hosts-popover-50-filter", popover(page), 40);
  await filter.fill("nothing-like-this");
  await shot("hosts-popover-50-no-match", popover(page), 40);
});

remote("links coming up: connecting and installing", "/?mock=remote", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("1 host");
  await send(
    page,
    { type: "host_link", host: "staging", state: "connecting" },
    { type: "host_link", host: "render-farm-01", state: "installing", cpu: "aarch64" },
    { type: "host_link", host: "team-box", state: "connected", shared: true },
  );
  await expect(hostsItem(page)).toHaveText("2 of 4 hosts connecting");
  await park(page);
  await shot("statusbar-hosts-connecting", statusbar(page), 0);
  await hostsItem(page).click();
  await expect(popover(page)).toBeVisible();
  await park(page);
  await shot("hosts-popover-coming-up", popover(page), 40);
});

// ---------------------------------------------------------------------------------------------
// A joined Hive (29.13c): the roles, the people here
// ---------------------------------------------------------------------------------------------

/** Alice's shared space shown, as a Viewer or a Collaborator. */
async function joined(page: Page) {
  await expect(hostsItem(page)).toHaveText("2 hosts");
  await pickSpace(page, "Default · alice@gpu-box");
  await expect(sidebar(page).getByRole("button", { name: "web", exact: true })).toBeVisible();
}

remote("alice's Hive as a Viewer", "/?mock=guest", async (page, shot) => {
  await joined(page);
  await expect(page.getByRole("list", { name: "People here" })).toBeVisible();
  await park(page);
  await shot("window-guest-viewer");
  await shot("sidebar-guest-viewer", sidebar(page), 0);
  await shot("titlebar-presence", titlebar(page), 0);
  await shot("statusbar-guest-viewer", statusbar(page), 0);
  const chip = page.getByRole("button", { name: /^Follow Alice Liddell/ });
  await chip.hover();
  await shot("titlebar-presence-hover", page.locator(".titlebar-presence"), 12);
  await ring(page, chip);
  await shot("titlebar-presence-focus", page.locator(".titlebar-presence"), 12);
  // The bell: her comment names this user (29.17), and the shared Hive's alert choice.
  await park(page);
  await shot("titlebar-bell-mention", page.locator(".pending-bell"), 12);
  await page.locator(".pending-bell").click();
  const menu = page.getByRole("menu", { name: "Notifications" });
  await expect(menu).toBeVisible();
  await park(page);
  await shot("inbox-mention", menu, 40);
  await menu.getByRole("menuitemcheckbox").click();
  await shot("inbox-alert-every-on", menu, 40);
  await page.keyboard.press("Escape");
  // The switcher offers no "Edit space…" on a Hive that is not the user's.
  await switcher(page).click();
  await expect(spaces(page)).toBeVisible();
  await park(page);
  await shot("switcher-guest", spaces(page), 40);
  await page.keyboard.press("Escape");
  await hostsItem(page).click();
  await expect(popover(page)).toBeVisible();
  await park(page);
  await shot("hosts-popover-guest", popover(page), 40);
  await page.keyboard.press("Escape");
  // Following her: the title bar says so, with Stop.
  await chip.click();
  await expect(page.locator(".following-bar")).toBeVisible();
  await park(page);
  await shot("titlebar-following", titlebar(page), 0);
  await page.locator(".following-stop").hover();
  await shot("titlebar-following-stop-hover", page.locator(".titlebar-presence"), 12);
});

remote("people away and reconnecting, several of them", "/?mock=guest", async (page, shot) => {
  await joined(page);
  const repo = "/home/alice/web";
  const person = (name: string, display: string, color: number, extra: object = {}) => ({
    name,
    display,
    app: `${name}-mac`,
    color,
    worktree: repo,
    tab: null,
    line: null,
    focused: true,
    away: false,
    reconnecting: false,
    ...extra,
  });
  await send(page, {
    type: "presence",
    host: "alice@gpu-box",
    people: [
      person("alice", "Alice Liddell", 0),
      person("bob", "Bob", 1, { away: true }),
      person("carol", "Carol Danvers", 2, { reconnecting: true }),
      person("dan", "Dan", 3, { worktree: `${repo}/.claude/worktrees/redesign` }),
      person("erin", "Erin", 4),
      person("frank", "Frank", 5),
      person("grace", "Grace Hopper", 6),
      person("heidi", "Heidi", 7),
    ],
  });
  await expect(page.getByRole("list", { name: "People here" }).getByRole("button")).toHaveCount(8);
  await park(page);
  await shot("titlebar-presence-many", titlebar(page), 0);
  await shot("tree-presence-marks", list(page), 0);
});

remote("alice's Hive as a Collaborator", "/?mock=guest&role=collaborator", async (page, shot) => {
  await joined(page);
  await park(page);
  await shot("sidebar-guest-collaborator", sidebar(page), 0);
  await shot("statusbar-guest-collaborator", statusbar(page), 0);
});

state(AREA, "shared terminals under their worktree", "/?mock=shared", async (page, shot) => {
  await expect(sidebar(page).locator(".tree-row.shared-terminal").first()).toBeVisible();
  await park(page);
  await shot("tree-shared-terminals", list(page), 0);
  await sidebar(page).locator(".tree-row.shared-terminal").first().hover();
  await shot("tree-shared-terminal-hover", list(page).locator("> li").first(), 0);
});

// ---------------------------------------------------------------------------------------------
// The title bar: the bell, the inbox, the update
// ---------------------------------------------------------------------------------------------

const bell = (page: Page) => page.locator(".pending-bell");
const inbox = (page: Page) => page.getByRole("menu", { name: "Notifications" });

state(AREA, "the title bar and the bell with nothing pending", "/", async (page, shot) => {
  await park(page);
  await shot("titlebar-default", titlebar(page), 0);
  await bell(page).hover();
  await shot("titlebar-bell-hover", bell(page), 12);
  await ring(page, bell(page));
  await shot("titlebar-bell-focus", bell(page), 12);
  await bell(page).click();
  await expect(inbox(page)).toBeVisible();
  await park(page);
  await shot("inbox-empty", inbox(page), 40);
});

state(AREA, "the bell with pending agents and the inbox's items", "/", async (page, shot) => {
  await agentIn(page, "fix-login");
  await type(page, "title Fix the login redirect on Safari and keep the session cookie");
  await expect(sidebar(page).locator(".tree-row.agent")).toContainText("Fix the login redirect");
  await moveTo(page, "waiting_permission");
  await agentIn(page, "feat-checkout", "waiting_you");
  await agentIn(page, "refactor-auth", "error");
  await expect(bell(page).locator(".pending-count")).toHaveText("3");
  await park(page);
  await shot("titlebar-bell-pending", titlebar(page), 0);
  // What the service's other alerts leave in the inbox: a finished command and a failed one, a
  // program's notification, a usage alert, a pull request that merged, an ended agent's alert.
  const shop = "/home/user/projects/shop";
  await send(
    page,
    { type: "command_finished", channel: 1, exit: 0, secs: 95 },
    { type: "command_finished", channel: 2, exit: 2, secs: 240 },
    {
      type: "terminal_notification",
      channel: 3,
      title: "Build",
      body: "Done in 4m",
      notify: false,
    },
    { type: "usage_alert", window: "session", threshold: 80, resets_at: NOW / 1000 + 7200 },
    {
      type: "pull_ended",
      project: shop,
      worktree: `${shop}/.claude/worktrees/fix-login`,
      number: 12,
      title: "Fix the login redirect",
      state: "merged",
    },
    {
      type: "pull_ended",
      project: shop,
      worktree: `${shop}/.claude/worktrees/gone`,
      number: 8,
      title: "An experiment",
      state: "closed",
    },
  );
  // A closed terminal's and an ended agent's items stay, disabled; a host's summary (26.18).
  await addToInbox(
    page,
    { at: NOW - 300_000, text: "Command finished: make docs", terminal: 99, failed: false },
    { at: NOW - 240_000, text: "Claude finished", agent: "ended-agent", state: "waiting_you" },
    { at: NOW - 180_000, text: "2 agents waiting on gpu-box", host: "gpu-box", summary: true },
  );
  await bell(page).click();
  await expect(inbox(page)).toBeVisible();
  await park(page);
  await shot("inbox-items", inbox(page), 40);
  await inbox(page).getByRole("menuitem").nth(1).hover();
  await shot("inbox-item-hover", inbox(page), 40);
  await page.keyboard.press("Escape");
  await park(page);
  // Opened once, everything is seen: the bell without its count.
  await shot("titlebar-bell-seen", titlebar(page), 0);
  // From the keyboard: Enter opens it with the focus on its first item.
  await ring(page, bell(page));
  await page.keyboard.press("Enter");
  await expect(inbox(page).getByRole("menuitem").first()).toBeFocused();
  await shot("inbox-item-focus", inbox(page), 40);
  await page.keyboard.press("Escape");
  // Many alerts: the list scrolls within 60% of the window.
  await addToInbox(
    page,
    ...Array.from({ length: 40 }, (_, i) => ({
      at: NOW - (i + 1) * 60_000,
      text: `Claude is waiting for permission in worktree-${i + 1}`,
      agent: `gone-${i}`,
      state: "waiting_permission",
      space: i % 2 ? "Work" : "Default",
    })),
  );
  await bell(page).click();
  await expect(inbox(page)).toBeVisible();
  await park(page);
  await shot("inbox-many", inbox(page), 40);
});

state(
  AREA,
  "an update ready, restarting, and one that failed",
  "/?mock=update",
  async (page, shot) => {
    const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
    await expect(update).toBeVisible();
    await park(page);
    await shot("titlebar-update", titlebar(page), 0);
    await update.hover();
    await shot("titlebar-update-hover", update, 12);
    await ring(page, update);
    await shot("titlebar-update-focus", update, 12);
    await patch(page, { update: { version: "9.9.9", installing: true } });
    await park(page);
    await shot("titlebar-update-restarting", titlebar(page), 0);
  },
);

state(
  AREA,
  "a plugin's layout: no bell, the version first",
  "/?mock=update&layout=tidy",
  async (page, shot) => {
    await expect(page.getByRole("button", { name: "Restart to update to v9.9.9" })).toBeVisible();
    await expect(bell(page)).toHaveCount(0);
    await park(page);
    await shot("titlebar-layout-tidy", titlebar(page), 0);
    await shot("statusbar-layout-tidy", statusbar(page), 0);
  },
);

state(AREA, "full screen: no room kept for the traffic lights", "/", async (page, shot) => {
  await page
    .locator("header.titlebar")
    .evaluate((el) => el.setAttribute("data-fullscreen", "true"));
  await park(page);
  await shot("titlebar-fullscreen", titlebar(page), 0);
});

// ---------------------------------------------------------------------------------------------
// The status bar
// ---------------------------------------------------------------------------------------------

const ringOf = (page: Page) => statusbar(page).locator(".session-usage");

state(AREA, "the status bar, the usage ring and its tooltip", "/", async (page, shot) => {
  await expect(ringOf(page)).toHaveAccessibleName(/^Session 42%/);
  await park(page);
  await shot("statusbar-default", statusbar(page), 0);
  await ringOf(page).hover();
  await expect(ringOf(page).locator(".usage-tip")).toBeVisible();
  await shot("statusbar-usage-tip", ringOf(page).locator(".usage-tip"), 40);
  await ring(page, ringOf(page));
  await shot("statusbar-usage-focus", ringOf(page).locator(".usage-tip"), 40);
  await ringOf(page).blur();
  // The warning colour from 80%, with the pace's forecast lines (17.23).
  const hour = 3600;
  await send(page, {
    type: "session_usage",
    usage: { used_percentage: 86, resets_at: NOW / 1000 + 2 * hour },
    week: { used_percentage: 97, resets_at: NOW / 1000 + 72 * hour },
    limit_at: NOW / 1000 + hour,
    week_limit_at: NOW / 1000 + 20 * hour,
  });
  await expect(ringOf(page)).toHaveAttribute("data-warning", "true");
  await park(page);
  await shot(
    "statusbar-usage-warning",
    statusbar(page).locator('[data-slot="statusbar.right"]'),
    6,
  );
  await ringOf(page).hover();
  await shot("statusbar-usage-warning-tip", ringOf(page).locator(".usage-tip"), 40);
  // A full window, the week alone (28.1), and none yet (21.8).
  await send(page, {
    type: "session_usage",
    usage: { used_percentage: 100, resets_at: NOW / 1000 + hour },
    week: null,
  });
  await park(page);
  await shot("statusbar-usage-full", statusbar(page).locator('[data-slot="statusbar.right"]'), 6);
  await send(page, {
    type: "session_usage",
    usage: null,
    week: { used_percentage: 12, resets_at: NOW / 1000 + 72 * hour },
  });
  await ringOf(page).hover();
  await shot("statusbar-usage-week-only-tip", ringOf(page).locator(".usage-tip"), 40);
  await send(page, { type: "session_usage", usage: null, week: null });
  await expect(ringOf(page)).toHaveAttribute("data-empty", "true");
  await park(page);
  await shot("statusbar-usage-empty", statusbar(page).locator('[data-slot="statusbar.right"]'), 6);
  await ringOf(page).hover();
  await shot("statusbar-usage-empty-tip", ringOf(page).locator(".usage-tip"), 40);
});

state(AREA, "the space's Claude account in the status bar", "/", async (page, shot) => {
  // An account besides the default one (22.5), never logged in (21.6).
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Accounts" }).click();
  await settings.getByRole("button", { name: "New account" }).click();
  await settings.getByLabel("New account name").fill("Work");
  await settings.getByLabel("Use an existing folder").check();
  await settings.getByLabel("New account folder").fill("/home/user/.claude-work");
  await settings.getByRole("button", { name: "Add", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  const account = statusbar(page).locator(".space-account");
  await expect(account).toHaveText("Default");
  const right = statusbar(page).locator('[data-slot="statusbar.right"]');
  await park(page);
  await shot("statusbar-account", statusbar(page), 0);
  await account.hover();
  await shot("statusbar-account-hover", right, 6);
  await ring(page, account);
  await shot("statusbar-account-focus", right, 6);
  // The space takes the new account: its mark until it logs in, and no usage yet.
  await account.click();
  const dialog = page.getByRole("dialog", { name: "Edit space" });
  await dialog.getByRole("combobox", { name: "Claude account" }).click();
  await page.getByRole("option", { name: "Work" }).click();
  await dialog.getByRole("button", { name: /^Save/ }).click();
  await expect(dialog).toHaveCount(0);
  await expect(account).toHaveText("Work");
  await park(page);
  await shot("statusbar-account-not-logged-in", right, 6);
  const mark = statusbar(page).locator(".not-logged-in-mark");
  if ((await mark.count()) > 0) {
    await sidebar(page).getByRole("button", { name: "fix-login", exact: true }).click();
    await mark.hover();
    await shot("statusbar-account-mark-hover", right, 6);
  }
});

remote("a remote space's account, or no Claude there", "/?mock=remote", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("1 host");
  await pickSpace(page, "Default · gpu-box");
  await expect(statusbar(page).locator(".space-account")).toHaveText("Default");
  await park(page);
  await shot("statusbar-remote-account", statusbar(page), 0);
  await terminalIn(page, "main");
  await type(page, "no-claude");
  await expect(statusbar(page).getByText("No Claude on gpu-box")).toBeVisible();
  await park(page);
  await shot("statusbar-remote-no-claude", statusbar(page), 0);
});

remote("a remote host with no Claude account logged in", "/?mock=remote", async (page, shot) => {
  await pickSpace(page, "Default · gpu-box");
  await expect(statusbar(page).locator(".space-account")).toHaveText("Default");
  await send(page, {
    type: "claude_logins",
    host: "gpu-box",
    logins: [{ config_dir: null, name: "Default", logged_in: false }],
    claude: true,
  });
  await expect(statusbar(page).locator(".space-account")).toHaveText(/No Claude account/);
  await park(page);
  await shot("statusbar-remote-no-account", statusbar(page), 0);
});

state(AREA, "a plugin's status item", "/?views=on", async (page, shot) => {
  const item = statusbar(page).locator(".plugin-status-item, [data-layout-id^='docker.']").first();
  await expect(item).toBeVisible();
  await park(page);
  await shot("statusbar-plugin-item", statusbar(page), 0);
  await item.hover();
  await shot("statusbar-plugin-item-hover", item, 12);
});

state(AREA, "the service's folder warning", "/", async (page, shot) => {
  await send(page, {
    type: "welcome",
    version: "mock",
    distro: "Ubuntu",
    warning: "Could not move ~/.config/hive into ~/.hive: Permission denied (os error 13)",
  });
  await expect(statusbar(page).locator(".folder-warning")).toBeVisible();
  await park(page);
  await shot("statusbar-folder-warning", statusbar(page), 0);
});

state(AREA, "connected on a Mac: the service names no distribution", "/", async (page, shot) => {
  // The fake service says "Ubuntu" (WSL's); on macOS the real one names none.
  await send(page, { type: "welcome", version: "mock", distro: null });
  await expect(statusbar(page).locator(".connection")).toHaveText("This Macconnected");
  await park(page);
  await shot("statusbar-connected-mac", statusbar(page), 0);
});

state(AREA, "connecting: before the service's welcome", "/", async (page, shot) => {
  await patch(page, { connection: { status: "connecting" } });
  await expect(statusbar(page).locator(".connection")).toHaveAttribute("data-status", "connecting");
  await park(page);
  await shot("statusbar-connecting", statusbar(page), 0);
});

state(
  AREA,
  "disconnected",
  "/?mock=disconnected",
  async (page, shot) => {
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await park(page);
    await shot("window-disconnected");
    await shot("statusbar-disconnected", statusbar(page), 0);
    await shot("connection-block-disconnected", page.getByRole("alertdialog"), 24);
  },
  { connected: false },
);

state(
  AREA,
  "a version mismatch",
  "/?mock=mismatch",
  async (page, shot) => {
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await park(page);
    await shot("statusbar-mismatch", statusbar(page), 0);
    await shot("connection-block-mismatch", page.getByRole("alertdialog"), 24);
  },
  { connected: false },
);

// ---------------------------------------------------------------------------------------------
// The window at its smallest (640 × 500 on macOS)
// ---------------------------------------------------------------------------------------------

state(AREA, "the bars at the smallest window", "/?mock=update", async (page, shot) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await expect(page.getByRole("button", { name: "Restart to update to v9.9.9" })).toBeVisible();
  await park(page);
  await shot("window-smallest");
});

remote("a joined Hive's bars at the smallest window", "/?mock=guest", async (page, shot) => {
  await joined(page);
  await page.getByRole("button", { name: /^Follow Alice Liddell/ }).click();
  await expect(page.locator(".following-bar")).toBeVisible();
  await page.setViewportSize({ width: 640, height: 500 });
  await park(page);
  await shot("window-smallest-guest");
});

remote(
  "a teammate on the terminal of an agent's row",
  "/?mock=guest&role=collaborator",
  async (page, shot) => {
    await joined(page);
    // An agent in a terminal of her Hive; the mock's terminals carry no shared id (29.14b), so
    // the store is given one, as the service's `terminal_opened` would.
    await agentIn(page, "main");
    const shared = 900;
    await page.evaluate(async (shared) => {
      const url = "/src/store.ts";
      const { useHive } = await import(/* @vite-ignore */ url);
      useHive.setState((s: { terminals: Record<string, object> }) => ({
        terminals: Object.fromEntries(
          Object.entries(s.terminals).map(([id, t]) => [id, { ...t, shared }]),
        ),
      }));
    }, shared);
    await send(page, {
      type: "presence",
      host: "alice@gpu-box",
      people: [
        {
          name: "alice",
          display: "Alice Liddell",
          app: "alice-mac",
          color: 0,
          worktree: "/home/alice/web",
          tab: { kind: "terminal", id: shared },
          line: null,
          focused: true,
          away: false,
          reconnecting: false,
        },
      ],
    });
    const row = sidebar(page).locator(".tree-row.agent").first();
    await expect(row.locator(".presence-marks")).toBeVisible();
    await park(page);
    await shot("tree-agent-presence", list(page), 0);
  },
);

remote("a joined Hive that dropped this app past a cap", "/?mock=guest", async (page, shot) => {
  await expect(hostsItem(page)).toHaveText("2 hosts");
  await terminalIn(page, "fix-login");
  await type(page, "limit-link");
  await expect(hostsItem(page)).toHaveText("1 of 2 hosts down");
  await hostsItem(page).click();
  await expect(popover(page)).toContainText("dropped, reconnecting");
  await park(page);
  await shot("hosts-popover-dropped", popover(page), 40);
});
