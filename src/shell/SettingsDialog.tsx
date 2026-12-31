import { useEffect, useState } from "react";
import { settingsPart } from "../parts";
import { SECTIONS, type Section } from "../settings";
import { onRemote, useHive } from "../store";
import { transport } from "../transport";
import { Dialog, Fact } from "../ui/Dialog";
import { openSettingsFile } from "../viewer/external";
import { Late } from "./Late";
import { useKept } from "./panelPlace";
import { SearchField } from "./SearchField";
import { Toasts } from "./Toasts";

/**
 * Ctrl+, (6.2): the service's settings by section, or every field matching the search. Each
 * change is sent at once (text and numbers once typing pauses, or on closing) as the whole settings; the
 * service's refusal shows at the top. Terminals and the theme follow the stored settings.
 */
export function SettingsDialog() {
  // The section picked last opens again, for this run (28.27), unless one is asked for.
  const [last, keepSection] = useKept<Section>("settings-section", "Terminal");
  const [section, setSection] = useState<Section>(() => {
    const s = useHive.getState();
    const asked = SECTIONS.find((name) => name === s.settingsSection);
    return asked ?? (s.modalProject ? "Projects" : last);
  });
  const [query, setQuery] = useState("");
  const error = useHive((s) => s.settingsError);
  const remote = useHive(onRemote);
  // Only the macOS app links to remote hosts (26.17): none where it offers WSL or Windows.
  const hosts = useHive((s) => s.appMode === null);
  // Sharing is a remote host's (29.12): only where hosts are.
  const sections = SECTIONS.filter((name) => hosts || (name !== "Hosts" && name !== "Sharing"));
  // The file, in the foot: this Mac's service says its path, a remote space's too.
  const file = useHive((s) => s.diagnostics?.settings_file);
  useEffect(() => void transport.getDiagnostics(), []);
  const searched = query.trim();
  return (
    <Dialog className="settings" focus="input">
      <Dialog.Header>Settings</Dialog.Header>
      <nav className="settings-nav" aria-label="Settings sections">
        <SearchField
          aria-label="Search settings"
          placeholder="Search settings"
          value={query}
          onChange={setQuery}
        />
        {sections.map((name) => (
          <button
            type="button"
            className="settings-section"
            key={name}
            aria-current={!query && name === section ? "page" : undefined}
            onClick={() => {
              setSection(name);
              keepSection(name);
              setQuery("");
            }}
          >
            {name}
          </button>
        ))}
      </nav>
      {/* Each section from its top. */}
      <Dialog.Body className="settings-body" key={searched ? "search" : section}>
        <h3 className="settings-title">{searched ? "Search results" : section}</h3>
        {error && (
          <span className="field-error" role="alert">
            {error}
          </span>
        )}
        <Late part={settingsPart}>
          {({ Content }) => <Content section={section} query={searched} />}
        </Late>
      </Dialog.Body>
      <Dialog.Footer line={file && <Fact name="file">{file}</Fact>}>
        {/* Off in a remote space, as every open of a path (26.18). */}
        {!remote && (
          <button type="button" className="secondary settings-file" onClick={openSettingsFile}>
            Open settings file
          </button>
        )}
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
      {/* The window's own are inert behind it: here their buttons work. */}
      <Toasts />
    </Dialog>
  );
}
