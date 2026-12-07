# Accessibility Code Patterns

Practical, copy-paste-ready patterns for common accessibility requirements. Each pattern is self-contained and linked from the main [SKILL.md](../SKILL.md).

---

## Modal focus trap

Trap keyboard focus inside a modal dialog so Tab/Shift+Tab cycle through its focusable elements and Escape closes it.

```javascript
function openModal(modal) {
  const focusableElements = modal.querySelectorAll(
    'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
  );
  const firstElement = focusableElements[0];
  const lastElement = focusableElements[focusableElements.length - 1];

  modal.addEventListener('keydown', (e) => {
    if (e.key === 'Tab') {
      if (e.shiftKey && document.activeElement === firstElement) {
        e.preventDefault();
        lastElement.focus();
      } else if (!e.shiftKey && document.activeElement === lastElement) {
        e.preventDefault();
        firstElement.focus();
      }
    }
    if (e.key === 'Escape') {
      closeModal();
    }
  });

  firstElement.focus();
}
```

The native `<dialog>` element handles focus trapping automatically—prefer it when browser support allows.

---

## Error handling

Announce errors to screen readers and focus the first invalid field on submit.

```html
<form novalidate>
  <div class="field" aria-live="polite">
    <label for="email">Email</label>
    <input type="email" id="email"
           aria-invalid="true"
           aria-describedby="email-error">
    <p id="email-error" class="error" role="alert">
      Please enter a valid email address (e.g., name@example.com)
    </p>
  </div>
</form>
```

```javascript
form.addEventListener('submit', (e) => {
  const firstError = form.querySelector('[aria-invalid="true"]');
  if (firstError) {
    e.preventDefault();
    firstError.focus();

    const errorSummary = document.getElementById('error-summary');
    errorSummary.textContent =
      `${errors.length} errors found. Please fix them and try again.`;
    errorSummary.focus();
  }
});
```

---

## Form labels

Every input needs an associated label—either explicit (`for`/`id`) or implicit (wrapping `<label>`).

```html
<!-- ❌ No label association -->
<input type="email" placeholder="Email">

<!-- ✅ Explicit label -->
<label for="email">Email address</label>
<input type="email" id="email" name="email"
       autocomplete="email" required>

<!-- ✅ Implicit label -->
<label>
  Email address
  <input type="email" name="email" autocomplete="email" required>
</label>

<!-- ✅ With instructions -->
<label for="password">Password</label>
<input type="password" id="password"
       aria-describedby="password-requirements">
<p id="password-requirements">
  Must be at least 8 characters with one number.
</p>
```

---

## Dragging movements

Any action triggered by dragging must offer a single-pointer alternative (WCAG 2.5.7).

```html
<!-- ❌ Drag-only reorder -->
<ul class="sortable-list" draggable="true">
  <li>Item 1</li>
  <li>Item 2</li>
</ul>

<!-- ✅ Drag + button alternatives -->
<ul class="sortable-list">
  <li>
    <span>Item 1</span>
    <button aria-label="Move Item 1 up">↑</button>
    <button aria-label="Move Item 1 down">↓</button>
  </li>
  <li>
    <span>Item 2</span>
    <button aria-label="Move Item 2 up">↑</button>
    <button aria-label="Move Item 2 down">↓</button>
  </li>
</ul>
```

Also applies to sliders, map panning, colour pickers, and similar drag-based widgets—always provide an equivalent click/tap or keyboard path.

---

## ARIA tabs

Tabs require `role="tablist"`, `role="tab"`, and `role="tabpanel"` with proper `aria-selected`, `aria-controls`, and keyboard support.

```html
<div role="tablist" aria-label="Product information">
  <button role="tab" id="tab-1" aria-selected="true"
          aria-controls="panel-1">Description</button>
  <button role="tab" id="tab-2" aria-selected="false"
          aria-controls="panel-2" tabindex="-1">Reviews</button>
</div>
<div role="tabpanel" id="panel-1" aria-labelledby="tab-1">
  <!-- Panel content -->
</div>
<div role="tabpanel" id="panel-2" aria-labelledby="tab-2" hidden>
  <!-- Panel content -->
</div>
```

Arrow keys should move focus between tabs; the active tab receives `tabindex="0"` while inactive tabs use `tabindex="-1"`.

---

## Live regions and notifications

### Choosing how to announce a change

Work down this list and stop at the first match:

1. **Focus moves there anyway**, as with an opened dialog or the first invalid field. Nothing extra is needed; the focus move is the announcement.
2. **Tied to a specific control**, such as a field error or a character count: `aria-describedby` on the control, announced with the field.
3. **Non-urgent and not tied to a control**, such as a toast, "Saved", a result count or a loading state: `role="status"` (equals `aria-live="polite"` plus `aria-atomic="true"`; waits for a pause).
4. **Urgent and not tied to a control**, such as a form-level failure: `role="alert"` (equals `aria-live="assertive"` plus `aria-atomic="true"`; interrupts at once).

Render a status region **empty first** and change its text later; a polite region inserted together with its text is announced inconsistently. Dynamically inserted `role="alert"` content is usually announced, but check it.

```tsx
// Region in the DOM from the start, message injected later
<div role="status" className="visually-hidden">
  {statusMessage}
</div>
```

Use `aria-live` to announce dynamic content changes to screen readers without moving focus.

```html
<!-- Status updates (polite — waits for pause in speech) -->
<div aria-live="polite" aria-atomic="true" class="status">
  <!-- Content updates announced to screen readers -->
</div>

<!-- Urgent alerts (assertive — interrupts) -->
<div role="alert" aria-live="assertive">
  <!-- Interrupts current announcement -->
</div>
```

```javascript
function showNotification(message, type = 'polite') {
  const container = document.getElementById(`${type}-announcer`);
  container.textContent = '';
  requestAnimationFrame(() => {
    container.textContent = message;
  });
}
```

Clear the container before writing to ensure the same message triggers a new announcement.

---

## Disabled vs aria-disabled

Native `disabled` gives the platform's whole disabled behaviour: it leaves the tab order, ignores activation, matches `:disabled` and is left out of form submission. `aria-disabled="true"` only announces the state; focus, behaviour and styling stay unchanged.

- Use native `disabled` when a control is genuinely unavailable.
- Use `aria-disabled="true"` only when the control must stay focusable; then block pointer, keyboard and form behaviour in code, style the state explicitly (forced colors included) and say nearby why it is unavailable.
- **A tooltip on a natively `disabled` control never opens** for keyboard users (it is not focusable) and often not for the pointer either. Put the reason in visible text beside the control, or switch to `aria-disabled="true"`.
- **A pending submit keeps focus.** Keep the label and show a spinner beside it ("Save" plus a spinner, not a bare spinner), mark the button `aria-disabled="true"` and ignore repeat clicks in the handler. Native `disabled` on the focused button drops focus to `<body>`.
- Never disable submit to gate validation; validate on submit. A destructive confirmation whose label states its one requirement (such as typing the object's name) may keep its button disabled until that is met.
- Never set both `disabled` and `aria-disabled` on one element.

---

## Accessible names

Name precedence: `aria-labelledby` > `aria-label` > native label (`<label>`, text content, `alt`) > `title`.

- Prefer visible text or `aria-labelledby` over `aria-label`, which is invisible and drifts out of sync with the UI.
- Icon-only buttons always need a name: `aria-label` on the button, the icon `aria-hidden="true"`.
- **Label in Name (2.5.3):** the accessible name contains the visible label, best at its start. A button showing "Send" with `aria-label="Submit message"` fails voice-control users who say "click Send".
- **No `aria-label` on a plain `<div>` or `<span>`:** ARIA 1.2 prohibits naming the `generic` role, and most screen readers ignore it. Give the element a role that takes a name, or use visible text.
- **No dangling IDs:** an `aria-labelledby`, `aria-describedby` or `aria-controls` that points at a missing ID silently produces nothing. Check the target is rendered whenever the reference is.

```tsx
// ❌ Visible "Send", spoken "Submit message"
<button aria-label="Submit message">Send</button>

// ✅ Name from the visible text, icon hidden
<button>
  <TrashIcon aria-hidden="true" /> Delete
</button>

// ✅ Icon-only, explicit name
<button aria-label="Delete">
  <TrashIcon aria-hidden="true" />
</button>
```

---

## aria-hidden over focusable content

`aria-hidden="true"` removes an element and its whole subtree from assistive tech. Use it for decorative icons and content duplicated for visual effect. **Never put it on or above a focusable element**: the result is a Tab stop that does not exist for a screen reader. To hide something interactive, take it out of the tab order too (`inert`, or don't render it).

---

## SVG

- Decorative SVG (an icon next to text, or inside a named button): `aria-hidden="true"`, no title.
- Meaningful standalone SVG: `role="img"` plus `aria-label`, or a `<title>` as its first child referenced by `aria-labelledby`.

```tsx
// Decorative icon inside a labelled button
<button aria-label="Close">
  <XIcon aria-hidden="true" />
</button>

// Standalone meaningful icon
<svg role="img" aria-label="Agent waiting for input">…</svg>
```

---

## Hit areas

The visible element can stay small; the hit area is what must reach 24×24px (2.5.8), and anything that looks clickable must be clickable across its whole visual extent. Extend the hit area with a pseudo-element on the `<button>`, or on the `<label>` wrapping an input, never on the `<input>` (form controls don't render `::before`/`::after` reliably):

```css
/* 16px icon button with a 24px hit area */
.icon-button {
  position: relative;
  width: 16px;
  height: 16px;
}
.icon-button::after {
  content: "";
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  width: 24px;
  height: 24px;
}
```

- **No overlaps:** where an extended hit area would cover another control, shrink it to the largest size that does not collide.
- **Decorative layers get `pointer-events: none`.** A scrim, glow or full-bleed `::after` painted over a control swallows its clicks: the control looks live and does nothing. A layer that is an element (not a pseudo-element) also gets `aria-hidden="true"`. A scrim that dismisses a dialog on click is a control, not decoration, and keeps its pointer events.

```css
.row-glow {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
```

---
