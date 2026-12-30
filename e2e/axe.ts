import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";

// Automated WCAG checks (the `accessibility` skill): axe's WCAG 2.0, 2.1 and 2.2 A and AA rules.
// A clean run is not conformance; it does not replace the keyboard and tree checks.

/** The WCAG 2.2 A/AA rule tags (2.2 builds on 2.1 and 2.0, so all their levels' tags). */
export const WCAG_AA = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22a", "wcag22aa"];

/**
 * Expects no WCAG A/AA violation inside the elements `include` selects (CSS selectors; the whole
 * page if none). Each failure is listed by rule and target, so the report says what broke.
 */
export async function expectNoAxeViolations(page: Page, include: string[] = []) {
  // `target-size` (24 px, WCAG 2.2) is off in axe unless asked for: its tag alone does not run it.
  let builder = new AxeBuilder({ page }).options({
    runOnly: { type: "tag", values: WCAG_AA },
    rules: { "target-size": { enabled: true } },
  });
  for (const selector of include) builder = builder.include(selector);
  const { violations } = await builder.analyze();
  const found = violations.flatMap((v) =>
    v.nodes.map((n) => `${v.id} (${v.impact}): ${n.target.join(" ")} — ${n.failureSummary}`),
  );
  expect(found).toEqual([]);
}
