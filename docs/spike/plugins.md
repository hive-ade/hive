# Spike 30.7: Plugins

Design task 30.7 (`TODO.md`, D34.2, D34.3, D34.4: no production code before the human approves). Written 2026-11-30 against `main` at `a76f16e8`, on the Apple Silicon host (macOS 26). Read: #6 (changed by 28.15), #14 (no network, the service's life), #35 (shortcuts), #37 (logic in Rust), #43 (untrusted output, sanitised Markdown), #47 (the settings file), #53 (no browser behaviour), the "Hive only observes" concept; the approved designs `docs/spike/code-intelligence.md` (28.15), `docs/spike/themes.md` (28.16), `docs/spike/keymap.md` (28.7), `docs/spike/ssh.md` §8 and 26.19's caps (`src-tauri/src/limits.rs`), `docs/spike/multiplayer.md` (a teammate as untrusted as a remote); `docs/architecture.md` → Pieces, Settings, Remote hosts, The shared plugin (21.9); the code named in section 3. Zed's extension docs (`zed.dev/docs/extensions`: developing, capabilities) and VS Code's (`code.visualstudio.com/api`: contribution points, activation events) were read on 2026-11-30. All experiments ran in a scratch folder outside the repository (section 9) and were deleted; nothing in the repository changed but this file.

"Plugin" here is a **Hive plugin**. It is unrelated to the Claude Code plugin Hive already ships for skills shared between accounts (21.9, `hive-shared`), which keeps its name.

## 1. Recommendation in one paragraph

A plugin is a **folder in `~/.hive/plugins/<id>/`** with a manifest, `hive-plugin.json`, that declares what it adds. Most of what the human asked for is **data, with no code**: a language's highlighting (a declarative grammar, run in a Web Worker the UI can kill), themes (28.16's theme files, unchanged), a language server to start (28.15's rules, unchanged), commands for the palette, and **layout changes** (hide or move an element from a fixed list of ids, D34.2). Data is validated by the service like `settings.json` and the theme files, so it needs no permission. **Logic** (a new feature, an integration with an outside tool or service) is a **WebAssembly component** run by a new binary, **`hive-plugins`**, which the service starts as a child process (as it starts `hive sheets`, 23.7), one process per active plugin, with `wasmtime` inside: a plugin that hangs is stopped by a deadline on every call, one that grows is stopped by a memory limit, and one that crashes, or crashes the runtime itself, takes only its own process with it, never a terminal. A plugin's code **never runs in the webview**: its panels, tabs and status bar items are **view trees** (lists, rows, text, sanitised Markdown, buttons) that Hive renders with its own components, through the same caps 26.19 puts on a remote. A plugin reaches the world only through **host calls gated by permissions** it declares and the user grants by name at install: read a worktree's files, `https` to named hosts, run named programs, read the agents' states, show notifications; each shown and revocable in Settings → Plugins. No plugin can type into a terminal or talk to an agent (Hive only observes). Install is **from a folder or a Git URL**, updates are manual and ask again for any new permission, and there is **no catalogue** at 1.0 (a Hive server would go against #14). The API is versioned as **`hive:plugin@1.0.0`** (a WIT package) plus manifest schema 1; a plugin built for 1.x runs on any later 1.y. Plugins are this Mac's, like themes: never uploaded to a remote. Cost: 79 of Stage 31's 89 reserved points, with two example plugins (section 12).

## 2. What Zed and VS Code do

| | Zed extensions | VS Code extensions | Taken for Hive |
|---|---|---|---|
| Manifest | `extension.toml`: `id`, `name`, `version`, `schema_version`, `authors`, `description`, `repository`; sections for `grammars`, `language_servers`, `context_servers`, `slash_commands`… | `package.json`: `engines.vscode` (a semver range), `activationEvents`, `contributes` (commands, menus, keybindings, languages, grammars, themes, views, configuration…), `main` | A JSON manifest (as Hive's other files) with Zed's flat identity and VS Code's `contributes` idea, as top-level arrays |
| Code | Rust compiled to `wasm32-wasip2` (a WebAssembly component), `zed_extension_api` crate implementing an `Extension` trait; run by `wasmtime` inside Zed's process. "Most extensions work without Rust code": themes, grammars, snippets are data | JavaScript in the **extension host**, a separate Node process with Node's full access (files, network, processes); no sandbox beyond Workspace Trust's restricted mode | Zed's: a WebAssembly component, Rust as the documented language. VS Code's: a separate process, so a crash is isolated. Not VS Code's: full access |
| Grammars | tree-sitter grammars, compiled to WebAssembly, plus `highlights.scm` queries | TextMate grammars (JSON/plist, Oniguruma regexes) | Neither fits Hive's Lezer editor (28.15 Q1): a declarative grammar of its own (section 5.1) |
| UI | No panels or UI API: extensions add languages, servers, slash commands, themes, icon themes, snippets, debuggers, MCP servers | Views (tree views fed by the extension), **webviews** (an iframe with the extension's HTML/JS, `postMessage` only), status bar items, menus | VS Code's tree-view idea (Hive renders, the plugin feeds data); not its webviews (section 4.4) |
| Permissions | `granted_extension_capabilities` in settings: `process:exec` (`command`, `args`), `download_file` (`host`, `path`), `npm:install` (`package`); the documented example grants each with `*`, and the user narrows or empties the list (then "many extensions" stop working) | None (Workspace Trust only limits some features in untrusted folders) | Zed's shape (kind + target), but **nothing granted by default**: asked by name at install (TODO 30.7) |
| Activation | Loaded when needed by a language or a command | `activationEvents` (`onCommand`, `onLanguage`, `onView`, `workspaceContains`, `onStartupFinished`, `*`…); since 1.74 a contributed command or view activates implicitly | Implicit only: a command run, a view shown, a subscribed event (section 4.3) |
| Distribution | A registry repository (`zed-industries/extensions`) that builds each extension from its source; updates automatic | Marketplace, automatic updates, signed packages | Folder or Git URL, manual updates, no catalogue (section 7) |
| Versioning | `schema_version` of the manifest, the `zed_extension_api` crate's version (the extension must pick one its Zed supports) | `engines.vscode` semver range; the API never breaks (proposed APIs aside) | Both: `api` in the manifest and the WIT package's version (section 8) |

## 3. What Hive has to build on

- **Highlighting** is CodeMirror's Lezer grammars in the frontend (#31, 28.15 Q1 approved); 30.1 adds Hive's own stream modes (Prisma, GraphQL, `Makefile`…). Language servers are run by the service, only for a trusted project, from `PATH` or the project, never installed (28.15 §6, Q4).
- **Themes** are files in `~/.hive/themes/`, validated by the service (`hive::theme`, 30.5b), sent to the app as a map of CSS variables; a bad value falls back per key (28.16 §5).
- **Commands** are the UI's `COMMANDS` table (`src/shortcuts.ts`, moving to `src/keymap.ts` in 28.7b); the keymap's service-side check lists an unknown command id as a problem (28.7 §3.3).
- **Child processes with limits**: `hive sheets` (`crates/hive/src/workbook.rs`) parses a workbook in a child with a memory limit (Linux `RLIMIT_AS`; macOS its footprint, watched through `libproc`) and a time limit, and the service survives whatever the child does. Language servers get the same watch (28.15 §6.3).
- **Untrusted peers**: a remote link's frames meet `src-tauri/src/limits.rs` (rates, list sizes, clipped text, no paths opened, `https` URLs only through `open_url`), 26.19.
- **The UI's places**: title bar (`TitleBar.tsx`: brand, presence, update button, pending bell), status bar (`StatusBar.tsx`: connection or hosts, folder warning, joined-as, account, usage, version), the right panel's views (`PanelView`: files, changes, comments, sessions, pulls, actions, scripts, with a rail of icons), the tab bar (terminal, chat, file tabs), the palette.
- **Shipping**: the app bundles `hive` (and on macOS `hive-linux-<cpu>`, uploaded to remote hosts, 26.13) as resources (`tauri.release*.conf.json`).

## 4. How a plugin runs

### 4.1 Two kinds of contribution

| Kind | Examples | Who reads it | Code? |
|---|---|---|---|
| **Data** | grammars, themes, language servers, commands that only open a view, layout changes, the plugin's settings | the service validates; the app renders | none |
| **Logic** | a command that does something, a panel's or status item's content, reacting to an event, an integration | the plugin's WebAssembly, in `hive-plugins` | `plugin.wasm` |

A plugin may be data only (a language, a theme pack, a layout tweak), and then never starts a process.

### 4.2 Where the code runs: `hive-plugins`, a child of the service

- **A new binary**, `crates/hive-plugins` (`hive-plugins host <id>`), shipped beside `hive` in the app bundle and **not** in `hive-linux-*`: `wasmtime` makes it large (section 9.1), and keeping it out of `hive` keeps the remote upload, `hive`'s build, its coverage and its mutants as they are.
- **One process per active plugin**, started by the service with separate arguments, its stdin/stdout the frames of section 4.5, stderr into a 64 KiB ring for "Show log" (never `daemon.log` at the default level), at a lower priority (nice 10, as language servers), in its own process group, killed with the service.
- **Why a process and not `wasmtime` in the service**: the service is built with `panic = "abort"`, so any panic or abort (a bug in Hive's host glue, a `wasmtime` bug, an allocation failure the limiter missed) would end every terminal (CLAUDE.md: "a panic in the service kills every terminal"). A process costs about 8 MB of memory and a few milliseconds to start (9.2); it also gives an OS-level memory cap on Linux (`RLIMIT_AS`) and a footprint watch on macOS, as `hive sheets` has.
- **Inside**, one `wasmtime` `Engine` with epoch interruption, one `Store` with a `StoreLimits` memory cap, the component instantiated against the host functions its granted permissions allow (a function not granted is linked to one that returns `denied`, so the plugin can still start and degrade).
- **What the process may do itself**: nothing beyond the host calls. A Rust component built for `wasm32-wasip2` imports WASI's interfaces (its standard library does), so `wasmtime-wasi` is linked, but with an **empty context**: no preopened folders, sockets refused (`allow_tcp(false)`, `allow_udp(false)`, no name lookup), no environment variables or arguments, no stdin, stdout and stderr into the plugin's log ring; clocks and random numbers are allowed. Every effect is a Hive host call, checked by the plugin's grants. The process itself does the `https` requests (section 6) so the service never does network; files, programs and agent data come from the service over the frames, with the service's own checks (`file::TEXT_LIMIT`, worktree containment, `hive::login_path`).

### 4.3 Activation and lifetime

- **Lazy, never at start** (VS Code's implicit activation, Zed's on-demand load): the process starts when the user runs one of its commands, shows one of its views or status items, or an event it subscribed to happens (section 5.6).
- **Stops** after 5 minutes without a call or a visible view, when disabled, removed or updated, and with the service. A status item that must stay current keeps it alive (shown in Settings → Plugins as "running").
- **At most 8 plugin processes** at once; a ninth stops the least recently used idle one.

### 4.4 Code in the webview: not at 1.0

VS Code's webviews (an iframe with the extension's own HTML and JavaScript) would let a plugin draw anything, which D34.2's "moving a button" does not need. Against them: a plugin's script in the webview sits next to the Tauri IPC, whose isolation from a frame depends on Tauri's origin checks and capabilities; the CSP would need a new `frame-src` origin for plugin files; a plugin's look would drift from Hive's (and from the theme); and every such frame is its own document (memory, focus, keyboard, #53's rules). Hive's own renderer of view trees (section 5.4) covers lists, tables, Markdown and buttons, which is what the human's examples need. A sandboxed frame (opaque origin, `sandbox="allow-scripts"`, its own `default-src 'none'` CSP, `postMessage` only) can be added after 1.0 as a new contribution kind without breaking 1.0's API (Q3).

### 4.5 Frames between the service and a plugin process

The same codec as the service's links (`[type][channel][length][payload]`, `MAX_PAYLOAD` 4 MiB), JSON control messages: the service sends `call {id, function, args}` (a command, a render, an event) and answers host calls; the process sends `host {id, call, args}` and `result {id, value | error}`. The service holds each plugin to a rate (at most 100 host calls per second, 16 MiB per second) and drops the process past it, as 26.19 drops a remote.

### 4.6 A plugin that hangs or crashes

| What | Limit (default) | Effect |
|---|---|---|
| A call that does not return | 2 s for a render or an event, 30 s for a command; `wasmtime` epoch deadline, ticked every 10 ms | the call traps; the view shows "Docker did not answer"; the process stays |
| A host call that waits (`https`, a program) | its own timeout (10 s, 30 s), counted inside the call's | the host call returns `timeout` |
| Memory of the instance | 128 MiB of linear memory (`StoreLimits`) | `memory.grow` fails; usually a trap in the guest |
| Memory of the process | 256 MiB (Linux `RLIMIT_AS` on the child; macOS footprint polled every second through `libproc`, as `hive sheets`) | killed |
| A trap, a crash of the process, a broken frame | — | restarted on the next need; after 3 in 10 minutes the plugin is **disabled** with the reason in Settings → Plugins and one toast |
| A flood of host calls or output | section 4.5 | killed, counted as a crash |

Terminals are never involved: the service's tasks only wait on a plugin with a timeout, and a dead process is an `Err` like a dead language server.

### 4.7 Remote spaces and shared services

- Plugins are **this Mac's**, like themes and settings: installed in the local `~/.hive/plugins`, run by the local service, never uploaded to a remote (whose `hive-linux-*` has no `wasmtime`), and never read from a remote's `~/.hive`. A remote service sends no `plugins` message (`REMOTE_TO_UI` does not gain it).
- **Data contributions apply everywhere** (a grammar colours a remote file; a theme and a layout are the app's).
- **Logic in a remote space, at 1.0**: a plugin's calls get the space's ids (host alias, worktree path) as context, but `files` and `process` host calls on a remote worktree return `unsupported` (the files are on another machine, behind a link the local service does not own). A remote-aware API (the request relayed through the app to the remote service, with that service's checks) is a later, additive API change (Q7). A joined teammate's service (29.13) is a remote for this purpose.

## 5. What a plugin can add

### 5.1 Language highlighting (data)

A grammar is a **declarative stream grammar** (`grammars/<name>.json`), the shape of CodeMirror's `simple-mode` and of 30.1's own stream modes: named states, each an ordered list of rules `{match, token, next?, push?, pop?, indent?}`, a `start` state, `comment` markers for the editor's comment toggle, and the tokens limited to the theme's syntax groups (`keyword`, `name`, `function`, `constant`, `type`, `operator`, `comment`, `string`, `plain`, 28.16 §9), so a plugin's language follows every theme.

```json
{
  "name": "Prisma",
  "files": ["*.prisma"],
  "comment": { "line": "//" },
  "states": {
    "start": [
      { "match": "//.*", "token": "comment" },
      { "match": "\"(?:[^\"\\\\]|\\\\.)*\"", "token": "string" },
      { "match": "\\b(?:model|enum|datasource|generator|type)\\b", "token": "keyword" },
      { "match": "@@?[A-Za-z_][\\w.]*", "token": "function" },
      { "match": "\\b[A-Z][\\w]*\\b", "token": "type" },
      { "match": "\\b\\d+(?:\\.\\d+)?\\b", "token": "constant" }
    ]
  }
}
```

Why not Lezer, the editor's own format: Lezer's parse tables are data, but 11 of the 13 Lezer grammars in `node_modules` also need **JavaScript** (external tokenizers for indentation, templates, raw strings; context trackers) (9.3); only JSON's (and Java's, whose keyword table is a plain map) round-trips as pure data. A Lezer grammar from a plugin would therefore mean plugin JavaScript in the webview (4.4). tree-sitter would mean a native or WebAssembly parser in the service, which 28.15 rejected for highlighting.

**Checks (service):** at most 32 states, 64 rules per state, 256 bytes per pattern, 64 KiB per file, 16 grammars per plugin; patterns parsed by `regex-syntax` (already in the lockfile through Tauri; a direct dependency of `hive` is new, Q9) and refused when they use what JavaScript and Rust read differently or what backtracks badly: backreferences, look-around, nested quantifiers (`(a+)+`), a quantified group that can match empty; every pattern is run by the UI as a sticky (`y`) JavaScript regex. File globs follow 30.1's `LanguageDescription` names; a plugin's grammar never replaces a built-in language (a clash is a problem: "Prisma is built in since 30.1").

**Running (app):** the static checks cannot rule out every slow regex (a backtracking engine is exponential on `(a+)+b` and polynomial on many others: 9.3), so plugin grammars are **tokenised in a Web Worker** (Hive's own script, `src/viewer/grammarWorker.ts`, which interprets the JSON: no plugin code), a line range at a time, returning token ranges that a CodeMirror `ViewPlugin` paints as `tok-*` classes. A range that takes more than 250 ms terminates the worker, the file shows plain text with "Prisma highlighting stopped: too slow on line 812", and the grammar is off until it changes. Built-in languages keep CodeMirror's in-thread parsing.

### 5.2 Themes (data)

`themes/*.json` in the plugin are **28.16's theme files, unchanged**: the same checks, fallback and contrast warnings. Their ids are `<plugin>.<file id>` (`dusk-pack.dusk`), listed in Settings → Appearance under the plugin's name; they may `extend` a built-in, a user theme or another theme of the same plugin. No fonts (28.16 Q12: installed and bundled families only; a plugin cannot ship font files at 1.0, Q8). Removing the plugin while one of its themes is shown falls back as a deleted theme file does (28.16 §6).

### 5.3 Language servers (data)

`servers` entries are 28.15's `code.servers` entries (languages, file globs, the program name and its arguments as a list), with every rule of 28.15 §6: the program found on the login `PATH` or in the project, never downloaded, started only for a project the user trusts, the same limits. A plugin cannot ship or download a server binary (Zed's `download_file` and `npm:install` are not copied). A server from a plugin needs the plugin's `process` permission naming that program (5.5), so the install dialog says "runs `prisma-language-server`".

### 5.4 Commands, views and status items

| Contribution | Shape | Rendered by |
|---|---|---|
| `commands` | `{id, label}`: shown in the palette as "<Plugin>: <label>"; runs the plugin's `run-command(id, context)` | palette (6.3); bindable in the keymap as `<plugin>.<id>` (28.7). **No default chord** from a plugin (Q5) |
| `views` | `{id, label, icon, place}`, `place` `panel` (a new view in the right panel's rail) or `tab` (a tab of the worktree's tab bar, opened by a command) | the view tree below |
| `status` | `{id, side}`, `side` `left` or `right` of the status bar | text ≤ 48 characters, an icon from Hive's set, a tooltip ≤ 256, a state colour name, a command on click |

**View trees.** `render-view(id, context)` returns a tree of Hive's own components: `section {title, children}`, `list {items}`, `row {label, detail, icon, badge, state, actions}`, `table {columns, rows}` (≤ 2,000 rows), `text`, `markdown` (#43's sanitiser: no raw HTML, no network images, links through `open_url`), `button {label, command, style}`, `empty {message}`, `progress`. Caps (26.19's spirit): at most 5,000 nodes, depth 16, 256 KiB of JSON, strings clipped at 1,024 characters (Markdown at 32 KiB), at most 10 renders per second per view. An action calls back `on-action(view, action-id)`; the plugin re-renders or pushes `refresh-view(id)`. Icons are names from Hive's set (`icons.tsx`), never images or SVG from a plugin. Colours are theme names (`state.working`, `git.added`), never values.

### 5.5 Layout changes (data, D34.2)

`layout` entries hide or move an element named by a **stable id** from a fixed list, into a named slot:

```json
"layout": [
  { "hide": "titlebar.update" },
  { "move": "statusbar.version", "to": "statusbar.left", "order": 0 },
  { "move": "panel.scripts", "to": "panel.rail", "order": 1 }
]
```

- **Ids at 1.0** (each becomes API, section 8): title bar `titlebar.presence`, `titlebar.update`, `titlebar.pending`; status bar `statusbar.connection`, `statusbar.account`, `statusbar.usage`, `statusbar.joined`, `statusbar.version`; right panel views `panel.files`, `panel.changes`, `panel.comments`, `panel.sessions`, `panel.pulls`, `panel.actions`, `panel.scripts`; and every plugin view and status item (`<plugin>.<id>`). Slots: `titlebar.left`, `titlebar.right`, `statusbar.left`, `statusbar.right`, `panel.rail`.
- **Never hidden or moved** (refused with a problem): window controls, the brand's drag region, the connection block (`statusbar.connection` may move, never hide), dialogs, toasts, anything that carries an error or a security prompt (the update's signature failure, a host's key prompt, the folder warning).
- The service merges every enabled plugin's entries in plugin id order, the user's own `layout` in `settings.json` last (so the user wins; Q4), and sends one resolved `layout` to the app; the app applies it as order and visibility, nothing else (no CSS from a plugin).
- Settings → Plugins lists the layout changes in effect and which plugin made each.

### 5.6 Events

A plugin with logic may subscribe (`events` in the manifest) to: `worktree-shown` (the worktree in view), `file-saved` (path, in a followed worktree; `files` permission), `agent-state` (an agent's state, title and activity; `agents` permission), `timer` (every N seconds, N ≥ 10). Events are coalesced (at most one pending per kind) and dropped while the plugin is disabled. There is no event for terminal output, keystrokes or the chat's text.

### 5.7 The plugin's own settings

`settings` declares typed keys (`boolean`, `number` with a range, `text` ≤ 256 bytes, `choice`), shown in Settings → Plugins → <plugin> and kept in `settings.json` under `plugins.<id>.settings` (#47's checks, the declared types and ranges; Q10). Read by the plugin with `get-setting`. Secrets (an API token) are a `secret` key stored in the macOS Keychain by the service, never in `settings.json`, never readable back by the UI (Q11).

### 5.8 Not at 1.0

Writing files, editing a buffer or decorating the editor, completions, a debugger, a terminal profile or anything that types into a terminal, the chat's composer, keystroke handlers, fonts, the menu bar icon (system's, 28.16 Q11), the app menu, CSS. Each would be a new contribution kind or host call, added without breaking 1.0.

## 6. Permissions

**Untrusted as a remote (26.19).** A plugin is someone else's code. It gets nothing it did not declare and the user did not grant; every byte it sends the UI meets the same caps a remote's does (rates, list sizes, clipped text, `https`-only URLs through `open_url`, nothing opened or revealed by path it names); its output is never in `daemon.log` at the default level.

| Permission (manifest) | Shown to the user as | Host calls it allows | Limits |
|---|---|---|---|
| `files: "read"` | "Read files in your projects' worktrees" | `list-dir`, `read-file` of a followed worktree (local) | the service's `open_file` rules: inside the worktree, no `.git`, text ≤ 1 MiB (`file::TEXT_LIMIT`), symlinks not followed out |
| `network: ["api.github.com", "*.sentry.io"]` | "Connect to api.github.com and *.sentry.io" | `https-request {method, url, headers, body}` | `https` only, host in the list (exact, or one `*.` label), no IP literals, no `localhost` or private ranges (Q6), no redirect outside the list, request ≤ 1 MiB, response ≤ 8 MiB, 30 s, 10 requests per second; no cookies kept |
| `process: ["docker", "kubectl"]` | "Run docker and kubectl" | `run {program, args, cwd}` | the program by name only, resolved on the login `PATH` (`hive::login_path`), never a path or a shell; separate arguments; `cwd` a followed worktree; no stdin, no PTY; stdout+stderr ≤ 4 MiB; 60 s; the plugin process's own limits do not apply to it, so at most 2 at once per plugin |
| `agents: "read"` | "See your agents' states, titles and activity" | `list-agents` (the `hive agents --json` shape, 28.10), `agent-state` events | never transcripts, prompts, tool inputs or the chat's text (Q12) |
| `notify` | "Show notifications" | `notify {title, body}` (a toast; an OS notification only while the window is not focused) | 3 per minute; 26.19's lengths (title 256, body 1,024) |
| *(none needed)* | | `log`, `get-setting`, `storage-get/set` (a key-value store of 1 MiB in `~/.hive/plugins-data/<id>/`, 0600), `open-url` (`https` only, the user's browser), `refresh-view`, `set-status` | |

- **Asked at install, by name**: the install dialog lists each permission in the words of the second column (and the plugin's data contributions: "Adds the Prisma language, 2 themes, hides the update button"), with "Install" and "Cancel". Nothing is granted by default, unlike Zed.
- **Shown and revocable in Settings → Plugins**: each permission is a switch; revoking one takes effect on the next call (`denied`), never uninstalls. Granted permissions live in `~/.hive/plugins.json` (0600, the service's), not in the plugin's folder (which an update replaces).
- **An update that asks for more** waits: the old version keeps running until the user approves the new permissions.
- **Data contributions need no permission**, but are listed, since a layout change or a grammar is visible.

## 7. Install and updates

### 7.1 Sources

| Source | How | Notes |
|---|---|---|
| A folder | Settings → Plugins → "Install from folder…" (`plugin_install {folder}`): the service checks it and **copies** the files the manifest declares (manifest, `plugin.wasm`, `grammars/`, `themes/`, `README.md`, `LICENSE`) into `~/.hive/plugins/<id>/` | for a plugin someone handed over |
| A folder, linked for development | `hive plugin dev <folder>` (CLI): the plugin is loaded from that folder, reloaded when its files change, marked "dev" in Settings, permissions still asked | Zed's "install dev extension" |
| A Git URL | `plugin_install {git, ref}`: `https://` only; the service runs `git clone --depth 1 --no-tags --branch <ref>` with separate arguments, `GIT_TERMINAL_PROMPT=0`, `-c core.hooksPath=/dev/null -c protocol.allow=never -c protocol.https.allow=always`, no submodules, no LFS, into a temporary folder; checks it; copies as a folder. `ref` a tag (default: the highest semver tag `v*`) | the repository must hold the built `plugin.wasm` at that tag (Hive never compiles a plugin); the commit id is recorded |

Every source goes through the same check (`hive plugin check <folder>` runs it from the CLI): the manifest (schema 1, `api` supported, id `^[a-z0-9][a-z0-9-]{0,47}$`, not taken by another source), every declared file present and within limits (manifest 64 KiB, `plugin.wasm` 32 MiB, the whole folder 64 MiB, at most 256 files, no symlinks), the grammars and themes valid, the component's imports all in the `hive:plugin` world of its `api` and its exports present (`wasmtime` reads them without running anything). Then the permission dialog; then the files move into place atomically.

### 7.2 Updates

- **Manual**: "Check for updates" in Settings → Plugins (and a palette command) asks each Git plugin's remote for its tags (`git ls-remote --tags`, the same arguments), offers the highest compatible version with what changes in its permissions and contributions, and installs it the same way. Nothing updates by itself: a plugin's new version is new code.
- **Removing** deletes `~/.hive/plugins/<id>/` and its `plugins-data`, its grants and its Keychain items, after an `ask` dialog (8.20).
- **Disabling** keeps it installed, starts nothing and drops its contributions.

### 7.3 No catalogue at 1.0

A catalogue run by Hive would be a server to keep (and to trust), against #14 and the project's size. A later option without a server: a list file in a GitHub repository (`name`, `description`, Git URL, tag), read by the service on demand from `raw.githubusercontent.com`, installs still by Git URL and still asking every permission (Q2).

## 8. A stable API for 1.0

- **What is the API**: the manifest's schema (`schema: 1`), the WIT package **`hive:plugin@1.0.0`** (the host functions of section 6, the exports `run-command`, `render-view`, `on-action`, `on-event`, the view tree and context types), the grammar format (5.1), the theme keys (28.16 §9, already a contract), the layout ids and slots (5.5), the command id form, the permission names and their limits as documented.
- **Versioning**: the manifest names `api: "1.0"`; Hive 1.y supports every `1.x` with `x ≤ y` (a new host function or contribution is a minor version; an old plugin never sees it). A plugin asking for a newer minor than the running Hive is refused at install with "needs Hive with plugin API 1.3". A major version (2.0) may remove things; Hive then keeps loading 1.x plugins for at least one major version through a WIT adapter, and Settings marks them "uses an old API".
- **What breaks a plugin** (never inside 1.x): a host function's signature, a type's fields (records are only extended through new functions), a view node's meaning, a layout id removed or renamed (an element that goes away keeps its id as a no-op), a token or theme key removed, a permission narrowed. Limits (sizes, rates, deadlines) may be **raised** within 1.x, never lowered.
- **How a plugin is tested**:
  - `hive plugin check <folder>` (7.1) in the author's CI.
  - A Rust crate in this repository, **`hive-plugin`** (`crates/hive-plugin`, the guest side: the WIT file, `wit-bindgen` bindings, a `Plugin` trait, the view tree builders), with a `testing` feature: a fake host that records host calls and answers them from fixtures, so a plugin's own `cargo test` runs natively without Hive. Authors depend on it by Git tag (publishing to crates.io: Q13).
  - Hive's own CI builds the two example plugins (section 11) for `wasm32-wasip2`, runs their tests, and loads them in `hive-plugins` integration tests (each host call, each limit, a hostile plugin: a hang, a flood, memory growth, a huge view tree, a `network` call to a host not granted, a program not granted).

## 9. Measurements

### 9.1 `wasmtime` in a binary: size and build time

Each variant is `hive` at `a76f16e8` plus the runtime and ten lines that load a component (so the linker keeps it), built from clean with the workspace's release profile (`lto = true`, `codegen-units = 1`, `strip`, `panic = "abort"`) on the M-series host (10 cores), aarch64-apple-darwin; `wasmtime` 51.0.0, `wasmi` 2.0.4; dependencies fetched beforehand, so the times are compilation only.

The host was shared with other agents' builds during the runs (load average 8–88 on 10 cores), so wall-clock times are meaningless (one release build took 2.9 hours); the table gives **CPU time** (user + system, `/usr/bin/time -p`), which load barely changes.

| Variant | Release binary | vs today | Release build, CPU | Dev build, CPU | Crates linked | Can run a plugin's `.wasm`? |
|---|---|---|---|---|---|---|
| `hive` today | 7.34 MB | — | 245 s | 99 s | 98 | — |
| + `wasmtime` `runtime`, `cranelift`, `component-model`, `std` (the core of the recommendation) | 13.74 MB | **+6.39 MB (+87 %)** | 609 s (+364 s) | 219 s (+120 s) | 180 | yes |
| + `wasmtime` defaults + `wasmtime-wasi` (Zed-like: WASI, cache, GC, threads, profiling, `wat`…) | 18.18 MB | +10.83 MB (+147 %) | 803 s (+558 s) | 367 s (+268 s) | 284 | yes |
| + `wasmtime` `runtime`, `component-model` (Pulley interpreter, no compiler) | 7.91 MB | +0.57 MB | 327 s | 158 s | 147 | only modules precompiled by the **same** `wasmtime` version: a plugin would break on every Hive update |
| + `wasmi` 2.0.4 (interpreter) | 8.87 MB | +1.53 MB | 253 s | 106 s | 111 | core modules only: **no component model**, so no WIT API; slower |

The recommendation (4.2) is the second row plus `wasmtime-wasi` with an empty context: between the second and third rows, about 14–18 MB, not built separately. Reading: the component model (a typed, versioned API, the whole point of section 8) needs `wasmtime` with its compiler; that adds 6.4 MB and roughly doubles the CPU time of a clean release build of the binary that holds it. In `hive` itself, that would make the binary uploaded to every remote host (26.13, 5.9–6.8 MB today on Linux) about twice as large, and every `cargo test`/`cargo mutants` build of the `hive` crate pay the extra dependencies. In a separate crate, `hive-plugins` (4.2), only that crate's builds pay, and only the macOS bundle grows (by the new binary, about 14–18 MB: it links `hive-protocol` but little else of `hive`). CI's coverage and mutants of `hive-plugins` are new jobs; its dependencies are cached as the others are.

### 9.2 `wasmtime` at run time

A scratch binary with the recommended features plus `wat` (7.0 MB stripped), a core module written in WAT, one engine with epoch interruption and a `StoreLimits` of 64 MiB, run twice on the loaded host:

| What | Measured |
|---|---|
| Compile a small module (Cranelift) | 1.0–6.2 ms |
| Instantiate it | 16–42 µs |
| 1,000,000 calls host → guest (`add`) | 10–17 ms (10–17 ns each) |
| 1,000,000 calls guest → host (a host function) | 11–14 ms |
| A guest in an endless loop, deadline 5 epochs, a thread ticking every 100 ms | stopped after 518 ms with a trap; the host goes on |
| A guest growing memory 1 MiB at a time | refused after 63 MiB (the 64 MiB limit); the guest sees `memory.grow` return -1 |
| A guest trap (`unreachable`) | an `Err` to the host; a fresh instance of the same module then answers 1 + 2 = 3 |
| Peak resident memory of the whole process | 7.6 MB |

So the deadline and the memory limit work as section 4.6 needs, and a call costs nothing next to what a plugin's host calls (a process, an `https` request) cost. A real plugin component (a few MB, Rust with `wit-bindgen`) compiles in tens to hundreds of milliseconds; `hive-plugins` keeps the compiled code in `~/.hive/plugins-cache/` (`Engine::precompile_component`, keyed by the file's hash and the `wasmtime` version) so a plugin's start is milliseconds after the first. Not measured: a real component (building one needs the `wasm32-wasip2` target, a change to the host's toolchain, Q14).

### 9.3 Grammars

**Can a plugin's Lezer grammar be pure data?** Every `@lezer/*` LR grammar in `node_modules` was loaded with `LRParser.deserialize` intercepted (Bun 1.4.5), its spec checked for JavaScript parts, and the data-only ones serialised to JSON, rebuilt and run on a file of this repository:

| Grammar | External tokenizers (code) | Context tracker (code) | Specializers | Tables as JSON | Pure data |
|---|---|---|---|---|---|
| JSON | 0 | no | 0 | 1.4 KiB | **yes**: rebuilt from JSON, the tree of `package.json` identical (2 ms) |
| Java | 0 | no | 1 (a keyword map) | 43.9 KiB | yes if the keyword map is data |
| CSS | 5 | no | 6 | 14.3 KiB | no |
| HTML | 6 | yes | 0 | 9.4 KiB | no |
| JavaScript/TypeScript | 7 | yes | 3 | 73.0 KiB | no |
| Python | 4 | yes | 1 | 32.6 KiB | no |
| Rust | 4 | no | 1 | 78.2 KiB | no |
| Go | 2 | yes | 1 | 24.9 KiB | no |
| C++ | 3 | no | 4 | 96.8 KiB | no |
| PHP | 4 | no | 2 | 89.7 KiB | no |
| XML | 4 | yes | 0 | 6.9 KiB | no |
| YAML | 4 | yes | 0 | 5.7 KiB | no |
| Sass | 8 | yes | 4 | 17.3 KiB | no |

So a Lezer grammar of a real language usually carries JavaScript; only simple ones are data. Hence the declarative stream grammar of 5.1.

**Why the stream grammar runs in a worker:** the same JavaScriptCore as the WebView (Bun), `/^(a+)+b$/` on a line of `a`s: 20 characters 3 ms, 24 → 45 ms, 26 → 147 ms, 28 → 472 ms (tripling every two characters). One such line in the main thread would freeze the window; the static checks of 5.1 refuse this pattern, but not every slow one, so the worker's 250 ms watchdog is the guarantee.

### 9.4 Reproducing

The scripts were throwaway and are not kept:

- **Sizes:** `git archive HEAD` unpacked five times in a scratch folder; in four, `cargo add -p hive` of the runtime with the features of the table and `main.rs` replaced by `hive::cli::run()` preceded by ten lines that build an engine, load a component (or a module, for `wasmi`) from a file named by an environment variable and instantiate it; each built with its own `CARGO_TARGET_DIR`, `cargo build --release -p hive` then `cargo build -p hive`, under `/usr/bin/time -p`; dependencies fetched first.
- **Run time:** a scratch crate with `wasmtime` (`runtime`, `cranelift`, `component-model`, `std`, `wat`), the module in WAT (`add`, an endless `loop`, a `memory.grow` loop, `unreachable`, a call to an imported host function), `Config::epoch_interruption`, `StoreLimitsBuilder::memory_size(64 MiB)`, a thread calling `Engine::increment_epoch` every 100 ms; `/usr/bin/time -l` for the peak resident memory.
- **Lezer:** a Bun script importing `@lezer/lr` from the worktree's `node_modules`, replacing `LRParser.deserialize` with a wrapper that keeps its argument, then importing each `@lezer/<language>`; counting the spec's non-numeric `tokenizers`, `context` and `specialized`; for pure-data ones, `JSON.stringify` of the spec without `propSources`, `deserialize` again, and `tree.toString()` of both parsers on a repository file compared.

## 10. Decisions it changes

- **Changes #37** ("toda a lógica em Rust"): a plugin's logic is WebAssembly, written in whatever compiles to a component (Rust is the documented one), run in a process of the service's side (`hive-plugins`), never in the frontend. The frontend still only renders (view trees, layout, grammar tokens from Hive's own worker). Proposed addition: "Plugins (30.7): a lógica de um plugin é WebAssembly rodando no `hive-plugins`, processo filho do serviço, com permissões; o frontend só desenha o que o plugin descreve, nunca executa código de plugin."
- **Changes #14** ("Sem rede"), in one point: nothing listens anywhere, still; but a plugin granted `network` makes outbound `https` requests (from `hive-plugins`, not the service), and a Git URL install clones over `https`. No server of Hive's is added (no catalogue).
- **Adds to #47**: `plugins {<id>: {enabled, settings}}` and the user's own `layout` in `settings.json`; grants in `~/.hive/plugins.json`.
- **Adds to #35 / 28.7**: plugin commands are bindable as `<plugin>.<id>`; the keymap's "unknown command" check accepts the enabled plugins' commands (an uninstalled plugin's bindings stay in the file as written, listed as problems, as 28.7 does for any unknown id). No default chords from plugins (Q5).
- **Applies #43** to every plugin text (Markdown sanitised, links `http(s)`/`mailto` through the app) and **26.19's caps** to every plugin message.
- **Keeps** the concept "Hive only observes": no host call writes to a terminal, starts or talks to an agent, or reads a transcript.
- **Answers 28.16 Q12's note** ("plugins may bring fonts"): not at 1.0 (Q8).
- **D34.2 and D34.3** are met as written: themes stay configuration (a plugin only carries theme files); moving or hiding an element is a plugin's (section 5.5).

`docs/hive.md` is the human's to update (rule 1).

## 11. Questions for the human

| # | Question | Recommendation |
|---|---|---|
| Q1 | Logic as WebAssembly in a separate process (`hive-plugins`, this design), in the service's own process (Zed's way: smaller, but a runtime crash ends every terminal), or no logic plugins at 1.0 (data only: grammars, themes, servers, layout; about 30 points)? | A separate process |
| Q2 | No catalogue at 1.0; later, if wanted, a list file in a GitHub repository, no server | Yes |
| Q3 | No plugin code in the webview at 1.0 (view trees only); a sandboxed frame later if a plugin needs drawing | Yes |
| Q4 | Layout: the user may also hide or move elements in `settings.json` (`layout`), winning over plugins, or only plugins do it (D34.2 read literally)? | The user too: it is the same data, and lets the user undo a plugin's change without removing it |
| Q5 | Plugin commands get no default chord (the user binds them in Settings → Keyboard) | Yes: no plugin can take a key from the terminal |
| Q6 | `network` refuses `localhost` and private addresses (a plugin cannot probe the LAN or a local dev server) | Yes at 1.0; a `local-network` permission later if a plugin needs it |
| Q7 | In a remote space, `files` and `process` return `unsupported` at 1.0 (plugins run only on this Mac) | Yes; a relayed API later, additive |
| Q8 | No fonts in plugins at 1.0 (28.16 Q12) | Yes |
| Q9 | New direct dependencies, each named: `wasmtime` (runtime, `cranelift`, `component-model`) and `wasmtime-wasi` (an empty context, 4.2), in `hive-plugins` only, `wit-bindgen` (in the guest crate `hive-plugin`), `regex-syntax` (in `hive`, for grammar checks; already in the lockfile through Tauri), an HTTP client in `hive-plugins` (`reqwest` with `rustls`, already in the lockfile through the updater, or `ureq`) | Approve these five |
| Q10 | A plugin's settings in `settings.json` under `plugins.<id>.settings`, checked against its declared types | Yes |
| Q11 | Secrets in the macOS Keychain (through the service; Windows frozen, D17.0, gets none: a `secret` key is unsupported there) | Yes |
| Q12 | `agents` gives states, titles and activity only, never transcripts or prompts | Yes |
| Q13 | The guest crate `hive-plugin` used by Git tag, not published to crates.io before 1.0 | Yes; publish after 1.0 if anyone outside writes plugins |
| Q14 | CI and the host need the `wasm32-wasip2` Rust target to build the example plugins (`rustup target add wasm32-wasip2`, a change to your toolchain, rule 5) | Approve: CI adds it in the workflow; locally only when you build an example |
| Q15 | The size of `hive-plugins` (9.1) in the app bundle, only on macOS (Windows frozen, D17.0) | Accept; it is downloaded once with the app and not uploaded to remotes |

## 12. The plan (Stage 31, after approval)

Written here as 31.2a…; the orchestrator copies them into `TODO.md` after the checkpoint. Order: the model and data first (useful on their own), then the process, then the UI, then the examples.

| Task | What | Tests | Pts |
|---|---|---|---|
| **31.2a Plugin model** | `hive::plugins`: `~/.hive/plugins/` made at start, the manifest (schema 1), ids, limits, the check of 7.1 (without the WebAssembly part), `~/.hive/plugins.json` (grants, enabled, source), `plugins` / `plugin_problems` messages, `hive plugin check`; `docs/architecture.md` | Rust: every rule and limit, a hostile folder (symlinks, 257 files, 64 MiB + 1, a bad id); `mutants` | 5 |
| **31.2b Grammars from plugins** | The grammar format and its checks (`regex-syntax`), `grammarWorker.ts` and the CodeMirror `ViewPlugin`, the watchdog, Settings' problems | Rust: each check (nested quantifiers, look-around, sizes); bun: the worker's tokens on fixtures, a slow pattern terminated at 250 ms; e2e: a plugin grammar coloured in both themes | 8 |
| **31.2c Themes and servers from plugins** | 5.2 and 5.3 into 30.5's theme list and 30.2a's server list | Rust; e2e: a plugin theme selected | 3 |
| **31.2d Commands and keymap** | Plugin commands in the palette and the keymap (`<plugin>.<id>`), the keymap check accepting them | bun, Rust | 3 |
| **31.2e Layout** | The ids and slots of 5.5 in the UI, the merge in the service (plugins, then the user's `layout`), refusals, Settings' list | Rust: merge and refusals; bun: each id moved and hidden; e2e: the update button hidden, the version moved | 5 |
| **31.2f `hive-plugins`** | The new crate and binary: `wasmtime` with an empty WASI context, the `hive:plugin@1.0.0` WIT, the frames, deadlines, `StoreLimits`, process limits, crash restarts and disabling, lazy start and idle stop; the service's side (spawn, rate caps); bundled on macOS | Rust: each limit with a hostile component (hang, grow, trap, flood); integration with `common::Env` | 13 |
| **31.2g Host calls and permissions** | `files`, `network` (`https-request` with every limit of section 6), `process`, `agents`, `notify`, storage, settings and Keychain secrets, events (5.6); `denied` when not granted | Rust: each call allowed and denied, each limit; a local `https` test server for `network` | 13 |
| **31.2h Views and status items** | The view tree's types and caps, its renderer (Hive's components), panel and tab places, status items, actions, refresh | bun: every node and cap; e2e on the mock: a plugin panel, a status item, an action | 8 |
| **31.2i Install, update, remove** | Settings → Plugins (list, permissions with switches, problems, log, disable, remove), the install dialog, from a folder, from a Git URL, `hive plugin dev`, updates with the permission diff | Rust: the git arguments, a tag picked, a refused URL; bun; e2e on the mock | 8 |
| **31.2j The guest crate and docs** | `crates/hive-plugin` (bindings, `Plugin` trait, view builders, the fake host), `docs/plugins.md` (the manifest, every contribution, permission and limit, a worked example), README link | the crate's own tests; a docs-coverage test (every manifest key and host call named) | 3 |
| **31.2k Example: a language, a theme, a layout** | `plugins/example-prisma-dusk`: data only, the Prisma grammar of 5.1 (moved from 30.1's built-in if the human prefers, else another language such as Nix), a theme, one layout change | `hive plugin check` in CI; e2e: installed from a folder | 2 |
| **31.2l Example: an integration** | `plugins/example-docker`: `process: ["docker"]`; a panel listing the worktree's Compose containers (`docker compose ps --format json` in the worktree), a status item with the running count, a "Docker: Restart container…" command, a `timer` event | its `cargo test` with the fake host; integration: loaded by `hive-plugins` with a fake `docker` on `PATH` (as `fake_claude`) | 5 |
| **31.2m Hostile plugins** | A suite like 26.19's: a plugin that floods, hangs, grows, renders 10 MB, asks for hosts and programs it was not granted, names paths outside a worktree, sends `javascript:` URLs; `security-reviewer` on the whole plugin path | the suite itself | 3 |
| | | **Total** | **79** |

79 of the 89 reserved points, leaving 10 for what the build finds (the worker's integration with CodeMirror and the WIT tooling are the least known). 31.3 (the human's hand check) follows unchanged.
