import {
  type CSSProperties,
  Fragment,
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useShallow } from "zustand/react/shallow";
import { version as appVersion } from "../../package.json";
import { ofRules } from "../alertRules";
import {
  altGr,
  bindings,
  chordOf,
  chordText,
  conflicts,
  effective,
  entries,
  overlap,
  parseChord,
  platform,
  withChords,
} from "../keymap";
import { changeText, elementName } from "../layout";
import {
  type Account,
  type AccountInstructions,
  type AppMode,
  type ClaudeLogin,
  type ProjectScripts,
  pluginLabel,
  type ResolvedTheme,
  type Settings,
  type ThemeInfo,
} from "../protocol";
import { type Command, commandsOf } from "../shortcuts";
import {
  ask,
  type HiveState,
  inSpace,
  onRemote,
  openModal,
  panelWorktree,
  scriptsOf,
  useHive,
} from "../store";
import { MAC_TERMINAL_KEYS, openClaude, showOpenFailure } from "../terminals";
import { shownTheme } from "../theme";
import { transport } from "../transport";
import { Dialog, Fact } from "../ui/Dialog";
import { NumberInput } from "../ui/NumberInput";
import { Segments } from "../ui/Segments";
import { Select, type SelectGroup, type SelectOption } from "../ui/Select";
import {
  openSettingsFile,
  openSharedFolder,
  openTheme,
  openThemesFolder,
} from "../viewer/external";
import { homeText, isMac, keyText } from "../window";
import { AlertRules } from "./AlertRules";
import { FolderField, useFolderListing } from "./FolderField";
import { HostsSettings } from "./Hosts";
import { CloseIcon } from "./icons";
import { PluginsSettings } from "./PluginsSettings";
import { useKept } from "./panelPlace";
import { SearchField } from "./SearchField";
import { SharingSettings } from "./Sharing";
import { accountName, useGhAccounts } from "./SpaceDialog";
import { Toasts } from "./Toasts";

const close = () => openModal(null);

/** How long typing in a text or number field must pause before the settings are saved. */
export const SAVE_DELAY_MS = 400;
/** The default account's name when it is not renamed (21.4). */
const DEFAULT_ACCOUNT = "Default";

export const SECTIONS = [
  "Terminal",
  "Appearance",
  "Notifications",
  "Agents",
  "Accounts",
  "Hosts",
  "Sharing",
  "Worktrees",
  "Projects",
  "Code intelligence",
  "Plugins",
  "Keyboard",
  "About",
] as const;
type Section = (typeof SECTIONS)[number];

/** Opens Settings on `section` (27.8: the status bar's hosts popover opens Hosts). */
export function openSettings(section: Section): void {
  openModal("settings");
  useHive.setState({ settingsSection: section });
}

/**
 * Changes made while a save waits for its answer, sent together once it arrives, and requests
 * answered by the settings too (22.3), each sent alone in its turn.
 */
const queued: (((next: Settings) => void) | { request: () => Promise<void> })[] = [];

/**
 * Sends the whole settings with `change` made to the ones stored (#37: the service checks). One
 * save at a time (9.24): the next one waits for the answer and builds on it, so a quick second
 * save cannot undo the first.
 */
export function saveSettings(change: (next: Settings) => void): void {
  queued.push(change);
  if (!useHive.getState().settingsPending) send();
}

/**
 * Sends `request`, answered by `settings` or `settings_failed` (22.3: an account made or
 * removed by the service), in turn with the saves: a save after it builds on its answer.
 */
export function requestSettings(request: () => Promise<void>): void {
  queued.push({ request });
  if (!useHive.getState().settingsPending) send();
}

function send(): void {
  useHive.setState({ settingsPending: true });
  const first = queued[0];
  if (typeof first === "object") {
    queued.shift();
    sentLast = null;
    void first.request();
    return;
  }
  put(useHive.getState().settings);
}

/** The settings sent last; null when a request was (what its answer holds is not known). */
let sentLast: Settings | null = null;

/** Sends `base` with the changes that wait made to it, up to a request. */
function put(base: Settings): void {
  const next = structuredClone(base);
  while (typeof queued[0] === "function") (queued.shift() as (next: Settings) => void)(next);
  sentLast = next;
  void transport.setSettings(next);
}

useHive.subscribe((s, before) => {
  if (before.settingsPending && !s.settingsPending && queued.length > 0) send();
});

/** The fields whose text waits for the typing to pause, by id, each with what saves it now. */
const waiting = new Map<string, () => void>();

/**
 * The window is about to close (37.21): sends what was typed and not saved yet, and the saves that
 * wait for an answer, which nobody will hear: built on the settings sent last. After a request
 * (an account being made) they are not sent: they would undo what it makes.
 */
export function saveNow(): void {
  for (const save of [...waiting.values()]) save();
  if (sentLast && typeof queued[0] === "function") put(sentLast);
}

/**
 * A text (or number) field saved once typing pauses, or as it goes away (37.21: Settings closed,
 * another section shown), and never twice for the same text. It keeps what was typed while the
 * service refuses it (the reason shows at the top) and follows the stored value when it changes,
 * except while focused: the service's answer never overwrites the text being typed (22.4).
 */
function Typed(props: {
  id: string;
  value: string;
  onSave: (text: string) => void;
  type?: "text" | "number" | "range" | "multiline";
  min?: number;
  max?: number;
  placeholder?: string;
  "aria-label"?: string;
  /** A number field's name, for its stepper buttons. */
  label?: string;
}) {
  const { value, onSave } = props;
  const [draft, setDraft] = useState(value);
  /** The text saved last, until it is the stored one or another is typed. */
  const sent = useRef<string | null>(null);
  // A layout effect: its cleanup runs before the one below takes the text away.
  useLayoutEffect(() => () => waiting.get(props.id)?.(), [props.id]);
  useEffect(() => {
    if (document.activeElement?.id !== props.id) setDraft(value);
  }, [value, props.id]);
  useEffect(() => {
    // Its answer came; or it was refused, and the stored text is typed again.
    const answered = value === sent.current || !useHive.getState().settingsPending;
    if (draft === value && answered) sent.current = null;
    if (draft === (sent.current ?? value)) return;
    const save = () => {
      stop();
      sent.current = draft;
      onSave(draft);
    };
    const later = setTimeout(save, SAVE_DELAY_MS);
    const stop = () => {
      clearTimeout(later);
      waiting.delete(props.id);
    };
    waiting.set(props.id, save);
    return stop;
  }, [draft, value, onSave, props.id]);
  if (props.type === "multiline") {
    return (
      <textarea
        id={props.id}
        aria-label={props["aria-label"]}
        value={draft}
        placeholder={props.placeholder}
        spellCheck={false}
        rows={3}
        onChange={(e) => setDraft(e.target.value)}
      />
    );
  }
  if (props.type === "number") {
    return (
      <NumberInput
        id={props.id}
        value={draft}
        onChange={setDraft}
        min={props.min ?? 0}
        max={props.max ?? Number.MAX_SAFE_INTEGER}
        label={props.label ?? ""}
      />
    );
  }
  return (
    <input
      id={props.id}
      type={props.type ?? "text"}
      min={props.min}
      max={props.max}
      value={draft}
      placeholder={props.placeholder}
      aria-label={props["aria-label"]}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => setDraft(e.target.value)}
    />
  );
}

/**
 * A whole number field for `get`/`set` of the settings; non-numeric text is not sent, and blank
 * text only with `clear`, which it then saves (e.g. the theme's font size).
 */
function NumberSetting(props: {
  id: string;
  label: string;
  get: (s: Settings) => number | null;
  set: (s: Settings, n: number) => void;
  clear?: (s: Settings) => void;
  min: number;
  max: number;
  type?: "number" | "range";
}) {
  const value = useHive((s) => props.get(s.settings));
  const { set, clear } = props;
  return (
    <Typed
      id={props.id}
      type={props.type ?? "number"}
      label={props.label}
      min={props.min}
      max={props.max}
      value={value === null ? "" : String(value)}
      onSave={(text) => {
        const n = Number(text);
        if (text.trim() === "") {
          if (clear) saveSettings(clear);
        } else if (Number.isInteger(n)) saveSettings((s) => set(s, n));
      }}
    />
  );
}

function Toggle(props: {
  label: string;
  get: (s: Settings) => boolean;
  set: (s: Settings, on: boolean) => void;
}) {
  const on = useHive((s) => props.get(s.settings));
  const { set } = props;
  return (
    <label className="checkbox">
      <input type="checkbox" checked={on} onChange={() => saveSettings((s) => set(s, !on))} />
      <span>{props.label}</span>
    </label>
  );
}

/** A setting; a checkbox (`check`) is its own label, a select is labelled by `<id>-label`. */
type Field = {
  section: Section;
  label: string;
  /** Its key in the settings file; none for what the app keeps itself (the service's place). */
  key?: string;
  help?: string;
  /** The rest of the help, in its tooltip (22.6: the help itself is one line). */
  tip?: string;
  check?: boolean;
  /** Shown only where the app offers WSL or Windows (12.5.4). */
  modes?: boolean;
  /** Shown only while the service runs natively on Windows (the app's mode, 12.5.4). */
  windows?: boolean;
  /** Shown only on macOS (the Dock, 17.16; Option as Meta, 17.14; the power assertion, 17.17). */
  mac?: boolean;
  /** Shown only where the app links to remote hosts (26.18): not where it offers WSL. */
  hosts?: boolean;
  /** In the Accounts section's Shared group (33.22), not its Sessions group. */
  shared?: boolean;
  control: (id: string, label: string) => ReactNode;
};

const CURSORS: SelectOption<Settings["terminal"]["cursor_style"]>[] = [
  { value: "block", label: "Block" },
  { value: "bar", label: "Bar" },
  { value: "underline", label: "Underline" },
];
const OPTION_SIDES: SelectOption<Settings["terminal"]["option_as_meta"]>[] = [
  { value: "off", label: "Off" },
  { value: "left", label: "Left Option" },
  { value: "right", label: "Right Option" },
  { value: "both", label: "Both" },
];
const SHELLS: SelectOption<Settings["terminal"]["shell"]>[] = [
  { value: "default", label: "PowerShell" },
  { value: "cmd", label: "Command Prompt" },
  { value: "git_bash", label: "Git Bash" },
];
const DIFF_COLORS: SelectOption<Settings["appearance"]["diff_colors"]>[] = [
  { value: "standard", label: "Standard" },
  { value: "color-blind", label: "Color-blind" },
];

/** Every setting, in section order; the search box filters them by label. */
const FIELDS: Field[] = [
  {
    section: "Terminal",
    label: "Service",
    help: "Where Hive's service runs your terminals and agents. WSL and Windows each keep their own projects, spaces and settings.",
    modes: true,
    control: (id) => <ServiceMode id={id} />,
  },
  {
    section: "Terminal",
    label: "Font family",
    key: "terminal.font_family",
    help: "Empty for the theme's.",
    control: (id) => <FontFamily id={id} />,
  },
  {
    section: "Terminal",
    label: "Font size",
    key: "terminal.font_size",
    help: "8 to 32; empty for the theme's.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={8}
        max={32}
        get={(s) => s.terminal.font_size}
        set={(s, n) => {
          s.terminal.font_size = n;
        }}
        clear={(s) => {
          s.terminal.font_size = null;
        }}
      />
    ),
  },
  {
    section: "Terminal",
    label: "Scrollback lines",
    key: "terminal.scrollback",
    help: "1000 to 100000.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={1000}
        max={100000}
        get={(s) => s.terminal.scrollback}
        set={(s, n) => {
          s.terminal.scrollback = n;
        }}
      />
    ),
  },
  {
    section: "Terminal",
    label: "Cursor style",
    key: "terminal.cursor_style",
    control: (id) => <CursorStyle id={id} />,
  },
  {
    section: "Terminal",
    label: "Blinking cursor",
    key: "terminal.cursor_blink",
    check: true,
    control: () => (
      <Toggle
        label="Blinking cursor"
        get={(s) => s.terminal.cursor_blink}
        set={(s, on) => {
          s.terminal.cursor_blink = on;
        }}
      />
    ),
  },
  {
    section: "Accounts",
    label: "Share sessions between accounts",
    key: "claude.share_sessions",
    check: true,
    help: "A resumed session runs as the space's account; its log moves into that account's folder.",
    tip:
      "Resuming a session from the history runs it as the current space's account, not the " +
      "one it ran as: its log moves into that account's folder (rewind checkpoints from before " +
      "the move are lost). Off, a session resumes as its own account.",
    control: () => (
      <Toggle
        label="Share sessions between accounts"
        get={(s) => s.claude.share_sessions}
        set={(s, on) => {
          s.claude.share_sessions = on;
        }}
      />
    ),
  },
  {
    section: "Accounts",
    label: "Use ~/.claude/CLAUDE.md in every account",
    key: "claude.share_instructions",
    check: true,
    shared: true,
    help: "Each account's CLAUDE.md imports it. ~/.claude/rules cannot be imported: it is a folder.",
    tip:
      "An account with a folder of its own (CLAUDE_CONFIG_DIR) reads that folder's CLAUDE.md, " +
      "not ~/.claude/CLAUDE.md. On, Hive makes a CLAUDE.md holding @~/.claude/CLAUDE.md in each " +
      "account that has none, and never changes one an account has. Off, Hive writes nothing. " +
      "~/.claude/rules is a folder, which cannot be imported: what it holds goes in " +
      "~/.claude/CLAUDE.md, or in each account's own rules folder.",
    control: () => (
      <Toggle
        label="Use ~/.claude/CLAUDE.md in every account"
        get={(s) => s.claude.share_instructions}
        set={(s, on) => {
          s.claude.share_instructions = on;
        }}
      />
    ),
  },
  {
    section: "Terminal",
    label: "Copy on select",
    key: "terminal.copy_on_select",
    check: true,
    control: () => (
      <Toggle
        label="Copy on select"
        get={(s) => s.terminal.copy_on_select}
        set={(s, on) => {
          s.terminal.copy_on_select = on;
        }}
      />
    ),
  },
  {
    section: "Terminal",
    label: "Option as Meta",
    key: "terminal.option_as_meta",
    help: "This Option key + a key sends Esc and the key (Claude Code's Option+P and Option+T need it) instead of typing accents and symbols; the other Option still types them.",
    mac: true,
    control: (id) => <OptionAsMeta id={id} />,
  },
  {
    section: "Terminal",
    label: "Screen reader",
    key: "terminal.screen_reader",
    check: true,
    help: "Lets VoiceOver and other screen readers read the terminal's text.",
    control: () => (
      <Toggle
        label="Screen reader"
        get={(s) => s.terminal.screen_reader}
        set={(s, on) => {
          s.terminal.screen_reader = on;
        }}
      />
    ),
  },
  {
    section: "Terminal",
    label: "Shell",
    key: "terminal.shell",
    help: "PowerShell is pwsh when installed, else Windows PowerShell. For new terminals.",
    windows: true,
    control: (id) => <Shell id={id} />,
  },
  {
    section: "Appearance",
    label: "Theme",
    key: "appearance.theme",
    help: "Your themes are JSON files in ~/.hive/themes, applied as they are saved.",
    control: (id) => <Theme id={id} />,
  },
  {
    section: "Appearance",
    label: "Diff colors",
    key: "appearance.diff_colors",
    help: "Added and removed lines in the diff, the editor's gutter and the files panels. Color-blind: blue and orange.",
    control: (id) => <DiffColors id={id} />,
  },
  {
    section: "Notifications",
    label: "Alert volume",
    key: "notifications.volume",
    help: "0 mutes the tone.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        type="range"
        min={0}
        max={100}
        get={(s) => s.notifications.volume}
        set={(s, n) => {
          s.notifications.volume = n;
        }}
      />
    ),
  },
  {
    section: "Notifications",
    label: "Bounce the Dock icon when an agent needs an action",
    key: "notifications.bounce",
    help: "Once, while Hive is not focused: permission, plan, question or error.",
    check: true,
    mac: true,
    control: () => (
      <Toggle
        label="Bounce the Dock icon when an agent needs an action"
        get={(s) => s.notifications.bounce}
        set={(s, on) => {
          s.notifications.bounce = on;
        }}
      />
    ),
  },
  {
    section: "Notifications",
    label: "Show agents in the menu bar",
    key: "notifications.menu_bar",
    help: "An icon in the color of the most urgent state; its menu lists the agents that need you.",
    check: true,
    mac: true,
    control: () => (
      <Toggle
        label="Show agents in the menu bar"
        get={(s) => s.notifications.menu_bar}
        set={(s, on) => {
          s.notifications.menu_bar = on;
        }}
      />
    ),
  },
  {
    section: "Notifications",
    label: "Long commands (seconds)",
    key: "notifications.command_secs",
    help:
      "0 to 3600, 0 never: a command that ran this long notifies when it ends, in a terminal " +
      "with no agent and not in view. " +
      "Needs a shell that marks its commands (OSC 133), as fish 4 does and zsh does in Hive.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={0}
        max={3600}
        get={(s) => s.notifications.command_secs}
        set={(s, n) => {
          s.notifications.command_secs = n;
        }}
      />
    ),
  },
  {
    section: "Notifications",
    label: "While you were away (minutes)",
    key: "notifications.away_minutes",
    help:
      "0 to 240, 0 never: once Hive has been without the focus this long, the bell's list says " +
      "which agents finished, failed or wait for you, and which pull requests ended.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={0}
        max={240}
        get={(s) => s.notifications.away_minutes}
        set={(s, n) => {
          s.notifications.away_minutes = n;
        }}
      />
    ),
  },
  {
    section: "Hosts",
    label: "Keep remote terminals (minutes)",
    key: "remote.keep_minutes",
    help: "1 to 10080 (7 days): how long a host keeps its terminals and agents running once its link drops or Hive quits keeping them.",
    hosts: true,
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={1}
        max={10080}
        get={(s) => s.remote.keep_minutes}
        set={(s, n) => {
          s.remote.keep_minutes = n;
        }}
      />
    ),
  },
  {
    section: "Agents",
    label: "Silence before waiting for you (seconds)",
    key: "agents.silence_secs",
    help: "2 to 60: how long a working agent's terminal stays quiet before it needs you.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={2}
        max={60}
        get={(s) => s.agents.silence_secs}
        set={(s, n) => {
          s.agents.silence_secs = n;
        }}
      />
    ),
  },
  {
    section: "Agents",
    label: "Same command before it looks stuck (minutes)",
    key: "agents.long_command_mins",
    help: "5 to 240: an agent this long in one command gets a quiet sign on its row.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={5}
        max={240}
        get={(s) => s.agents.long_command_mins}
        set={(s, n) => {
          s.agents.long_command_mins = n;
        }}
      />
    ),
  },
  {
    section: "Agents",
    label: "Alert rules",
    key: "agents.alert_rules",
    help: "Be told when an agent does, or wants to do, something you name. A rule only tells you: it never stops the agent.",
    control: (id) => <AlertRules labelledBy={`${id}-label`} />,
  },
  {
    section: "Agents",
    label: "Confirm closing Hive with agents running",
    key: "agents.confirm_close",
    check: true,
    control: () => (
      <Toggle
        label="Confirm closing Hive with agents running"
        get={(s) => s.agents.confirm_close}
        set={(s, on) => {
          s.agents.confirm_close = on;
        }}
      />
    ),
  },
  {
    section: "Agents",
    label: "Keep the Mac awake while agents work",
    key: "agents.keep_awake",
    help: "While an agent is working or has subagents at work, the Mac does not sleep when idle. The display still sleeps, and closing the lid on battery still sleeps the Mac.",
    check: true,
    mac: true,
    control: () => (
      <Toggle
        label="Keep the Mac awake while agents work"
        get={(s) => s.agents.keep_awake}
        set={(s, on) => {
          s.agents.keep_awake = on;
        }}
      />
    ),
  },
  {
    section: "Worktrees",
    label: "Default base branch",
    key: "worktrees.default_base",
    help: "Empty: the project's current branch.",
    control: (id) => <DefaultBase id={id} />,
  },
  {
    section: "Code intelligence",
    label: "Servers at once",
    key: "code.max_servers",
    help: "1 to 16. One more stops the one used least recently.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={1}
        max={16}
        get={(s) => s.code.max_servers}
        set={(s, n) => {
          s.code.max_servers = n;
        }}
      />
    ),
  },
  {
    section: "Code intelligence",
    label: "Memory per server (MiB)",
    key: "code.memory_mib",
    help: "256 to 65536. A server using more is stopped.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={256}
        max={65536}
        get={(s) => s.code.memory_mib}
        set={(s, n) => {
          s.code.memory_mib = n;
        }}
      />
    ),
  },
  {
    section: "Code intelligence",
    label: "Idle minutes",
    key: "code.idle_minutes",
    help: "1 to 1440. A server with no file of its language open stops after this long.",
    control: (id, label) => (
      <NumberSetting
        id={id}
        label={label}
        min={1}
        max={1440}
        get={(s) => s.code.idle_minutes}
        set={(s, n) => {
          s.code.idle_minutes = n;
        }}
      />
    ),
  },
];

const MODES: { value: AppMode; label: string }[] = [
  { value: "wsl", label: "WSL" },
  { value: "native", label: "Windows" },
];

/** Not a service setting: the app keeps it, and switching reconnects (12.5.4). Asked first. */
function ServiceMode({ id }: { id: string }) {
  const value = useHive((s) => s.appMode?.mode ?? "wsl");
  return (
    <Select
      aria-labelledby={`${id}-label`}
      value={value}
      options={MODES}
      onChange={(v) => {
        const mode = MODES.find((m) => m.value === v) as (typeof MODES)[number];
        ask({
          title: `Run Hive on ${mode.label}?`,
          text: `Hive reconnects to its service on ${mode.label}. Every open terminal ends, and the projects, spaces and settings become that service's own.`,
          action: "Switch",
          back: "settings",
          run: () => void transport.setMode(mode.value),
        });
      }}
    />
  );
}

function FontFamily({ id }: { id: string }) {
  const value = useHive((s) => s.settings.terminal.font_family);
  const theirs = useHive((s) => shownTheme(s)?.terminal.font_family);
  return (
    <Typed
      id={id}
      value={value ?? ""}
      placeholder={theirs}
      onSave={(text) =>
        saveSettings((s) => {
          s.terminal.font_family = text.trim() === "" ? null : text;
        })
      }
    />
  );
}

function DefaultBase({ id }: { id: string }) {
  const value = useHive((s) => s.settings.worktrees.default_base);
  return (
    <Typed
      id={id}
      value={value ?? ""}
      placeholder="Current branch"
      onSave={(text) =>
        saveSettings((s) => {
          s.worktrees.default_base = text.trim() === "" ? null : text;
        })
      }
    />
  );
}

function CursorStyle({ id }: { id: string }) {
  const value = useHive((s) => s.settings.terminal.cursor_style);
  return (
    <Segments
      aria-labelledby={`${id}-label`}
      value={value}
      options={CURSORS}
      onChange={(v) =>
        saveSettings((s) => {
          s.terminal.cursor_style = v;
        })
      }
    />
  );
}

function OptionAsMeta({ id }: { id: string }) {
  const value = useHive((s) => s.settings.terminal.option_as_meta);
  return (
    <Segments
      aria-labelledby={`${id}-label`}
      value={value}
      options={OPTION_SIDES}
      onChange={(v) =>
        saveSettings((s) => {
          s.terminal.option_as_meta = v;
        })
      }
    />
  );
}

function Shell({ id }: { id: string }) {
  const value = useHive((s) => s.settings.terminal.shell);
  return (
    <Segments
      aria-labelledby={`${id}-label`}
      value={value}
      options={SHELLS}
      onChange={(v) =>
        saveSettings((s) => {
          s.terminal.shell = v;
        })
      }
    />
  );
}

/** A theme of the list as an option: a file's says its appearance and how many problems it has. */
function themeOption(t: ThemeInfo): SelectOption {
  if (t.builtin) return { value: t.id, label: t.name };
  const problems =
    t.problems === 0 ? "" : `, ${t.problems} ${t.problems === 1 ? "problem" : "problems"}`;
  return { value: t.id, label: `${t.name} (${t.appearance}${problems})` };
}

/**
 * The Theme select's options (§8): System, then the built-ins, then the user's themes, then each
 * plugin's under its name and id (31.2c; 28.18's groups). A file with problems stays selectable: it then
 * shows its fallback and the problems.
 */
export function themeOptions(themes: ThemeInfo[]): (SelectOption | SelectGroup)[] {
  const yours = themes.filter((t) => !t.builtin && t.plugin === null).map(themeOption);
  const plugins = [
    ...new Map(
      themes.flatMap((t) => (t.plugin === null ? [] : [[t.plugin.id, t.plugin]])),
    ).values(),
  ];
  return [
    { value: "system", label: "System" },
    { group: "Built-in", options: themes.filter((t) => t.builtin).map(themeOption) },
    ...(yours.length > 0 ? [{ group: "Your themes", options: yours }] : []),
    ...plugins.map((plugin) => ({
      group: pluginLabel(plugin),
      options: themes.filter((t) => t.plugin?.id === plugin.id).map(themeOption),
    })),
  ];
}

/**
 * `options` with `value` added when no option holds it: as its theme of `themes` (a System slot
 * naming a theme of the other appearance, which the service accepts), else as "<value> (missing)"
 * (its file gone, or the list not there yet), so the select still shows what the setting names.
 */
export function withMissing(
  options: (SelectOption | SelectGroup)[],
  value: string,
  themes: ThemeInfo[],
): (SelectOption | SelectGroup)[] {
  const values = options.flatMap((o) => ("group" in o ? o.options : [o])).map((o) => o.value);
  if (values.includes(value)) return options;
  const theme = themes.find((t) => t.id === value);
  return [...options, theme ? themeOption(theme) : { value, label: `${value} (missing)` }];
}

/** An id for a new theme named `name`: lower case letters and digits joined by `-` (§3). */
export const themeId = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 64)
    .replace(/-+$/, "");

/**
 * Settings → Appearance's theme (30.5, §8): the select; with System, the dark and light themes it
 * switches between; the shown theme's problems, hints and contrast warnings; New theme…, Edit
 * theme and Open themes folder (never in a remote space: themes are this Mac's). Every name and
 * message is the file's own text, shown as text only.
 */
function Theme({ id }: { id: string }) {
  const appearance = useHive((s) => s.settings.appearance);
  const value = appearance.theme;
  const { themes, problems } = useHive((s) => s.themes);
  const shown = useHive(shownTheme);
  const remote = useHive(onRemote);
  const [naming, setNaming] = useState<string | null>(null);
  // Only a theme of yours has a file to edit: not a built-in, nor a plugin's (31.2c).
  const listed = themes.find((t) => t.id === shown?.id);
  const yours = listed !== undefined && !listed.builtin && listed.plugin === null;
  const pick = (key: "theme" | "dark_theme" | "light_theme") => (v: string) =>
    saveSettings((s) => {
      s.appearance[key] = v;
    });
  const side = (slot: "dark" | "light") =>
    themes.filter((t) => t.appearance === slot).map(themeOption);
  const newId = themeId(naming ?? "");
  // Why Create is off: it extends the theme shown, and its id is made of the name's a–z and 0–9.
  const why = !shown
    ? "The theme shown has not come from the service yet."
    : naming?.trim() && !newId
      ? "A theme's name needs a letter from a to z or a digit."
      : null;
  const create = () => {
    if (!shown || !newId || !naming) return;
    // A theme that can't be used is shown as its built-in: the new one extends that.
    const extends_ = shown.fallback ? `one-${shown.appearance}` : shown.id;
    openTheme(newId, { name: naming.trim(), extends_ });
    setNaming(null);
  };
  return (
    <>
      <Select
        aria-labelledby={`${id}-label`}
        value={value}
        options={withMissing(themeOptions(themes), value, themes)}
        onChange={pick("theme")}
      />
      {value === "system" && (
        <div className="theme-system">
          {(["dark", "light"] as const).map((slot) => (
            <Fragment key={slot}>
              <span id={`${id}-${slot}`}>{slot === "dark" ? "Dark theme" : "Light theme"}</span>
              <Select
                aria-labelledby={`${id}-${slot}`}
                value={appearance[`${slot}_theme`]}
                options={withMissing(side(slot), appearance[`${slot}_theme`], themes)}
                onChange={pick(`${slot}_theme`)}
              />
            </Fragment>
          ))}
        </div>
      )}
      {shown && <ThemeNotes theme={shown} folder={problems} />}
      {!remote && (
        <div className="theme-actions">
          <button type="button" className="secondary" onClick={() => setNaming("")}>
            New theme…
          </button>
          {shown && yours && (
            <button type="button" className="secondary" onClick={() => openTheme(shown.id)}>
              Edit theme
            </button>
          )}
          <button type="button" className="secondary" onClick={openThemesFolder}>
            Open themes folder
          </button>
        </div>
      )}
      {naming !== null && !remote && (
        <form
          className="theme-new"
          onSubmit={(e) => {
            e.preventDefault();
            create();
          }}
        >
          <input
            aria-label="New theme's name"
            placeholder="Theme name"
            value={naming}
            maxLength={64}
            onChange={(e) => setNaming(e.target.value)}
          />
          <button
            type="submit"
            className="primary"
            disabled={!newId || !shown}
            aria-describedby={why ? `${id}-why` : undefined}
          >
            Create
          </button>
          <button type="button" className="secondary" onClick={() => setNaming(null)}>
            Cancel
          </button>
          {why && (
            <p className="field-help" id={`${id}-why`}>
              {why}
            </p>
          )}
        </form>
      )}
    </>
  );
}

/** A contrast warning's ratio: none for a translucent colour, which cannot be judged. */
const ratioText = (ratio: number | null) => (ratio === null ? "translucent" : `${ratio}:1`);

/** The shown theme's problems (and the folder's), hints and contrast warnings, as text. */
function ThemeNotes({ theme, folder }: { theme: ResolvedTheme; folder: string[] }) {
  const { warnings } = theme;
  const n = warnings.length;
  return (
    <>
      {[...theme.problems, ...folder].map((p) => (
        <p className="field-error" key={p}>
          {p}
        </p>
      ))}
      {theme.hints.map((h) => (
        <p className="field-help" key={h}>
          {h}
        </p>
      ))}
      {n > 0 && (
        <details className="theme-warnings">
          <summary>{n === 1 ? "1 contrast warning" : `${n} contrast warnings`}</summary>
          <ul>
            {warnings.map((w) => (
              <li key={`${w.text} ${w.background}`}>
                {w.text} on {w.background}: {ratioText(w.ratio)}, needs {w.needs}:1
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}

function DiffColors({ id }: { id: string }) {
  const value = useHive((s) => s.settings.appearance.diff_colors);
  return (
    <Segments
      aria-labelledby={`${id}-label`}
      value={value}
      options={DIFF_COLORS}
      onChange={(v) =>
        saveSettings((s) => {
          s.appearance.diff_colors = v;
        })
      }
    />
  );
}

function Fields({ fields }: { fields: Field[] }) {
  return fields.map((f) => {
    const id = `setting-${f.label.toLowerCase().replaceAll(/[^a-z]+/g, "-")}`;
    return (
      <div className="field setting" key={f.label}>
        {f.check ? (
          f.control(id, f.label)
        ) : (
          <label id={`${id}-label`} htmlFor={id}>
            {f.label}
          </label>
        )}
        {f.key && <code className="setting-key">{f.key}</code>}
        {f.help && (
          <p className="field-help" title={f.tip}>
            {f.help}
          </p>
        )}
        {!f.check && f.control(id, f.label)}
      </div>
    );
  });
}

/** A note under a command's row: why a chord was refused, or a conflict to settle. */
type Note = { id: string; text: string; conflict?: { chord: string; other: Command } };

/** A search as commands are searched: lowercase, without spaces and `+`. */
const squeeze = (text: string) => text.toLowerCase().replace(/[\s+]/g, "");

/** The text to search a command by: its label, id and chords, written several ways. */
function searchText(c: Command, chords: string[]): string {
  const keys = chords.flatMap((k) => [k, chordText(k)]);
  return squeeze([c.label, c.id, ...keys].join(" "));
}

/** The commands `query` finds by label, id or chord, with their effective chords. */
function foundCommands(query: string): Command[] {
  const of = effective();
  const commands = commandsOf(useHive.getState().plugins.plugins);
  return commands.filter((c) => searchText(c, of.get(c.id)?.chords ?? []).includes(squeeze(query)));
}

/** The local keys of #35 and the terminal's own: never in the keymap. */
function fixedKeys(): { label: string; keys: string }[] {
  const mac = isMac();
  return [
    { label: "Copy in the terminal", keys: mac ? "⌘C" : "Ctrl+Shift+C" },
    { label: "Paste in the terminal", keys: mac ? "⌘V" : "Ctrl+Shift+V" },
    ...(mac ? MAC_TERMINAL_KEYS : []),
    { label: "Move in the tree, lists and menus", keys: "↑ ↓" },
    { label: "Collapse or expand in the tree", keys: "← →" },
    { label: "Select or run", keys: keyText("Enter") },
    { label: "Close a dialog, a menu or a search", keys: keyText("Esc") },
    { label: "Move a focused agent in its list", keys: mac ? "⌥↑ ⌥↓" : "Alt+↑ Alt+↓" },
    { label: "Save the file in the editor", keys: keyText("Ctrl+S") },
  ];
}

/**
 * Settings → Keyboard (28.7): every command with its chords, filtered by its own search; record,
 * remove, reset one or all, conflicts and the service's problems shown; then the keys that stay
 * fixed. Every change saves the keymap's changes only (`withChords`), as every other setting.
 * `search`: shown by the settings' search, the commands it finds only.
 */
function Keyboard({ search }: { search?: string }) {
  const keymap = useHive((s) => s.settings.keymap);
  const problems = useHive((s) => s.settingsProblems).filter((p) => !ofRules(p));
  const remote = useHive(onRemote);
  const [filter, setFilter] = useState("");
  const [recording, setRecording] = useState<string | null>(null);
  const [note, setNote] = useState<Note | null>(null);
  // The plugins' commands in use too (31.2d), after the app's, none with a default.
  const plugins = useHive((s) => s.plugins.plugins);
  const commands = commandsOf(plugins);
  const on = platform();
  const of = bindings(keymap, commands, on);
  const found = conflicts(commands, of);
  const chordsOf = (c: Command) => of.get(c.id)?.chords ?? [];
  const wanted = squeeze(search ?? filter);
  const rows = commands.filter((c) => searchText(c, chordsOf(c)).includes(wanted));
  const save = (changes: [Command, string[]][]) =>
    saveSettings((s) => {
      for (const [c, chords] of changes) s.keymap = withChords(s.keymap, c, chords, on);
    });
  const add = (c: Command, chord: string) => {
    const reaches = !chord.includes("Cmd+") && (chord.includes("Ctrl+") || chord.includes("Alt+"));
    save([[c, [...chordsOf(c), chord]]]);
    setNote(
      reaches ? { id: c.id, text: `${chordText(chord)} no longer reaches the terminal` } : null,
    );
  };
  const recorded = (c: Command, event: KeyboardEvent) => {
    const chord = chordOf(event);
    if (!chord) return;
    setRecording(null);
    // An AltGr character (Windows) is never a shortcut: it is not recorded as Ctrl+Alt+key.
    if (altGr(event)) {
      setNote({ id: c.id, text: `${event.key} is a character AltGr types, not a shortcut` });
      return;
    }
    const parsed = parseChord(chord, on, c.id);
    if (parsed.error !== undefined) {
      setNote({ id: c.id, text: parsed.error.replace(JSON.stringify(chord), chordText(chord)) });
      return;
    }
    if (chordsOf(c).includes(chord)) return;
    const other = commands.find(
      (o) => o !== c && overlap(o.context, c.context) && chordsOf(o).includes(chord),
    );
    if (other) {
      // With both, the user's chord beats a default; of two of the user's, table order (D1).
      const first = commands.indexOf(c) < commands.indexOf(other);
      const runs = of.get(other.id)?.user && !first ? other : c;
      const text = `${chordText(chord)} is also the shortcut of ${other.label}; with both, ${runs.label} runs`;
      setNote({ id: c.id, text, conflict: { chord, other } });
      return;
    }
    add(c, chord);
  };
  return (
    <>
      {problems.length > 0 && (
        <section className="field settings-group keymap-problems" aria-labelledby="keymap-problems">
          <h4 id="keymap-problems">Problems in the settings file</h4>
          {problems.map((p, i) => (
            // Two equal lines (two hand-typed copies) each keep a key: the text and its copy.
            <p
              className="field-warning"
              key={`${p} ${problems.slice(0, i).filter((q) => q === p).length}`}
            >
              {p}
            </p>
          ))}
          {!remote && (
            <button type="button" className="secondary" onClick={openSettingsFile}>
              Open settings file
            </button>
          )}
        </section>
      )}
      {search === undefined && (
        <SearchField
          aria-label="Search shortcuts"
          placeholder="Search shortcuts"
          value={filter}
          onChange={setFilter}
        />
      )}
      {rows.length === 0 && <p className="field-help">No command matches.</p>}
      <ul className="keymap">
        {rows.map((c) => {
          const chords = chordsOf(c);
          const user = of.get(c.id)?.user ?? false;
          const mine = note?.id === c.id ? note : null;
          return (
            <li className="keymap-row" key={c.id}>
              <span className="keymap-label">
                {c.label}
                {user && <span className="keymap-changed" title="Changed from Hive's default" />}
              </span>
              <span className="keymap-chords">
                {chords.map((k) => (
                  <span className="keymap-chord" key={k}>
                    <kbd>{chordText(k)}</kbd>
                    <button
                      type="button"
                      className="ghost keymap-remove"
                      aria-label={`Remove ${chordText(k)} from ${c.label}`}
                      onClick={() => {
                        setNote(null);
                        save([[c, chords.filter((x) => x !== k)]]);
                      }}
                    >
                      <CloseIcon />
                    </button>
                  </span>
                ))}
                {chords.length === 0 && recording !== c.id && (
                  <span className="field-help">No shortcut</span>
                )}
                {recording === c.id ? (
                  <input
                    className="keymap-record"
                    aria-label={`New shortcut for ${c.label}`}
                    placeholder="Press the keys…"
                    readOnly
                    // biome-ignore lint/a11y/noAutofocus: the field exists to catch the next key.
                    autoFocus
                    onBlur={() => setRecording(null)}
                    onKeyDown={(event) => {
                      // Nothing else gets the key: neither the dialog (Esc) nor a shortcut.
                      event.preventDefault();
                      event.stopPropagation();
                      const { key, ctrlKey, altKey, shiftKey, metaKey } = event;
                      if (key === "Escape" && !ctrlKey && !altKey && !shiftKey && !metaKey) {
                        setRecording(null);
                        return;
                      }
                      recorded(c, event.nativeEvent);
                    }}
                  />
                ) : (
                  <button
                    type="button"
                    className="ghost keymap-add"
                    aria-label={`Add a shortcut to ${c.label}`}
                    title="Add a shortcut"
                    onClick={() => {
                      setNote(null);
                      setRecording(c.id);
                    }}
                  >
                    +
                  </button>
                )}
                {user && (
                  <button
                    type="button"
                    className="link"
                    aria-label={`Reset ${c.label}`}
                    onClick={() => {
                      setNote(null);
                      save([[c, c.defaults[on]]]);
                    }}
                  >
                    Reset
                  </button>
                )}
              </span>
              {found.get(c.id)?.map((f) => (
                <p className="field-warning keymap-note" key={`${f.chord} ${f.other.id}`}>
                  {f.runs
                    ? `${chordText(f.chord)} is also the shortcut of ${f.other.label}; this one runs`
                    : `${chordText(f.chord)} runs ${f.other.label}`}
                </p>
              ))}
              {mine && (
                <p className="field-help keymap-note" role="status">
                  {mine.text}
                  {mine.conflict && (
                    <>
                      {" "}
                      <button
                        type="button"
                        className="link"
                        onClick={() => {
                          const { chord, other } = mine.conflict as NonNullable<Note["conflict"]>;
                          setNote(null);
                          save([
                            [c, [...chords, chord]],
                            [other, chordsOf(other).filter((x) => x !== chord)],
                          ]);
                        }}
                      >
                        Take it
                      </button>{" "}
                      <button
                        type="button"
                        className="link"
                        onClick={() =>
                          add(c, (mine.conflict as NonNullable<Note["conflict"]>).chord)
                        }
                      >
                        Keep both
                      </button>
                    </>
                  )}
                </p>
              )}
            </li>
          );
        })}
      </ul>
      {search === undefined && Object.keys(entries(keymap)).length > 0 && (
        <button
          type="button"
          className="secondary keymap-reset"
          onClick={() =>
            ask({
              title: "Reset every shortcut?",
              text: "Every command gets Hive's default shortcuts back.",
              action: "Reset all",
              back: "settings",
              run: () =>
                saveSettings((s) => {
                  s.keymap = {};
                }),
            })
          }
        >
          Reset all
        </button>
      )}
      {search === undefined && (
        <section className="field settings-group" aria-labelledby="fixed-keys">
          <h4 id="fixed-keys">Fixed keys</h4>
          <table className="settings-keys">
            <tbody>
              {fixedKeys().map((row) => (
                <tr key={row.label}>
                  <td>{row.label}</td>
                  <td>
                    <kbd>{row.keys}</kbd>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}
    </>
  );
}

function About() {
  const connection = useHive((s) => s.connection);
  const diagnostics = useHive((s) => s.diagnostics);
  const unhooked = useHive((s) =>
    Object.values(s.terminals)
      .filter((t) => t.unhooked && !t.exited)
      .map((t) => t.id)
      .join(", "),
  );
  useEffect(() => void transport.getDiagnostics(), []);
  const rows: [string, string][] = [
    ["Hive app", appVersion],
    ["Hive service", connection.status === "connected" ? connection.version : "not connected"],
    ["Settings file", diagnostics?.settings_file ?? "…"],
    ["claude wrapper", diagnostics?.wrapper ?? "…"],
    ["claude it runs", diagnostics ? (diagnostics.claude ?? "not found on PATH") : "…"],
    ...(diagnostics?.git_error ? [["git", diagnostics.git_error] as [string, string]] : []),
    ["Terminals without hooks", unhooked || "none"],
  ];
  return (
    <dl className="settings-about">
      {rows.map(([name, value]) => (
        <div key={name}>
          <dt>{name}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Saves `change` made to the scripts of the project `id`. */
function saveScripts(id: string, change: (scripts: ProjectScripts) => void): void {
  saveSettings((s) => {
    const scripts = structuredClone(scriptsOf(s, id));
    change(scripts);
    s.projects[id] = { ...s.projects[id], scripts };
  });
}

/** Blank text is no script. */
const script = (text: string) => (text.trim() === "" ? null : text);

/**
 * Per-project scripts (6.8), the user's own: they live in the settings only, never in the
 * repository. The service checks them.
 */
/**
 * The Project select's options (28.18): a group per space of the host shown, the current space's
 * first, each with its projects (a group's repositories too, 14.1), so a project in two spaces
 * is in both; a project in no space last, under "No space". One flat list until the spaces
 * arrive. Grouping for display only: the spaces and their projects are the service's.
 */
export function projectChoices(
  s: Pick<HiveState, "projects" | "spaces" | "currentSpace">,
): (SelectOption | SelectGroup)[] {
  const all = Object.values(s.projects ?? {});
  const option = (p: { id: string; name: string }) => ({ value: p.id, label: p.name });
  if (!s.spaces) return all.map(option);
  const spaces = [
    ...s.spaces.filter((space) => space.id === s.currentSpace),
    ...s.spaces.filter((space) => space.id !== s.currentSpace),
  ];
  const groups = spaces.map((space) => ({
    group: space.name,
    options: all.filter((p) => inSpace(space, p)).map(option),
  }));
  const none = all.filter((p) => !spaces.some((space) => inSpace(space, p))).map(option);
  return [...groups, { group: "No space", options: none }].filter((g) => g.options.length > 0);
}

function ProjectScriptsSection() {
  const choices = projectChoices(
    useHive(
      useShallow((s) => ({
        projects: s.projects,
        spaces: s.spaces,
        currentSpace: s.currentSpace,
      })),
    ),
  );
  const projects = choices.flatMap((o) => ("group" in o ? o.options : [o]));
  // Opened for a project (the Scripts tab's link, 23.4): that one first.
  const [picked, setPicked] = useState<string | null>(() => useHive.getState().modalProject);
  const id = projects.find((p) => p.value === picked)?.value ?? projects[0]?.value;
  if (id === undefined) return <p className="field-help">Add a project to give it scripts.</p>;
  return (
    <>
      <div className="field">
        <label id="setting-project-label" htmlFor="setting-project">
          Project
        </label>
        <Select
          aria-labelledby="setting-project-label"
          value={id}
          options={choices}
          onChange={setPicked}
        />
        <p className="field-help">
          These scripts are kept in Hive's settings. Run scripts also come from the repository's{" "}
          <code>package.json</code>, <code>Taskfile.yml</code> and <code>Makefile</code> (the
          Scripts tab); one here with the same name replaces it. Setup and archive come only from
          here, and nothing runs until you click it. Hive's terminals in a worktree have{" "}
          <code>$HIVE_PORT</code> (the first of 10 ports kept for it),{" "}
          <code>$HIVE_WORKTREE_PATH</code> and <code>$HIVE_ROOT_PATH</code>. They also have that
          port as <code>$PORT</code> (unless your shell already sets one), which most dev servers
          read; Vite needs <code>server.port: Number(process.env.PORT)</code> in its config.
        </p>
      </div>
      <ScriptFields key={id} id={id} />
    </>
  );
}

type RunScript = ProjectScripts["run"][number];
type RunRow = RunScript & { key: number };
let runKeys = 0;
const keyed = (run: RunScript[]): RunRow[] => run.map((r) => ({ ...r, key: runKeys++ }));
const sameRuns = (a: RunScript[], b: RunScript[]) =>
  a.length === b.length && a.every((r, i) => r.name === b[i]?.name && r.command === b[i]?.command);

function ScriptFields({ id }: { id: string }) {
  const scripts = useHive((s) => scriptsOf(s.settings, id));
  // On native Windows the archive script runs in the terminals' shell (12.5.6a).
  const shell = useHive((s) =>
    s.appMode?.mode === "native"
      ? SHELLS.find((o) => o.value === s.settings.terminal.shell)?.label
      : undefined,
  );
  // The run scripts as shown, each row with a key of its own (9.24): renaming one keeps its
  // fields (and the focus), and an edit names its row, never a position a removal shifted.
  const [rows, setRows] = useState(() => keyed(scripts.run));
  const shown = useRef(rows);
  // A stored list other than ours, with nothing of ours on the way, is shown as it is. A refused
  // save changes nothing stored: its edit stays shown, like a refused field's text.
  useEffect(() => {
    if (useHive.getState().settingsPending || sameRuns(shown.current, scripts.run)) return;
    shown.current = keyed(scripts.run);
    setRows(shown.current);
  }, [scripts.run]);
  const edit = (change: (rows: RunRow[]) => RunRow[]) => {
    shown.current = change(shown.current);
    setRows(shown.current);
    const run = shown.current.map(({ name, command }) => ({ name, command }));
    saveScripts(id, (s) => {
      s.run = run;
    });
  };
  const editRow = (key: number, change: Partial<RunScript>) => {
    // A row just removed is not saved again for what was typed in it (37.21).
    if (!shown.current.some((r) => r.key === key)) return;
    edit((rows) => rows.map((r) => (r.key === key ? { ...r, ...change } : r)));
  };
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const add = () => {
    edit((rows) => [...rows, ...keyed([{ name: name.trim(), command }])]);
    setName("");
    setCommand("");
  };
  return (
    <>
      <div className="field">
        <label htmlFor="setting-setup">Setup script</label>
        <Typed
          id="setting-setup"
          type="multiline"
          value={scripts.setup ?? ""}
          placeholder="bun install"
          onSave={(text) =>
            saveScripts(id, (s) => {
              s.setup = script(text);
            })
          }
        />
        <p className="field-help">Typed into a new terminal in each worktree Hive creates.</p>
      </div>
      <div className="field">
        <span>Run scripts</span>
        {rows.map((run) => (
          <div className="script-run" key={run.key}>
            <Typed
              id={`setting-run-${run.key}`}
              aria-label="Name"
              value={run.name}
              onSave={(text) => editRow(run.key, { name: text.trim() })}
            />
            <Typed
              id={`setting-run-${run.key}-command`}
              aria-label={`Command of ${run.name}`}
              value={run.command}
              onSave={(text) => editRow(run.key, { command: text })}
            />
            <button
              type="button"
              className="ghost"
              title={`Remove ${run.name}`}
              onClick={() => edit((rows) => rows.filter((r) => r.key !== run.key))}
            >
              <CloseIcon />
            </button>
          </div>
        ))}
        <form
          className="script-run"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <input
            aria-label="New run script name"
            placeholder="dev"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <input
            aria-label="New run script command"
            placeholder="bun run dev --port $HIVE_PORT"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
          />
          <button type="submit" className="secondary" disabled={!name.trim() || !command.trim()}>
            Add
          </button>
        </form>
        <p className="field-help">
          Each is a "Run" item in the worktree's menu: a new terminal with the command typed in.
        </p>
      </div>
      <div className="field">
        <label htmlFor="setting-archive">Archive script</label>
        <Typed
          id="setting-archive"
          type="multiline"
          value={scripts.archive ?? ""}
          placeholder="docker compose down"
          onSave={(text) =>
            saveScripts(id, (s) => {
              s.archive = script(text);
            })
          }
        />
        <p className="field-help">
          Run by the service{" "}
          {shell === undefined ? (
            <>
              with <code>sh -c</code>
            </>
          ) : (
            `in ${shell} (the Shell setting; Command Prompt takes one line only)`
          )}{" "}
          in the worktree before removing it, for at most 60 s. If it fails, the worktree stays
          (unless the removal is forced) and its output is shown.
        </p>
      </div>
    </>
  );
}

/**
 * Whether the account whose folder is `dir` (null: the default one) has logged in (21.6): yes
 * until the service says otherwise.
 */
export const loggedIn = (logins: ClaudeLogin[] | null, dir: string | null) =>
  logins?.find((l) => l.config_dir === dir)?.logged_in ?? true;

/**
 * Asks the service whether each Claude account has logged in (21.6): once connected, whenever
 * the accounts change, and whenever the window comes back to the front (a `/login` finishes in
 * the browser).
 */
export function useClaudeLogins() {
  const connected = useHive((s) => s.connection.status === "connected");
  const accounts = useHive((s) => s.settings.claude.accounts);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `accounts` says when to ask again.
  useEffect(() => {
    if (!connected) return;
    const ask = () => void transport.listClaudeLogins();
    ask();
    window.addEventListener("focus", ask);
    return () => window.removeEventListener("focus", ask);
  }, [connected, accounts]);
}

/**
 * "Not logged in" (21.6) as a badge in its own column (22.6), for an account that never finished
 * its `/login`; an empty cell when it did, so the row's actions stay in place.
 */
export function NotLoggedIn({ dir }: { dir: string | null }) {
  const logins = useHive((s) => s.claudeLogins);
  return (
    <span className="account-status">
      {loggedIn(logins, dir) ? null : <span className="tab-badge warn">Not logged in</span>}
    </span>
  );
}

/**
 * Opens a new terminal where a new terminal would open (the files panel's worktree) running
 * `claude` as the account whose folder is `dir` (null: the default one), where the user types
 * `/login`; null while no worktree is selected. Hive never reads or writes credentials (#45).
 */
export function useLogIn(dir: string | null): (() => void) | null {
  const where = useHive((s) => panelWorktree(s)?.worktree.path ?? null);
  if (where === null) return null;
  return () => {
    close();
    showOpenFailure(openClaude(where, "", { config_dir: dir }));
  };
}

/** "Log in…" for the account whose folder is `dir` (null: the default one), `useLogIn`. */
export function LogIn({ dir, name }: { dir: string | null; name: string }) {
  const logIn = useLogIn(dir);
  return (
    <button
      type="button"
      className="secondary"
      disabled={logIn === null}
      title={
        logIn === null
          ? "Select a worktree to open the terminal in"
          : `A terminal running claude as ${name}: type /login there`
      }
      onClick={logIn ?? undefined}
    >
      Log in…
    </button>
  );
}

/**
 * A folder in a fixed-width cell (22.6): the start of the path gives way first, so its last
 * segment (`.claude-work`) stays readable; the whole path in the tooltip.
 */
function FolderCell({ path }: { path: string }) {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  const tail = { "--tail": path.length - cut } as CSSProperties;
  return (
    <span className="folder-cell" title={path} style={tail}>
      <span className="folder-head">{path.slice(0, cut)}</span>
      <span className="folder-tail">{path.slice(cut)}</span>
    </span>
  );
}

/**
 * The Claude accounts (12.2): the default one (`~/.claude`, renamed here but never removed,
 * 21.4) and the user's, each a name and a `CLAUDE_CONFIG_DIR`, renamed, removed or added here
 * and picked in each space's settings. The service checks them. One row per account in fixed
 * columns (22.6): name, folder, status, "Log in…", remove (an empty slot on the default row).
 */
function Accounts() {
  const accounts = useHive((s) => s.settings.claude.accounts);
  const defaultName = useHive((s) => s.settings.claude.default_name);
  // Asked again when the section opens: a `/login` may have finished in a Hive terminal.
  useEffect(() => void transport.listClaudeLogins(), []);
  // The 22.3 form, opened by "New account".
  const [adding, setAdding] = useState(false);
  const nameField = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (adding) nameField.current?.focus();
  }, [adding]);
  const [name, setName] = useState("");
  // An existing folder chosen (as before 22.3), else the service makes one.
  const [existing, setExisting] = useState(false);
  const [dir, setDir] = useState("");
  const listing = useFolderListing(dir);
  // The account just made (22.3), offered its log in.
  const [made, setMade] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [deleteFolder, setDeleteFolder] = useState(false);
  const fresh = accounts.find((a) => a.hive_folder && a.name === made);
  const add = () => {
    const trimmed = name.trim();
    if (existing) {
      const account = { name: trimmed, config_dir: dir.trim() };
      saveSettings((s) => {
        s.claude.accounts.push(account);
      });
    } else {
      requestSettings(() => transport.createAccount(trimmed));
      setMade(trimmed);
    }
    setName("");
    setDir("");
    setAdding(false);
  };
  const remove = (a: Account) => {
    // Only a folder Hive made may be deleted (22.3): it asks first.
    if (a.hive_folder) {
      setRemoving(a.config_dir);
      setDeleteFolder(false);
      return;
    }
    saveSettings((s) => {
      s.claude.accounts = s.claude.accounts.filter((b) => b.config_dir !== a.config_dir);
    });
  };
  return (
    <section className="field settings-group" aria-labelledby="accounts-title">
      <h4 id="accounts-title">Claude accounts</h4>
      <p
        className="field-help"
        title={
          "The first one is ~/.claude itself: it can be renamed but not removed, and an empty " +
          'name is "Default" again. An account a space uses cannot be removed; removing one ' +
          "leaves a folder you chose on disk, and one Hive made may be deleted with it. Hive " +
          "never reads or writes credentials."
        }
      >
        Each account is a <code>CLAUDE_CONFIG_DIR</code> with its own login, settings and sessions;
        each space picks one.
      </p>
      <div className="accounts">
        <div className="account-row">
          <Typed
            id="setting-account-default"
            aria-label="Name of the default account"
            // An empty field is the default name (22.4): the service settles "" to "Default".
            placeholder={DEFAULT_ACCOUNT}
            value={defaultName === DEFAULT_ACCOUNT ? "" : defaultName}
            onSave={(text) => {
              if ((text.trim() || DEFAULT_ACCOUNT) === defaultName) return;
              saveSettings((s) => {
                s.claude.default_name = text.trim();
              });
            }}
          />
          <FolderCell path="~/.claude" />
          <NotLoggedIn dir={null} />
          <LogIn dir={null} name={defaultName} />
          {/* The default account cannot be removed: its slot stays empty. */}
          <span />
        </div>
        {accounts.map((a) => (
          <Fragment key={a.config_dir}>
            <div className="account-row">
              <Typed
                id={`setting-account-${a.config_dir}`}
                aria-label={`Name of ${a.config_dir}`}
                value={a.name}
                onSave={(text) =>
                  saveSettings((s) => {
                    const renamed = s.claude.accounts.find((b) => b.config_dir === a.config_dir);
                    if (renamed) renamed.name = text.trim();
                  })
                }
              />
              <FolderCell path={a.config_dir} />
              <NotLoggedIn dir={a.config_dir} />
              <LogIn dir={a.config_dir} name={a.name} />
              <button
                type="button"
                className="ghost"
                title={`Remove ${a.name}`}
                onClick={() => remove(a)}
              >
                <CloseIcon />
              </button>
            </div>
            <AccountInstructionsNote account={a} />
            {removing === a.config_dir && (
              <fieldset className="new-account account-wide" aria-label={`Remove ${a.name}`}>
                <p className="field-help">
                  Hive made its folder, <code>{a.config_dir}</code>: deleting it loses the account's
                  sessions, settings and skills. Run <code>/logout</code> in its terminal first:
                  Claude Code keeps its credentials outside the folder (on macOS, in the Keychain),
                  and Hive never touches them.
                </p>
                <label className="checkbox">
                  <input
                    type="checkbox"
                    checked={deleteFolder}
                    onChange={(e) => setDeleteFolder(e.target.checked)}
                  />
                  Also delete its folder
                </label>
                <div className="script-run">
                  <button type="button" className="secondary" onClick={() => setRemoving(null)}>
                    Cancel
                  </button>
                  <button
                    type="button"
                    className="primary"
                    onClick={() => {
                      setRemoving(null);
                      requestSettings(() => transport.removeAccount(a.config_dir, deleteFolder));
                    }}
                  >
                    Remove
                  </button>
                </div>
              </fieldset>
            )}
          </Fragment>
        ))}
      </div>
      {fresh && (
        // Its row above has the "Log in…" (22.6).
        <p className="field-help" role="status">
          {fresh.name} is made: log in to it.
        </p>
      )}
      {adding ? (
        <form
          className="new-account"
          aria-label="New account"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <input
            aria-label="New account name"
            placeholder="Name, e.g. Work"
            value={name}
            ref={nameField}
            onChange={(e) => setName(e.target.value)}
          />
          <label className="checkbox">
            <input
              type="checkbox"
              checked={existing}
              onChange={(e) => setExisting(e.target.checked)}
            />
            Use an existing folder
          </label>
          {existing ? (
            <>
              {/* Starts at the home folder; account folders are often hidden ones (22.2). */}
              <FolderField
                id="new-account-folder"
                aria-label="New account folder"
                value={dir}
                onChange={setDir}
                placeholder={homeText("/home/you/.claude-work")}
                hidden
                home
              />
              {listing?.path === dir && listing.claude && (
                <p className="field-help" role="status">
                  A Claude config folder: it has a <code>.claude.json</code> or{" "}
                  <code>settings.json</code>.
                </p>
              )}
            </>
          ) : (
            <p className="field-help">
              Hive makes its folder, in <code>accounts</code> in Hive's folder (<code>~/.hive</code>
              ).
            </p>
          )}
          <div className="form-buttons">
            <button
              type="button"
              className="secondary"
              onClick={() => {
                setAdding(false);
                setName("");
                setDir("");
              }}
            >
              Cancel
            </button>
            <button
              type="submit"
              className="primary"
              disabled={!name.trim() || (existing && !dir.trim())}
            >
              Add
            </button>
          </div>
        </form>
      ) : (
        <div>
          <button type="button" className="secondary" onClick={() => setAdding(true)}>
            New account
          </button>
        </div>
      )}
    </section>
  );
}

/**
 * The GitHub accounts (24.13): those logged in to `gh` in its own config (`~/.config/gh`, never
 * removed) and in each gh config folder added here, one row per folder in the Claude accounts'
 * columns (22.6): its logins, the folder, why none is listed, remove (an empty slot on gh's
 * own). Each space picks one of them in its settings; the service refuses to remove a folder a
 * space's account is in.
 */
function GhAccountsPart() {
  const folders = useGhAccounts();
  const [adding, setAdding] = useState(false);
  const [dir, setDir] = useState("");
  const add = () => {
    const folder = dir.trim();
    saveSettings((s) => {
      s.gh.config_dirs.push(folder);
    });
    setDir("");
    setAdding(false);
  };
  const remove = (folder: string) =>
    saveSettings((s) => {
      s.gh.config_dirs = s.gh.config_dirs.filter((d) => d !== folder);
    });
  return (
    <section className="field settings-group" aria-labelledby="gh-accounts-title">
      <h4 id="gh-accounts-title">GitHub accounts</h4>
      <p
        className="field-help"
        title={
          "The first one is gh's own config. A space whose account is in another folder gets " +
          "it as GH_CONFIG_DIR; a folder a space's account is in cannot be removed. Run " +
          "gh auth login with GH_CONFIG_DIR set to add an account to a folder. Hive never " +
          "reads a token into the app."
        }
      >
        Each gh config folder is a <code>GH_CONFIG_DIR</code> with its own logins; each space picks
        an account.
      </p>
      <div className="accounts">
        {folders.map(({ dir, listed }) => {
          const logins = (listed?.accounts ?? []).map(accountName).join(", ");
          return (
            <div className="account-row" key={dir ?? ""}>
              <span className="gh-logins" title={logins}>
                {listed ? logins || "No account" : "…"}
              </span>
              <FolderCell path={dir ?? "~/.config/gh"} />
              <span className="account-status">
                {listed?.problem && (
                  <span className="tab-badge warn" title={listed.problem}>
                    {listed.accounts.length ? "Incomplete" : "Not logged in"}
                  </span>
                )}
              </span>
              <span />
              {dir === null ? (
                // gh's own config cannot be removed: its slot stays empty.
                <span />
              ) : (
                <button
                  type="button"
                  className="ghost"
                  title={`Remove ${dir}`}
                  onClick={() => remove(dir)}
                >
                  <CloseIcon />
                </button>
              )}
            </div>
          );
        })}
      </div>
      {adding ? (
        <form
          className="new-account"
          aria-label="Add a gh config folder"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          {/* Starts at the home folder; gh config folders are often hidden ones (22.2). */}
          <FolderField
            id="new-gh-folder"
            aria-label="New gh config folder"
            value={dir}
            onChange={setDir}
            placeholder={homeText("/home/you/.config/gh-work")}
            hidden
            home
          />
          <div className="form-buttons">
            <button
              type="button"
              className="secondary"
              onClick={() => {
                setAdding(false);
                setDir("");
              }}
            >
              Cancel
            </button>
            <button type="submit" className="primary" disabled={!dir.trim()}>
              Add
            </button>
          </div>
        </form>
      ) : (
        <div>
          <button type="button" className="secondary" onClick={() => setAdding(true)}>
            Add a gh config folder
          </button>
        </div>
      )}
    </section>
  );
}

/**
 * Under an account's row (33.22): why it does not read `~/.claude/CLAUDE.md`, as the service
 * found its `CLAUDE.md`, with a button that adds the import when Hive may (no file, or one
 * without it); nothing when it reads it.
 */
function AccountInstructionsNote({ account }: { account: Account }) {
  const found = useHive((s) =>
    s.shared?.instructions.find((i) => i.config_dir === account.config_dir),
  );
  if (!found || found.state === "imported") return null;
  const addable = found.state === "missing" || found.state === "without";
  return (
    <div className="account-wide account-note">
      <p className="field-help">{INSTRUCTIONS_WHY[found.state]}</p>
      {addable && (
        <button
          type="button"
          className="secondary"
          aria-label={`Add import to ${account.name}`}
          title="Adds @~/.claude/CLAUDE.md at the top of its CLAUDE.md, made when missing"
          onClick={() => void transport.importInstructions(account.config_dir)}
        >
          Add import
        </button>
      )}
      {found.error && <p className="field-error">{found.error}</p>}
    </div>
  );
}

/** Why an account does not read `~/.claude/CLAUDE.md` (33.22), by its `CLAUDE.md`'s state. */
const INSTRUCTIONS_WHY: Record<AccountInstructions["state"], string> = {
  imported: "",
  missing: "Does not read ~/.claude/CLAUDE.md: it has no CLAUDE.md.",
  without: "Does not read ~/.claude/CLAUDE.md: its CLAUDE.md does not import it.",
  link: "Its CLAUDE.md is a link: add @~/.claude/CLAUDE.md to the file it leads to.",
  unreadable: "Does not read ~/.claude/CLAUDE.md:",
};

/**
 * The folder every account shares (21.9), a titled group (22.6): its path, a button that opens
 * it in the file manager, what the service found in it on one line, and `fields`, the group's
 * settings (33.22). Asked when the section opens and whenever the accounts or the instructions'
 * switch change (the service may have made an account's `CLAUDE.md`, 33.22).
 */
function SharedPlugin({ fields }: { fields: Field[] }) {
  const shared = useHive((s) => s.shared);
  const remote = useHive(onRemote);
  const accounts = useHive((s) => s.settings.claude.accounts);
  const on = useHive((s) => s.settings.claude.share_instructions);
  // biome-ignore lint/correctness/useExhaustiveDependencies: they say when to ask again.
  useEffect(() => void transport.getShared(), [accounts, on]);
  const named = (names: string[]) => names.map((n) => `/${shared?.plugin}:${n}`);
  const held = shared
    ? (
        [
          ["Skills", named(shared.skills)],
          ["Commands", named(shared.commands)],
          ["Agents", shared.agents.map((n) => `${shared.plugin}:${n}`)],
          ["MCP servers", shared.mcp_servers],
        ] as const
      ).filter(([, names]) => names.length)
    : [];
  return (
    <section className="field settings-group" aria-labelledby="shared-title">
      <h4 id="shared-title">Shared</h4>
      <p
        className="field-help"
        title={
          "Skills (skills/<name>/SKILL.md), agents (agents/), commands (commands/) and MCP " +
          "servers (.mcp.json) in this folder reach every account's claude in Hive's terminals, " +
          "as a plugin. Credentials are never shared: each account logs in on its own."
        }
      >
        Skills, agents, commands and MCP servers here reach every account, as a plugin.
      </p>
      <div className="shared-row">
        {shared ? <FolderCell path={shared.folder} /> : <span className="folder-cell">…</span>}
        {!remote && (
          <button type="button" className="secondary" onClick={openSharedFolder}>
            Open folder
          </button>
        )}
      </div>
      {shared?.error && <p className="field-error">{shared.error}</p>}
      {shared && (
        <p className="field-help shared-held">
          {held.length
            ? held.map(([label, names]) => `${label}: ${names.join(", ")}`).join(" · ")
            : "Skills, commands, agents and MCP servers: none"}
        </p>
      )}
      <Fields fields={fields} />
    </section>
  );
}

/**
 * A hint while the OS keeps Hive from notifying (17.19: macOS's settings say "denied"), with a
 * link to them. Asked when the section opens and whenever the window comes back to the front,
 * as from System Settings.
 */
function NotificationsOff() {
  const denied = useHive((s) => s.notificationPermission === "denied");
  useEffect(() => {
    const check = () => void transport.checkNotifications();
    check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, []);
  if (!denied) return null;
  return (
    <p className="field-help notifications-off" role="note">
      Notifications from Hive are turned off in System Settings: alerts show only in the inbox.{" "}
      <button
        type="button"
        className="link"
        onClick={() => void transport.openNotificationSettings()}
      >
        Open System Settings
      </button>
    </p>
  );
}

/**
 * What programs in Hive's terminals get from macOS through Hive (25.5), such as Claude Code's
 * Computer Use. Read by the app (never prompting) when the section opens and whenever the window
 * comes back to the front, as from System Settings; nothing shows until the app has an answer,
 * and none comes where it cannot read them.
 */
function TerminalPermissions() {
  const { screenRecording, accessibility } = useHive((s) => s.terminalPermissions);
  useEffect(() => {
    const check = () => void transport.checkTerminalPermissions();
    check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, []);
  if (screenRecording === "unknown" && accessibility === "unknown") return null;
  const rows = [
    ["Screen Recording", screenRecording, "screen_recording"],
    ["Accessibility", accessibility, "accessibility"],
  ] as const;
  return (
    <section className="field settings-group" aria-labelledby="terminal-permissions-title">
      <h4 id="terminal-permissions-title">macOS permissions</h4>
      <p className="field-help">
        Programs you run in Hive's terminals, such as Claude Code's Computer Use, get these through
        Hive. After granting Screen Recording, restart Hive, which closes its terminals.
      </p>
      {rows.map(([label, permission, pane]) => (
        <div className="terminal-permission" key={pane}>
          <span>{label}</span>
          <span className="terminal-permission-state">
            {permission === "granted" ? "Granted" : "Not granted"}
          </span>
          <button
            type="button"
            className="link"
            aria-label={`Open System Settings for ${label}`}
            onClick={() => void transport.openPrivacySettings(pane)}
          >
            Open System Settings
          </button>
        </div>
      ))}
    </section>
  );
}

/**
 * Settings → Code intelligence (30.2a): the language servers this Mac's service finds, each
 * language on or off and its diagnostics shown or not (30.4b), and the projects allowed to run
 * them (Q4). Hive never installs a server.
 */
function CodeServersPart() {
  const servers = useHive((s) => s.codeServers);
  const off = useHive(useShallow((s) => s.settings.code.off));
  const quiet = useHive(useShallow((s) => s.settings.code.diagnostics_off));
  // Asked again when the section opens: a server may have been installed meanwhile.
  useEffect(() => void transport.listCodeServers(), []);
  const flip = (list: string[], language: string) =>
    list.includes(language) ? list.filter((l) => l !== language) : [...list, language];
  const toggle = (language: string) =>
    saveSettings((s) => {
      s.code.off = flip(s.code.off, language);
    });
  const toggleDiagnostics = (language: string) =>
    saveSettings((s) => {
      s.code.diagnostics_off = flip(s.code.diagnostics_off, language);
    });
  return (
    <section className="field settings-group" aria-labelledby="code-servers-title">
      <h4 id="code-servers-title">Language servers</h4>
      <p className="field-help">
        Found on your login <code>PATH</code> or in each project; Hive never installs one. Without a
        server, the editor shows text matches.
      </p>
      {servers === null ? (
        <p className="field-help">Looking for servers…</p>
      ) : (
        <div className="code-servers">
          {servers.map((server, i) => (
            <div className="code-server" key={`${server.language}\n${server.program}`}>
              {/* One checkbox per language, on its first server's row. */}
              {servers.findIndex((s) => s.language === server.language) === i ? (
                <>
                  <label className="checkbox">
                    <input
                      type="checkbox"
                      checked={!off.includes(server.language)}
                      onChange={() => toggle(server.language)}
                    />
                    {server.name}
                  </label>
                  <label className="checkbox">
                    <input
                      type="checkbox"
                      aria-label={`${server.name} diagnostics`}
                      checked={!quiet.includes(server.language)}
                      onChange={() => toggleDiagnostics(server.language)}
                    />
                    Diagnostics
                  </label>
                </>
              ) : (
                <>
                  <span />
                  <span />
                </>
              )}
              <span className="code-server-where">
                <code>{server.program}</code> {server.path ?? server.note ?? "not found"}
                {server.path && server.note ? ` (${server.note})` : ""}
              </span>
              <span className="code-server-version">{server.version ?? ""}</span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

/** The projects asked about code intelligence (30.2a, Q4): each allowed or not, revocable. */
function CodeProjectsPart() {
  const answered = useHive(
    useShallow((s) =>
      Object.entries(s.settings.projects)
        .filter(([, p]) => typeof p.code === "boolean")
        .map(([id, p]) => `${p.code ? "1" : "0"}${id}`),
    ),
  );
  const names = useHive((s) => s.projects);
  const set = (id: string, allowed: boolean) =>
    saveSettings((s) => {
      s.projects[id] = { ...s.projects[id], scripts: scriptsOf(s, id), code: allowed };
    });
  return (
    <section className="field settings-group" aria-labelledby="code-projects-title">
      <h4 id="code-projects-title">Projects</h4>
      <p className="field-help">
        A language server runs the project's build tools, so each project is asked once.
      </p>
      {answered.length === 0 ? (
        <p className="field-help">No project asked yet.</p>
      ) : (
        answered.map((entry) => {
          const id = entry.slice(1);
          const allowed = entry[0] === "1";
          const name = names?.[id]?.name ?? id;
          return (
            <div className="code-project" key={id}>
              <span className="code-project-name" title={id}>
                {name}
              </span>
              <span className="code-project-state">{allowed ? "Allowed" : "Not allowed"}</span>
              <button
                type="button"
                className="secondary"
                aria-label={`${allowed ? "Revoke" : "Allow"} ${name}`}
                onClick={() => set(id, !allowed)}
              >
                {allowed ? "Revoke" : "Allow"}
              </button>
            </div>
          );
        })
      )}
    </section>
  );
}

/**
 * Settings → Appearance → Layout (31.2e): the layout changes in effect, each with who made it
 * (a plugin, or the settings file's own `layout`, which comes last), and the problems of the
 * file's. The service merges them (the `layout` message); a change is made in the file or by
 * a plugin.
 */
function LayoutPart() {
  const layout = useHive((s) => s.layout);
  const plugins = useHive((s) => s.plugins.plugins);
  const remote = useHive(onRemote);
  // A plugin always shows with its id, so none can pass for the settings file by its name.
  const by = (id: string) => {
    if (id === "") return "Settings file";
    const plugin = plugins.find((p) => p.id === id);
    return plugin ? pluginLabel(plugin) : id;
  };
  const { changes, problems } = layout;
  return (
    <section className="field settings-group" aria-labelledby="layout-title">
      <h4 id="layout-title">Layout</h4>
      <p className="field-help">
        Plugins and <code>layout</code> in the settings file hide or move parts of the window; the
        file's changes come last. A hand edit of the file applies when the service restarts, and
        changing a setting here saves Hive's own copy over it.
      </p>
      {problems.map((p, i) => (
        // Two equal lines (two hand-typed copies) each keep a key.
        <p
          className="field-warning"
          key={`${p} ${problems.slice(0, i).filter((q) => q === p).length}`}
        >
          {p}
        </p>
      ))}
      {changes.length === 0 ? (
        <p className="field-help">No changes: every part is in its place.</p>
      ) : (
        <ul className="layout-changes" aria-label="Layout changes">
          {changes.map((c) => (
            <li key={c.id} className="layout-row">
              <span className="layout-element">{elementName(c.id)}</span>
              <span className="layout-change">{changeText(c, layout)}</span>
              <span className="layout-by">{by(c.by)}</span>
            </li>
          ))}
        </ul>
      )}
      {!remote && (
        <button type="button" className="secondary" onClick={openSettingsFile}>
          Open settings file
        </button>
      )}
    </section>
  );
}

function Content({ section, query }: { section: Section; query: string }) {
  const modes = useHive((s) => s.appMode?.wsl === true);
  const windows = useHive((s) => s.appMode?.mode === "native");
  const mac = isMac();
  const linking = useHive((s) => s.appMode === null);
  const fields = FIELDS.filter(
    (f) =>
      (modes || !f.modes) && (windows || !f.windows) && (mac || !f.mac) && (linking || !f.hosts),
  );
  if (query) {
    const found = fields.filter((f) => f.label.toLowerCase().includes(query.toLowerCase()));
    // The Keyboard section by its name (every command), or the commands the query finds.
    const keys = "keyboard shortcuts".includes(query.toLowerCase());
    const commands = keys || foundCommands(query).length > 0;
    if (found.length === 0 && !commands) {
      return <p className="field-help">No setting matches.</p>;
    }
    return (
      <>
        <Fields fields={found} />
        {commands && <Keyboard search={keys ? "" : query} />}
      </>
    );
  }
  if (section === "Keyboard") return <Keyboard />;
  if (section === "About") return <About />;
  if (section === "Projects") return <ProjectScriptsSection />;
  if (section === "Sharing") return <SharingSettings />;
  if (section === "Plugins") return <PluginsSettings />;
  if (section === "Code intelligence") {
    return (
      <>
        <CodeServersPart />
        <CodeProjectsPart />
        <section className="field settings-group" aria-labelledby="code-limits-title">
          <h4 id="code-limits-title">Limits</h4>
          <Fields fields={fields.filter((f) => f.section === section)} />
        </section>
      </>
    );
  }
  const ofSection = fields.filter((f) => f.section === section);
  const shown = <Fields fields={ofSection.filter((f) => !f.shared)} />;
  if (section === "Hosts") {
    return (
      <>
        <HostsSettings />
        {shown}
      </>
    );
  }
  if (section === "Accounts") {
    return (
      <>
        <Accounts />
        <GhAccountsPart />
        <section className="field settings-group" aria-labelledby="sessions-title">
          <h4 id="sessions-title">Sessions</h4>
          {shown}
        </section>
        <SharedPlugin fields={ofSection.filter((f) => f.shared)} />
      </>
    );
  }
  if (section === "Terminal" && mac) {
    return (
      <>
        {shown}
        <TerminalPermissions />
      </>
    );
  }
  if (section === "Appearance") {
    return (
      <>
        {shown}
        <LayoutPart />
      </>
    );
  }
  if (section !== "Notifications") return shown;
  return (
    <>
      <NotificationsOff />
      {shown}
    </>
  );
}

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
        <Content section={section} query={searched} />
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
