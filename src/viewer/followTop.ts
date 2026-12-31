import type { EditorView } from "@codemirror/view";
import { useEffect } from "react";
import { type OpenFile, useHive } from "../store";
import { restoreView } from "./editor";

/**
 * Brings the followed line (`followTop`) to the top of the view `viewOf` gives, the view of file
 * `f`, once its text is there (`ready` changes with it); then it is taken. Called after the
 * effects that make the view and show its text.
 */
export function useFollowTop(
  viewOf: () => EditorView | undefined,
  f: OpenFile,
  ready: unknown,
): void {
  const top = useHive((s) => s.followTop);
  useEffect(() => {
    const view = viewOf();
    if (!view || !top || !ready || top.worktree !== f.worktree || top.path !== f.path) return;
    restoreView(view, null, top.line);
    useHive.setState({ followTop: null });
  }, [viewOf, top, f.worktree, f.path, ready]);
}
