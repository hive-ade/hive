import type { ChangedFile, FileText, MovedBlock } from "../protocol";

// `?mock=moved`: feat-checkout's changes with blocks that moved between its files (37.16). The
// real rule lives in Rust (`hive::moved`); these are its answers, written out.

export const MOVED_WORKTREE = "/home/user/projects/shop/.claude/worktrees/feat-checkout";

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

/** Each file's text at the base and now; null for none. */
const TEXTS: Record<string, [string | null, string]> = {
  [CART]: [
    `${HEAD}\n${COUNT}\n${TOTAL}\n${REGION}\nexport const add = (item: Item) => cart.push(item);\n`,
    `${HEAD}\nexport const add = (item: Item) => cart.push(item);\n\nexport namespace Cart {\n${COUNT_IN}}\n`,
  ],
  [TOTALS]: [null, `import type { Item } from "./item";\n\n${TOTAL}`],
  [MOVED_FAR]: [null, `const RATES = new Map([["eu", 4]]);\n\n${REGION}`],
};

/** The line of `text` where `part` starts. */
const lineOf = (text: string, part: string) => text.slice(0, text.indexOf(part)).split("\n").length;
const linesIn = (part: string) => part.split("\n").length - 1;

/** What moved, by its text there and here. */
const MOVES = [
  { part: TOTAL, path: TOTALS, now: TOTAL },
  { part: REGION, path: MOVED_FAR, now: REGION },
  { part: COUNT, path: CART, now: COUNT_IN },
];

export const MOCK_MOVED: ChangedFile[] = Object.entries(TEXTS).map(([path, [base, now]]) => ({
  path,
  status: base === null ? "untracked" : "modified",
  old_path: null,
  added: base === null ? linesIn(now) : 6,
  removed: base === null ? 0 : 18,
  staged: "no",
}));

/** The two texts of `path`, or null for a file not of these. */
export function movedTexts(path: string): Pick<FileText, "base" | "content"> | null {
  const texts = TEXTS[path];
  return texts ? { base: texts[0], content: texts[1] } : null;
}

/** The blocks that left `path` or came to it, in its lines' order. */
export function movedBlocks(path: string): MovedBlock[] {
  const text = (at: string, side: 0 | 1) => TEXTS[at]?.[side] ?? "";
  return MOVES.flatMap(({ part, path: to, now }): MovedBlock[] => {
    const left = lineOf(text(CART, 0), part);
    const came = lineOf(text(to, 1), now);
    const block = { lines: linesIn(part), changed: part !== now };
    return [
      ...(path === CART
        ? [{ ...block, side: "base" as const, line: left, other: { path: to, line: came } }]
        : []),
      ...(path === to
        ? [{ ...block, side: "worktree" as const, line: came, other: { path: CART, line: left } }]
        : []),
    ];
  }).sort((a, b) => a.line - b.line);
}
