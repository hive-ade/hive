import { expect, test } from "bun:test";
import type { ChangedFile, Changes, FileClass } from "./protocol";
import { grouped, groupKey, leftToRead, seenByIn, startsFolded, toRead } from "./reading";
import { MOCK_NOISE } from "./transport/mock";

// 37.14: the reading order's groups and what of them counts.

const file = (path: string, kind?: FileClass, seen?: ChangedFile["seen"]): ChangedFile => ({
  path,
  status: "modified",
  staged: null,
  old_path: null,
  added: 1,
  removed: 0,
  ...(kind && { class: kind }),
  ...(seen && { seen }),
});
const changes = (files: ChangedFile[]): Changes => ({
  path: "/w",
  base: "head",
  branch: null,
  base_error: null,
  files,
  added: 0,
  removed: 0,
  error: null,
});

test("the groups come in reading order, those with nothing to read last, empty ones left out", () => {
  expect(grouped(MOCK_NOISE).map((g) => [g.label, g.noise, g.files.map((f) => f.path)])).toEqual([
    ["Code", false, ["src/checkout/CheckoutSummary.tsx", "src/checkout/shipping.ts"]],
    ["Tests", false, ["src/checkout/shipping.test.ts"]],
    ["Docs and settings", false, ["docs/checkout.md", "package.json"]],
    ["Generated", true, ["bun.lock", "src/api/client.ts"]],
    ["Renamed only", true, ["src/checkout/money.ts"]],
  ]);
  expect(grouped([file("a", "docs"), file("b", "code")]).map((g) => g.id)).toEqual([
    "code",
    "docs",
  ]);
  expect(grouped([])).toEqual([]);
});

test("generated and renamed files count only by path", () => {
  expect(toRead(MOCK_NOISE, "path")).toBe(MOCK_NOISE);
  expect(toRead(MOCK_NOISE, "reading")).toHaveLength(5);
  const left = (files: ChangedFile[]) =>
    (["reading", "path"] as const).map((order) => leftToRead(changes(files), order));
  expect(left([file("a", undefined, "seen")])).toEqual([false, false]);
  expect(left([file("a", undefined, "changed")])).toEqual([true, true]);
  expect(left([file("a", "tests")])).toEqual([true, true]);
  expect(left([file("a", undefined, "seen"), file("b", "generated")])).toEqual([false, true]);
  expect(left([])).toEqual([false, false]);
});

test("other people's counts leave out what holds nothing to read, and who saw only that", () => {
  const seenBy = [
    { name: "ana", count: 5, noise: 2 },
    { name: "bob", count: 2, noise: 2 },
    { name: "carol", count: 1 },
  ];
  expect(seenByIn(seenBy, "path")).toBe(seenBy);
  expect(seenByIn(seenBy, "reading")).toEqual([
    { name: "ana", count: 3 },
    { name: "carol", count: 1 },
  ]);
});

test("only the groups with nothing to read start folded", () => {
  const folded = (["code", "tests", "docs", "generated", "renamed"] as const).filter((id) =>
    startsFolded(groupKey("/w", id)),
  );
  expect(folded).toEqual(["generated", "renamed"]);
  expect(startsFolded("changes:/w/generated")).toBe(false);
  expect(startsFolded("/projects/generated")).toBe(false);
});
