# Focus and keyboard

tabindex, roving tabindex, `aria-activedescendant`, the APG key map per widget, Escape and layers, and where focus goes when a dialog opens and closes. Linked from the main [SKILL.md](../SKILL.md).

The keys below are local to a widget. App shortcuts are decided by `docs/hive.md` #35; a widget key that would collide with a #35 shortcut is a question for the human.

---

## tabindex

| Value | Use |
|---|---|
| `0` | Only for a custom interactive element that is not natively focusable |
| `-1` | Programmatic focus: a heading or container you move focus to, a modal container, roving-tabindex members |
| Positive | Never. It breaks the natural order; fix the DOM order instead |

### Roving tabindex

Tabs, menus, toolbars and radio groups each take one Tab stop. The active item has `tabIndex={0}`, every other item `-1`; arrow keys move both focus and the `0`:

```tsx
<div role="tablist" aria-label="Views">
  {tabs.map((tab, i) => (
    <button
      key={tab.id}
      role="tab"
      tabIndex={i === activeIndex ? 0 : -1}
      aria-selected={i === activeIndex}
      onKeyDown={handleArrowKeys} // ArrowLeft/ArrowRight move activeIndex, wrapping
    >
      {tab.label}
    </button>
  ))}
</div>
```

### aria-activedescendant

When DOM focus must stay on one element, as in a combobox, do not move focus into the list. Point `aria-activedescendant` on the focused element at the `id` of the highlighted option and update it on the arrow keys:

- Each option has a stable, unique `id`, inside the popup the focused element names with `aria-controls`.
- Set it only while the popup is open; with the popup closed it points at nothing, so leave it unset.
- The browser's focus ring stays on the focused element, so style the active option yourself (and in forced colors).

Hive's `src/ui/Select.tsx` works this way: the trigger is a `<button role="combobox">` with `aria-controls` on the listbox and `` aria-activedescendant={open ? `${id}-${active}` : undefined} ``.

---

## Keyboard patterns (ARIA APG)

Native elements come with these behaviours; custom widgets must implement them.

| Widget | Keys |
|---|---|
| Dialog | Tab and Shift+Tab stay inside; Escape closes |
| Tabs | Arrow keys move between tabs (wrapping); Tab exits to the panel; Home/End jump to first/last |
| Menu button | Enter/Space/ArrowDown opens and focuses the first item; ArrowUp opens and focuses the last; arrows navigate; Escape closes and refocuses the button |
| Disclosure / accordion | The header is a `<button aria-expanded>`; Enter and Space toggle |
| Combobox | ArrowDown opens / moves into the list; Enter accepts; Escape closes and returns to the input; typing filters |
| Listbox / radio group | Arrow keys move the selection; one Tab stop for the whole group |

Tabs choose their activation mode: automatic (the panel switches on arrow focus) when panels render instantly, manual (Enter/Space activates) when switching is expensive.

---

## Escape and layers

Escape dismisses the layer that opened last, one layer per press: a tooltip, then a menu, then the dialog under it. A menu inside a dialog closes on the first Escape and leaves the dialog open.

---

## Dialogs: focus on open and close

Prefer `<dialog>` opened with `showModal()`: it makes everything behind it inert and closes on Escape (Hive's dialogs, e.g. `src/shell/ConfirmDialog.tsx`, use it). The [modal focus trap pattern](A11Y-PATTERNS.md#modal-focus-trap) covers the rest.

A custom overlay that cannot use `<dialog>` needs `role="dialog"`, `aria-modal="true"` and a name through `aria-labelledby`. Put `inert` on everything behind it, which removes the background from the tab order and from assistive tech in one move. Render the overlay **outside** the inert container (a portal or a sibling element): `inert` on an ancestor disables the dialog too.

```tsx
// On open
document.getElementById("app-content").inert = true;
const dialog = dialogRef.current;
(dialog.querySelector("[autofocus]") ??
  dialog.querySelector("button, [href], input, select, textarea"))?.focus();

// On close
document.getElementById("app-content").inert = false;
triggerRef.current?.focus();
```

Either way:

- **On open,** focus the first focusable element. For a destructive confirmation, focus the least destructive action instead (Cancel), as `ConfirmDialog` does.
- **On close,** return focus to the trigger, or to the nearest logical container when the trigger is gone (a deleted row's list, for example).
