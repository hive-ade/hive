import type { CodeDiagnostic, CodeSeverity } from "../protocol";

// The severities of a file's diagnostics (30.4b), and how its header counts them.

/** From the most serious down. */
export const SEVERITIES: CodeSeverity[] = ["error", "warning", "info", "hint"];
/** How serious `s` is: 0 the most. */
export const rank = (s: CodeSeverity) => SEVERITIES.indexOf(s);

/** Each severity's name, as a message starts with it and the header counts it. */
export const NAMES: Record<CodeSeverity, [string, string]> = {
  error: ["Error", "errors"],
  warning: ["Warning", "warnings"],
  info: ["Note", "notes"],
  hint: ["Hint", "hints"],
};

/** The most serious severity of `items`, or null for none. */
export const worstOf = (items: readonly CodeDiagnostic[]): CodeSeverity | null =>
  SEVERITIES.find((s) => items.some((d) => d.severity === s)) ?? null;

/** What the file header says of `items`: "2 errors, 1 warning", or null for none. */
export function countText(items: readonly CodeDiagnostic[]): string | null {
  const parts = SEVERITIES.flatMap((s) => {
    const n = items.filter((d) => d.severity === s).length;
    const word = n === 1 ? NAMES[s][0].toLowerCase() : NAMES[s][1];
    return n === 0 ? [] : [`${n} ${word}`];
  });
  return parts.length === 0 ? null : parts.join(", ");
}
