import type { AgentStatus, Stuck } from "./protocol";

// An agent or a subagent that looks stuck (37.6). The service decides it (#37); here is only how
// it reads.

/** "40 min", "2 h 5 min". */
function lasted(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / 60_000));
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} h${rest ? ` ${rest} min` : ""}`;
}

/** A sign in words, at `now` (ms): "Same command 5× in 3 min", "40 min in the same Edit call". */
export function stuckLine(stuck: Stuck, now: number): string {
  const shell = stuck.tool === "Bash" || stuck.tool === "PowerShell";
  const call = shell ? "command" : `${stuck.tool} call`;
  return stuck.kind === "repeating"
    ? `Same ${call} ${stuck.times}× in ${lasted(stuck.secs * 1000)}`
    : `${lasted(now - stuck.since_ms)} in the same ${call}`;
}

/** The signs of an agent and of its subagents, a tooltip's line each; empty without one. */
export function stuckLines(status: AgentStatus | undefined, now: number): string {
  const own = status?.stuck ? [stuckLine(status.stuck, now)] : [];
  const subagents = (status?.subagents ?? []).flatMap((sub) => {
    const name = sub.teammate_name ?? sub.agent_type ?? "subagent";
    return sub.stuck ? [`${name}: ${stuckLine(sub.stuck, now)}`] : [];
  });
  return [...own, ...subagents].join("\n");
}

/** Whether one of them is a time, which grows. */
export const stuckLong = (status: AgentStatus | undefined): boolean =>
  !!status && [status, ...status.subagents].some((one) => one.stuck?.kind === "long");
