/** Whether the focus is on nothing of its own: on the page, or on something that holds `place`. */
export const unfocused = (place: Element): boolean =>
  document.activeElement?.contains(place) ?? true;
