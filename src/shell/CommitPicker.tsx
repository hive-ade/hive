import { useEffect, useState } from "react";
import { setDiffBase, useHive } from "../store";
import { transport } from "../transport";
import { Picker, PickerGroup, PickerRow } from "../ui/Picker";

/** The local date a commit was made, as `YYYY-MM-DD` (R32.4.13: every date shown is local). */
function day(ms: number): string {
  const d = new Date(ms);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/**
 * "A commit…" in the Changes panel's base menu (27.2): the worktree's last commits, as the
 * service lists them (`list_commits`, asked when it opens), its branch's first under "This
 * branch", filtered by subject, short id or author; arrows move, Enter (or a click) compares the
 * worktree with that commit, Esc closes.
 */
export function CommitPicker(props: { path: string; onClose: () => void }) {
  const { path, onClose } = props;
  const listed = useHive((s) => s.commits[path]);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  useEffect(() => {
    void transport.listCommits(path);
  }, [path]);
  const q = query.toLowerCase();
  const commits = (listed?.commits ?? []).filter((c) =>
    `${c.subject} ${c.short} ${c.author}`.toLowerCase().includes(q),
  );
  const pick = (i: number) => {
    const commit = commits[i];
    if (!commit) return;
    onClose();
    setDiffBase(path, { commit: { id: commit.id } });
  };
  const note =
    commits.length === 0
      ? !listed
        ? "Loading commits…"
        : (listed.error ?? "No commits found")
      : listed?.truncated && `Only the last ${listed.commits.length} commits are listed`;
  // The branch's own commits, then the older ones, as the service lists them.
  const groups = [true, false].map((own) => ({
    name: own ? "This branch" : "Older commits",
    rows: commits.flatMap((commit, i) => (commit.on_branch === own ? [{ commit, i }] : [])),
  }));
  return (
    <Picker
      label="Compare with a commit"
      placeholder="Compare with a commit…"
      search="Filter commits"
      query={query}
      onQuery={(next) => {
        setQuery(next);
        setIndex(0);
      }}
      index={index}
      count={commits.length}
      onMove={setIndex}
      onHover={setIndex}
      onPick={pick}
      onClose={onClose}
      action="compare"
      note={note}
    >
      {groups.map(
        ({ name, rows }) =>
          rows.length > 0 && (
            <PickerGroup key={name} name={name}>
              {rows.map(({ commit, i }) => (
                <PickerRow key={commit.id} i={i} className="commit-row">
                  <span className="picker-project commit-short">{commit.short}</span>
                  <span className="picker-name">{commit.subject}</span>
                  <span className="picker-path">
                    {commit.author} · {day(commit.time_ms)}
                  </span>
                </PickerRow>
              ))}
            </PickerGroup>
          ),
      )}
    </Picker>
  );
}
