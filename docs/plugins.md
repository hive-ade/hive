# Plugins

A plugin adds to Hive what Hive does not have: a language's highlighting, themes, language servers, commands, views in the right panel or as tabs, status bar items, and changes to where Hive's own buttons and views are. A plugin is a folder with a manifest, `hive-plugin.json`. What it adds as **data** (grammars, themes, servers, layout changes, a command that opens a view) needs no code. What it adds as **logic** (a command that does something, a view's or a status item's content, reacting to events) is a WebAssembly component, `plugin.wasm`, that Hive runs in a process of its own, `hive-plugins`, never in the service or the window.

A plugin is someone else's code. It gets nothing it did not ask for in its manifest and you did not grant when installing it: every file, request, program and notification goes through Hive, which checks it against the grant. A plugin never draws its own HTML: its views are trees of Hive's own components, in your theme.

Plugins belong to this Mac, like the settings and themes: they are installed in `~/.hive/plugins` (`$HIVE_HOME/plugins` when `HIVE_HOME` is set), run by the local service, and never uploaded to a remote host. Their data contributions apply everywhere (a grammar colours a remote file too); their code runs here, and in a remote space its `files` and `process` calls are not supported.

This page is for plugin authors: [the folder](#a-plugins-folder), [installing and trying one](#installing-and-trying-a-plugin), [the manifest](#the-manifest), [each contribution](#contributions), [permissions](#permissions), [the code's API](#the-api-hiveplugin100) and [its limits](#limits), [the Rust crate](#writing-the-code-in-rust-hive-plugin), [a worked example](#a-worked-example-todos), and [a second one that runs a program](#a-second-example-docker).

## A plugin's folder

| File | What |
|---|---|
| `hive-plugin.json` | The manifest, at most 64 KiB. Required |
| `plugin.wasm` | The code, a WebAssembly component of the `hive:plugin@1.0.0` world, at most 32 MiB. Required when the manifest has logic: a command without `view`, a view, a status item or an event |
| `grammars/<name>.json` | Grammars the manifest's `grammars` names, each at most 64 KiB |
| `themes/<name>.json` | Themes the manifest's `themes` names, each at most 64 KiB |
| `README.md`, `LICENSE` | Copied with the plugin when there |

Hive reads the whole folder: at most 256 files and folders (folders count too), 8 folders deep and 64 MiB in all, and no symbolic link anywhere. A folder past a limit is refused, so keep the plugin's folder to the plugin's files: a `.git` or a build's `target` folder inside it counts. Hive reads at most 64 plugins (those loaded with `hive plugin dev` first, then the installed ones by id); one past them is listed with a problem and not loaded.

## Installing and trying a plugin

- **`hive plugin check <folder>`** checks a folder as installing it would and prints what it adds, each permission it asks, and every problem (one per line), then `ok` or how many problems; exit code 0 when `ok`. Where `hive-plugins` is installed (the macOS app), it also checks that `plugin.wasm` fits the `hive:plugin` world, running nothing of it. Run it in your plugin's CI.
- **`hive plugin dev <folder>`** asks the running Hive to load the folder in place, marked "dev" in Settings → Plugins: the install dialog asks for its permissions, and Hive reads it again whenever a file in it changes (rebuild, copy, and it reloads).
- **Settings → Plugins → Install from folder…** checks a folder and copies the files the manifest declares (and `README.md`, `LICENSE`) into `~/.hive/plugins/<id>/`.
- **Settings → Plugins → Install from Git…** clones an `https://` repository at a tag (by default its highest stable `vX.Y.Z` tag), without submodules, LFS or hooks, and installs its root as a folder. The tag must hold the built `plugin.wasm`: Hive never compiles a plugin. **Check for updates** offers a newer tag, with what changes in its permissions.

Every install shows what the plugin adds and asks for each permission by name; nothing is granted by default. Settings → Plugins lists each plugin with its switch, a switch per permission kind it asks (turning one off takes effect at the plugin's next call), its problems, its **Log** (what the plugin wrote, its last 64 KiB), and Remove. Removing deletes the plugin's folder, its store and its secrets: every secret it declared since it was installed, even if its folder is broken by then. An update deletes the secrets it no longer declares.

## The manifest

`hive-plugin.json` is a JSON object. Every key is checked: a key Hive does not know, or a value out of its shape or limits, is a problem, and a plugin with any problem is never loaded. Texts are on one line, without control or invisible characters.

```json
{
  "schema": 1,
  "api": "1.0",
  "id": "docker",
  "name": "Docker",
  "version": "1.2.0",
  "description": "The worktree's Compose containers.",
  "authors": ["Ada <ada@example.com>"],
  "repository": "https://github.com/example/hive-docker",
  "permissions": { "process": ["docker"], "notify": true },
  "commands": [
    { "id": "restart", "label": "Restart container…" },
    { "id": "open", "label": "Show containers", "view": "logs" }
  ],
  "views": [
    { "id": "containers", "label": "Containers", "icon": "box", "place": "panel" },
    { "id": "logs", "label": "Logs", "icon": "terminal", "place": "tab" }
  ],
  "status": [{ "id": "running", "side": "right" }],
  "layout": [{ "move": "docker.running", "to": "statusbar.left", "order": 0 }],
  "events": { "worktree-shown": true, "timer": 30 },
  "settings": [
    { "key": "all", "type": "boolean", "label": "Show stopped containers" },
    { "key": "lines", "type": "number", "label": "Log lines", "min": 10, "max": 1000, "default": 200 }
  ]
}
```

| Key | Value |
|---|---|
| `$schema` | Anything: ignored, for editors that read it |
| `schema` | `1`, the only manifest schema. Required |
| `api` | The plugin API it was built for, `"<major>.<minor>"`: `"1.0"`, or `"1.1"` for a manifest with `languages`. Required. See [Versions](#versions) |
| `id` | Lower case letters, digits and `-`, starting with a letter or a digit, at most 48 characters; never `titlebar`, `statusbar` or `panel`; nor, for a plugin with `languages`, `typescript`, `python`, `rust` or `deno` (the plugins that come with Hive). Installed, it is the plugin's folder name. Required |
| `name` | 1–64 characters. Required |
| `version` | `MAJOR.MINOR.PATCH`, optionally `-pre.1`, at most 64 characters. Required |
| `description` | At most 256 characters |
| `authors` | At most 16, each at most 128 characters |
| `repository` | An `https://` URL, at most 512 characters |
| `permissions` | What the code may do: [Permissions](#permissions) |
| `permissions.files` | `"read"` |
| `permissions.network` | At most 32 host names |
| `permissions.process` | At most 16 program names |
| `permissions.agents` | `"read"` |
| `permissions.notify` | `true` or `false` |
| `grammars` | At most 16 files, `"grammars/<name>.json"`: [Grammars](#grammars) |
| `themes` | At most 16 files, `"themes/<name>.json"`: [Themes](#themes) |
| `servers` | At most 8 language servers: [Language servers](#language-servers) |
| `servers[].language`, `servers[].files`, `servers[].program`, `servers[].args` | As a `code.servers` entry of the settings |
| `languages` | At most 8 languages, each with its server: [Languages](#languages). Needs `"api": "1.1"` |
| `languages[].id` | An id, unique among the languages |
| `languages[].name` | 1–64 characters: what Hive shows ("Rust") |
| `languages[].files` | 1–32 file names or `*.ext` endings, as in `code.servers` |
| `languages[].markers` | At most 8 file names (`"deno.json"`, no path, no `*`): the language then serves only the folders that hold one |
| `languages[].server` | Its server. Required |
| `languages[].server.name` | 1–64 characters. Required |
| `languages[].server.access` | `"project"` or `"read"`. Required, with no default |
| `languages[].server.args` | The server's arguments, at most 64, as in `code.servers` |
| `languages[].server.existing` | At most 8 programs the user may already have, by name, never a path, each once: looked for in order on the login `PATH`, started with the server's `args` |
| `languages[].server.project` | The server's path inside the project, looked for before `existing`: relative, no `..`, at most 256 characters: letters, digits and `._+-@` between `/` |
| `languages[].server.init` | Only for what comes with Hive: the options the server is told at its start (`initializationOptions`) |
| `languages[].server.setup` | Only for what comes with Hive: the command that installs the server, at most 256 characters, which the editor shows to copy when there is none |
| `languages[].server.told` | Only for what comes with Hive: `true` for a server that never looks for the files changed on disk by itself, so Hive tells it of them wherever it runs |
| `languages[].server.needs` | At most 4 programs the server needs on the `PATH` |
| `languages[].server.needs[].program`, `languages[].server.needs[].name`, `languages[].server.needs[].url` | The program's name, what it is of ("Rust"), and the `https://` page that says how to install it. All required |
| `languages[].server.version`, `languages[].server.license`, `languages[].server.home` | At most 64 characters, at most 128, and an `https://` page of a public host. Required with `get` |
| `languages[].server.team` | The Apple Team ID that signed its Mac program |
| `languages[].server.get` | Where Hive downloads it from, by platform. Only for plugins of Hive's list |
| `languages[].server.get.darwin-arm64`, `languages[].server.get.darwin-x64`, `languages[].server.get.linux-arm64`, `languages[].server.get.linux-x64` | That platform's archive, every key of it required |
| `languages[].server.get.*.url`, `languages[].server.get.*.format`, `languages[].server.get.*.program` | Its `https://` address, `"gz"`, `"tar.gz"` or `"zip"`, and the program's path in it, relative and without `..` |
| `languages[].server.get.*.size`, `languages[].server.get.*.unpacked`, `languages[].server.get.*.sha256` | The archive's bytes (at most 128 MiB), those it unpacks to (at most 384 MiB), and its SHA-256, 64 lower case hexadecimal digits |
| `commands` | At most 64: [Commands](#commands) |
| `commands[].id` | An id (as `id`), unique among the commands |
| `commands[].label` | 1–64 characters |
| `commands[].view` | One of the plugin's views: the command only opens it (no code runs) |
| `views` | At most 16: [Views](#views) |
| `views[].id` | An id, unique among the views and status items |
| `views[].label` | 1–64 characters |
| `views[].icon` | One of [Hive's icons](#icons-and-states) |
| `views[].place` | `"panel"` or `"tab"` |
| `status` | At most 8: [Status items](#status-items) |
| `status[].id` | An id, unique among the views and status items |
| `status[].side` | `"left"` or `"right"` of the status bar |
| `layout` | At most 64 changes: [Layout](#layout) |
| `layout[].hide` | An element's id: `{"hide": "titlebar.pending"}` |
| `layout[].move`, `layout[].to`, `layout[].order` | An element's id, a slot, and its place there (0–99, default 0) |
| `events` | What the code is called for: [Events](#events) |
| `events.worktree-shown` | `true` or `false` |
| `events.file-saved` | `true` or `false`; needs `permissions.files` |
| `events.agent-state` | `true` or `false`; needs `permissions.agents` |
| `events.timer` | Every this many seconds, 10–86400 |
| `settings` | At most 32 of the plugin's own settings: [Settings](#settings) |
| `settings[].key` | An id, unique among the settings |
| `settings[].type` | `"boolean"`, `"number"`, `"text"`, `"choice"` or `"secret"` |
| `settings[].label` | 1–64 characters |
| `settings[].default` | Of its type (none for a `secret`) |
| `settings[].min`, `settings[].max` | A `number`'s range. Required for a `number` |
| `settings[].choices` | A `choice`'s 1–32 choices of 1–64 characters. Required for a `choice` |

## Contributions

### Grammars

`grammars/<name>.json` gives a language's highlighting as a **stream grammar**: named states, each an ordered list of rules; at each position the first rule whose pattern matches there colours the match with its token, and may change the state.

```json
{
  "name": "Prisma",
  "files": ["*.prisma"],
  "comment": { "line": "//", "block": { "open": "/*", "close": "*/" } },
  "states": {
    "start": [
      { "match": "//.*", "token": "comment" },
      { "match": "\"(?:[^\"\\\\]|\\\\.)*\"", "token": "string" },
      { "match": "(?:model|enum)\\b", "token": "keyword" },
      { "match": "\\{", "token": "plain", "push": "block" }
    ],
    "block": [
      { "match": "\\}", "token": "plain", "pop": true },
      { "match": "\\w+", "token": "name" }
    ]
  }
}
```

- `name`: the language's name (1–64 characters); `files`: the file names it highlights, `*.ext` or a whole name, at most 32 of 64 characters; `comment`: the markers the editor's comment toggle uses, `line` and `block` (`open`, `close`), each at most 8 characters.
- `states`: at most 32, named with at most 32 characters, one of them `start`; each at most 64 rules. A rule is `{match, token}` with at most one of `next` (go to that state), `push` (go to it, remembering this one) and `pop` (`true`: back to the remembered one).
- `token`: one of the theme's syntax groups, `keyword`, `name`, `function`, `constant`, `type`, `operator`, `comment`, `string` or `plain`, so the language follows every theme.
- `match`: a regular expression of at most 256 bytes, run by the app as a sticky JavaScript (`uy`) regex. Refused: backreferences, look-around, nested quantifiers (`(a+)+`), a repeated part that can match nothing (`(a*)*`), a repeated alternation whose branches can start alike (`(a|ab)+`), repetitions of the same characters one after the other (`a*a*`), a pattern that can match nothing at all, and anything JavaScript and Rust read differently.
- A grammar never replaces one of Hive's languages: a name or a file ending of one is a problem. Hive tokenises plugin grammars in a worker: a line range that takes more than 250 ms stops the grammar ("highlighting stopped: too slow on line …") until it changes.

### Themes

`themes/<name>.json` files are [theme files](themes.md) exactly as yours, with the same keys and checks. Each is the theme `<plugin>.<name>` (the plugin `dusk-pack`'s `themes/dawn.json` is `dusk-pack.dawn`), listed in Settings → Appearance under the plugin's name. One may extend a built-in, one of your themes, or another theme of the same plugin. A plugin cannot ship fonts.

### Language servers

A `servers` entry is a `code.servers` entry of the settings: `language`, `files`, `program` (a name, never a path) and `args`. The program must be one `permissions.process` names, so the install dialog says it runs it. Every rule of code intelligence applies: found on the login `PATH` or in the project, never downloaded, started only in a project you allowed. A server of your own settings for the same language or files wins.

### Languages

A `languages` entry (plugin API 1.1) is a language: its files, and the server that gives them definitions, references, completion and errors. Hive's own TypeScript, Rust, Python, Go and Deno are written this way. It does more than `servers`: several programs that may serve it, the project's own first, and markers.

```json
{
  "schema": 1,
  "api": "1.1",
  "id": "gleam",
  "name": "Gleam",
  "version": "1.0.0",
  "permissions": { "process": ["gleam"] },
  "languages": [
    {
      "id": "gleam",
      "name": "Gleam",
      "files": ["*.gleam"],
      "server": { "name": "Gleam", "args": ["lsp"], "access": "project", "existing": ["gleam"] }
    }
  ]
}
```

**Which language a file is**, in this order:

1. The first server of your own settings (`code.servers`) whose files match, then of the plugins' `servers`.
2. A marker: of the languages that take the file, the one whose marker is in the nearest folder above it, inside the worktree (a link is no marker, and a folder linked from outside has none). A worktree can use Deno in one folder and TypeScript in another. Two in one folder: the plugin first by id.
3. The first language without markers whose `files` match: the plugins' by id, then Hive's.

So a plugin's language comes before Hive's for the same files, and a language with markers serves no file outside its folders. A language with the id or the name of one of Hive's, or of an earlier plugin's, is not used, with a problem. One that takes files of a language of Hive's you turned off (`code.off`) is not used either; so with TypeScript off, Hive's Deno is not.

**Which program serves it**: `project` in the project, then each of `existing` on the login `PATH`. It starts only in a project you allowed, as every server. Settings lists them with the plugin's name.

**What a plugin from a folder or a Git repository may not do**, since a server is a program outside the WebAssembly sandbox:

- `get` is refused: only plugins of Hive's list may download a program. In [Hive's list](https://github.com/hive-ade/plugins), check yours with `hive plugin check --listed <folder>`. A folder loaded with `hive plugin dev` may name a file already on this disk (`"url": "file:///…"`, a path of letters, digits and `._+-@` between `/`, at most 256 characters), so its shape can be tried; nothing downloads or starts it yet.
- `access` is `"project"`: `"read"`, a server that works inside a sandbox, is only for what comes with Hive or from its list.
- `init` is refused: a server's options can name a program to start (rust-analyzer's `cargo.buildScripts.overrideCommand`), one that no permission would show. So is `setup`: a command to paste into a terminal. So is `told`, which would have Hive watch the disk for the server.
- Every program of `existing` and the file name of `project` must be one `permissions.process` names, so the install dialog says the plugin runs it. One you did not grant is not looked for.

No key says what a server may do: those sentences are Hive's own, chosen by `access`.

### Commands

A command is shown in the palette as "<plugin name>: <label>" and can be bound in Settings → Keyboard as `<plugin>.<id>`; a plugin never gets a default shortcut. A command with `view` opens that view (a `tab` view is opened only by such a command); any other runs the code's `run-command`, with 30 s to finish.

### Views

A view is shown in the right panel's rail (`place` `panel`, with its `icon` and `label`) or as a tab of the worktree's tab bar (`place` `tab`, opened by a command). Its content is what the code's `render-view` returns: a tree of Hive's components.

| Node | What |
|---|---|
| section | A titled group of any nodes |
| list | A list of rows |
| row | A label, what follows it (`detail`), an icon, a short badge (32 characters), a state colour, and up to 8 buttons, each with a label and calling `on-action` with its `id` |
| table | Column headings (at most 32) and rows of cells (at most 2,000 rows, each no more cells than columns) |
| text | Plain text, never read as Markdown or HTML; line ends kept |
| markdown | Markdown, at most 32 KiB (cut past it, ending in `…`): no raw HTML, no image loaded, a link only when `https://` (opened in your browser); at most 1,024 links |
| button | A label (never empty) and an action id for `on-action`; `normal`, `primary` or `danger` (which asks "<label>?" first) |
| empty | What a view with nothing to show says |
| progress | A label and a percentage (0–100), or none while it cannot say how far |

Hive checks every render before showing it, and shows why instead of any of it when one passes a limit: 5,000 nodes, 16 deep, 256 KiB as JSON, a table or row past its size, a progress past 100, an icon or a state not in the lists below, an action id that is not 1–256 bytes, a button or a row's button with an empty label, a Markdown link to anything but `https://` (`javascript:`, `data:`, `file:`, `http:`, `mailto:`), a Markdown node with more than 1,024 links, or a link longer than 2,048 bytes (counted from its `(`, `:` or `<`, blanks before the destination included; a destination in `<…>` runs to its `>`). Texts are clipped at 1,024 characters and Markdown at 32 KiB, each ending in `…`; a text node and Markdown keep their line ends, every other text but a tooltip is one line. A view is rendered when it is shown, after each of its actions, when the code calls `refresh-view`, and when the plugin changes; at most 10 times a second.

### Status items

A status item is shown on its `side` of the status bar. Its content is what the code's `render-status` returns: a text (48 characters, one line), an icon, a tooltip (256 characters; its line breaks kept), a state colour (a dot), and one of the plugin's commands, run on a click. The text may be empty only with an icon and a tooltip that is not blank: the icon shows alone, and the tooltip names it. A status with neither is refused: the bar shows a warning mark, with why as its tooltip.

### Icons and states

Icons are names of Hive's own set, never images: `bell`, `box`, `branch`, `bug`, `chart`, `check`, `circle`, `clock`, `cloud`, `code`, `cpu`, `cube`, `database`, `eye`, `file`, `folder`, `gear`, `globe`, `heart`, `info`, `lightning`, `list`, `lock`, `play`, `pulse`, `refresh`, `rocket`, `server`, `stack`, `star`, `stop`, `tag`, `terminal`, `user`, `warning`, `x-circle`.

States are the theme's colours, never values: `state.working`, `state.permission`, `state.error`, `state.idle`, `state.ended`, `state.subagents`, `git.added`, `git.modified`, `git.deleted`, `git.renamed`.

### Layout

A layout change hides one of Hive's elements or moves it to a slot; the app only orders and shows them (no CSS from a plugin). Every plugin's changes apply in plugin id order, then yours (`layout` in `settings.json`, the same shape), so you can undo a plugin's change without removing it. Settings → Plugins lists the changes in effect.

- Elements: `titlebar.presence` (a plugin moves it, never hides it), `titlebar.update` (a plugin moves it, never hides it), `titlebar.pending`; `statusbar.connection` (moved, never hidden), `statusbar.joined` (a plugin moves it, never hides it), `statusbar.account`, `statusbar.usage`, `statusbar.version`; the right panel's views `panel.files`, `panel.changes`, `panel.comments`, `panel.scripts`, `panel.references`, `panel.pulls`, `panel.actions`, `panel.sessions`; and each plugin's panel views and status items, `<plugin>.<id>` (a tab view has no place in the layout).
- Slots: `titlebar.left` and `titlebar.right` for the title bar's elements, `statusbar.left` and `statusbar.right` for the status bar's and status items, `panel.rail` for panel views.
- The window's buttons, the connection block, warnings, dialogs and toasts are never hidden or moved.
- Whether a teammate is watching (`titlebar.presence`), whom you joined as (`statusbar.joined`) and that an update waits (`titlebar.update`) stay shown whatever a plugin does: a plugin may move them, never hide them. Your own `layout` may hide them.

### Events

With `events`, the code's `on-event` is called (2 s) when:

- `worktree-shown`: the worktree in view changes (the call's context names it);
- `file-saved`: a file of a followed worktree is saved (its path within the worktree); needs `files`;
- `agent-state`: an agent starts, or its state, title or activity changes; needs `agents`;
- `timer`: every `timer` seconds, the first one a period after the plugin is in use.

Events are coalesced: while one of a kind is delivered, only the latest after it waits. A plugin that is off, or no longer granted what an event needs, gets none. There is no event for terminal output, keystrokes or the chat.

### Settings

`settings` declares the plugin's own settings, read by the code with `get-setting`. Their values are in `settings.json` under `plugins.<id>.settings` (`{"plugins": {"docker": {"settings": {"all": true}}}}`); a value that does not fit the declared type or range reads as the default.

- `boolean`: `default` `true` or `false` (`false` when left out).
- `number`: `min` and `max`, `default` within them (`min` when left out).
- `text`: `default` at most 256 bytes, without control characters (empty when left out).
- `choice`: `choices`, `default` one of them (the first when left out).
- `secret`: kept in the macOS Keychain, never in a file, never shown back: the generic password of the service `hive-plugin.<id>` and the account `<key>` (`security add-generic-password -s hive-plugin.docker -a token -w`). `get-setting` reads none until it is set. Windows has no Keychain: a `secret` is not supported there.
  - A secret is kept out of files and out of sight, not out of reach of your own programs: the item trusts `/usr/bin/security`, which writes it, so any process you run can read it without a prompt (`security find-generic-password -s hive-plugin.docker -a token -w`), as it could read a file only you can read. An access list naming Hive alone comes later, with Settings' field for secrets.

## Permissions

| Permission | The install dialog says | Host calls | Limits |
|---|---|---|---|
| `files: "read"` | Read files in your projects' worktrees | `list-dir`, `read-file` | Worktrees Hive follows, on this Mac; inside the worktree after links, never a `.git`; UTF-8 text of at most 1 MiB; at most 4,096 entries a folder |
| `network: ["api.github.com", "*.sentry.io"]` | Connect to api.github.com and *.sentry.io | `https-request` | `https` only, to a host the list names (exactly, or one label before a `*.` name's rest), never an address, `localhost` or a private network (a name with any address that is not public is `denied`), never with a user name or password in the URL (`denied`); a URL of at most 8 KiB; at most 64 headers, a name of 256 bytes and a value of 8 KiB, never `host`, `content-length`, `transfer-encoding`, `connection`, `keep-alive`, `upgrade`, `te`, `trailer` or a `proxy-*` header, which are the client's (past any of these the call fails); no redirect followed; request body 1 MiB, response 8 MiB, 30 s, 10 requests a second; no cookies kept |
| `process: ["git", "gh"]` | Run git and gh with any arguments: the plugin can do whatever they can, including running other commands | `run` | The program by name, found on the login `PATH` (never a path), started directly (never through a shell); separate arguments (at most 256 of 4,096 bytes, 128 KiB in all); in a followed worktree; no input; output 4 MiB, 60 s |
| `agents: "read"` | See your agents' states, titles and activity | `list-agents` | States, titles and activity only: never transcripts, prompts or the chat |
| `notify: true` | Show notifications | `notify` | A toast; title 256 characters, body 1,024; 3 a minute |

A `process` grant lets the plugin do whatever that program can: the plugin chooses the arguments, and many programs run other commands from them (`git -c alias.x='!sh …' x`, `docker run -v /:/host …`, a package's scripts). Hive does not restrict the arguments, so the install dialog says it: "Run git with any arguments: the plugin can do whatever git can, including running other commands". For a shell, an interpreter, a launcher, a package or build tool, or a container or cluster tool (`sh`, `python`, `node`, `env`, `npm`, `make`, `cargo`, `docker`, `kubectl` and the like) it warns more strongly: "Run sh with any arguments: sh runs any program or code it is given, so the plugin can do anything you can". Hive knows these programs by name, with or without a Windows extension (`.exe`, `.cmd`, `.bat`, `.ps1`) or a version (`python3.12`); the list is not exhaustive, so a program missing from it is not safer, and the plain wording applies to every program: the plugin can do whatever it can. Grant it only to a plugin you trust as much as that program.

`log`, `get-setting`, `storage-get`, `storage-set` and `refresh-view` need no permission. Data contributions need none either, but are listed when installing. A call the plugin was not granted, or one past its grant (a path out of the worktree, a host or a program not listed), answers `denied`; turning a permission off in Settings takes effect at the next call. An update's dialog shows what it asks that the installed version did not; nothing changes until you confirm it, and a kind you turned off stays off.

## The API (`hive:plugin@1.0.0`)

A plugin's code is a WebAssembly component of the world `hive:plugin@1.0.0`, whose WIT is `crates/hive-plugins/wit/plugin.wit` in Hive's repository. Each call has a `context`: `host`, the remote space's host alias (none on this Mac), and `worktree`, the path of the worktree in view (none when there is none).

### What the code exports

| Export | Called | Time |
|---|---|---|
| `run-command(id, context)` | The user ran a command of `commands` that has no `view` | 30 s |
| `render-view(id, context) -> list<view-item>` | A view of `views` is shown or rendered again: its nodes as a flat list, each after its parent | 2 s |
| `render-status(id, context) -> status` | A status item of `status` is shown or rendered again | 2 s |
| `on-action(view, action, context)` | The user clicked a button of the view; the view is rendered again after it | 30 s |
| `on-event(event, context)` | An event of `events` happened | 2 s |

Each returns `result<_, string>`: an `err` is shown to the user with the plugin's name ("Docker: no container web").

### Host calls

| Host call | Needs | What |
|---|---|---|
| `log(level, message)` | | A line of the plugin's log (Settings → Plugins → Log; never Hive's own log), at `debug`, `info`, `warn` or `error` |
| `list-dir(worktree, path)` | `files` | The entries of a folder (`path` relative to the worktree, `""` its root): `{name, folder}`, sorted by name |
| `read-file(worktree, path)` | `files` | A file's text |
| `https-request(request)` | `network` | `{method, url, headers, body}`, `method` one of `GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE`, `OPTIONS`, within the limits of [`network`](#permissions); answered `{status, headers, body}` (at most 64 of its headers passed on) |
| `run(program, args, cwd)` | `process` | Runs a program in the worktree `cwd`; answered `{status, stdout, stderr}` (no status when a signal ended it) |
| `list-agents()` | `agents` | Every live agent: `{id, state, title, activity}` |
| `notify(title, body)` | `notify` | A notification toast; `title` must not be empty (control and invisible characters show as spaces) |
| `get-setting(key)` | | A setting of `settings`: a boolean, a number or a text; none for a `secret` not set |
| `storage-get(key)` | | The value kept under `key` in the plugin's own store, if any |
| `storage-set(key, value)` | | Keeps `value` under `key` (none removes it): keys of 1–256 bytes without control characters, at most 1,024 keys and 1 MiB in all, in `~/.hive/plugins-data/<id>/`; at most 10 writes a second |
| `refresh-view(id)` | | Renders a view or status item of the plugin again, wherever it is shown (after an event or a timer) |

A host call fails with `denied` (not granted, or past the grant), `unsupported` (`files` and `process` in a remote space, a `secret` without a Keychain), `timeout` (past its own limit or the call's time), or `failed` with why. No host call outlasts the call it is made in.

### Limits

| What | Limit | When passed |
|---|---|---|
| A render or an event; a command or an action | 2 s; 30 s | The call is stopped (`timeout`); the view says the plugin did not answer |
| The code's memory | 128 MiB of linear memory | Growing fails (usually a crash of the code) |
| The process's memory | 256 MiB | The process is ended: a crash |
| Host calls | 100 a second | The process is ended: a crash |
| A host call's arguments | 2 MiB | The host call fails, never sent |
| What Hive copies out of the code's memory at once (a host call's arguments, a call's answer), counting each text and each list's elements | 4 MiB | A crash: "it gave Hive more than 4 MiB at once" (a list of texts that all point at one place counts each time) |
| What the process sends | 16 MiB a second | The process is ended: a crash |
| Crashes | 3 within 10 minutes | The plugin is turned off ("turned off" in Settings → Plugins, with why and **Turn on again**): its commands, views, status items, themes and language servers leave until it is turned on again |
| Processes | 8 plugins at once, those showing a view or status item included | The one idle longest, neither busy nor showing anything, is stopped; when there is none, the new one cannot start ("<name> cannot start: 8 plugins are running, each busy or showing a view") |
| Idle | 5 minutes without a call or a view or status item shown | The process is stopped; the next call starts it again |
| Calls of one plugin waiting | 16 | One more is refused ("busy") |

A new process's first call has 10 s more than its own time (the plugin is compiled first), and a call after a crash or a timeout 2 s more (a new instance starts first); its host calls never get that time: from its first host call on, they end by the call's own time from then.

The process starts at the plugin's first call (never when Hive starts), at a lower priority, and is ended with the service. Inside, the component gets an empty WASI context: no files, sockets, environment variables, arguments or input; clocks and random numbers work, and a sleep never lasts past the call's time. What it prints goes to its log. Every effect is a host call.

## Writing the code in Rust: `hive-plugin`

`hive-plugin` (`crates/hive-plugin` in Hive's repository) is the guest side of the API: the bindings of the WIT, a `Plugin` trait, builders for views and status items, the host calls as Rust functions, and a fake host for tests. Depend on it by a tag of Hive's repository (a Hive release whose plugin API is the manifest's `api`); it is not on crates.io.

```toml
[package]
name = "todos"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
hive-plugin = { git = "https://github.com/hive-ade/hive", tag = "vX.Y.Z" }
```

- **`Plugin`**: `run_command`, `render_view`, `render_status`, `on_action`, `on_event`, each with the call's `Context`, each returning `Err(why)` when it could not; what a plugin does not write answers that it has no such thing. `hive_plugin::export!(MyPlugin)` once in `lib.rs` makes a type that implements `Plugin` and `Default` the component's exports: one value of it answers every call, so it may keep what it learnt between calls.
- **`hive_plugin::view`**: `View::new().with(node)`, nodes from `section(title, children)`, `list(rows)`, `text`, `markdown`, `empty`, `Row::new(label)` (`.detail`, `.icon`, `.badge`, `.state`, `.action(id, label)`), `Table::new(columns).row(cells)`, `Button::new(label, action)` (`.primary()`, `.danger()`), `Progress::percent(label, n)` / `Progress::busy(label)`; `Status::new(text)` (`.icon`, `.tooltip`, `.state`, `.command`). The tree is flattened into the world's list for you.
- **`hive_plugin::host`**: `log`, `list_dir`, `read_file`, `https_request`, `run`, `list_agents`, `notify`, `get_setting`, `storage_get`, `storage_set`, `refresh_view`. A host call's `Error` (`Denied`, `Unsupported`, `Timeout`, `Failed(why)`) turns into words with `?` in a function returning `Result<_, String>`.
- **`hive_plugin::testing::FakeHost`** (on every target but WebAssembly): `FakeHost::install()` makes a fake host for the test's thread, answering from fixtures (`.dir`, `.file`, `.response`, `.program`, `.agents`, `.setting`, `.stored`), refusing what `.deny(Permission::Files)` takes away, and recording every call (`.calls()`, `.storage()`). A call it has no fixture for fails naming the call. So `cargo test` runs natively, without Hive. The fake host checks no grant, limit or manifest: it does not read `hive-plugin.json`, so a call the manifest does not ask for, a path out of the worktree, a host or a program not listed, or a value past a limit succeeds when a fixture answers it. Test how the plugin takes a refusal with fixtures that give one, `Err(Error::Denied)`, `Err(Error::Timeout)` or `Err(Error::Failed(..))`, or with `.deny`.

Build with the `wasm32-wasip2` target, which makes a component:

```sh
rustup target add wasm32-wasip2
cargo test
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/todos.wasm plugin.wasm
```

## A worked example: TODOs

A panel listing the files at the root of the worktree in view that mention TODO, a status item with how many lines do, a "Refresh" command and button, and both shown again when a file is saved. It is `plugins/example-todos` in Hive's repository, built for `wasm32-wasip2` and tested by Hive's CI.

`hive-plugin.json`:

```json
{
  "schema": 1,
  "api": "1.0",
  "id": "todos",
  "name": "TODOs",
  "version": "0.1.0",
  "description": "The files at the root of the worktree that mention TODO.",
  "permissions": { "files": "read" },
  "commands": [{ "id": "refresh", "label": "Refresh" }],
  "views": [{ "id": "todos", "label": "TODOs", "icon": "list", "place": "panel" }],
  "status": [{ "id": "count", "side": "right" }],
  "events": { "file-saved": true }
}
```

`Cargo.toml` is the one above; `src/lib.rs`, with its tests:

```rust
//! TODOs: a panel listing the files at the root of the worktree in view that mention TODO, a
//! status item with how many, a "Refresh" command and button, and both shown again when a file
//! is saved. The worked example of `docs/plugins.md`.

use hive_plugin::host::{self, Level};
use hive_plugin::view::{self, Button, Row, View};
use hive_plugin::{Context, Event, Plugin, Status};

#[derive(Default)]
struct Todos;

/// Each file at the root of `worktree` that mentions TODO, with how many lines do.
fn todos(worktree: &str) -> Result<Vec<(String, usize)>, String> {
    let entries = host::list_dir(worktree, "")?;
    let mut found = Vec::new();
    for entry in entries.iter().filter(|entry| !entry.folder) {
        // A file that is not text, or larger than 1 MiB, is not read.
        let Ok(text) = host::read_file(worktree, &entry.name) else {
            continue;
        };
        let lines = text.lines().filter(|line| line.contains("TODO")).count();
        if lines > 0 {
            found.push((entry.name.clone(), lines));
        }
    }
    Ok(found)
}

/// The view and the status item rendered again, wherever they are shown.
fn refresh() -> Result<(), String> {
    host::refresh_view("todos")?;
    Ok(host::refresh_view("count")?)
}

impl Plugin for Todos {
    fn run_command(&mut self, id: &str, _context: &Context) -> Result<(), String> {
        match id {
            "refresh" => refresh(),
            _ => Err(format!("no command {id}")),
        }
    }

    fn render_view(&mut self, _id: &str, context: &Context) -> Result<View, String> {
        let Some(worktree) = &context.worktree else {
            return Ok(View::new().with(view::empty("No worktree in view")));
        };
        let files = todos(worktree)?;
        if files.is_empty() {
            return Ok(View::new().with(view::empty("No TODOs")));
        }
        let rows = (files.into_iter())
            .map(|(file, lines)| Row::new(file).icon("file").badge(lines.to_string()));
        Ok(View::new()
            .with(view::list(rows))
            .with(Button::new("Refresh", "refresh")))
    }

    fn render_status(&mut self, _id: &str, context: &Context) -> Result<Status, String> {
        let lines: usize = match &context.worktree {
            Some(worktree) => todos(worktree)?.iter().map(|(_, lines)| lines).sum(),
            None => 0,
        };
        Ok(Status::new(format!("{lines} TODOs"))
            .icon("list")
            .tooltip("Lines that mention TODO in the worktree's root files")
            .command("refresh"))
    }

    fn on_action(&mut self, _view: &str, action: &str, _context: &Context) -> Result<(), String> {
        match action {
            // Hive renders the view again after any action: the status item is asked for.
            "refresh" => Ok(host::refresh_view("count")?),
            _ => Err(format!("no action {action}")),
        }
    }

    fn on_event(&mut self, event: &Event, _context: &Context) -> Result<(), String> {
        if let Event::FileSaved(path) = event {
            host::log(Level::Debug, &format!("{path} saved"));
        }
        refresh()
    }
}

hive_plugin::export!(Todos);

#[cfg(test)]
mod tests {
    use hive_plugin::Error;
    use hive_plugin::host::DirEntry;
    use hive_plugin::testing::{Call, FakeHost, Permission};
    use hive_plugin::view::Node;

    use super::*;

    fn at(worktree: &str) -> Context {
        Context {
            host: None,
            worktree: Some(worktree.to_owned()),
        }
    }

    fn entry(name: &str, folder: bool) -> DirEntry {
        let name = name.to_owned();
        DirEntry { name, folder }
    }

    /// A worktree `/w` holding `notes.md` (two TODOs), `main.rs` (none), a large file and a
    /// folder.
    fn worktree() -> FakeHost {
        let host = FakeHost::install();
        let entries = vec![
            entry("big.bin", false),
            entry("main.rs", false),
            entry("notes.md", false),
            entry("src", true),
        ];
        host.dir("/w", "", Ok(entries))
            .file(
                "/w",
                "big.bin",
                Err(Error::Failed("larger than 1 MiB".into())),
            )
            .file("/w", "main.rs", Ok("fn main() {}\n".into()))
            .file("/w", "notes.md", Ok("TODO: one\ndone\nTODO: two\n".into()));
        host
    }

    #[test]
    fn the_panel_lists_the_files_that_mention_todo() {
        let _host = worktree();
        let view = Todos.render_view("todos", &at("/w")).unwrap();
        let row = Row::new("notes.md").icon("file").badge("2");
        let expected = View::new()
            .with(view::list([row]))
            .with(Button::new("Refresh", "refresh"));
        assert_eq!(view, expected);
    }

    #[test]
    fn the_panel_says_when_there_is_nothing() {
        let host = FakeHost::install();
        host.dir("/w", "", Ok(vec![entry("main.rs", false)])).file(
            "/w",
            "main.rs",
            Ok("fn main() {}\n".into()),
        );
        let view = Todos.render_view("todos", &at("/w")).unwrap();
        assert_eq!(view.nodes, [Node::Empty("No TODOs".into())]);
        let none = Context {
            host: None,
            worktree: None,
        };
        let view = Todos.render_view("todos", &none).unwrap();
        assert_eq!(view.nodes, [Node::Empty("No worktree in view".into())]);
        assert_eq!(Todos.render_status("count", &none).unwrap().text, "0 TODOs");
    }

    #[test]
    fn the_status_item_counts_the_lines() {
        let _host = worktree();
        let status = Todos.render_status("count", &at("/w")).unwrap();
        assert_eq!(status.text, "2 TODOs");
        assert_eq!(status.command.as_deref(), Some("refresh"));
    }

    #[test]
    fn without_files_granted_it_says_why() {
        let host = worktree();
        host.deny(Permission::Files);
        let denied = Todos.render_view("todos", &at("/w")).unwrap_err();
        assert_eq!(denied, "not granted");
        assert!(Todos.render_status("count", &at("/w")).is_err());
    }

    #[test]
    fn refresh_and_a_saved_file_render_both_again() {
        let host = FakeHost::install();
        Todos.run_command("refresh", &at("/w")).unwrap();
        Todos
            .on_event(&Event::FileSaved("notes.md".into()), &at("/w"))
            .unwrap();
        Todos.on_event(&Event::WorktreeShown, &at("/w")).unwrap();
        Todos.on_action("todos", "refresh", &at("/w")).unwrap();
        let refresh = |id: &str| Call::RefreshView { id: id.into() };
        let log = Call::Log {
            level: Level::Debug,
            message: "notes.md saved".into(),
        };
        let both = [refresh("todos"), refresh("count")];
        let calls = [&both[..], &[log], &both, &both, &[refresh("count")]].concat();
        assert_eq!(host.calls(), calls);
        assert!(Todos.run_command("other", &at("/w")).is_err());
        assert!(Todos.on_action("todos", "other", &at("/w")).is_err());
    }
}
```

Build it, then try it from a folder that holds only the plugin's files (Hive reads the whole folder, and the crate's `target` would pass its limits):

```sh
cargo test
cargo build --release --target wasm32-wasip2
mkdir -p ~/plugins-dev/todos
cp hive-plugin.json ~/plugins-dev/todos/
cp target/wasm32-wasip2/release/todos.wasm ~/plugins-dev/todos/plugin.wasm
hive plugin check ~/plugins-dev/todos
hive plugin dev ~/plugins-dev/todos
```

Hive shows the install dialog ("Read files in your projects' worktrees"); once installed, **TODOs** is in the right panel's rail and "0 TODOs" in the status bar. Copy a new build into the folder and Hive loads it again. To publish it, commit `hive-plugin.json` and the built `plugin.wasm` at the root of a repository, tag it `v0.1.0`, and install it with **Install from Git…** (a repository's `.git` is not counted; its other files are).

## A second example: Docker

`plugins/example-docker` in Hive's repository is a plugin that runs a program: a **Containers** panel listing the Compose containers of the worktree in view, each with a **Restart** button, a status item with how many are running ("2 running"), and both rendered again every 30 seconds (`"events": { "timer": 30 }`). Its manifest asks `"process": ["docker"]`; the command "Docker: Restart container…" has `"view": "containers"`, so it only opens the panel, and a click on the status item runs it.

- It lists with `run("docker", ["compose", "ps", "--all", "--format", "json"], worktree)`. Compose prints a JSON array (before 2.21) or an object a line (since): the plugin reads both, and takes what docker prints as untrusted: fields it does not know are ignored, and output it cannot read, a missing Compose file, a failed or missing `docker` are shown in the panel (and the status item's tooltip) as a message, never a crash. Of a failure it shows docker's first error line, past Compose's warnings (`WARN[…]`, `level=warning`).
- Compose looks for its file in the folders above the worktree too, so a worktree without one of its own would list the main checkout's project: the plugin shows only the containers whose `com.docker.compose.project.working_dir` label is the worktree, and without any, the worktree has no Compose project.
- A row's Restart is the action `restart:<service>` (a service of several containers shows each by its container's name). The plugin lists the containers again and restarts only a service of the worktree's project listed now, by a name Compose could have given (letters, digits, `_`, `.`, `-`, never starting with `-`, at most 128 bytes), after `--`: `docker compose restart -- <service>`.
- Its tests use the fake host's `.program` fixtures for docker's answers; Hive's CI also builds it and loads it into `hive-plugins` with a fake `docker` on the `PATH`.

## Versions

The manifest's `api` is the plugin API it was built for. Hive with plugin API 1.y runs every plugin of `1.x` with x ≤ y: a new host call or contribution is a new minor version, which an older plugin never sees. A plugin asking for a newer minor than the running Hive is refused at install ("needs Hive with plugin API 1.3"). Within 1.x nothing a plugin uses changes: a host call's signature, a type's fields, a view node's meaning, a layout id (an element that goes away keeps its id, doing nothing), a theme key or a permission. Limits may be raised within 1.x, never lowered.

**1.1** added the key `languages`, and nothing else: the code's world is still `hive:plugin@1.0.0`, and a 1.0 plugin is read as before. A Hive with plugin API 1.0 does not load a 1.1 plugin: it lists it with "needs Hive with plugin API 1.1: this one runs 1.0". Write `"api": "1.1"` only with `languages`.
