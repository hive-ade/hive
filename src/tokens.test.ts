import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { AA_TEXT, contrast, parseHex } from "./contrast";
import fixture from "./transport/mockThemes.json" with { type: "json" };

// The design system's guard (33.1, docs/review/design/design-system.md): every measure of the
// style sheet is a token, so a later change cannot bring back a size, a radius or a shadow that
// belongs to no scale. The theme's tokens are the first `:root` (kept equal to One Dark by
// `theme.test.ts`); the ones no theme sets are the second.

type Declaration = { line: number; selector: string; property: string; value: string };

/** Every declaration of `css` with the selector (and at-rules) around it, comments left out. */
function declarations(css: string): Declaration[] {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " "));
  const found: Declaration[] = [];
  const around: string[] = [];
  let piece = "";
  let line = 1;
  let start = 1;
  const declare = () => {
    const at = piece.indexOf(":");
    if (at > 0 && around.length > 0) {
      found.push({
        line: start,
        selector: around.join(" | "),
        property: piece.slice(0, at).trim(),
        value: piece
          .slice(at + 1)
          .replace(/\s+/g, " ")
          .trim(),
      });
    }
    piece = "";
  };
  for (const char of text) {
    if (char === "\n") line++;
    if (char === "{") {
      around.push(piece.replace(/\s+/g, " ").trim());
      piece = "";
    } else if (char === "}") {
      declare();
      around.pop();
    } else if (char === ";") {
      declare();
    } else {
      if (piece.trim() === "") start = line;
      piece += char;
    }
  }
  return found;
}

const sheet = declarations(readFileSync(join(import.meta.dir, "styles.css"), "utf8"));
/** The rules' own declarations: not a token's definition, not a font's file. */
const rulesOf = (found: Declaration[]) =>
  found.filter((d) => !d.property.startsWith("--") && d.selector !== "@font-face");
const rules = rulesOf(sheet);

/** A token defined by a rule for its own element, not by one of the two `:root`s of the scales. */
const localTokens = (found: Declaration[]) =>
  found.filter((d) => d.property.startsWith("--") && !/^:root(\[|$)/.test(d.selector));

/** `found` as lines to read in a failure: where, and what. */
const lines = (found: Declaration[]) =>
  found.map((d) => `${d.line}: ${d.selector} { ${d.property}: ${d.value} }`);

/** A length written as a number: `5px`, `1.5em`; `0px` (inside a `calc`) is no length. */
const RAW_LENGTH = /(?<![\w.-])(?!0px)\d*\.?\d+(px|r?em|ch)\b/;
/** A token cut off its scale: multiplied by a fraction or divided (`var(--space-1) * 2.5`, `/ 2`). */
const OFF_STEP = /var\(--[a-z0-9-]+\)\s*(\*\s*\d*\.\d+|\/\s*\d)/;
const raw = (value: string) => RAW_LENGTH.test(value) || OFF_STEP.test(value);

const SPACING = /^(padding|margin)(-(top|right|bottom|left|inline|block))?$|^(row-|column-)?gap$/;
/** Paddings, margins and gaps off the spacing scale. */
const rawSpacing = (found: Declaration[]) =>
  rulesOf(found).filter((d) => SPACING.test(d.property) && raw(d.value));
/** Tokens a rule defines with a raw length: a measure of its own belongs in the second `:root`. */
const rawLocalTokens = (found: Declaration[]) => localTokens(found).filter((d) => raw(d.value));

test("the parser reads declarations, their selectors and their lines", () => {
  const css =
    "a {\n  color: red; /* b { x: y } */\n}\n@media (x) {\n  b:hover {\n    gap: 1px\n  }\n}\n";
  expect(declarations(css)).toEqual([
    { line: 2, selector: "a", property: "color", value: "red" },
    { line: 6, selector: "@media (x) | b:hover", property: "gap", value: "1px" },
  ]);
});

test("every padding, margin and gap is a step of the spacing scale or a named measure", () => {
  expect(lines(rawSpacing(sheet))).toEqual([]);
});

test("a token a rule defines for itself takes its measure from the scales too", () => {
  expect(lines(rawLocalTokens(sheet))).toEqual([]);
});

test("a raw measure hidden in a rule's own token, or a step cut off its scale, is caught", () => {
  const probe = declarations(
    ".probe-b { --my-pad: 5px; padding: var(--my-pad); margin: calc(var(--space-1) * 2.5) }",
  );
  expect(lines(rawLocalTokens(probe))).toEqual(["1: .probe-b { --my-pad: 5px }"]);
  expect(lines(rawSpacing(probe))).toEqual(["1: .probe-b { margin: calc(var(--space-1) * 2.5) }"]);
  // The scales' own `:root`s define the measures; a theme's `:root[…]` may too.
  const scales = declarations(':root { --x: 5px }\n:root[data-appearance="light"] { --y: 1px }');
  expect(rawLocalTokens(scales)).toEqual([]);
});

test("every font size is a step of the type scale", () => {
  const off = rules.filter(
    (d) => d.property === "font-size" && !/^(var\(--fs-[a-z0-9-]+\)|inherit)$/.test(d.value),
  );
  expect(lines(off)).toEqual([]);
});

test("every font weight is one the bundled fonts have", () => {
  // Atkinson Hyperlegible Next and IBM Plex Mono ship 400, 500 and 600 (`src/styles.css`'s
  // `@font-face`s, `@fontsource/ibm-plex-mono`); `bold` is Hive Mono's, in code only: the syntax
  // tokens and the completion list's matched letters.
  const code = /^\.tok-|\.cm-completionMatchedText$/;
  const off = rules.filter(
    (d) =>
      d.property === "font-weight" &&
      !/^(400|500|600|normal|var\(--syn-[a-z]+-weight\))$/.test(d.value) &&
      !(d.value === "bold" && code.test(d.selector)),
  );
  expect(lines(off)).toEqual([]);
});

test("every corner radius is a radius token, a circle or square", () => {
  const off = rules.filter(
    (d) =>
      d.property.endsWith("radius") &&
      !d.value.split(" ").every((v) => /^(var\(--radius(-[a-z]+)?\)|50%|0)$/.test(v)),
  );
  expect(lines(off)).toEqual([]);
});

test("every border, outline and shadow takes its widths and its geometry from a token", () => {
  const drawn = /^(border(-(top|right|bottom|left|width))?|outline(-offset)?|box-shadow)$/;
  const raw = rules.filter((d) => drawn.test(d.property) && RAW_LENGTH.test(d.value));
  expect(lines(raw)).toEqual([]);
});

test("every transition and animation takes its duration from a token", () => {
  const raw = rules.filter(
    (d) => /^(transition|animation)$/.test(d.property) && /(?<![\w.-])\d*\.?\d+m?s\b/.test(d.value),
  );
  expect(lines(raw)).toEqual([]);
});

test("no colour is written outside the theme's tokens", () => {
  const raw = rules.filter((d) => /#[0-9a-f]{3,8}\b|\b(rgba?|hsla?)\(/i.test(d.value));
  expect(lines(raw)).toEqual([]);
});

test("the prototype's off-scale steps are gone: no `--proto-*` is defined or used (changes #1)", () => {
  // 33.19: docs/prototype/'s 1, 3, 5, 7 and 14 px went onto the spacing scale (icon and label 6,
  // the dialogs' rhythm 16, two-line rows 2, the rest the next step); a rule takes `--space-*`.
  const proto = sheet.filter((d) => d.property.startsWith("--proto-") || /--proto-/.test(d.value));
  expect(lines(proto)).toEqual([]);
});

test("the 26 declarations that held a `--proto-*` step take the approved one (changes #1)", () => {
  // The human's choice of 2026-12-20, from the preview's table: icon and label 6px, the dialogs'
  // and the empty state's rhythm 16px, two-line rows 2px, the rest the next step.
  const approved: [selector: string, property: string, value: string][] = [
    [".ghost", "gap", "var(--space-3)"],
    [".sidebar .ghost", "padding", "0 var(--space-4) 0 var(--space-3)"],
    [".tab", "gap", "var(--space-3)"],
    [".tab-label", "gap", "var(--space-3)"],
    [".terminal-host", "padding", "var(--space-6) var(--space-7) var(--space-6)"],
    [".files-info", "gap", "var(--space-2)"],
    [".status-dot", "margin-right", "var(--space-2)"],
    [
      ".tree-row.agent",
      "padding",
      "var(--space-2) var(--space-4) var(--space-2) var(--indent-agent)",
    ],
    [".agent .row-main", "gap", "var(--space-3)"],
    [".subagent-line", "gap", "var(--space-3)"],
    [".agent-lines", "gap", "var(--space-1)"],
    [".session-main", "gap", "var(--space-1)"],
    [".empty-state-content", "gap", "var(--space-7)"],
    [".empty-state-example", "padding-top", "var(--space-7)"],
    // The approved identity's dialogs and Settings (R, 36.1): rows with a hairline, no gaps.
    [".dialog-body", "padding", "0 var(--space-7) var(--space-6)"],
    [".settings-body .setting", "padding", "var(--space-5) 0"],
    [".settings-title", "margin", "0 0 var(--space-3)"],
    [".settings-body > .settings-group", "padding", "var(--space-7) 0 0"],
    [".host-join", "margin-top", "var(--space-7)"],
    [".branch-list", "padding", "var(--space-2)"],
    [".folder-list", "padding", "var(--space-2)"],
    [".dialog footer.picker-hints", "gap", "var(--space-7)"],
    [".dialog footer.picker-hints", "padding", "var(--space-4) var(--space-6)"],
    [".dialog footer.picker-hints > span", "gap", "var(--space-3)"],
    [".toast-text", "padding-top", "var(--space-1)"],
    [".pulls-bar .ghost:not(.icon)", "gap", "var(--space-3)"],
  ];
  expect(approved.length).toBe(26);
  const set = approved.map(([selector, property]) => {
    const value = rules.find((d) => d.selector === selector && d.property === property)?.value;
    return [selector, property, value ?? "(not set)"];
  });
  expect(set).toEqual(approved);
});

test("the focus ring is the accent's, and a field's is as thick as a button's (changes #4)", () => {
  // The look before the service answers: `--focus` is `--accent`'s colour, `--focus-w` 2px.
  const root = (name: string) =>
    sheet.find((d) => d.selector === ":root" && d.property === name)?.value;
  expect(root("--focus")).toBe(root("--accent"));
  expect(root("--focus-w")).toBe("2px");
  // A field's border is one pixel of its ring already: the shadow outside it draws the rest, so
  // the ring is `--focus-w` thick and not a border thicker. Only a ring drawn inside (a row's, a
  // ghost button's) or past a gap (the primary's) takes the whole width.
  const whole = rules.filter((d) =>
    d.value.split(",").some((shadow) => /^\s*0 0 0 var\(--focus-w\)/.test(shadow)),
  );
  expect(lines(whole)).toEqual([]);
  const rings = rules.filter((d) => d.value.includes("var(--focus-w) - var(--border-w)"));
  expect(rings.length).toBeGreaterThan(8);
  for (const ring of rings) {
    const border = rules.find(
      (d) =>
        d.selector === ring.selector && d.line < ring.line && /^border(-color)?$/.test(d.property),
    );
    expect(`${ring.selector}: ${border?.value}`).toMatch(/var\(--(focus|error)\)$/);
  }
});

test("Restart to update is filled with the primary's colours, AA at rest and hovered (33.19)", () => {
  /** The value of `property` the rule `selector` sets, a token's name. */
  const token = (selector: string, property: string) => {
    const value = rules.find((d) => d.selector === selector && d.property === property)?.value;
    return /^var\((--[a-z0-9-]+)\)$/.exec(value ?? "")?.[1] ?? `${selector} ${property}: ${value}`;
  };
  const text = token(".update-button", "color");
  const rest = token(".update-button", "background");
  const hover = token(".update-button:not(:disabled):hover", "background");
  expect([text, rest, hover]).toEqual(["--on-accent", "--accent", "--accent-hover"]);
  for (const theme of [fixture.dark["one-dark"], fixture.light["one-light"]]) {
    const vars: Record<string, string> = theme.vars;
    const rgb = (name: string) => parseHex(vars[name] ?? "")?.rgb ?? [0, 0, 0];
    for (const background of [rest, hover]) {
      expect(contrast(rgb(text), rgb(background))).toBeGreaterThanOrEqual(AA_TEXT);
    }
  }
});

test("a placeholder reads as the tertiary text, AA in a field, in every built-in theme (38.16)", () => {
  const inks = rules
    .filter((d) => d.selector.includes("::placeholder") && d.property === "color")
    .map((d) => d.value);
  expect(inks).toEqual(["var(--text-3)"]);
  for (const theme of [
    fixture.dark["hive-dark"],
    fixture.light["hive-light"],
    fixture.dark["one-dark"],
    fixture.light["one-light"],
  ]) {
    const vars: Record<string, string> = theme.vars;
    const rgb = (name: string) => parseHex(vars[name] ?? "")?.rgb ?? [0, 0, 0];
    expect(contrast(rgb("--text-3"), rgb("--bg"))).toBeGreaterThanOrEqual(AA_TEXT);
    expect(contrast(rgb("--text-3"), rgb("--panel"))).toBeGreaterThanOrEqual(AA_TEXT);
  }
});

test("a pull request's number is AA on the sidebar's rows, in every built-in theme (38.16)", () => {
  const badge = sheet.filter((d) => d.selector.startsWith(".pull-badge"));
  const color = badge.find((d) => d.property === "color")?.value ?? "";
  const share = Number(
    /^color-mix\(in srgb, var\(--ink\) (\d+)%, var\(--text\)\)$/.exec(color)?.[1],
  );
  const inks = badge
    .filter((d) => d.property === "--ink")
    .map((d) => /^var\((.*)\)$/.exec(d.value)?.[1] ?? "");
  expect(inks).toEqual(["--git-added", "--text-3", "--merged", "--git-deleted"]);
  // A row at rest, hovered, selected, and selected and hovered.
  const surfaces = ["--frame-hover", "--frame-selected", "--frame-selected-hover"].map((name) =>
    Number(
      /^color-mix\(in srgb, var\(--text\) (\d+)%, var\(--window\)\)$/.exec(
        sheet.find((d) => d.selector.includes(".sidebar") && d.property === name)?.value ?? "",
      )?.[1],
    ),
  );
  expect(surfaces).toEqual([4, 8, 12]);
  for (const theme of [
    fixture.dark["hive-dark"],
    fixture.light["hive-light"],
    fixture.dark["one-dark"],
    fixture.light["one-light"],
  ]) {
    const vars: Record<string, string> = theme.vars;
    const rgb = (name: string) => parseHex(vars[name] ?? "")?.rgb ?? [0, 0, 0];
    const text = rgb("--text");
    for (const ink of inks) {
      const mix = (a: typeof text, b: typeof text, part: number): typeof text => {
        const of = (i: 0 | 1 | 2) => (a[i] * part + b[i] * (100 - part)) / 100;
        return [of(0), of(1), of(2)];
      };
      for (const part of [0, ...surfaces]) {
        const row = mix(text, rgb("--window"), part);
        expect(contrast(mix(rgb(ink), text, share), row)).toBeGreaterThanOrEqual(AA_TEXT);
      }
    }
  }
});

test("black and white drawings both show on an SVG's checks, whatever the theme (38.22)", () => {
  const under = sheet
    .filter((d) => d.selector === ".media-view .svg-image")
    .map((d) => d.value)
    .join();
  const names = new Set([...under.matchAll(/var\((--svg-[a-z-]+)\)/g)].map(([, name]) => name));
  const checks = [...names].map((name) => sheet.find((d) => d.property === name)?.value ?? "");
  expect(checks).toHaveLength(2);
  for (const check of checks) {
    const grey = parseHex(check)?.rgb ?? [0, 0, 0];
    // WCAG 1.4.11's contrast of a graphic.
    expect(contrast(grey, [0, 0, 0])).toBeGreaterThanOrEqual(3);
    expect(contrast(grey, [255, 255, 255])).toBeGreaterThanOrEqual(3);
  }
});

test("every token the rules use is defined, and every token defined is used", () => {
  const defined = new Set(sheet.filter((d) => d.property.startsWith("--")).map((d) => d.property));
  const used = new Set(
    sheet.flatMap((d) => [...d.value.matchAll(/var\((--[a-z0-9-]+)/g)].map((m) => m[1] as string)),
  );
  // Set from a component, for one element: its style attribute, or the editor's own.
  const fromCode = [
    "--chip",
    "--tail",
    "--toast-life",
    "--drop",
    "--split",
    // The room beside a terminal's centred text (38.23).
    "--text-inset",
    "--depth",
    "--dialog-height",
    "--docs-width",
    "--docs-height",
    // A bar of the timeline, and the chart's length and time (37.8), in ms.
    "--bar-start",
    "--bar-end",
    "--axis",
    "--now",
    "--lane",
  ];
  const missing = [...used].filter((name) => !defined.has(name) && !fromCode.includes(name));
  expect(missing).toEqual([]);
  // A theme's keys are the theme file's API (28.16), whether a rule reads them or the app does
  // (the terminal's colours, the presence chips'): only the measures no theme sets must be used.
  const themeKeys = new Set(Object.keys(fixture.dark["one-dark"].vars));
  const unused = [...defined].filter((name) => !themeKeys.has(name) && !used.has(name));
  expect(unused).toEqual([]);
  // A property set from code never shares a theme variable's name: on its element it would hide
  // the theme's value (33.20: `--progress`, a theme colour, and the tab's percentage). Only names
  // written as literals are seen: one built at run time is not.
  expect(fromCode.filter((name) => themeKeys.has(name))).toEqual([]);
  const setInCode = sources().flatMap((text) =>
    [...text.matchAll(/"(--[a-z0-9-]+)":|setProperty\(\s*"(--[a-z0-9-]+)"/g)].map(
      (m) => (m[1] ?? m[2]) as string,
    ),
  );
  expect(setInCode.filter((name) => themeKeys.has(name))).toEqual([]);
});

/** The text of every component and module of the app, tests left out. */
function sources(): string[] {
  const read = (folder: string): string[] =>
    readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
      const path = join(folder, entry.name);
      if (entry.isDirectory()) return read(path);
      return /\.tsx?$/.test(entry.name) && !entry.name.includes(".test.")
        ? [readFileSync(path, "utf8")]
        : [];
    });
  return read(import.meta.dir);
}

test("every icon is drawn at a size of the icon scale", () => {
  // 10 carets, 12 beside text, 14 the icon, 16 the title bar's, 28 an empty state's.
  // `size={12}`, a default `({ size = 12 })`, or an object of props `{ size: 14, … }`.
  const sizes = sources().flatMap((source) =>
    [...source.matchAll(/\bsize=\{(\d+)\}|\{\s*size = (\d+)|\bsize: (\d+)/g)].map((m) =>
      Number(m[1] ?? m[2] ?? m[3]),
    ),
  );
  expect(sizes.length).toBeGreaterThan(20);
  expect([...new Set(sizes)].sort((a, b) => a - b)).toEqual([10, 12, 14, 16, 28]);
});

test("a tab's words are AA on the strip and on the pane, in every built-in theme (34.2)", () => {
  /** The token the rule `selector` sets for `property`. */
  const token = (selector: string, property: string) => {
    const value = rules.find((d) => d.selector === selector && d.property === property)?.value;
    return /^var\((--[a-z0-9-]+)\)$/.exec(value ?? "")?.[1] ?? `${selector} ${property}: ${value}`;
  };
  // Inactive tabs (and their notes and label chip) are words on the frame; the open one is on
  // the pane, its notes too.
  const words = [
    token(".tab", "color"),
    token(".tab-note", "color"),
    token(".tab .tab-badge", "color"),
  ];
  const open = token('.tab[data-active="true"]', "color");
  expect([...words, open]).toEqual(["--text-2", "--text-2", "--text-2", "--text"]);
  expect([
    token(".terminals", "background"),
    token('.tab[data-active="true"]', "background"),
  ]).toEqual(["--window", "--pane"]);
  const themes = [
    fixture.dark["hive-dark"],
    fixture.light["hive-light"],
    fixture.dark["one-dark"],
    fixture.light["one-light"],
  ];
  for (const theme of themes) {
    const vars: Record<string, string> = theme.vars;
    // Every colour is the theme's own, an opaque hex: none missing, none read as black.
    const used = [...new Set([...words, open, "--window", "--pane"])];
    expect(used.filter((name) => !parseHex(vars[name] ?? ""))).toEqual([]);
    const rgb = (name: string) => parseHex(vars[name] as string)?.rgb as [number, number, number];
    for (const [text, surface] of [
      ...words.flatMap((w) => [
        [w, "--window"],
        [w, "--pane"],
      ]),
      [open, "--pane"],
    ] as [string, string][]) {
      expect(`${text} on ${surface}: ${contrast(rgb(text), rgb(surface)) >= AA_TEXT}`).toBe(
        `${text} on ${surface}: true`,
      );
    }
  }
});
