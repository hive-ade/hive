# Source of `animation-performance`

- **Upstream:** https://github.com/emilkowalski/skills, path `skills/animation-performance/`
- **Commit:** `f2a50de0df80919bea4a498af1c7d2b38bce5ebf`
- **License:** MIT
- **Review:** `docs/review/skills.md` section 9 (2026-12-07); recommendation **Adapt**.
- **Copied:** fetched on 2026-12-07 with the skills CLI and read as text; no script from it was run.

## What changed

- Dropped the canned "Initial Response" and the link to `animate-expo` (not imported).
- Added an "In Hive" section like `animate`'s: no motion library, the prototype wins, tokens and motion in `src/styles.css`, `e2e/animations.e2e.ts`, TDD and the gates for a fix.
- The Motion version table, shorthands and "Framer Motion for complex motion" are background only; the working split is CSS plus WAAPI, and a library needs the human (`CLAUDE.md` rule 3).
- "Profile on a real mid-range phone" became profiling in Hive's WebView (WKWebView through Safari's Web Inspector, 120 Hz displays) and checking with `e2e/animations.e2e.ts`; recordings go to the scratchpad. The Phase 1 example row is Hive's busy tab bar.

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
