import { expect, test } from "bun:test";
import type { ServiceMessage, ShownView, TreeNode } from "../protocol";
import { DOCKER_FAILURE, mockViews } from "./mockViews";

// 31.2h: the mock `docker`'s views, as its code would render them and the service send them.

const at = (view: string, worktree: string | null = "/w/shop"): ShownView => ({
  plugin: "docker",
  view,
  host: null,
  worktree,
});

function setUp(inUse = () => true) {
  const sent: ServiceMessage[] = [];
  const views = mockViews((m) => sent.push(m), inUse);
  const take = () => sent.splice(0);
  return { views, take };
}

/** Every node of `nodes`, depth first. */
const all = (nodes: TreeNode[]): TreeNode[] => nodes.flatMap((n) => [n, ...all(n.children)]);

const content = (m: ServiceMessage | undefined) =>
  m?.type === "plugin_view" ? m.content : undefined;

test("each place newly shown is rendered: the panel, the tab, the status item", () => {
  const { views, take } = setUp();
  views.show([at("containers"), at("logs"), at("running")]);
  const [panel, logs, running] = take();
  const nodes = (content(panel) as { nodes: TreeNode[] }).nodes;
  const kinds = new Set(all(nodes).map((n) => n.kind));
  for (const kind of ["section", "list", "row", "table", "markdown", "button", "empty", "progress"])
    expect(kinds.has(kind as TreeNode["kind"])).toBe(true);
  expect(nodes[0]).toMatchObject({ kind: "section", title: "Compose: shop" });
  expect(content(logs)).toMatchObject({ kind: "tree" });
  expect(content(running)).toEqual({
    kind: "status",
    item: {
      text: "2 up",
      icon: "box",
      tooltip: "2 of 3 Compose containers running: click to restart them",
      state: "state.permission",
      command: "restart",
    },
  });
  expect(panel).toMatchObject({
    type: "plugin_view",
    place: { plugin: "docker", view: "containers", host: null },
  });
  // Shown again: nothing new; one more: that one, its host kept.
  views.show([at("containers"), at("logs"), at("running")]);
  expect(take()).toEqual([]);
  views.show([{ ...at("containers", null), host: "gpu" }]);
  const [remote] = take();
  expect(remote).toMatchObject({ place: { host: "gpu", worktree: null } });
  expect((content(remote) as { nodes: TreeNode[] }).nodes[0]).toMatchObject({
    title: "Compose: none",
  });
});

test("an action changes the containers and renders every place again; `fail` fails", () => {
  const { views, take } = setUp();
  views.show([at("containers"), at("running")]);
  take();
  views.act("docker", "containers", "start:worker");
  const [panel, running] = take();
  const texts = all((content(panel) as { nodes: TreeNode[] }).nodes).filter(
    (n) => n.kind === "text",
  );
  expect(texts).toEqual([{ kind: "text", text: "start: worker", children: [] }]);
  expect(content(running)).toMatchObject({ item: { text: "3 up", state: "state.idle" } });
  views.act("docker", "containers", "stop:web");
  expect(content(take()[1])).toMatchObject({ item: { text: "2 up" } });
  views.act("docker", "containers", "pull");
  const pulled = all((content(take()[0]) as { nodes: TreeNode[] }).nodes);
  expect(pulled).toContainEqual({ kind: "text", text: "Pulled 3 images", children: [] });
  // An action of no container keeps what it said.
  views.act("docker", "containers", "refresh");
  expect(all((content(take()[0]) as { nodes: TreeNode[] }).nodes)).toContainEqual({
    kind: "text",
    text: "Pulled 3 images",
    children: [],
  });
  views.act("docker", "containers", "fail");
  expect(take()).toEqual([
    { type: "plugin_action_failed", plugin: "docker", view: "containers", message: DOCKER_FAILURE },
  ]);
  views.restart();
  const [, after] = take();
  expect(content(after)).toMatchObject({ item: { text: "3 up" } });
});

test("a view of no plugin in use says so", () => {
  let on = false;
  const { views, take } = setUp(() => on);
  views.show([at("containers"), { ...at("x"), plugin: "other" }]);
  expect(take().map(content)).toEqual([
    { kind: "error", message: 'No plugin in use has the view "docker.containers"' },
    { kind: "error", message: 'No plugin in use has the view "other.x"' },
  ]);
  on = true;
});
