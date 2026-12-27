import type { ChangedFile, FileText, MovedBlock } from "../protocol";

// `?mock=moved`: feat-checkout's changes with blocks that moved between its files (37.16). The
// real rule lives in Rust (`hive::moved`); these are its answers, written out. In fix-login two
// big files are split: one's functions went to another in reverse, each a block of its own, and
// a few came out of the other, longer than CodeMirror shows whole.

export const MOVED_WORKTREE = "/home/user/projects/shop/.claude/worktrees/feat-checkout";

export const SPLIT_WORKTREE = "/home/user/projects/shop/.claude/worktrees/fix-login";

/** A file with a long name, deep in folders: the label over a block has to fit it. */
export const MOVED_FAR =
  "src/checkout/pricing/regional/adjustments/calculateRegionalShippingAdjustments.ts";
const CART = "src/checkout/cart.ts";
const TOTALS = "src/checkout/totals.ts";

const TOTAL = `export function total(items: Item[]): number {
  let sum = 0;
  for (const item of items) {
    sum += item.price * item.quantity;
  }
  return sum;
}
`;
const REGION = `export function regionalRate(region: string): number {
  const rate = RATES.get(region);
  if (rate === undefined) throw new Error("no rate for this region");
  return rate;
}
`;
const HEAD = `import type { Item } from "./item";\n\nconst cart: Item[] = [];\n`;
const COUNT = `export function count(items: Item[]): number {
  return items.reduce((n, item) => n + item.quantity, 0);
}
`;
const COUNT_IN = COUNT.replace(/^(?=.)/gm, "  ");

/** The `i`th function of a big file: eight lines and a blank one. */
const step = (name: string, i: number) =>
  `export function ${name}${i}(order: Order): Order {
  const from = order.steps[${i}];
  const to = order.steps[${i} + 1];
  if (!from || !to) return order;
  const spent = to.at - from.at;
  log("${name} ${i}", spent);
  return { ...order, spent };
}
`;
const steps = (name: string, all: number[]) => all.map((i) => step(name, i)).join("\n");
const upTo = (n: number) => Array.from({ length: n }, (_, i) => i + 1);
export const SPLIT = { from: "src/orders/small.ts", to: "src/orders/smallSteps.ts", steps: 30 };
export const SPLIT_LONG = {
  from: "src/orders/long.ts",
  to: "src/orders/longSteps.ts",
  steps: 400,
  /** Those that went: near its start, in the middle left out, near its end. */
  moved: [350, 200, 40],
};

/** Each file's text at the base and now; null for none. */
const TEXTS: Record<string, [string | null, string]> = {
  [CART]: [
    `${HEAD}\n${COUNT}\n${TOTAL}\n${REGION}\nexport const add = (item: Item) => cart.push(item);\n`,
    `${HEAD}\nexport const add = (item: Item) => cart.push(item);\n\nexport namespace Cart {\n${COUNT_IN}}\n`,
  ],
  [TOTALS]: [null, `import type { Item } from "./item";\n\n${TOTAL}`],
  [MOVED_FAR]: [null, `const RATES = new Map([["eu", 4]]);\n\n${REGION}`],
  [SPLIT.from]: [steps("small", upTo(SPLIT.steps)), "export {};\n"],
  [SPLIT.to]: [null, steps("small", upTo(SPLIT.steps).reverse())],
  [SPLIT_LONG.from]: [steps("long", upTo(SPLIT_LONG.steps)), "export {};\n"],
  [SPLIT_LONG.to]: [null, steps("long", SPLIT_LONG.moved)],
};

/** The line of `text` where `part` starts. */
const lineOf = (text: string, part: string) => text.slice(0, text.indexOf(part)).split("\n").length;
const linesIn = (part: string) => part.split("\n").length - 1;

/** What moved, by its text there and here. */
const whole = (from: string, path: string, part: string) => ({ from, path, part, now: part });
const MOVES = [
  whole(CART, TOTALS, TOTAL),
  whole(CART, MOVED_FAR, REGION),
  { from: CART, path: CART, part: COUNT, now: COUNT_IN },
  ...upTo(SPLIT.steps).map((i) => whole(SPLIT.from, SPLIT.to, step("small", i))),
  ...SPLIT_LONG.moved.map((i) => whole(SPLIT_LONG.from, SPLIT_LONG.to, step("long", i))),
];

const changedFile = (path: string, added: number, removed: number): ChangedFile => ({
  path,
  status: removed === 0 ? "untracked" : "modified",
  old_path: null,
  added,
  removed,
  staged: "no",
});
const linesNow = (path: string) => linesIn(TEXTS[path]?.[1] ?? "");
const splitFiles = ({ from, to }: { from: string; to: string }) => [
  changedFile(from, 1, linesIn(TEXTS[from]?.[0] ?? "")),
  changedFile(to, linesNow(to), 0),
];

/** The changes of each worktree of the scenario. */
export const MOCK_MOVED: Record<string, ChangedFile[]> = {
  [MOVED_WORKTREE]: [
    changedFile(CART, 6, 18),
    changedFile(TOTALS, linesNow(TOTALS), 0),
    changedFile(MOVED_FAR, linesNow(MOVED_FAR), 0),
  ],
  [SPLIT_WORKTREE]: [...splitFiles(SPLIT), ...splitFiles(SPLIT_LONG)],
};

/** The two texts of `path`, or null for a file not of these. */
export function movedTexts(path: string): Pick<FileText, "base" | "content"> | null {
  const texts = TEXTS[path];
  return texts ? { base: texts[0], content: texts[1] } : null;
}

/** The blocks that left `path` or came to it, in its lines' order. */
export function movedBlocks(path: string): MovedBlock[] {
  const text = (at: string, side: 0 | 1) => TEXTS[at]?.[side] ?? "";
  return MOVES.flatMap(({ from, part, path: to, now }): MovedBlock[] => {
    const left = lineOf(text(from, 0), part);
    const came = lineOf(text(to, 1), now);
    const block = { lines: linesIn(part), changed: part !== now };
    return [
      ...(path === from
        ? [{ ...block, side: "base" as const, line: left, other: { path: to, line: came } }]
        : []),
      ...(path === to
        ? [{ ...block, side: "worktree" as const, line: came, other: { path: from, line: left } }]
        : []),
    ];
  }).sort((a, b) => a.line - b.line);
}
