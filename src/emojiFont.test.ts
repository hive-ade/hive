import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// 36.8: which characters styles.css gives to Twemoji, the terminal's and the editor's emoji.

const read = (path: string) => readFileSync(join(import.meta.dir, path));
const faces =
  read("styles.css")
    .toString()
    .match(/@font-face \{[^}]*\}/g) ?? [];
const facesOf = (family: string) => faces.filter((f) => f.includes(`font-family: "${family}"`));

/** Whether a face's `unicode-range` has the character. */
function covers(face: string | undefined, char: string): boolean {
  const code = char.codePointAt(0) ?? -1;
  const range = /unicode-range:([^;]+);/.exec(face ?? "")?.[1] ?? "";
  return [...range.matchAll(/U\+([0-9A-F]+)(?:-([0-9A-F]+))?/g)].some(
    ([, from, to]) =>
      code >= Number.parseInt(from ?? "", 16) && code <= Number.parseInt(to ?? from ?? "", 16),
  );
}

const [twemoji, ...others] = facesOf("Twemoji");
const [text, ...otherTexts] = facesOf("Twemoji Text");

test("Twemoji draws the emoji, and never a digit, a text-style sign, an icon or a flag's letter", () => {
  expect([...others, ...otherTexts]).toEqual([]);
  for (const face of [twemoji, text]) {
    // U+200D and U+FE0F join a sequence. Upright in italic text: the face covers its slant.
    for (const char of "🦀🥟✅❌❎🟢🔴🚀🎉🔥⭐⌚⏰❓❗➕🫠🖥🗂🛠🈯🀄🏽\u200d\ufe0f")
      expect(covers(face, char), char).toBe(true);
    for (const char of "0123456789#*aW ©®™✓✔✗✘⚠❯❤☁★●▶⏺ℹ↩↔─█⚡🇧🇷\ue7a8\uf09b\u20e3")
      expect(covers(face, char), char).toBe(false);
    expect(face).toContain("font-style: oblique 0deg 20deg;");
  }
});

test("in running text, an emoji that begins a sequence the font lacks is the system's", () => {
  // 🤷‍♀ (no U+FE0F), 👩‍⚕, 🏃‍➡️, 🐦‍🔥, 🏳‍🌈: Twemoji would draw their parts side by side.
  for (const char of "🤷🤦👩👨🧑🏃🚶🐦🍋🍄🏳🏴👁") {
    expect(covers(twemoji, char), char).toBe(true);
    expect(covers(text, char), char).toBe(false);
  }
});

test("Hive Mono keeps every character but ❌, which Twemoji draws", () => {
  const mono = facesOf("Hive Mono");
  expect(mono).toHaveLength(2);
  for (const face of mono) {
    // WebKit's fallback starts from this family: a Twemoji face in it would take ⚠ and ❤ too.
    expect(face).toContain("HiveMono-");
    for (const char of " W0#*✓❯❋❍═\u{10ffff}") expect(covers(face, char), char).toBe(true);
    expect(covers(face, "❌")).toBe(false);
  }
});

test("the font is the one scripts/build-terminal-font.sh makes", () => {
  const script = read("../scripts/build-terminal-font.sh").toString();
  const pinned = /^TWEMOJI_BUILT_SHA=([0-9a-f]{64}) /m.exec(script)?.[1];
  const font = createHash("sha256").update(read("assets/fonts/Twemoji.Mozilla.ttf")).digest("hex");
  expect(font).toBe(pinned as string);
});
