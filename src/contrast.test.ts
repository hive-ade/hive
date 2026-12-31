import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  AA_LARGE,
  AA_TEXT,
  contrast,
  luminance,
  over,
  parseHex,
  passesAA,
  type Rgb,
  toHex,
} from "./contrast";
import { HIVE_DARK, HIVE_LIGHT, ONE_DARK, ONE_LIGHT } from "./transport/mockThemes";

test("hex colours parse in their three forms and nothing else", () => {
  expect(parseHex("#fff")).toEqual({ rgb: [255, 255, 255], alpha: 1 });
  expect(parseHex(" #282C33 ")).toEqual({ rgb: [40, 44, 51], alpha: 1 });
  expect(parseHex("#85beff40")).toEqual({ rgb: [133, 190, 255], alpha: 64 / 255 });
  for (const bad of ["", "#", "#ff", "#ffff", "#fffff", "#fffffff", "282c33", "#gggggg", "red"]) {
    expect(parseHex(bad)).toBeNull();
  }
  expect(toHex([40, 44, 51])).toBe("#282c33");
  expect(toHex([0, 10, 255])).toBe("#000aff");
});

test("luminance and contrast follow WCAG 2.2", () => {
  expect(luminance([0, 0, 0])).toBe(0);
  expect(luminance([255, 255, 255])).toBe(1);
  // Each channel's weight, and the linear part below 0.04045.
  expect(luminance([255, 0, 0])).toBeCloseTo(0.2126, 4);
  expect(luminance([0, 255, 0])).toBeCloseTo(0.7152, 4);
  expect(luminance([0, 0, 255])).toBeCloseTo(0.0722, 4);
  expect(luminance([10, 10, 10])).toBeCloseTo(10 / 255 / 12.92, 6);
  expect(luminance([11, 11, 11])).toBeCloseTo(((11 / 255 + 0.055) / 1.055) ** 2.4, 6);
  expect(contrast([0, 0, 0], [255, 255, 255])).toBe(21);
  expect(contrast([255, 255, 255], [0, 0, 0])).toBe(21);
  expect(contrast([40, 44, 51], [40, 44, 51])).toBe(1);
  // Known pairs: #767676 on white is the classic 4.54.
  expect(contrast([118, 118, 118], [255, 255, 255])).toBeCloseTo(4.54, 2);
});

test("a translucent colour is composited over what is under it", () => {
  expect(over([255, 255, 255], 1, [0, 0, 0])).toEqual([255, 255, 255]);
  expect(over([255, 255, 255], 0, [0, 0, 0])).toEqual([0, 0, 0]);
  expect(over([255, 0, 100], 0.5, [0, 255, 0])).toEqual([128, 128, 50]);
});

test("AA is 4.5 for text and 3 for large text and marks, at its ends", () => {
  expect(AA_TEXT).toBe(4.5);
  expect(AA_LARGE).toBe(3);
  // #767676 (4.54) passes on white, #777777 (4.48) does not.
  expect(passesAA("#767676", "#ffffff")).toBe(true);
  expect(passesAA("#777777", "#ffffff")).toBe(false);
  expect(passesAA("#777777", "#ffffff", true)).toBe(true);
  // #949494 is 3.03 on white, #959595 2.99.
  expect(passesAA("#949494", "#ffffff", true)).toBe(true);
  expect(passesAA("#959595", "#ffffff", true)).toBe(false);
  // Exactly at the threshold passes: black on a grey whose ratio is 3 or 4.5.
  const grey = (ratio: number) => {
    // luminance = ratio * 0.05 - 0.05 for black text; find the channel by search.
    for (let c = 0; c < 256; c++) if (contrast([c, c, c], [0, 0, 0]) >= ratio) return c;
    return 255;
  };
  const at = grey(AA_TEXT);
  expect(passesAA("#000", toHex([at, at, at]))).toBe(true);
  expect(passesAA("#000", toHex([at - 1, at - 1, at - 1]))).toBe(false);
  // Translucent text counts as it shows: half-transparent black on white is mid grey.
  expect(passesAA("#00000080", "#ffffff")).toBe(false);
  expect(passesAA("#000000ff", "#ffffff")).toBe(true);
  // What cannot be judged fails: a name, a translucent background.
  expect(passesAA("black", "#ffffff")).toBe(false);
  expect(passesAA("#000000", "white")).toBe(false);
  expect(passesAA("#000000", "#ffffff80")).toBe(false);
});

// The vectors the service's port (`crates/hive/src/contrast.rs`, 30.5b) is tested on: both
// functions give these answers.
test("the vectors shared with the service's contrast check give these answers", () => {
  const file = join(import.meta.dir, "../crates/hive/src/contrast_vectors.json");
  const vectors: {
    text: string;
    background: string;
    large: boolean;
    passes: boolean;
    ratio: number | null;
  }[] = JSON.parse(readFileSync(file, "utf8"));
  expect(vectors.length).toBeGreaterThanOrEqual(20);
  for (const v of vectors) {
    const fg = parseHex(v.text);
    const bg = parseHex(v.background);
    const ratio =
      fg && bg && bg.alpha === 1 ? contrast(over(fg.rgb, fg.alpha, bg.rgb), bg.rgb) : null;
    expect({ ...v, passes: passesAA(v.text, v.background, v.large), ratio }).toEqual(v);
  }
});

// 28.6 and 28.24: both diff palettes pass AA in both themes, as the service resolves the
// built-ins (30.5: `crates/hive/themes/*.json`, through `mockThemes.json`).
const BUILT_INS = {
  "one-dark": ONE_DARK,
  "one-light": ONE_LIGHT,
  "hive-dark": HIVE_DARK,
  "hive-light": HIVE_LIGHT,
};
const STANDARD = Object.fromEntries(Object.entries(BUILT_INS).map(([id, t]) => [id, t.vars]));
const THEMES = Object.fromEntries(
  Object.entries(BUILT_INS).map(([id, t]) => [id, { ...t.vars, ...t.colorblind_vars }]),
);
const PALETTES = { standard: STANDARD, "colour-blind": THEMES };
const SURFACES = ["--bg", "--panel", "--hover", "--selected"];
const COLORS = ["--diff-added", "--diff-modified", "--diff-removed", "--diff-renamed"];

/** `tints`, each over the last, over `base`: what a line of the diff shows. */
function layered(base: string, ...tints: string[]): string {
  let rgb = parseHex(base)?.rgb ?? ([0, 0, 0] as const);
  for (const tint of tints) {
    const top = parseHex(tint);
    if (!top) throw new Error(`not hex: ${tint}`);
    rgb = over(top.rgb, top.alpha, rgb);
  }
  return toHex(rgb);
}

for (const [palette, themes] of Object.entries(PALETTES)) {
  for (const [theme, t] of Object.entries(themes)) {
    test(`the ${palette} diff colours pass AA as text on every surface, in ${theme} (28.6, 28.24)`, () => {
      for (const color of COLORS) {
        for (const surface of SURFACES) {
          expect({ color, surface, passes: passesAA(t[color], t[surface]) }).toEqual({
            color,
            surface,
            passes: true,
          });
        }
      }
    });

    test(`the text passes AA on the ${palette} diff's line tints, in ${theme} (28.6, 28.24)`, () => {
      const lines = [
        layered(t["--bg"], t["--diff-added-line"]),
        layered(t["--bg"], t["--diff-added-line"], t["--diff-added-text"]),
        layered(t["--bg"], t["--diff-removed-line"]),
        layered(t["--bg"], t["--diff-removed-line"], t["--diff-removed-text"]),
        layered(t["--bg"], t["--diff-moved-line"]),
      ];
      for (const line of lines) {
        expect({ line, passes: passesAA(t["--text"], line) }).toEqual({ line, passes: true });
      }
      // The label over a moved block (37.16), on the line's own tint.
      const moved = layered(t["--bg"], t["--diff-moved-line"]);
      expect(passesAA(t["--diff-moved"], moved)).toBe(true);
    });
  }
}

for (const [palette, themes] of Object.entries(PALETTES)) {
  test(`a comment reads on the ${palette} diff's changed lines and words in Hive's themes, One's as they were (39.14)`, () => {
    for (const [id, t] of Object.entries(themes)) {
      if (id.startsWith("one-")) {
        expect([id, t["--diff-comment"]]).toEqual([id, t["--syn-comment"]]);
        continue;
      }
      for (const kind of ["added", "removed"]) {
        for (const tints of [
          [`--diff-${kind}-line`],
          [`--diff-${kind}-line`, `--diff-${kind}-text`],
        ]) {
          const line = layered(t["--bg"], ...tints.map((v) => t[v]));
          const passes = passesAA(t["--diff-comment"], line);
          expect({ id, tints, passes }).toEqual({ id, tints, passes: true });
        }
      }
      // Still quieter than the code around it.
      const quiet = (v: string) =>
        contrast(parseHex(t[v])?.rgb as Rgb, parseHex(t["--bg"])?.rgb as Rgb);
      expect(quiet("--diff-comment")).toBeLessThan(quiet("--syn-plain"));
    }
  });
}

for (const [palette, themes] of Object.entries(PALETTES)) {
  for (const [theme, t] of Object.entries(themes)) {
    test(`the ${palette} diff's collapsed row passes AA, at rest and under the pointer, in ${theme} (35.1)`, () => {
      const ink = t["--diff-hunk-text"];
      const rest = layered(t["--bg"], t["--diff-hunk"]);
      // 14 % of its ink over the pane (`src/viewer/editor.ts`).
      const hover = layered(t["--bg"], `${ink}24`);
      for (const row of [rest, hover]) {
        expect({ row, passes: passesAA(ink, row) }).toEqual({ row, passes: true });
      }
    });
  }
}

for (const [palette, themes] of Object.entries(PALETTES)) {
  test(`One Dark's selection stands apart from its plain, added and removed lines on the ${palette} diff, its code as legible as on the old one (36.5)`, () => {
    const t = themes["one-dark"];
    const selection = parseHex(t["--editor-selection"])?.rgb as Rgb;
    for (const tints of [
      [],
      ["--diff-added-line"],
      ["--diff-added-line", "--diff-added-text"],
      ["--diff-removed-line"],
      ["--diff-removed-line", "--diff-removed-text"],
    ]) {
      const line = parseHex(layered(t["--bg"], ...tints.map((v) => t[v])))?.rgb as Rgb;
      const apart = selection.reduce((sum, v, i) => sum + Math.abs(v - line[i]), 0);
      // The old grey was 22 to 76 from them: the added line's own grey, nearly.
      expect({ tints, far: apart > 55 }).toEqual({ tints, far: true });
    }
    const inks = Object.keys(t).filter((v) => /^--syn-[a-z]+$/.test(v));
    expect(inks).toHaveLength(10);
    for (const ink of inks) {
      const rgb = parseHex(t[ink])?.rgb as Rgb;
      const legible = contrast(rgb, selection) >= contrast(rgb, [0x3e, 0x44, 0x51]);
      expect({ ink, legible }).toEqual({ ink, legible: true });
    }
  });
}

test("the colour-blind diff's line tints are its colours' own (28.6)", () => {
  for (const t of Object.values(THEMES)) {
    expect(t["--diff-added-line"].slice(0, 7)).toBe(t["--diff-added"]);
    expect(t["--diff-removed-text"].slice(0, 7)).toBe(t["--diff-removed"]);
  }
});

test("a moved line is a grey, neither added nor removed, in every palette (37.16)", () => {
  for (const themes of Object.values(PALETTES)) {
    for (const [id, t] of Object.entries(themes)) {
      const rgb = parseHex(t["--diff-moved"])?.rgb as Rgb;
      expect({ id, grey: Math.max(...rgb) - Math.min(...rgb) < 20 }).toEqual({ id, grey: true });
      expect(t["--diff-moved-line"].slice(0, 7)).toBe(t["--diff-moved"]);
      // Told from the plain lines and from the other two: by its tint, and by an edge of the
      // colour itself, 3:1 on each (WCAG 1.4.11), where code at AA leaves only pale tints.
      const line = (...tints: string[]) =>
        parseHex(layered(t["--bg"], ...tints.map((v) => t[v])))?.rgb as Rgb;
      const moved = line("--diff-moved-line");
      for (const other of [line(), line("--diff-added-line"), line("--diff-removed-line")]) {
        const apart = moved.reduce((sum, v, i) => sum + Math.abs(v - other[i]), 0);
        expect({ id, other, far: apart > 11 }).toEqual({ id, other, far: true });
        expect({ id, other, edge: contrast(rgb, other) >= 3 }).toEqual({ id, other, edge: true });
      }
      if (!id.startsWith("hive-")) continue;
      // Its code stays readable, as on Hive's added and removed lines.
      for (const ink of Object.keys(t).filter((v) => /^--syn-[a-z]+$/.test(v))) {
        // A comment takes its own ink there (39.14).
        const shown = ink === "--syn-comment" ? "--diff-comment" : ink;
        const passes = contrast(parseHex(t[shown])?.rgb as Rgb, moved) >= 4.5;
        expect({ id, ink, passes }).toEqual({ id, ink, passes: true });
      }
    }
  }
});

test("the standard diff colours keep the git colours' hues: green, yellow, red, blue (28.24)", () => {
  const hue = (hex: string) => {
    const [r, g, b] = (parseHex(hex)?.rgb ?? [0, 0, 0]).map((c) => c / 255);
    const max = Math.max(r, g, b);
    const d = max - Math.min(r, g, b);
    const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return (h * 60 + 360) % 360;
  };
  for (const [id, t] of Object.entries(STANDARD)) {
    for (const [diff, git] of [
      ["--diff-added", "--git-added"],
      ["--diff-modified", "--git-modified"],
      ["--diff-removed", "--git-deleted"],
      ["--diff-renamed", "--git-renamed"],
    ]) {
      // Within a few degrees of the git colour: rounding to bytes moves the hue a little.
      const off = Math.abs(hue(t[diff]) - hue(t[git]));
      expect({ id, diff, near: Math.min(off, 360 - off) < 6 }).toEqual({ id, diff, near: true });
    }
    // In One Dark and One Light every one passes now, which the git colours alone did not (the
    // 28.6 ledger row); Hive's pair was drawn after it.
    if (id.startsWith("one-")) {
      expect(
        passesAA(t["--git-added"], t["--panel"]) && passesAA(t["--git-deleted"], t["--panel"]),
      ).toBe(false);
    }
  }
});

test("the colour-blind diff colours use neither red nor green (28.6)", () => {
  for (const t of Object.values(THEMES)) {
    const [r, g, b] = parseHex(t["--diff-added"])?.rgb ?? [0, 0, 0];
    // Added is a blue: blue the strongest channel.
    expect(b).toBeGreaterThan(Math.max(r, g));
    // Removed is an orange: red over green over blue.
    const [rr, rg, rb] = parseHex(t["--diff-removed"])?.rgb ?? [0, 0, 0];
    expect(rr).toBeGreaterThan(rg);
    expect(rg).toBeGreaterThan(rb);
  }
});

test("the frame's steps (34.1): the quiet text reads on hover and selection, not one step more", () => {
  // The sidebar's steps as styles.css mixes them: the text's ink over the frame, in percent.
  const css = readFileSync(join(import.meta.dir, "styles.css"), "utf8");
  const sidebar = css.slice(
    css.indexOf("\n.sidebar {"),
    css.indexOf("}", css.indexOf("\n.sidebar {")),
  );
  const step = (name: string) => {
    const found = sidebar.match(
      new RegExp(
        `--frame-${name}: color-mix\\(in srgb, var\\(--text\\) (\\d+)%, var\\(--window\\)\\)`,
      ),
    );
    return Number(found?.[1]) / 100;
  };
  const [hover, selected, selectedHover] = [
    step("hover"),
    step("selected"),
    step("selected-hover"),
  ];
  expect([hover, selected, selectedHover]).toEqual([0.04, 0.08, 0.12]);
  const vars = HIVE_LIGHT.vars;
  const hex = (name: string) => parseHex(vars[name] as string)?.rgb as Rgb;
  const on = (alpha: number) =>
    contrast(hex("--text-3"), over(hex("--text"), alpha, hex("--window")));
  // Hive Light, the lightest frame: the quiet text passes AA on the row hovered and selected
  // (4.58), and would not on the step a selected row under the pointer would take (4.22): that
  // row keeps its selection's step.
  expect(on(hover)).toBeGreaterThanOrEqual(AA_TEXT);
  expect(on(selected)).toBeGreaterThanOrEqual(AA_TEXT);
  expect(on(selected)).toBeCloseTo(4.58, 1);
  expect(on(selectedHover)).toBeLessThan(AA_TEXT);
  expect(on(selectedHover)).toBeCloseTo(4.22, 1);
  // No rule gives a selected tree row the further step.
  expect(css).not.toMatch(
    /\.tree-row\[data-selected="true"\]:hover[^{]*\{[^}]*frame-selected-hover/,
  );
});
