import { useState } from "react";
import { openModal, useHive } from "../store";
import { openTerminal, showOpenFailure } from "../terminals";
import { Picker, PickerRow } from "../ui/Picker";
import { BranchIcon } from "./icons";

const close = () => openModal(null);

/**
 * Ctrl+Shift+T: every worktree of every project, filtered by worktree or project name;
 * arrows move, Enter (or a click) opens a terminal in the worktree, Esc closes.
 */
export function WorktreePicker() {
  const projects = useHive((s) => s.projects);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const q = query.toLowerCase();
  const items = Object.values(projects ?? {}).flatMap((project) =>
    project.worktrees
      .filter((w) => `${w.name} ${project.name}`.toLowerCase().includes(q))
      .map((worktree) => ({ worktree, project })),
  );
  const pick = (i: number) => {
    const picked = items[i];
    if (!picked) return;
    close();
    showOpenFailure(openTerminal(picked.worktree.path));
  };
  return (
    <Picker
      label="Open a terminal in worktree"
      placeholder="Open a terminal in worktree…"
      query={query}
      onQuery={(next) => {
        setQuery(next);
        setIndex(0);
      }}
      index={index}
      count={items.length}
      onMove={setIndex}
      onHover={setIndex}
      onPick={pick}
      onClose={close}
      action="open"
      note={items.length === 0 && "No worktrees found"}
    >
      {items.map(({ worktree, project }, i) => (
        <PickerRow key={worktree.id} i={i}>
          <BranchIcon />
          <span className="picker-name">{worktree.name}</span>
          <span className="picker-project">{project.name}</span>
          <span className="picker-path">{worktree.path}</span>
        </PickerRow>
      ))}
    </Picker>
  );
}
