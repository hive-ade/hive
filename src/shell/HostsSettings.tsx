import { useState } from "react";
import { joinedName } from "../protocol";
import { saveSettings } from "../settings";
import { useHive } from "../store";
import { transport } from "../transport";
import { HostActions, linkText, MANY_HOSTS, matches } from "./Hosts";
import { CloseIcon } from "./icons";
import { SearchField } from "./SearchField";

/**
 * Settings → Hosts (26.18): the remote hosts the app links to, each by its alias in
 * `~/.ssh/config`, typed in (Hive does not read that file); each with its link's state, Test
 * (tries the link now) and Remove. The service checks an alias when the settings are saved.
 * With many hosts (27.8) the list scrolls and a filter narrows it. A link with a problem offers
 * the popover's action (27.10, `HostActions`): Reconnect, or "Restart the remote service".
 */
export function HostsSettings() {
  const own = useHive((s) => s.settings.remote.hosts);
  const joined = useHive((s) => s.settings.remote.joined);
  const links = useHive((s) => s.links);
  const [alias, setAlias] = useState("");
  const [query, setQuery] = useState("");
  // The user's own hosts, then the Hives joined (29.12), by the names their links have.
  const hosts = [...own, ...joined.map(joinedName)];
  const many = hosts.length > MANY_HOSTS;
  const listed = many ? hosts.filter((h) => matches(h, query)) : hosts;
  const remove = (host: string) =>
    saveSettings((s) => {
      s.remote.hosts = s.remote.hosts.filter((h) => h !== host);
      s.remote.joined = s.remote.joined.filter((j) => joinedName(j) !== host);
    });
  const add = () => {
    const name = alias.trim();
    if (!name) return;
    saveSettings((s) => {
      s.remote.hosts.push(name);
    });
    setAlias("");
  };
  return (
    <section className="field settings-group" aria-labelledby="hosts-title">
      <h4 id="hosts-title">Remote hosts</h4>
      <p className="field-help">
        Linux hosts reached with your own <code>ssh</code>, by their alias in{" "}
        <code>~/.ssh/config</code>. Hive runs its service there; each host keeps its own spaces.
      </p>
      {many && (
        <SearchField
          aria-label="Filter hosts"
          placeholder="Filter hosts"
          value={query}
          onChange={setQuery}
        />
      )}
      <div className="hosts" data-many={many || undefined}>
        {listed.map((host) => {
          const link = links[host];
          return (
            <div className="host-row" key={host}>
              <span className="connection" data-status={link?.state ?? "connecting"}>
                <span className="connection-dot" />
                <span>{host}</span>
              </span>
              <span className="connection-state host-row-state" title={link && linkText(link)}>
                {link ? linkText(link) : "not linked yet"}
              </span>
              <span className="host-row-actions">
                <HostActions host={host} link={link} />
              </span>
              <button
                type="button"
                className="secondary"
                title={`Try the link to ${host} now`}
                onClick={() => void transport.reconnectHost(host)}
              >
                Test
              </button>
              <button
                type="button"
                className="ghost"
                title={`Remove ${host}`}
                aria-label={`Remove ${host}`}
                onClick={() => remove(host)}
              >
                <CloseIcon />
              </button>
            </div>
          );
        })}
        {listed.length === 0 && many && <p className="field-help">No host matches.</p>}
      </div>
      <form
        className="host-add"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <input
          aria-label="Host alias"
          placeholder="Alias in ~/.ssh/config"
          value={alias}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          onChange={(e) => setAlias(e.currentTarget.value)}
        />
        <button type="submit" className="secondary" disabled={!alias.trim()}>
          Add host
        </button>
      </form>
      <JoinHive />
    </section>
  );
}

/**
 * "Join someone's Hive" (29.12): the alias of your own login on their host, and their login
 * name there. The link runs your own `hive bridge --join <owner>` on that host; the service
 * checks both when the settings are saved.
 */
export function JoinHive() {
  const [alias, setAlias] = useState("");
  const [owner, setOwner] = useState("");
  const ready = alias.trim() !== "" && owner.trim() !== "";
  return (
    <form
      className="host-add host-join"
      aria-labelledby="join-title"
      onSubmit={(e) => {
        e.preventDefault();
        if (!ready) return;
        const joined = { alias: alias.trim(), owner: owner.trim() };
        saveSettings((s) => {
          s.remote.joined.push(joined);
        });
        setAlias("");
        setOwner("");
      }}
    >
      <h5 id="join-title">Join someone's Hive</h5>
      <p className="field-help">
        A teammate shares their Hive on a host you log in to as yourself (their Settings → Sharing).
        It runs as them; you see the spaces they share.
      </p>
      <input
        aria-label="Your alias of their host"
        placeholder="Alias in ~/.ssh/config"
        value={alias}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        onChange={(e) => setAlias(e.currentTarget.value)}
      />
      <input
        aria-label="Their login name"
        placeholder="Their login name"
        value={owner}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        onChange={(e) => setOwner(e.currentTarget.value)}
      />
      <button type="submit" className="secondary" disabled={!ready}>
        Join
      </button>
    </form>
  );
}
