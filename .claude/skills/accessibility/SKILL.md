---
name: accessibility
description: Audit and improve the accessibility of Hive's UI following WCAG 2.2 (keyboard, focus, contrast in both themes, targets, ARIA, live regions, reduced motion), with evidence from Playwright on the mock transport and findings rated HIGH/MEDIUM/LOW with a Block or Approve verdict. Use for UI tasks that add or change interactive components, when asked to "improve accessibility", "a11y audit", "keyboard navigation" or "screen reader support", and in the frontend audit.
license: MIT
metadata:
  author: web-quality-skills
  version: "2.0"
---

# Accessibility (a11y)

Comprehensive accessibility guidelines based on WCAG 2.2. Goal: make content usable by everyone, including people with disabilities.

## Evidence-led audit workflow

Hive is a desktop app (a Tauri WebView); its UI is checked in a browser against the Vite dev
server on the mock transport, never in the installed app. The look's authority stays
`docs/prototype/`, `docs/ui-reference.md` and `docs/hive.md` (shortcuts: #35): an accessibility
fix that changes the look or a shortcut is a question for the human first.

1. Start the dev server on your own port and open the flow with the `playwright-cli` skill
   (`pw snapshot`): the accessibility tree gives names, roles, states and landmarks.
2. Exercise the flow with the keyboard only (`pw press Tab`, `Enter`, `Escape`, the #35
   shortcuts), in the light and dark themes (`pw set-color-scheme dark`) and with
   `pw set-reduced-motion reduce`.
3. Localize each problem to its component under `src/` and fix the source.
4. Lock the fix in an e2e spec: a `toMatchAriaSnapshot` of the region (names and roles), keyboard
   steps with web-first assertions, focus checks (`toBeFocused()`).

Automated rule checks (axe): the human approved `@axe-core/playwright` as a dev-dependency on
2026-11-27, but it is not installed yet. The first task that writes an axe check adds it with
`bun add -d @axe-core/playwright` (never by editing `package.json`) and uses it inside an e2e
spec (`new AxeBuilder({ page }).analyze()`, asserting on the violations). No global axe CLI
and no page audit run against a URL. Automated tools detect only a subset of accessibility barriers: a clean run is
not WCAG conformance, and it does not replace the keyboard and tree checks above.

## WCAG Principles: POUR

| Principle | Description |
|-----------|-------------|
| **P**erceivable | Content can be perceived through different senses |
| **O**perable | Interface can be operated by all users |
| **U**nderstandable | Content and interface are understandable |
| **R**obust | Content works with assistive technologies |

## Conformance levels

| Level | Requirement | Target |
|-------|-------------|--------|
| **A** | Minimum accessibility | Must pass |
| **AA** | Standard compliance | Should pass (legal requirement in many jurisdictions) |
| **AAA** | Enhanced accessibility | Nice to have |

---

## Perceivable

### Text alternatives (1.1)

**Images require alt text:**
```html
<!-- ❌ Missing alt -->
<img src="chart.png">

<!-- ✅ Descriptive alt -->
<img src="chart.png" alt="Bar chart showing 40% increase in Q3 sales">

<!-- ✅ Decorative image (empty alt) -->
<img src="decorative-border.png" alt="" role="presentation">

<!-- ✅ Complex image with longer description -->
<figure>
  <img src="infographic.png" alt="2024 market trends infographic" 
       aria-describedby="infographic-desc">
  <figcaption id="infographic-desc">
    <!-- Detailed description -->
  </figcaption>
</figure>
```

**Icon buttons need accessible names:**
```html
<!-- ❌ No accessible name -->
<button><svg><!-- menu icon --></svg></button>

<!-- ✅ Using aria-label -->
<button aria-label="Open menu">
  <svg aria-hidden="true"><!-- menu icon --></svg>
</button>

<!-- ✅ Using visually hidden text -->
<button>
  <svg aria-hidden="true"><!-- menu icon --></svg>
  <span class="visually-hidden">Open menu</span>
</button>
```

**Visually hidden class:**
```css
.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
```

### Color contrast (1.4.3, 1.4.6)

| Text Size | AA minimum | AAA enhanced |
|-----------|------------|--------------|
| Normal text (< 24px / < 18.67px bold) | 4.5:1 | 7:1 |
| Large text (≥ 24px / ≥ 18.67px bold) | 3:1 | 4.5:1 |
| UI components & graphics | 3:1 | 3:1 |

WCAG states large text in points (18pt, or 14pt bold); 24px and 18.67px bold are the CSS pixel equivalents.

```css
/* ❌ Low contrast (2.5:1) */
.low-contrast {
  color: #999;
  background: #fff;
}

/* ✅ Sufficient contrast (7:1) */
.high-contrast {
  color: #333;
  background: #fff;
}
```

Focus indicators need 3:1 too (1.4.11); see [Focus visible](#focus-visible-247).

**Don't rely on color alone:**
```html
<!-- ❌ Only color indicates error -->
<input class="error-border">
<style>.error-border { border-color: red; }</style>

<!-- ✅ Color + icon + text -->
<div class="field-error">
  <input aria-invalid="true" aria-describedby="email-error">
  <span id="email-error" class="error-message">
    <svg aria-hidden="true"><!-- error icon --></svg>
    Please enter a valid email address
  </span>
</div>
```

## Operable

### Keyboard accessible (2.1)

**All functionality must be keyboard accessible.** Prefer native interactive elements — `<button>`, `<a href>`, and form controls handle Enter/Space activation, focus, and assistive-tech semantics for free. Only add manual keyboard handling when you cannot use a native element.

```html
<!-- ❌ Non-interactive element with click only: not focusable, no keyboard activation -->
<div class="card" onclick="handleAction()">Open</div>

<!-- ✅ Best: use a native button -->
<button type="button" onclick="handleAction()">Open</button>
```

```javascript
// ✅ When you MUST use a non-interactive element (e.g. div with role="button"),
// make it focusable AND handle keyboard activation. Do NOT add this to a native
// <button> — Enter/Space already fire click, so you'd double-trigger.
element.setAttribute('role', 'button');
element.setAttribute('tabindex', '0');
element.addEventListener('click', handleAction);
element.addEventListener('keydown', (e) => {
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault();
    handleAction();
  }
});
```

**No keyboard traps.** Users must be able to Tab into and out of every component. Use the [modal focus trap pattern](references/A11Y-PATTERNS.md#modal-focus-trap) for dialogs—the native `<dialog>` element handles this automatically.

Use `tabindex="0"` and `tabindex="-1"` only, roving tabindex in composite widgets and `aria-activedescendant` where focus must stay put (as in `src/ui/Select.tsx`). The tabindex rules, the APG key map per widget, Escape and layers, and where focus goes when a dialog opens and closes are in [references/FOCUS-KEYBOARD.md](references/FOCUS-KEYBOARD.md). Widget keys are local; app shortcuts follow `docs/hive.md` #35.

### Focus visible (2.4.7)

Style `:focus-visible`, not bare `:focus`. Prefer the browser's unmodified ring.

```css
/* ❌ Never remove the outline without a verified replacement */
*:focus { outline: none; }

/* ✅ Best: keep the browser's ring, only give it room */
:focus-visible {
  outline-offset: 2px;
}

/* ✅ When the design needs a custom ring: Hive's focus token (set in both themes) */
:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

/* ✅ Forced colors: name a system colour */
@media (forced-colors: active) {
  :focus-visible {
    outline: 2px solid Highlight;
  }
}
```

A custom ring passes only when its whole perimeter reaches 3:1 (1.4.11) against every adjacent
colour it crosses: the component's fill, the panel behind it, and the hover and selected states,
in the light and dark themes. A token or `currentColor` gets the same check; neither passes by
default. A `box-shadow` ring disappears in forced-colors mode, so pair it with an outline or a
`forced-colors` rule; `forced-color-adjust: none` freezes the authored colour, so use it only where
the control stays perceivable. Changing how a ring looks is a question for the human first.

### Focus not obscured (2.4.11) — new in 2.2

When an element receives keyboard focus, it must not be entirely hidden by other author-created content such as sticky headers, footers, or overlapping panels. At Level AAA (2.4.12), no part of the focused element may be hidden.

```css
/* ✅ Account for sticky headers when scrolling to focused elements */
:target {
  scroll-margin-top: 80px;
}

/* ✅ Ensure focused items clear fixed/sticky bars */
:focus {
  scroll-margin-top: 80px;
  scroll-margin-bottom: 60px;
}
```

### Target size (2.5.8) — new in 2.2

Interactive targets must be at least **24 × 24 CSS pixels** (AA). Exceptions: inline text links, elements where the browser controls the size, and targets where a 24px circle centered on the bounding box does not overlap another target.

```css
/* ✅ Minimum target size */
button,
[role="button"],
input[type="checkbox"] + label,
input[type="radio"] + label {
  min-width: 24px;
  min-height: 24px;
}

/* ✅ Comfortable target size (recommended 44×44) */
.touch-target {
  min-width: 44px;
  min-height: 44px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
```

### Dragging movements (2.5.7) — new in 2.2

Any action that requires dragging must have a single-pointer alternative (e.g., buttons, inputs) and a keyboard one. In Hive, reordering by drag also works with Alt+↑/↓ (#57).

### Timing (2.2)

Nothing the user needs runs on a timer. For toasts:

- Focus never moves to a toast. Announce it through a `role="status"` region and leave focus where the user is working.
- A toast that carries an action or an error stays until the user dismisses it.
- A timed toast stays at least 5 seconds and pauses its timer while it is hovered or focused.
- Critical information never lives only in a timed element: a toast that vanishes with the only undo is data loss on a schedule.

### Motion (2.3)

Make motion opt-in: wrap it in `@media (prefers-reduced-motion: no-preference)`, so users who asked
for reduced motion get the static version without an override per animation.

```css
/* ✅ Static by default, motion only when the user has no preference */
.panel {
  /* static styles */
}
@media (prefers-reduced-motion: no-preference) {
  .panel {
    transition: transform 200ms ease-out;
  }
}
```

Reduced motion targets vestibular triggers, not feedback:

| Disable entirely | Replace | Keep |
|---|---|---|
| Parallax scrolling | Slide/scale/zoom transitions → opacity cross-fade | Loading spinners and progress |
| Autoplaying video, GIFs, looping decoration | Smooth scrolling → instant jump | Instant state changes (hover color, focus ring) |
| Spinning, large-scale movement across the screen | Auto-rotating carousels → start paused | Brief functional feedback (button press) |

---

## Understandable

### Consistent navigation (3.2.3)

```html
<!-- Navigation should be consistent across pages -->
<nav aria-label="Main">
  <ul>
    <li><a href="/" aria-current="page">Home</a></li>
    <li><a href="/products">Products</a></li>
    <li><a href="/about">About</a></li>
  </ul>
</nav>
```

### Consistent help (3.2.6) — new in 2.2

If a help mechanism (contact info, chat widget, FAQ link, self-help option) is repeated across multiple pages, it must appear in the **same relative order** each time. Users who rely on consistent placement shouldn't have to hunt for help on every page.

### Form labels (3.3.2)

Every input needs a programmatically associated label. See the [form labels pattern](references/A11Y-PATTERNS.md#form-labels) for explicit, implicit, and instructional examples.

### Error handling (3.3.1, 3.3.3)

Announce errors to screen readers with `role="alert"` or `aria-live`, set `aria-invalid="true"` on invalid fields, and focus the first error on submit. See the [error handling pattern](references/A11Y-PATTERNS.md#error-handling) for full markup and JS.

### Redundant entry (3.3.7) — new in 2.2

Don't force users to re-enter information they already provided in the same session. Auto-populate from earlier steps, or let users select from previously entered values. Exceptions: security re-confirmation and content that has expired.

```html
<!-- ✅ Auto-fill shipping address from billing -->
<fieldset>
  <legend>Shipping address</legend>
  <label>
    <input type="checkbox" id="same-as-billing" checked>
    Same as billing address
  </label>
  <!-- Fields auto-populated when checked -->
</fieldset>
```

## Robust

### ARIA usage (4.1.2)

**Prefer native elements:**
```html
<!-- ❌ ARIA role on div -->
<div role="button" tabindex="0">Click me</div>

<!-- ✅ Native button -->
<button>Click me</button>

<!-- ❌ ARIA checkbox -->
<div role="checkbox" aria-checked="false">Option</div>

<!-- ✅ Native checkbox -->
<label><input type="checkbox"> Option</label>
```

**When ARIA is needed,** use the correct roles and states. See the [ARIA tabs pattern](references/A11Y-PATTERNS.md#aria-tabs) for a complete tablist example.

### Live regions (4.1.3)

Use `aria-live` regions to announce dynamic content changes without moving focus. See the [live regions pattern](references/A11Y-PATTERNS.md#live-regions-and-notifications) for the four-step order that picks focus, `aria-describedby`, `role="status"` or `role="alert"`, markup and a `showNotification()` helper.

Accessible-name precedence and Label in Name (2.5.3), disabled vs `aria-disabled`, `aria-hidden`, SVG naming and hit-area extension are in [A11Y-PATTERNS.md](references/A11Y-PATTERNS.md).

---

## Testing checklist

### Automated testing

In the e2e suite on the mock transport (`E2E_PORT=<port> bun run e2e`): aria snapshots of the
changed regions, keyboard paths, focus assertions, and, once `@axe-core/playwright` is added (see
the audit workflow above), an axe scan of the changed view with its violations asserted empty.

### Manual testing

- [ ] **Keyboard navigation:** Tab through the whole view, use Enter/Space to activate
- [ ] **Screen reader:** VoiceOver on macOS, in the dev server's page (a manual check for the human when it matters)
- [ ] **Zoom:** Content usable at 200% zoom
- [ ] **High contrast:** `pw set-forced-colors active` and `pw set-contrast more`
- [ ] **Reduced motion:** Test with `prefers-reduced-motion: reduce`
- [ ] **Focus order:** Logical and follows visual order
- [ ] **Target size:** Interactive elements meet 24×24px minimum


---

## Before you finish

Search the changed files for these patterns:

| Pattern | Fix |
|---|---|
| `outline: none` with no `:focus-visible` replacement nearby | Restore the browser ring or add a verified custom one |
| `<div onClick` or `<span onClick` | Use `<button>`, or `<a href>` when it navigates |
| `role="button"` or `role="tab"` with no `onKeyDown` | Use the native element, or implement the APG key map |
| `tabIndex={1}` or any positive `tabindex` | Fix the DOM order and use `0` |
| `disabled={!isValid}` on a submit button | Keep it enabled and validate on submit |
| `{msg && <div role="status">`, region mounted with its text | Render the empty region first and update its text |
| `aria-live="assertive"` on a success toast | `role="status"` |
| `<img` with no `alt` attribute | `alt=""` if decorative, otherwise describe the purpose |
| `aria-label` whose text omits the visible label | Start the name with the visible text |
| `aria-hidden` on an ancestor of a button, link or input | Remove it, or make the subtree inert |
| Tooltip on a natively `disabled` control | Text beside it, or `aria-disabled` so it stays focusable |
| `draggable` or `onDragStart` with no other path | Add a single-pointer and a keyboard path to the same result (reorder: Alt+↑/↓, #57) |

## Findings and verdict

**Severity.** A finding cites a WCAG 2.2 Level A or AA criterion by number, or a concrete task an
assistive-technology user (keyboard, screen reader, voice control) cannot complete.

- `HIGH`: breaks an A/AA criterion or blocks such a task, e.g. a control with no accessible name
  (4.1.2), no visible focus (2.4.7), a pointer path with no keyboard path (2.1.1), meaning carried
  by colour alone (1.4.1).
- `MEDIUM`: makes an interaction meaningfully harder.
- `LOW`: isolated polish.

AAA criteria, APG conventions and the 44px / 40px targets are recommendations, never `HIGH`.

**Format.** Group findings under the principle each violates (POUR), ordered by severity, one row
per root cause listing every location it appears in:

| Severity | Location | Before | After | Why |
|---|---|---|---|---|

`Location` is `file:line` (e.g. `src/ui/Select.tsx:197`). `Why` names the WCAG criterion or
principle and the user impact.

**Verdict.** End with **Block** when any `HIGH` remains, **Approve** otherwise, leaving the rest in
the table as work to do. Never approve what you did not inspect: every check from the workflow
above that you could not run (a theme, forced colors, reduced motion, VoiceOver, axe before it is
installed) is listed as **Not verified**. With nothing to report, state "No actionable
accessibility findings" and list what was verified.

## References

- [WCAG 2.2 Quick Reference](https://www.w3.org/WAI/WCAG22/quickref/)
- [WAI-ARIA Authoring Practices](https://www.w3.org/WAI/ARIA/apg/)
- [Deque axe Rules](https://dequeuniversity.com/rules/axe/)
- [WCAG criteria reference](references/WCAG.md)
- [Accessibility code patterns](references/A11Y-PATTERNS.md)
- [Focus and keyboard](references/FOCUS-KEYBOARD.md)
