import { useEffect, useState } from "react";
import type { UninstallFailure, UninstallKind } from "../protocol";
import { useHive } from "../store";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";
import { closeWindow } from "../window";

// Uninstall Hive (23.5, D22.17): the app menu's and the palette's "Uninstall Hive…". The service
// lists what goes and removes it (#37); the dialog shows its list, the two boxes and the confirm.

/** The heading of each kind of item, in the order the service lists them. */
export const KIND_LABEL: Record<UninstallKind, string> = {
  data: "Settings, spaces and accounts",
  account: "Claude account folders Hive made",
  program: "The service and the hive shortcut",
  cache: "Caches and logs",
  app: "The app",
};

/** Hive is uninstalled: it quits, unless something could not go, which the dialog then lists. */
export function onUninstalled(failed: UninstallFailure[]): void {
  if (failed.length === 0) closeWindow();
}

/** Says how many `count` of `one` there are: "1 terminal", "2 terminals". */
const counted = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;

export function UninstallDialog() {
  const [keepData, setKeepData] = useState(false);
  const [accounts, setAccounts] = useState(false);
  const [sent, setSent] = useState(false);
  const list = useHive((s) => s.uninstallList);
  const failed = useHive((s) => s.uninstallFailed);
  const terminals = useHive((s) => Object.keys(s.terminals).length);
  const agents = useHive((s) => Object.keys(s.agents).length);
  // Asked again on each box: the service decides what goes.
  useEffect(() => {
    void transport.listUninstall(keepData, accounts && !keepData);
  }, [keepData, accounts]);
  // A list from an earlier opening is not shown: what is there may have changed since.
  useEffect(() => useHive.setState({ uninstallList: null }), []);
  // The list for the boxes as they are now, not one still on its way.
  const current =
    list && list.keep_data === keepData && list.accounts === (accounts && !keepData) ? list : null;
  const confirm = () => {
    setSent(true);
    void transport.uninstall(keepData, accounts && !keepData);
  };
  const kinds = [...new Set(current?.items.map((i) => i.kind))];
  return (
    // Destructive: opened on Cancel, so Enter uninstalls nothing. Esc does nothing once sent.
    <Dialog
      className="uninstall"
      destructive
      busy={sent}
      onSubmit={() => {
        if (failed) closeWindow();
        else confirm();
      }}
    >
      <Dialog.Header>{failed ? "Hive is uninstalled" : "Uninstall Hive?"}</Dialog.Header>
      {failed ? (
        <Dialog.Body>
          <p>These could not be removed; remove them by hand:</p>
          <ul className="uninstall-list" aria-label="Not removed">
            {failed.map((f) => (
              <li key={f.path} className="uninstall-item">
                <code>{f.path}</code>
                <span className="field-error">{f.error}</span>
              </li>
            ))}
          </ul>
        </Dialog.Body>
      ) : (
        <Dialog.Body>
          {terminals > 0 && (
            <p className="field-warning">
              {counted(terminals, "terminal")} {terminals === 1 ? "is" : "are"} open
              {agents > 0 ? `, with ${counted(agents, "agent")}` : ""}: uninstalling closes them, as
              quitting does.
            </p>
          )}
          <p>These go to the Trash, so you can put them back:</p>
          {current === null ? (
            <p className="field-help">Listing…</p>
          ) : current.items.length === 0 ? (
            <p className="field-help">Nothing of Hive's is left to remove.</p>
          ) : (
            kinds.map((kind) => (
              <section key={kind} aria-label={KIND_LABEL[kind]}>
                <h3 className="uninstall-kind">{KIND_LABEL[kind]}</h3>
                <ul className="uninstall-list">
                  {current.items
                    .filter((i) => i.kind === kind)
                    .map((i) => (
                      <li key={i.path}>
                        <code>{i.path}</code>
                      </li>
                    ))}
                </ul>
              </section>
            ))
          )}
          {current?.items.some((i) => i.path.endsWith("/archives")) && (
            <p className="field-warning">
              Your archived worktrees go too: restore first the ones you still need.
            </p>
          )}
          <label className="checkbox">
            <input
              type="checkbox"
              checked={keepData}
              disabled={sent}
              onChange={(e) => setKeepData(e.target.checked)}
            />
            Keep my settings, spaces and accounts
          </label>
          {(list?.account_folders.length ?? 0) > 0 && (
            <>
              <label className="checkbox">
                <input
                  type="checkbox"
                  checked={accounts && !keepData}
                  disabled={sent || keepData}
                  onChange={(e) => setAccounts(e.target.checked)}
                />
                Also remove the Claude account folders Hive made
              </label>
              <p className="field-help">
                They hold those accounts' sessions, settings and skills:{" "}
                {list?.account_folders.join(", ")}.
              </p>
            </>
          )}
          <p className="field-help">
            Never touched: ~/.claude, ~/.claude.json, your projects, their worktrees and branches.
            To remove Claude Code's login too, run /logout in claude first.
          </p>
        </Dialog.Body>
      )}
      <Dialog.Footer>
        {failed ? (
          <Dialog.Submit>Quit</Dialog.Submit>
        ) : (
          <>
            <Dialog.Cancel />
            <Dialog.Submit disabled={sent || !current || current.items.length === 0}>
              {sent ? "Uninstalling…" : "Uninstall"}
            </Dialog.Submit>
          </>
        )}
      </Dialog.Footer>
    </Dialog>
  );
}
