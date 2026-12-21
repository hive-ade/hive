import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";

// SCRATCH SPEC OF 33.23 (never committed under e2e/): today's state icons as the app draws them
// (Phosphor, `?mock=states`), one <svg> per state, for the page's "today" specimens. Also the
// title bar's bell, filled and not. Writes MOTION_SRC/today-icons.json.
const SRC = resolve(process.env.MOTION_SRC ?? ".");

test("motion: today's state icons", async ({ page }) => {
  await page.goto("/?mock=states");
  await expect(page.locator(".statusbar")).toContainText("connected");
  const grab = () => page.evaluate(() => {
    const out: Record<string, string> = {};
    for (const svg of document.querySelectorAll<SVGSVGElement>(".tree-row.agent svg.state-icon[data-state]")) {
      const st = svg.dataset.state ?? "";
      if (out[st]) continue;
      const copy = svg.cloneNode(true) as SVGSVGElement;
      for (const a of ["class", "aria-label", "role", "data-state", "data-muted", "style", "width", "height"])
        copy.removeAttribute(a);
      out[st] = copy.outerHTML;
    }
    const bell = document.querySelector(".pending-bell svg");
    if (bell) out.bell = (bell.cloneNode(true) as SVGSVGElement).outerHTML;
    return out;
  });
  // The mock shows seven states; two agents then take the other two.
  const icons = await grab();
  await page.evaluate(async () => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    for (const [id, state] of [
      ["mock-state-2", "waiting_plan"],
      ["mock-state-3", "waiting_answer"],
    ])
      apply({
        type: "agent_state",
        id,
        state,
        urgency: 6,
        pending: true,
        interrupted: false,
        alert: null,
        notify: false,
        subagents: [],
        activity: null,
        since_ms: Date.now(),
      });
  });
  Object.assign(icons, { ...(await grab()), ...icons });
  writeFileSync(`${SRC}/today-icons.json`, `${JSON.stringify(icons, null, 0)}\n`);
});
