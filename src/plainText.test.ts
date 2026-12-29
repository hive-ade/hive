import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { plainText, visibleText } from "./plainText";

test("a text is shown without control or bidirectional characters, the rest as it is", () => {
  expect(plainText("src/\u202egnp.\u202cexe\u0000\n\u2066a\u2069\u200f\u061c.ts")).toBe(
    "src/gnp.exea.ts",
  );
  expect(plainText("caf\u00e9 \u65e5\u672c/a b.ts")).toBe("caf\u00e9 \u65e5\u672c/a b.ts");
});

test("what nobody sees is the service's set, and nothing else is taken out", () => {
  const source = readFileSync(`${import.meta.dir}/../crates/hive/src/adapter.rs`, "utf8");
  const body = /pub fn invisible\(c: char\) -> bool \{([\s\S]*?)\n\}/.exec(source)?.[1] ?? "";
  const code = String.raw`'\\u\{([0-9A-F]+)\}'`;
  const ranges = [...body.matchAll(new RegExp(`${code}(?:\\.\\.=${code})?`, "g"))].map(
    ([, from = "", to = from]) => [Number.parseInt(from, 16), Number.parseInt(to, 16)] as const,
  );
  expect(ranges.length).toBeGreaterThan(10);
  const inSet = (c: number) =>
    c < 0x20 || (c >= 0x7f && c < 0xa0) || ranges.some(([from, to]) => c >= from && c <= to);
  const wrong: string[] = [];
  for (let c = 0; c <= 0x10ffff; c++) {
    // No character: half of one.
    if (c >= 0xd800 && c <= 0xdfff) continue;
    if ((visibleText(String.fromCodePoint(c)) === "") !== inSet(c)) wrong.push(c.toString(16));
  }
  expect(wrong).toEqual([]);
});
