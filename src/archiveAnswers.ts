import type {
  ArchivePlan,
  ArchiveRestorePlan,
  ArchiveRisk,
  Archives,
  WorktreeUse,
} from "./protocol";
import type { Archiving, HiveState } from "./store";

// What the service's answers about the archived worktrees (38.13) change; `archives.ts` asks.

export const LOST = "The connection was lost meanwhile:";
const LOST_ARCHIVE = `${LOST} if it was archived, it is in Archived worktrees`;
const LOST_RESTORE = `${LOST} if it came back, it is in the sidebar`;

type Asked = NonNullable<Archiving["asked"]>;

const of = (s: HiveState, part: Partial<Archiving>): Partial<HiveState> => ({
  archiving: { ...s.archiving, ...part },
});

export function archivePlanned(s: HiveState, plan: ArchivePlan): Partial<HiveState> {
  const { asked } = s.archiving;
  // The dialog asks about another one by now.
  return asked?.path === plan.path && !asked.busy ? of(s, { asked: { ...asked, plan } }) : {};
}

export const archivesListed = (s: HiveState, list: Archives) => of(s, { list });

export function backPlanned(s: HiveState, plan: ArchiveRestorePlan): Partial<HiveState> {
  const { back } = s.archiving;
  return back?.id === plan.id && !back.busy ? of(s, { back: { ...back, plan } }) : {};
}

/** The archive `id` was not restored, or not deleted: nothing changed. */
export function archiveFailed(s: HiveState, id: number, message: string): Partial<HiveState> {
  const { back } = s.archiving;
  if (back?.id !== id || !back.busy) return of(s, { failure: message });
  return of(s, { back: { ...back, plan: null, busy: false, refused: message } });
}

/** The name of the worktree at `path` when it is the one being archived. */
export const archivedNow = (s: HiveState, path: string): string | null => {
  const { asked } = s.archiving;
  return asked?.busy && asked.path === path ? asked.name : null;
};

/**
 * The worktree at `path` was not archived: why, and its plan again; with a `risk`, the user may go
 * past that one from now on.
 */
export function notArchived(
  s: HiveState,
  path: string,
  message: string,
  risk: ArchiveRisk | null,
): Partial<HiveState> {
  if (archivedNow(s, path) === null) return {};
  const asked = s.archiving.asked as Asked;
  const told = asked.risks.filter((known) => known !== risk);
  const risks = risk ? [...told, risk] : told;
  return of(s, { asked: { ...asked, plan: null, busy: false, refused: message, risks } });
}

export const measured = (s: HiveState, use: WorktreeUse) =>
  of(s, { uses: { ...s.archiving.uses, [use.path]: use } });

/** What the host shown in `s` was doing when its connection ended is never answered. */
export function archivingUnanswered(s: HiveState): Partial<HiveState> {
  const { asked, back } = s.archiving;
  const lost = { plan: null, busy: false };
  if (!asked?.busy && !back?.busy) return {};
  return of(s, {
    asked: asked?.busy ? { ...asked, ...lost, refused: LOST_ARCHIVE } : asked,
    back: back?.busy ? { ...back, ...lost, refused: LOST_RESTORE } : back,
  });
}
