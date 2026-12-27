import { expect, test } from "bun:test";
import { plainText } from "./plainText";

test("a text is shown without control or bidirectional characters, the rest as it is", () => {
  expect(plainText("src/\u202egnp.\u202cexe\u0000\n\u2066a\u2069\u200f\u061c.ts")).toBe(
    "src/gnp.exea.ts",
  );
  expect(plainText("caf\u00e9 \u65e5\u672c/a b.ts")).toBe("caf\u00e9 \u65e5\u672c/a b.ts");
});
