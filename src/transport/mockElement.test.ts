import { expect, test } from "bun:test";
import { mockPage } from "./mockElement";

test("the fake page answers what is at a point and beside it, a pick with its component", () => {
  const ask = mockPage();
  const picked = (a: ReturnType<typeof ask>) => ("element" in a ? a.element?.picked : null);
  // Nothing before the first point, nor outside the page.
  expect(ask(20_000, { kind: "choose" })).toEqual({ element: null });
  expect(ask(20_000, { kind: "point", x: -1, y: 0 })).toEqual({ element: null });
  // The arrows alone start at its root.
  expect(picked(mockPage()(20_000, { kind: "step", to: "child" }))?.selector).toBe(
    "main > section.card",
  );
  const save = picked(ask(20_000, { kind: "point", x: 40, y: 100 }));
  expect(save).toMatchObject({ selector: "button#save", text: "Save", hint: null });
  const card = picked(ask(20_000, { kind: "step", to: "parent" }));
  expect(card?.selector).toBe("main > section.card");
  expect(picked(ask(20_000, { kind: "step", to: "next" }))).toEqual(card);
  ask(20_000, { kind: "step", to: "parent" });
  expect(picked(ask(20_000, { kind: "step", to: "parent" }))?.selector).toBe("main");
  ask(20_000, { kind: "step", to: "child" });
  const chosen = picked(ask(20_010, { kind: "choose" }));
  expect(chosen?.page).toBe("http://localhost:20010/");
  expect(chosen?.hint?.component).toBe("Card");
});
