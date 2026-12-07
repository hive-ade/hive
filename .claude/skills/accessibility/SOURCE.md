# Source of `accessibility`

- **Upstream:** https://github.com/addyosmani/web-quality-skills, path `skills/accessibility/`
- **Commit:** `afa8da942115f2961fdbfa80807ea0b232ff6c00`
- **License:** MIT
- **Review:** `docs/review/skills.md` (task 28.3); recommendation **Adapt**, approved by the human on 2026-11-27.
- **Copied:** Hive task 28.4. Fetched on 2026-11-27 as the pinned commit's tarball (`codeload.github.com/<repo>/tar.gz/<commit>`) into a new empty folder outside the repository (the agent's worktree isolation refused a `git clone` there); read as text, no script from it was run.

Merged in later from a second upstream:

- **Upstream:** https://github.com/jakubkrehel/skills, path `skills/better-accessibility/`
- **Commit:** `0a657eaee0c43cbc6ec32ccb92abe9a946c972a6`
- **License:** MIT
- **Review:** `docs/review/skills.md` section 9 (2026-12-07).
- **Merged:** 2026-12-07, from a copy installed by the skills CLI outside the repository, read as text; no script from it was run.

## What changed

From `addyosmani/web-quality-skills`:

- The evidence workflow and the automated testing section use Playwright on the mock transport (accessibility snapshots, keyboard paths, `toMatchAriaSnapshot`) instead of Lighthouse and a global axe CLI; `@axe-core/playwright` approved (2026-11-27) but added only by the first task that uses it.
- Dropped website-only sections: media alternatives, skip links, page language, accessible authentication; the drag alternative names Hive's Alt+↑/↓ (#57).
- `references/A11Y-PATTERNS.md` without the skip-link and screen-reader-commands sections; `references/WCAG.md` with the testing-tools table updated.

From `jakubkrehel/skills` (`better-accessibility`, 2026-12-07):

- `SKILL.md`: "Common issues by impact" replaced by "Findings and verdict" from its `reporting.md` (HIGH only for a WCAG A/AA criterion or a blocked assistive-tech task; AAA, APG conventions and 44/40px targets are recommendations; `file:line` / Before / After / Why table; Block or Approve; unrun checks "Not verified"). The frontmatter description mentions the findings and verdict; its triggers are unchanged.
- `SKILL.md`: large text corrected to 24px / 18.67px bold (WCAG states points); the focus-ring examples now keep the browser default first, else Hive's `--focus` token checked at 3:1 against every adjacent colour (hover and selected included), plus a forced-colors rule with a system colour; the claim that a `currentColor` ring is already contrast-checked is gone.
- `SKILL.md`: a "Before you finish" grep table (without its viewport row; the drag row names #57).
- `SKILL.md`: the reduced-motion kill switch replaced by the opt-in `prefers-reduced-motion: no-preference` pattern and the disable / replace / keep table; the session-expiry Timing example replaced by its toast rules.
- New `references/FOCUS-KEYBOARD.md`: tabindex values, roving tabindex, `aria-activedescendant` (as in `src/ui/Select.tsx`), the APG key map per widget, Escape closes the most recent layer, destructive confirmations focus the least destructive action, focus returns to the trigger or the nearest container, a custom overlay renders outside the `inert` container.
- `references/A11Y-PATTERNS.md`: disabled vs `aria-disabled` (tooltips on disabled controls, pending submit keeps focus), the four-step announcement order (status regions rendered empty first), accessible-name precedence and Label in Name (2.5.3), no `aria-label` on a plain `div`, no dangling IDs, no `aria-hidden` over focusable content, SVG naming, hit-area extension by pseudo-element and `pointer-events: none` on decorative layers.
- Left out: cross-links to its other `better-*` skills, `agents/openai.yaml`, the website-only parts (skip link, `<main>` and `document.title`, SPA route focus, Cmd/middle-click links, the `autocomplete`/`inputmode` tables, viewport `maximum-scale`, iOS zoom, captions, `rem` media queries, HIG/Material sizes) and its ⌘/Ctrl+Enter submit shortcut (shortcuts follow `docs/hive.md` #35).

## License notices

`addyosmani/web-quality-skills`:

```
MIT License

Copyright (c) 2026 Addy Osmani

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

`jakubkrehel/skills`:

```
MIT License

Copyright (c) 2026 Jakub Krehel

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
