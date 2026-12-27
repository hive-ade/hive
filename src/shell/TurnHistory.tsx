import { useEffect, useState } from "react";
import { askRestore, changedText, compareWith, turnTime } from "../restore";
import { openModal, useHive } from "../store";
import { transport } from "../transport";
import { Picker, PickerGroup, PickerRow } from "../ui/Picker";

const close = () => openModal(null);

/** Why there may be nothing here, said when there is nothing. */
const NONE = "No turns yet: Hive keeps the files of a worktree when an agent's turn starts in it";

/**
 * "Turn history…" (37.13): the turns kept of the worktree `path`, the latest first, each with its
 * prompt, its agent and what it changed, and under "Before a restore" what restores replaced;
 * filtered by any of it. Enter compares the worktree with a turn, whose files can then be
 * restored from the Diff view, or asks to restore what a restore replaced.
 */
export function TurnHistory() {
  const path = useHive((s) => s.modalWorktree);
  return path && <History key={path} path={path} />;
}

function History({ path }: { path: string }) {
  const listed = useHive((s) => s.turns[path]);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  useEffect(() => {
    void transport.listTurns(path);
  }, [path]);
  const q = query.toLowerCase();
  const holds = (...texts: string[]) => texts.join(" ").toLowerCase().includes(q);
  const turns = (listed?.turns ?? []).filter((t) =>
    holds(t.prompt ?? "", t.title, changedText(t.files)),
  );
  const saves = (listed?.saves ?? []).filter((x) => holds("restore", changedText(x.files)));
  const pick = (i: number) => {
    const turn = turns[i];
    const save = saves[i - turns.length];
    if (turn) {
      close();
      compareWith(path, turn);
    } else if (save) askRestore(path, { save: { id: save.id } });
  };
  const count = turns.length + saves.length;
  const none = q ? "No turn found" : NONE;
  return (
    <Picker
      label="Turn history"
      className="turn-history"
      placeholder="Compare with an earlier turn…"
      search="Filter turns"
      query={query}
      onQuery={(next) => {
        setQuery(next);
        setIndex(0);
      }}
      index={index}
      count={count}
      onMove={setIndex}
      onHover={setIndex}
      onPick={pick}
      onClose={close}
      action={index < turns.length || count === 0 ? "compare" : "restore…"}
      note={listed ? (listed.error ?? (count === 0 && none)) : "Loading turns…"}
    >
      {turns.length > 0 && (
        <PickerGroup name="Turns">
          {turns.map((turn, i) => (
            <PickerRow key={`${turn.session}:${turn.n}`} i={i} className="turn-row">
              <span className="picker-project">{turnTime(turn.started_ms)}</span>
              <span className="turn-what">
                <span className="picker-name">{turn.prompt ?? "No prompt told"}</span>
                <span className="picker-path">
                  {turn.title} · {changedText(turn.files)}
                  {turn.late && " · may miss its first edit"}
                </span>
              </span>
            </PickerRow>
          ))}
        </PickerGroup>
      )}
      {saves.length > 0 && (
        <PickerGroup name="Before a restore">
          {saves.map((save, i) => (
            <PickerRow key={save.id} i={turns.length + i} className="turn-row">
              <span className="picker-project">{turnTime(save.made_ms)}</span>
              <span className="turn-what">
                <span className="picker-name">
                  What {save.undo ? "an undo" : "a restore"} replaced
                </span>
                <span className="picker-path">{changedText(save.files)}</span>
              </span>
            </PickerRow>
          ))}
        </PickerGroup>
      )}
    </Picker>
  );
}
