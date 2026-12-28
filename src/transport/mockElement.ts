import type { PickAnswer, PickAsk, ShownElement } from "../elementPicker";

/** The fake page, from its root down: each element inside the one before it. */
const PAGE: [tag: string, box: ShownElement["box"], text: string][] = [
  ["main", [0, 0, 2000, 2000], "Settings Name Save"],
  ["section.card", [16, 16, 220, 140], "Name Save"],
  ["button#save", [32, 96, 96, 32], "Save"],
];

/** Answers what the app asks a page (38.14), about a page of three elements. */
export function mockPage(): (port: number, ask: PickAsk) => PickAnswer {
  let at: number | null = null;
  const step = { parent: -1, child: 1, next: 0, previous: 0 };
  return (port, ask) => {
    if (ask.kind === "point") {
      const inside = ([, [x, y, w, h]]: (typeof PAGE)[number]) =>
        ask.x >= x && ask.x < x + w && ask.y >= y && ask.y < y + h;
      // The innermost one.
      at = PAGE.filter(inside).length - 1;
    } else if (ask.kind === "step" && at !== null) {
      at = Math.min(PAGE.length - 1, Math.max(0, at + step[ask.to]));
    }
    const found = at === null ? undefined : PAGE[at];
    if (!found) return { element: null };
    const [name, box, text] = found;
    const steps = PAGE.slice(0, PAGE.indexOf(found) + 1).map(([tag]) => tag);
    const hint = { component: "Card", file: "src/Card.jsx", line: null, used: true };
    return {
      element: {
        tag: name.split(/[.#]/)[0] as string,
        box,
        picked: {
          page: `http://localhost:${port}/`,
          selector: name.includes("#") ? name : steps.join(" > "),
          matches: 1,
          text,
          hint: ask.kind === "choose" ? hint : null,
        },
      },
    };
  };
}
