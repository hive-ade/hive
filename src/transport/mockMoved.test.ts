import { expect, test } from "bun:test";
import type { FileText, MovedText, ServiceMessage } from "../protocol";
import { createMockTransport, mockVersion } from "./mock";
import {
  MOCK_MOVED,
  MOVED_FAR,
  MOVED_WORKTREE,
  movedBlocks,
  movedTexts,
  SPLIT,
  SPLIT_LONG,
} from "./mockMoved";

const linesAt = (text: string | null | undefined, line: number, lines: number) =>
  (text ?? "").split("\n").slice(line - 1, line - 1 + lines);

test("each block is at its lines in both files, told from both ends", () => {
  const files = Object.values(MOCK_MOVED).flat();
  const all = files.flatMap(({ path }) => movedBlocks(path).map((block) => ({ path, block })));
  expect(all).toHaveLength(6 + 2 * (SPLIT.steps + SPLIT_LONG.moved.length));
  for (const { path, block } of all) {
    const [here, there] = block.side === "base" ? ["base", "content"] : ["content", "base"];
    const mine = linesAt(movedTexts(path)?.[here as "base"], block.line, block.lines);
    const { other } = block;
    const its = linesAt(movedTexts(other.path)?.[there as "base"], other.line, block.lines);
    expect(mine.map((l) => l.trim())).toEqual(its.map((l) => l.trim()));
    expect(block.changed).toBe(mine.join("\n") !== its.join("\n"));
    const back = movedBlocks(other.path).find(
      (b) => b.side !== block.side && b.line === other.line,
    );
    expect(back?.other).toEqual({ path, line: block.line });
  }
  expect(movedTexts("none.ts")).toBeNull();
  expect(movedBlocks("none.ts")).toEqual([]);
});

/** The messages of the mock service of `scenario`, its changes listed. */
async function connected(scenario: string) {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport(scenario);
  await transport.connect((m) => void messages.push(m as ServiceMessage));
  const last = async <T extends string>(type: T) => {
    await new Promise((done) => setTimeout(done, 20));
    return messages.filter((m) => m.type === type).at(-1);
  };
  return { transport, last };
}

test("the scenario's answer is of the texts it shows; any other has no block (37.16)", async () => {
  const { transport, last } = await connected("moved");
  await transport.openFile(MOVED_WORKTREE, MOVED_FAR, "head");
  const added = (await last("file")) as FileText;
  expect(added).toMatchObject({ base: null, content: movedTexts(MOVED_FAR)?.content });
  expect(added).not.toHaveProperty("base_version");
  await transport.openFile(MOVED_WORKTREE, "src/checkout/cart.ts", "head");
  const file = (await last("file")) as FileText;
  expect(file.base_version).toBe(mockVersion(file.base as string));
  await transport.getMoved(MOVED_WORKTREE, "src/checkout/cart.ts", "head");
  const moved = (await last("moved")) as MovedText;
  const { version, base_version = null } = file;
  expect(moved).toMatchObject({ version, base_version, error: null });
  expect(moved.blocks).toHaveLength(4);
  // Another file of its worktree, and the same one without the scenario.
  await transport.getMoved(MOVED_WORKTREE, "package.json", "head");
  expect(await last("moved")).toMatchObject({ blocks: [] });
  const plain = await connected("");
  await plain.transport.getMoved(MOVED_WORKTREE, "src/checkout/cart.ts", "head");
  expect(await plain.last("moved")).toMatchObject({ blocks: [] });
  // Written since, its text is the new one.
  const { version: was } = file;
  await transport.saveFile(MOVED_WORKTREE, "src/checkout/cart.ts", "x\n", was as string);
  await transport.openFile(MOVED_WORKTREE, "src/checkout/cart.ts", "head");
  expect(await last("file")).toMatchObject({ content: "x\n", base: file.base });
});
