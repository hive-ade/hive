# Source of `break-ui`

- **Upstream:** https://github.com/emilkowalski/skills, path `skills/break-ui/`
- **Commit:** `f2a50de0df80919bea4a498af1c7d2b38bce5ebf`
- **License:** MIT
- **Review:** `docs/review/skills.md` section 9 (2026-12-07); recommendation **Adapt**.
- **Copied:** fetched on 2026-12-07 with the skills CLI and read as text; no script from it was run.

## What changed

- Dropped the canned "Initial Response" and the links to skills not imported (`prototype`, `emil-design-eng`).
- Added an "In Hive" section: the prototype wins, the worst case enters through the mock transport (`src/transport/mock.ts`) as Playwright e2e cases, screenshots go to the scratchpad, and there is no in-app "Demo / Worst case" toggle and no standalone HTML file in the repository (Phase 3 rewritten, the invocation variants and closing line with it).
- Limits come from the Rust service; "add a limit in both" became: a missing service limit is Rust domain logic (#37), so it goes to the human. Fixes go through TDD and the gates.
- English-only UI (#34): dropped the RTL and translation rows and checks in `SKILL.md` and `CATALOG.md`. `CATALOG.md` gained a "Hive values" section (branch, worktree and path names, emoji, counts 0/1/1,000+, many agents and tabs); the rest is background. Widths are Hive's smallest window (800×500) and a wide one instead of 320px; both themes and Chromium plus WebKit instead of dark mode.
- The description names Hive's worst-case values and the e2e route instead of the toggle; its triggers are upstream's, minus the `emil-design-eng` pointer.

## License notice

```
MIT License

Copyright (c) 2026 Emil Kowalski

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
