# 36.8 — Emoji in the terminal: Twemoji

The test the task asked for, and what it decided. Pages with xterm.js 6 and its WebGL and DOM
renderers, the real `@font-face` rules of `src/styles.css`, headless Playwright WebKit and Chromium on
macOS 27, at 1x and 2x, font sizes 8, 13 and 32 px (the settings' smallest, the default, the largest).

**Result: WebKit draws Twemoji well, so it is bundled.** Fluent Emoji Flat, the other option, was not
needed and not tested.

Pictures (WebKit, WebGL, 13 px, 2x): [before](terminals/emoji-before.webp) →
[after](terminals/emoji-after.webp). [Both engines and renderers](terminals/emoji-engines.webp) at
32 px; [8 px](terminals/emoji-8px.webp) at 1x and 2x, before and after.

## The font

`Twemoji.Mozilla.ttf`, release v0.7.0 of [mozilla/twemoji-colr](https://github.com/mozilla/twemoji-colr)
(Twemoji 14), pinned by sha256 in `scripts/build-terminal-font.sh`. Twemoji itself releases only
pictures, no font. The script makes one change: the variation selector U+FE0F gets no width. As
released it is as wide as an emoji, and WebKit left a blank after 🛠️ or ⭐️. The pictures are Mozilla's,
and the sha256 of the result is pinned too.

| | Before | After |
|---|---|---|
| Frontend bundle (`dist/`, bytes) | 6,189,791 | 7,693,316 (+1,501,720 the font) |

It stays a TTF: FontForge, the script's converter, does not keep colour tables. `woff2_compress`, a
tool the script does not use, makes it 493,000 bytes. Brotli alone takes the TTF to 608 KB.

## What was tested

| Question | Answer |
|---|---|
| Colour format | COLR v0: both engines, both renderers. An SVG font (TwitterColorEmoji-SVGinOT 15.1): WebKit in colour, Chromium only outlines ([picture](terminals/emoji-svg-font.webp)), and it is 15 MB. COLR it is |
| Wins over Apple Color Emoji | Yes, in all four combinations |
| Sharpness | Vector at every size: clean at 13 and 32 px, 1x and 2x; at 8 px and 1x (an 8 px picture) shapes blur as the system's do, ✅ ❌ 🟢 🔴 still told apart |
| Two cells | Fits at every size. At 8 and 13 px the system's emoji touched the next character; Twemoji's do not |
| Skin tones, ZWJ | WebGL: drawn as their parts, side by side (👍 and a swatch, 👩 and 💻), as before: xterm gives each part its cells. DOM: joined, as before; 🏳️‍🌈 there is a cell narrower than its two parts on WebKit |
| Flags | A country flag is two letters of one cell each to xterm, and a Twemoji letter is two cells wide: they covered each other ("🇺🇸" read "LS"). Left as they were (dashed letters). 🏴󠁧󠁢󠁥󠁮󠁧󠁿 is one character with tags and is Twemoji's |
| Digits, `#`, `*`, ✓ ✔ ✗ ⚠ ❯ ❤ ☁ ★ ● ▶ ⏺ ℹ ™ © ® | Not a pixel differs from before, in the 24 combinations of engine, renderer, size and scale |
| Nerd Font icons, ligatures | Unchanged. ⚡ is one of Nerd Font's icons (prompts use it) and stays |
| Bold, italic, dim | Bold and italic: the same picture, upright (the face is declared for both, so the font is fetched once; the pictures here are from before that and show italic slanted). Dim: dimmed on Chromium, full colour on WebKit, as the system's |

## The editor

The editor is DOM text, where the system's font joins a sequence into one picture. A sequence that
begins with a character of Twemoji's range and that the font lacks would show as its parts instead. All
6,227 sequences of Unicode 16's `emoji-test.txt`, and each emoji followed by U+FE0F, were measured in a
CodeMirror view, 32 px, with the family before Twemoji and after:

| Wider than before (split, or with a blank) | WebKit | Chromium |
|---|---|---|
| The font as released, the terminal's range (DOM text) | 2,380 | 17 |
| U+FE0F with no width, the terminal's range (DOM text) | 1,131 | 17 |
| And the editor's own range (CodeMirror) | 0 | 0 |

In the first two rows ❌ counts as one: Plex's thin sign became an emoji, on purpose. So running text
(`--font-code`: the editor, Markdown's code) names a second family, **Twemoji Text**: the same file, less
the characters that begin a sequence the font lacks (most people, 🐦 🍋 🍄 🏳 🏴 👁 😶). Those stay the
system's, whole.

## What it decided

- **`unicode-range`:** the emoji the system drew in colour without a variation selector, measured in both
  engines: Unicode's `Emoji_Presentation` and the pictographs from U+1F300 up (🖥 🗂 🛠), less the flags'
  letters and ⚡.
- **❌** was not the system's: IBM Plex Mono has a thin one of its own, in the text's colour. The task
  wants ✅ / ❌ to keep their meaning, so U+274C is left out of Hive Mono's `unicode-range` (the font
  file is unchanged) and Twemoji's red one shows.
- **Never a Twemoji face inside the "Hive Mono" family.** It was the first try for ❌: WebKit starts its
  own fallback from the first family's faces, whatever their range, and drew ⚠ ❤ ✔ ▶ and the flags'
  letters with Twemoji. `src/emojiFont.test.ts` and `e2e/terminal-emoji.e2e.ts` guard it.

## What stays the system's

- **Signs with a variation selector: ⚠️ ❤️ ✔️ ℹ️ ▶️ and keycaps (1️⃣).** On macOS both engines choose the font
  by the first character, so ⚠️ and ⚠ go together: giving Twemoji ⚠️ would turn every plain ⚠ into a wide colour
  picture, which the task rules out. WebKit's Linux port differs: it looks for the font of a sign with
  U+FE0F with a 🐈 in the sign's place (`fontForCombiningCharacterSequence`), so Twemoji draws ⚠️ and ❤️
  there whatever the range; a plain ⚠ or ❤ is unchanged. WebKit turns that rule
  (`ENABLE_EMOJI_POLICY_FONT_MATCHING`) off on Apple's platforms, so WKWebView should not show it.
  In the editor there, ❤️‍🔥 is therefore Twemoji's and shows as ❤ and 🔥: that port also hands HarfBuzz the
  plain ❤ for ❤ and U+FE0F (`SkiaHarfBuzzFont::glyph`), and the font's sequence is spelled with U+FE0F.
  `hb-shape` shows the same: one glyph with U+FE0F, two without. Hive's app does not run on that port.
- **Mixed sequences.** ❤️‍🔥 begins with ❤: in the editor it is the system's, whole. In a terminal each part
  has its own cells (WebGL), so the two styles meet: the system's ❤️ beside Twemoji's 🔥, and Twemoji's 🤷
  beside the system's ♀️ for 🤷‍♀️. Before, both parts were the system's.
- **In the editor, the characters Twemoji Text leaves out**, with or without a sequence: 🤷 or 👩 alone is
  the system's there and Twemoji's in a terminal.
- **Emoji newer than Unicode 14** (🫨 🪿 🩷 and 24 more of Emoji 16): Mozilla's font does not have them.

## What only the real app can prove

Playwright's WebKit is close to WKWebView, not the same build. In Hive on the Mac:

1. In a terminal: `printf '🦀 🥟 ✅ ❌ 🟢 🔴 🚀 | ⚠ ✓ ❯ 0123 #* | ⚠️ 1️⃣\n'`. The first group is flat (Twemoji),
   the second as always, the third the system's.
2. ⌘- down to 8 and ⌘= up to 32: still sharp, each emoji within its two cells.
3. On a 1x external display, the same line.
4. Open a file with emoji in the editor: the same pictures.
5. Quit, open Hive again and look at the first terminal: no emoji in the system's style left over from
   before the font loaded.
