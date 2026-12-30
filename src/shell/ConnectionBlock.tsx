import { type ReactNode, useEffect, useState } from "react";
import { connect } from "../connect";
import { useHive } from "../store";
import { transport } from "../transport";
import { focusHolder } from "../ui/focus";
import { isMac, keyText } from "../window";

// The installed app brings its own service (4.18), so a mismatch is an old service still
// waiting for an app: a refused handshake does not stop it. Only development builds (`bundled`
// false, decided by the app's Rust side) use `cargo install`; installed users never need it (12.4).
const INSTALL = "cargo install --path crates/hive";
const STOP = "pkill -f 'hive daemon'";
/** The same on Windows itself (12.5.4): every `hive.exe`, the bridge and the old service. */
const STOP_WINDOWS = "taskkill /F /IM hive.exe";

function reconnect() {
  useHive.setState({ connection: { status: "connecting" } });
  void connect();
}

/**
 * The block's alert (33.2 §5.4, R k2): a small pane, its facts in rows, the reason the system gave
 * as the plain line in its foot beside the one action, which shows its key (it has the focus).
 */
function Dialog({
  title,
  reason,
  children,
}: {
  title: string;
  reason?: string;
  children: ReactNode;
}) {
  // What had the focus gets it back (38.15): one goes on typing in the terminal. After React is
  // done, when the workspace is no longer inert.
  const [before] = useState(focusHolder);
  useEffect(
    () => () => {
      if (document.activeElement === document.body) before?.focus();
    },
    [before],
  );
  return (
    <div className="connection-block">
      <div role="alertdialog" aria-modal="true" aria-labelledby="connection-title">
        <h2 id="connection-title">{title}</h2>
        {children}
        <div className="actions">
          {reason && <span className="connection-reason">{reason}</span>}
          <button
            type="button"
            className="primary"
            aria-label="Reconnect"
            onClick={reconnect}
            // Focus leaves the inert workspace for the one available action.
            ref={(button) => button?.focus()}
          >
            Reconnect
            <kbd>{keyText("Enter")}</kbd>
          </button>
        </div>
      </div>
    </div>
  );
}

const two = (n: number) => String(n).padStart(2, "0");

/**
 * What a lost service means, in rows (R k2): which service, since when (the moment the app first
 * saw it go, kept through failed Reconnects; this block's first render if the store has none),
 * the terminals and the conversations.
 */
function Lost({ place }: { place: string }) {
  const [shown] = useState(() => Date.now());
  const since = new Date(useHive((s) => s.serviceLostAt) ?? shown);
  return (
    <dl>
      <dt>Service</dt>
      <dd>
        {place} <small>· not answering</small>
      </dd>
      <dt>Since</dt>
      <dd className="connection-fact">
        {two(since.getHours())}:{two(since.getMinutes())}:{two(since.getSeconds())}
      </dd>
      <dt>Terminals</dt>
      <dd>back when it answers, if it still runs</dd>
      <dt>Conversations</dt>
      <dd>
        kept by Claude Code <small>·</small> <code>claude --resume</code>
      </dd>
    </dl>
  );
}

/**
 * The first run on Windows with WSL (12.5.4): where the service runs. Nothing starts until the
 * user picks; the settings switch it later. One pick only: a second would switch twice.
 */
function ModeChoice() {
  const [chosen, setChosen] = useState(false);
  const choose = (mode: "wsl" | "native") => {
    setChosen(true);
    // Not saved (the app's error): the user picks again.
    transport.setMode(mode).catch(() => setChosen(false));
  };
  return (
    <div className="connection-block">
      <div role="alertdialog" aria-modal="true" aria-labelledby="connection-title">
        <h2 id="connection-title">Where should Hive run?</h2>
        <p>
          Hive's service runs your terminals and agents, in WSL or on Windows itself. Each keeps its
          own projects, spaces and settings. You can switch later in Settings.
        </p>
        <div className="actions">
          <button
            type="button"
            className="secondary"
            disabled={chosen}
            onClick={() => choose("native")}
          >
            Windows
          </button>
          <button
            type="button"
            className="primary"
            disabled={chosen}
            onClick={() => choose("wsl")}
            ref={(button) => button?.focus()}
          >
            WSL
          </button>
        </div>
      </div>
    </div>
  );
}

/** Covers the workspace while there is no usable service connection (#29). */
export function ConnectionBlock() {
  const c = useHive((s) => s.connection);
  const mode = useHive((s) => s.appMode?.mode);
  if (mode === null) return <ModeChoice />;
  // On macOS, or in native mode on Windows (12.5.4), the service does not run in WSL.
  const where = isMac() || mode === "native" ? "" : " in WSL";
  const stop = mode === "native" ? STOP_WINDOWS : STOP;
  // Where the service runs, as the status bar names it.
  const place = isMac() ? "This Mac" : mode === "native" ? "Windows" : "WSL";
  if (c.status === "version_mismatch") {
    return (
      <Dialog title="The app and the Hive service versions differ">
        <dl>
          <dt>App</dt>
          <dd className="connection-fact">
            {c.app_version} (protocol {c.app_protocol})
          </dd>
          <dt>Service</dt>
          <dd className="connection-fact">
            {c.version} (protocol {c.protocol})
          </dd>
        </dl>
        <p>Hive brings its own service. Stop the old one{where}:</p>
        <pre>{stop}</pre>
        <p>Then reconnect, or restart Hive.</p>
        {c.bundled ? (
          <p>If it keeps happening, reinstall Hive.</p>
        ) : (
          <p>
            A development build runs the service from <code>{INSTALL}</code>: build both from the
            same commit.
          </p>
        )}
      </Dialog>
    );
  }
  if (c.status === "disconnected") {
    return (
      <Dialog title="Lost the connection to the Hive service" reason={c.reason}>
        <Lost place={place} />
        {c.bundled ? (
          <p>Reconnect, or restart Hive. If it keeps failing, reinstall Hive.</p>
        ) : (
          <p>
            Reconnect, or restart Hive. If it keeps failing, check that <code>hive</code> is
            installed{where}: <code>{INSTALL}</code>
          </p>
        )}
      </Dialog>
    );
  }
  return null;
}
