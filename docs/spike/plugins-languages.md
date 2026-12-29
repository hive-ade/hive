# Spike 37.20: Plugins in one click, and languages as plugins

Design task 37.20 (`TODO.md`); 38.21 builds it once the human approves. Written 2026-12-27 against `main` at `5835f8ed`; revised the same day after a security review (§11.5). No product code changed.

**The screens:** [`plugins-languages/index.html`](plugins-languages/index.html), one file that works offline, in Hive Dark and Hive Light. The first window on it is a working prototype.

Two approved decisions change here, marked **CHANGES** where they appear and listed in §12: "never downloaded" (28.15 §6; `plugins.md` §5.3) and "no catalogue at 1.0" (`plugins.md` §7.3, Q2). Questions for the human: §14.

## 1. The proposal

- **One window, "Plugins"**, opened from the palette, the app's menu and a line in Settings. Left: what needs you, what is installed, what is available, with a search. Right: the plugin's page. Install is on the page, where what the plugin can do is in view, so one click is enough and there is no second dialog.
- **The list is a signed file in a GitHub repository** that the human merges into. Hive carries a copy, so it can be browsed offline. No server of Hive's.
- **Every language is a plugin.** A language plugin is data: which files, which server, where the server comes from and its hash. No plugin code runs for it.
- **TypeScript and JavaScript come with Hive**, on TypeScript 7's own native server. Node is never needed. The app's download grows from 52.1 to about 74.4 MB.
- **Next: Python (`ty`), Rust, Deno, Go.** They need no Node either. Go is the exception to "one click": Go publishes no ready-made `gopls`.
- **A server is downloaded only by a click**, at a version and SHA-256 written in the signed list. The service itself still does no network.
- **Opening a file** of a language without its plugin offers it once, in the line under the file's header.
- **A server that can run a project's code asks once for each project and language.** For TypeScript and Python, macOS can hold the server to reading the project and nothing else, by a sandbox that denies everything not listed (§6.4). Only there could they start without a question; whether they do is question 3. **A project the user refused starts nothing.**
- **Cost: 55 points, not the 21 reserved** (§13).

## 2. What is hard today

Walked on the mock transport with headless Playwright (WebKit for the pictures, Chromium for the keyboard), in both Hive themes. Pictures: the page, "What is hard today".

| Screen | What is hard | What the design does |
|---|---|---|
| Finding | Nothing shows what exists. Palette: "language", "extension", "server" find nothing; "plugin" finds only "Check for updates" | The list; palette entries "Plugins…" and "Install language support: Rust" |
| Install | Five steps (Settings, Plugins, a button, a URL or folder typed, "Fetch…" or "Check…"), then a dialog. "Tag" is a word for authors | Two clicks from the window: the row, Install. The folder and Git forms stay, behind "Install from folder or Git…" |
| The install dialog | "Adds 2 commands, 2 views, 1 status item, code": counts, not uses. No author, licence or size | The page says what it adds in words, who made it, licence, size, source |
| Permissions | Clear since R32.5.7, but the longest sentence is the label of a checkbox | A short label and the warning under it. The service still writes both |
| Update | A button that asks the network each time; nothing marks a waiting update elsewhere. It names a new permission but not what changed | "Needs you" at the top; "Update all" for those asking nothing new; a line of notes from the list |
| A plugin turned off by Hive | The switch still shows On; the reason is under the permissions; "Turn on again" is at the bottom | The problem comes first on the page, with its action. One Turn on / Turn off button, never contradicting it |
| Remove | Clear: says what is deleted, opens on Cancel | Kept, with the size freed |
| Language servers | A table of program names. "Not found on PATH" has no action; in the editor "Install a server" opens a web page | The table goes away (§9) |
| 640 × 500 | One plugin and a half in view | One side at a time: the list, or the page |

Found while reading, and true today: **in an allowed project, TypeScript 7's server runs `npm` on its own** to fetch type packages (§3.2). Hive says it never installs anything; this does. It is not a new way to run code (the project is allowed, and the call has `--ignore-scripts`), but it uses the network unannounced. **The small fix ships apart, in task 37.21:** Hive answers the server's `js/ts` settings with `automaticTypeAcquisition` disabled. This design keeps that answer for every TypeScript 7 server, the project's own included.

## 3. The servers

### 3.1 Facts, checked on 2026-12-27

Sizes in MB (10⁶). "Down" is the archive, "on disk" what it unpacks to. I downloaded and unpacked the Mac arm64 builds of TypeScript, rust-analyzer, ty, Pyrefly and Deno; the other sizes are what the registry or release lists.

| Server | Version | Licence | Mac arm64 down / on disk | Mac x64 · Linux arm64 · Linux x64 (down) | Needs | Proof of origin |
|---|---|---|---|---|---|---|
| TypeScript 7 `tsc --lsp --stdio` [1] | 7.1.2 | Apache-2.0 | 10.7 / 30.2 (`tsc` 26.3) | 11.6 · 10.2 · 11.2 | nothing | npm registry signature and sha512; the GitHub asset is the same file (same SHA-256); binary signed by Microsoft; no attestation |
| rust-analyzer [2] | 2026-12-21 | MIT or Apache-2.0 | 14.6 / 39.6 | 15.3 · 15.3 · 15.8 | `cargo`, `rustc` | GitHub's SHA-256 digest only; ad-hoc signature; release not immutable |
| ty [3] | 1.5.0 | MIT | 14.9 / 30.9 | 15.2 · 15.3 · 17.7 | nothing | GitHub attestation, `.sha256` files, immutable release; signed by OpenAI OpCo, LLC |
| Pyrefly [4] | 1.5.3 | MIT | 15.6 / 32.4 | 16.3 · 15.9 · 17.4 | the project's Python | `.sha256` files; ad-hoc signature |
| Deno `deno lsp` [5] | 2.9.10 | MIT | 39.6 / 83.9 | 44.1 · 40.8 · 43.0 | nothing | GitHub attestation, `.sha256sum` files, immutable release; signed by Deno Land Inc. |
| gopls [6] | 0.25.0 | BSD-3-Clause | none published | none | Go, to build it and to run it | Go's module checksums, when `go install` builds it |
| pyright, basedpyright [7] | 1.1.414, 1.40.3 | MIT | 19.5, 27.9 on disk | same | Node | npm signature |
| postgres-language-server [8] | 0.28.2 | MIT | 26.5, not compressed | 27.2 · 26.8 · 28.9 | nothing | GitHub's digest |
| Eclipse JDT LS (Java) [9] | not checked | EPL-2.0 | not checked | not checked | Java 25 | not stated on its page |

YAML, HTML/CSS/JSON (`vscode-langservers-extracted`), Bash, Prisma and Tailwind servers are published as npm packages for Node [7]. Hive offers none of them: carrying Node would add a runtime for each host. These languages keep their highlighting and text matches.

`TODO.md` says 26 MB for TypeScript: that is the binary; with its library files it is 30.2 MB.

Sources: [1] `registry.npmjs.org/@typescript/typescript-darwin-arm64`, `github.com/microsoft/TypeScript/releases/tag/v7.1.2` · [2] `github.com/rust-lang/rust-analyzer/releases/tag/2026-12-21` and its `Cargo.toml` · [3] `github.com/astral-sh/ty/releases/tag/1.5.0`, `docs.astral.sh/ty/features/language-server` · [4] `github.com/facebook/pyrefly/releases/tag/1.5.3`, `pyrefly.org/en/docs/IDE-features` · [5] `github.com/denoland/deno/releases/tag/v2.9.10` · [6] `proxy.golang.org/golang.org/x/tools/gopls/@latest`, `go.dev/gopls` · [7] `registry.npmjs.org/<package>/latest` (`engines.node`) · [8] `github.com/supabase-community/postgres-language-server/releases` · [9] `github.com/eclipse-jdtls/eclipse.jdt.ls`.

### 3.2 What each one runs, tested

A small LSP client opened a file in a temporary project with a temporary `HOME`. The `PATH` held fake `npm`, `node`, `python`, `uv`, `git`, `cargo` and `rustc` that only wrote down that they were called. A list of fakes finds only what it lists: the first round had no `uv` and missed ty's call.

| Server | Programs it started, with nothing holding it | In §6.4's sandbox |
|---|---|---|
| TypeScript 7.1.2 | `npm install --ignore-scripts types-registry@latest`: for a loose `.js` file, and in a project whose `tsconfig.json` turns `typeAcquisition` on. With `automaticTypeAcquisition` disabled: none, in both | works, starts nothing |
| ty 1.5.0 | **`uv workspace metadata …`, when the project's `ty.toml` says `[project-manager] project = "uv"`.** The program also holds the text of a `uv sync` call, which I did not see run. None otherwise, with a `.venv` too | works, starts nothing |
| Pyrefly 1.5.3 | the project's `.venv/bin/python` | not tried |
| rust-analyzer | `rustc` and `cargo`, several times. Without `cargo`: "Failed to load workspaces" and no references | cannot: it needs `cargo` |
| Deno 2.9.10 | none | not tried |

- **So no server is trusted to run nothing: a project's own settings can make ty run a program.** Only the sandbox makes the sentence true.
- **Without a sandbox both read outside the project.** A repository's `import "../secret/creds.json"` put that file's keys in a TypeScript error; ty's `extra-paths` resolved a value from a Python file outside. In §6.4's sandbox both are "cannot find module".
- TypeScript 7.1 can also run **content mappers**, commands that packages declare for `.vue`-like files. Its source runs them only when the client sends `runExternalCode: true` (`tsc/internal/project/session.go`). Hive sends no such option, and must never.
- rust-analyzer's own book says it "assumes that all code is trusted": build scripts and macros run by default, and `rust-toolchain.toml` or `.cargo/config` can replace `rustc` (`rust-analyzer.github.io/book/security.html`).
- A project's own `node_modules/@typescript/…/tsc` is a program the project brings: running it is running the project's code, whatever the version.

### 3.3 Which languages, and which server

File endings under `~/Development`, names and counts only, dependency and build folders left out. 25 checkouts; worktrees of one repository may count more than once.

| Language | Files | Checkouts | Plan |
|---|---|---|---|
| TypeScript, JavaScript | 28,397 | about 16 | **Comes with Hive**: TypeScript 7 |
| SQL | 2,567 | 12 | Next after the first set: `postgres-language-server`, if the SQL is Postgres (I did not open the files) |
| Python | 367 | 11 | **First set**: ty |
| Java | 603 | 1 | Not now: needs Java 25 installed |
| Rust | 272 | 1 | **First set**: rust-analyzer |
| Deno (`deno.jsonc`) | 1 | 1 | **First set**: the project picks it, as `TODO.md` asks |
| Go | 0 | 0 | First set, because `TODO.md` names it; it costs little |
| CSS, HTML, YAML, JSON, Prisma, shell | about 900 | up to 22 | Highlighting only: their servers need Node |

- **Python: ty.** It needs no Node, works in the sandbox and has every feature Hive uses (definition, references, highlights, hover, completion, symbols, diagnostics). Pyrefly runs the project's Python; pyright and basedpyright need Node. I did not compare how right their type errors are.
- **TypeScript below 7.** TypeScript 7 reads those projects, but gives hard errors for `baseUrl`, `moduleResolution: node` and `target: es5` (`devblogs.microsoft.com/typescript/announcing-typescript-7-0`). So where the project's installed `typescript` is below 7, definitions, references and hover work, and errors are hidden, with a line that says so and "Show errors". `tsserver` plugins and Vue/Svelte/Astro files are not covered.
- **Go.** The plugin uses the `gopls` on the `PATH` or in Go's `bin` folder. Without one it shows the command `go install golang.org/x/tools/gopls@v0.25.0` with Copy. Hive does not run it: that would be a build, not a checked download.

### 3.4 What picks the server for a file

1. The user's own `code.servers`, if one matches. It wins, as today.
2. A **marker**: the nearest folder above the file, inside the worktree, holding a file some language plugin names (`deno.json`, `deno.jsonc`). In a Deno folder TypeScript's server stays silent, since it would report false errors. A worktree can use both, one per subfolder.
3. The language plugin whose `files` match.

Then, within the plugin, the program:

1. The one chosen on its page ("on this Mac"), for an install that already used one (§9).
2. The project's own TypeScript 7, only in a project where the user allowed TypeScript: it matches what the project builds with.
3. The plugin's own.

## 4. The language plugin

### 4.1 Its manifest

It is today's `hive-plugin.json` with **one new key, `languages`**, so the plugin API becomes **1.1**. Every 1.0 plugin works unchanged, `servers` included: that key keeps meaning "a program you already have, granted through `process`". An older Hive refuses a 1.1 plugin with today's message.

```json
{
  "schema": 1, "api": "1.1", "id": "rust", "name": "Rust", "version": "1.0.0",
  "description": "Definitions, references, completion, types and errors in Rust files, by rust-analyzer.",
  "authors": ["Hive"], "repository": "https://github.com/hive-ade/plugins",
  "languages": [{
    "id": "rust", "name": "Rust", "files": ["*.rs"], "markers": [],
    "server": {
      "name": "rust-analyzer", "version": "2026-12-21",
      "license": "MIT OR Apache-2.0", "home": "https://rust-analyzer.github.io",
      "args": [], "access": "project",
      "needs": [{ "program": "cargo", "name": "Rust", "url": "https://www.rust-lang.org/tools/install" }],
      "existing": ["rust-analyzer"],
      "get": {
        "darwin-arm64": {
          "url": "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-21/rust-analyzer-aarch64-apple-darwin.gz",
          "format": "gz", "size": 14555362, "unpacked": 39607376, "program": "rust-analyzer",
          "sha256": "eb71f5344cb3ab3c91ebd392390388d829c82fe2629a421871cc7247534aad7d"
        }
      }
    }
  }]
}
```

| Key | Meaning and limits |
|---|---|
| `languages` | At most 8. `files` as in `code.servers`; `markers` at most 8 file names |
| `server.access` | `"project"`: it may run programs and use the network, so it needs the project's permission. `"read"`: it works inside §6.4's sandbox. Required, with no default |
| `server.team` | The Apple Team ID that must have signed the Mac program, where the publisher signs (§6.1) |
| `server.needs` | At most 4 programs looked for on the login `PATH`; `url` is `https` and opened only by a click |
| `server.existing` | Names a server the user may already have; never run without that choice or §9's migration |
| `server.project` | A path inside the project to prefer (TypeScript 7's) |
| `server.init` | JSON for `initialize`, at most 4 KiB. `runExternalCode` is refused by name |
| `server.get` | By platform: `darwin-arm64`, `darwin-x64`, `linux-arm64`, `linux-x64`. `size` 1 byte to 128 MiB, `unpacked` at most 384 MiB, `sha256` 64 lower-case hex digits, `format` `gz`, `tar.gz` or `zip`, `program` a relative path with no `..` |

### 4.2 What only the list may say

**Permission sentences are Hive's.** No key of the manifest describes what a server may do; the page and the question use §6.5's sentences, chosen by `access`.

**Only plugins of Hive's list, and those that come with Hive.** A server is native code outside the WebAssembly sandbox. From a folder or a Git URL, a manifest with `get` is refused: "Only plugins of Hive's list may download a program". `hive plugin dev` accepts it only for a file already on disk, so an author can test without a hole for everyone.

In a folder or Git plugin the rest of `languages` is also limited:

- `access: "read"` is refused: it could start without a question.
- A program named by `existing` needs the `process` grant for that name, as `servers` does today (`Plugins::servers`). Else `existing` with `args` would run a program nobody granted.

### 4.3 What comes with Hive, and the app's size

- The app bundles TypeScript's **published archives, unchanged**, for both Mac architectures: 10.7 + 11.6 = 22.3 MB. The first time it is needed, the right one is checked and unpacked into the same folder as a downloaded one. "Preinstalled" is the normal install with the archive already there: one code path, Microsoft's signature intact.
- Measured on v0.41.0: the installed app is 102 MB, the update download 52.1 MB. They become about **124 MB** and **74.4 MB**, plus 30 MB in `~/.hive/servers` on first use.
- Alternatives: Apple silicon only (+10.7 MB; an Intel Mac would need a click, against "it works on opening"); a joined universal binary (about +58 MB installed, and Microsoft's signature is lost).
- Its licence and notice files join the app's `licenses/`.
- It updates with the app, or from the list by a click, whichever is newer. Removed, it stays removed across updates, and is offered once again like any language. Installing it again needs no network.

## 5. The plugin list

**CHANGES** `plugins.md` §7.3 and Q2: it takes the "later option without a server" written there.

- **Where:** a public repository, `hive-ade/plugins`. `plugins/<id>.json` per entry, written by people; `index.json`, built by CI, read by Hive.
- **An entry:** the whole manifest; for a plugin with files, its Git URL, tag **and commit id**; the kind (language, theme, tool); one line of notes for the version; when it was added; `withdrawn`, if it was.
- **What the page shows is computed by the service from that manifest**, with the same code as today's dialog. An author cannot describe permissions in their own words. At install the fetched manifest must be byte for byte the listed one, and the commit the listed commit; else nothing is installed.
- **Who can add:** anyone, by a pull request. CI clones the commit, runs `hive plugin check`, downloads each `get`, compares sizes, hashes and Team IDs, and checks that the licence allows use and redistribution. **The human merges.** For a language plugin CI also verifies the origin where one exists (npm signature, GitHub attestation). For `access: "read"` it records **every** program the server starts (`strace -f -e trace=execve` on Linux, not a list of fakes) on projects that try to make it start one, and runs §6.4's checks on a Mac.
- **That CI runs strangers' code**, so its jobs have no secret, a read-only token and no cache shared with the signing workflow.
- **Signed:** `index.json`'s first line is a minisign signature of the rest. `minisign-verify` is already in the lockfile, through the updater.
- **The key.** It is not the updater's. It is a secret of a protected GitHub environment. An environment alone is not enough: whoever approves a run gives the key to whatever workflow that run holds. So:
  - `main` is protected, and a change under `.github/` needs the human's review;
  - the environment accepts only `main`;
  - one job does nothing but sign: actions pinned by commit, no plugin's code, no package installed. The job before it prints the difference between the live list and the new one, and the human reads that before approving.
- **If the key is stolen,** the thief can offer a server or plugin from an allowed host, and a click would run it. The updater's key, also in GitHub, can already replace the whole app, so this adds a second key of the same weight, not a new kind of trust. Hive carries a second public key whose private half never touches GitHub: the human keeps it offline. The answer to a theft is a new Hive release without the first key, and the next list signed with the second.
- **Not older than what is known:** the file has a growing `serial`; a lower one is refused. A list older than 14 days shows its date in words.
- **When it is read:** when the window opens, at most once an hour; on "Try again"; and **on every Install and Update, the editor's included, always anew**. If that read fails, nothing is installed. Whether also once a day is question 6. Opening a file never asks the network: the offer uses the copy on disk, and the click checks it.
- **One exception:** TypeScript's own archive inside the app installs offline, unless the last list Hive read withdrew it.
- **Limits:** 2 MiB, 512 entries, `https`, 15 s. Texts bounded, control and bidirectional characters removed, shown as plain text.
- **Withdrawing:** an entry gets `withdrawn {date, reason, versions}` and stays in the file. Hive then turns the plugin off, stops its server or code, and shows why with Remove. It never deletes by itself, and there is no "turn on anyway".
  - A withdrawn version is refused from its Git address too, by repository and id. A copy under another address is not recognised; its page says "not in Hive's list".
  - A connected remote host is told at once: it stops the server and refuses to start it. A host not connected is told first thing at its next connection, before any file is opened. A host's servers start only for a connected app.
- **Hive's delay:** a withdrawal reaches an install only when the list is read. That is the reason for question 6.

## 6. Downloading, keeping, starting

### 6.1 The download

- **Only by a click**: Install, Update, "Update all", or Try again. Never by opening a file, starting Hive or reading the list.
- **By whom:** `hive-plugins fetch`, a one-shot child process of the binary that already holds the HTTP client. The service still does no network.
- **From where:** the hosts are in Hive's code, not in the list: `registry.npmjs.org` and `github.com` releases (with GitHub's own redirect host). Another host needs a new Hive.
- **Checks, in order:** `https` only; at most 5 redirects, **each one's host checked** against the fixed list and never a private address (today's client follows none, `net.rs`); stop at `size` bytes; the byte count; the SHA-256. Only then is it unpacked, from the same open file that was hashed.
- **Unpacking:** regular files and folders only. A link, a device, an absolute path, `..`, or two names that are the same or differ only in case refuse the whole archive. At most 512 files and `unpacked` bytes. Files 0400, the program 0500, the folder 0700.
- **Limits:** 10 minutes, 30 s without a byte, two downloads at a time, one for each plugin and platform (a second click joins the first). Cancel deletes what arrived.
- **The publisher, where there is one:** on a Mac, before the first start, `codesign --verify` with the entry's Team ID (TypeScript `UBF8T346G9`, ty `2DC432GLL2`, Deno `2H4KBF436B`; tried on TypeScript's). rust-analyzer has no publisher's signature: **its hash in the signed list is the only check.**
- **macOS does not check these files for us.** Gatekeeper looks at files marked as quarantined. The ones I downloaded without a browser had no such mark, and Hive's own client would set none either. Task a tries whether Hive should.
- **No setting or button skips a check.**

### 6.2 Where it is kept

`~/.hive/servers/<plugin>/<platform>-<first 12 of the sha256>/`, not inside the plugin's folder, whose limit is 64 MiB and which updates replace. It is written in a hidden folder and renamed into place. At start, a folder that no installed plugin names and any leftover download are deleted.

### 6.3 Updating, removing, offline

- **Updating** installs the new version beside the old. A running server keeps the old one until it stops or the user restarts it; then the old one is deleted. Going back is a newer list entry that names the older version.
- **"Update all"** leaves out a plugin that asks for a new permission, or whose server changes from `read` to `project`.
- **Turning off** stops its servers and keeps the files. **Removing** also deletes them. The allowed projects stay in the settings.
- **Offline:** everything installed works; the list shows Hive's copy; Install fails with its reason and Try again.

### 6.4 Starting a server

What a server may do depends on the user's answer for that project and language (§6.5):

| The user's answer | `access: "project"` (Rust, Deno, Go, a program already on this Mac) | `access: "read"` (TypeScript, ty; the plugin's own copy) |
|---|---|---|
| Never asked | Asks, starts nothing | macOS: starts **in the sandbox** if question 3 is yes, else asks. A remote host, or a sandbox that fails: asks |
| Allowed | Starts with the login `PATH`, as today | The same, without the sandbox; the project's own TypeScript 7 is used if there is one |
| Refused | **Nothing starts** | **Nothing starts**, in the sandbox either |

**The sandbox denies everything that is not listed.** This is the whole profile, given to `/usr/bin/sandbox-exec -f` with the four paths as `-D` parameters, resolved to their real paths. (The one in use is `crates/hive/src/code/sandbox/server.sb`, held by a test to `approved.sb` beside it; this is the text as it was approved.)

```scheme
(version 1)
(deny default)
; Itself: its program, its threads, its own signals.
(allow process-exec (literal (param "PROGRAM")))
(allow signal (target self))
(allow sysctl-read (sysctl-name-prefix "hw.") (sysctl-name-prefix "kern.os") (sysctl-name "kern.hostname" "kern.version"))
; What it may read: the worktree, its own files, its cache.
(allow file-read*
  (subpath (param "WORKTREE"))
  (subpath (param "SERVER"))
  (subpath (param "CACHE")))
; What macOS needs to start any program.
(allow file-read*
  (literal "/")
  (subpath "/usr/lib")
  (subpath "/System/Library")
  (subpath "/System/Volumes/Preboot/Cryptexes/OS")
  (literal "/dev/null") (literal "/dev/urandom"))
(allow file-map-executable (subpath "/usr/lib") (subpath "/System/Library") (subpath (param "SERVER")))
; Names only, of the folders above the three: to resolve a path, not to list or read.
(allow file-read-metadata (path-ancestors (param "WORKTREE")) (path-ancestors (param "SERVER")) (path-ancestors (param "CACHE")))
; What it may write: its cache.
(allow file-write* (subpath (param "CACHE")) (literal "/dev/null"))
```

Tried on 2026-12-27 on macOS 27.2.1 with Apple silicon, with the real TypeScript 7.1.2 and ty 1.5.0, and with a small C program that tried each thing itself:

| Tried | Result |
|---|---|
| Read, or ask about, a file outside; list the folder above or `/Users`; read through a link inside the project | refused |
| Write in the project | refused |
| Start `/bin/sh`; `fork`; signal another process | refused |
| Connect to this Mac by TCP, or to a Unix socket | refused |
| Reach system services: Launch Services (a way to start programs from outside), the pasteboard, the keychain's, file events | refused |
| Read outside, from a project folder named to break out of the profile (`x") (allow default) …`) | refused |
| TypeScript on this repository | the same 2,825 references as without it |
| ty with a `.venv`, a package in it, the standard library | right |
| **Read another program's arguments and environment**, given its process number | **not refused** |

- **What is left open.** That last line: environments can hold tokens. It was not refused under any profile that lets the servers start. A server does not do this by itself; a repository would first have to break into the server through a bug, and with no network and no other program I found no way to send out what it reads. The names in `/` can also be listed.
- **What it breaks.** A package linked from outside the worktree (`npm link`, a shared `node_modules`, an editable install elsewhere) is "cannot find module". The page says it, with "Allow TypeScript in shop", which starts it without the sandbox. Go to definition in Python's standard library opens ty's own stubs.
- **Changes on disk.** In the sandbox TypeScript cannot use macOS's file events and kept showing old errors after a file changed; ty never watches by itself, sandbox or not. So Hive must say it can watch files and send `workspace/didChangeWatchedFiles` from its own watcher. Tried with both in the sandbox: errors were right within a second. It serves every server, not only these.
- **The cache** is one folder for each project and server, in `~/.hive/cache/servers`, so one repository cannot poison another's. At most 256 MiB each; deleted with the project or the plugin.
- `PATH` is one empty folder. `sandbox-exec` is marked deprecated in its manual; if it is missing or fails, Hive asks, and never starts the server without it.
- **Not tried:** from Hive's service or the signed app, on an Intel Mac, on another macOS. Task b2 repeats this table as tests.

Everything else of 28.15 §6.3 stays: one per worktree, the limits, restarts, `nice`, the bounded output.

### 6.5 The project's permission

Today one answer covers every language of the project, those installed later included, and "Not now" is stored as a refusal. The design is stricter:

- **One answer for each project and language**, in a new key `projects.<id>.code_languages` (`{"rust": true, "deno": false}`). Installing a plugin allows nothing.
- `projects.<id>.code: false`, today's refusal, stays and **wins over everything**: no server of any language, sandbox or not, and no offer.
- The buttons are "Allow" and "Don't allow", since the answer is kept. Both can be changed on the plugin's page and in Settings, for a project that was never asked too.
- **The sentences are Hive's**, the same for every plugin:

| Where | Sentence |
|---|---|
| The question | "Rust's server can run this project's code and any program, as you. Allow it in shop?" |
| The page, `project` | "In a project you allow: the project's code and any program, as you" |
| The page, `read`, on this Mac | "Reads the project's files. macOS stops it from reading your other files, starting programs and using the network" |
| The question, `read`, on a remote host or without the sandbox | "Nothing limits Python's server on devbox: it can read your files and run programs there, as you. Allow it in shop?" |

## 7. In the editor

One line under the file's header, where today's question is. It never takes the focus. The service decides the state; the app shows it.

| State | Line | Actions |
|---|---|---|
| Ready | nothing | |
| No plugin | "Rust can show definitions, references and errors here." | Install, 14.6 MB · Not now |
| Installing | "Installing Rust: 6.1 of 14.6 MB" | Cancel |
| Project not asked | "Rust's server can run this project's code and any program, as you. Allow it in shop?" | Allow · Don't allow |
| Refused | nothing; the page and Settings show it | |
| Toolchain missing | "Rust needs cargo, which is not on your PATH." | How to install Rust · Check again |
| Go without gopls | the command | Copy · Check again |
| Withdrawn since the copy on disk | "Rust was withdrawn from Hive's list", with the reason | Open Plugins |
| Failed | what happened, in one sentence | Try again · Open Plugins |
| Older TypeScript | "Read with TypeScript 7.1; this project uses 5.9, so its errors are hidden." | Show errors |

- **Once** means once for each language on this Mac: it is recorded when the line is first shown, in `~/.hive/plugins.json`, not when it is answered. The palette's "Install language support: Rust" and the window remain.
- Only languages in the list are offered; a file of an unknown language shows nothing.
- With several files open, one line shows, in the file in view.
- A teammate in a shared service sees none of these lines and can ask for none of it.

## 8. Remote hosts

**CHANGES** `plugins.md` §4.7 ("never uploaded to a remote") for a language's server only.

- The host's service runs the servers, as today, and looks first for one on the host's `PATH`. The app tells it which language plugins are on, as data; the host checks that data as if it came from a stranger.
- Without one, the line says "Rust is not on devbox. This Mac downloads it and sends it over ssh", with "Install on devbox, 15.8 MB".
- **The Mac downloads and checks** the Linux archive, then sends it as it already sends `hive`: a fixed command. Today's first line of its input is the size and the SHA-256; it gains the plugin's id and the platform. **Nothing of the plugin is ever part of the ssh command.** The host's own `hive` checks the id's form, that the platform is its own, the size and the hash, and unpacks by §6.1's rules into its `~/.hive/servers`.
- Why not download on the host: `hive-linux-*` has no HTTP client, and many hosts cannot reach the internet.
- **There is no sandbox there, so every language asks**, TypeScript and Python too, with §6.5's last sentence. The answer is the host's own, as today. TypeScript is not bundled for Linux: its first use on a host is that click (11.2 MB).
- Removing a plugin removes it from the connected hosts; one not connected is cleaned at its next connection. **A joined teammate's Hive is never written to.** Plugin code stays on this Mac.
- A host whose system cannot start the program (an old glibc, musl) shows the program's own error and falls back to text matches.

## 9. What happens to today's settings and installs

The rule: **what works today works after the update, without a click.**

| Today | After |
|---|---|
| TypeScript 7 in the project | The same program, in an allowed project |
| A server on the `PATH`, in a Hive with an allowed project (`rust-analyzer`, `pyright-langserver`, `gopls`, `typescript-language-server`, `vtsls`) | The plugin is there and on, with "on this Mac" chosen. Nothing is downloaded. Its page offers Hive's own |
| No server for the language | The offer, once |
| `code.off: ["rust"]` | Rust's plugin off if there is one, else its offer counts as answered |
| `code.off`, as a key | Hive goes on writing it from the plugins' switches, for an older Hive. The rule "a plugin never turns on a language the user turned off" (`discover::view`) follows the switch, so a 1.0 plugin with `*.rs` cannot turn Rust back on |
| `code.diagnostics_off` | Kept. The control moves to the plugin's page |
| `code.servers` | Kept, and still wins. Settings counts them and opens the file |
| `code.max_servers`, `memory_mib`, `idle_minutes` | Kept, in Settings → Code |
| `projects.<id>.code: false` | Kept: nothing starts |
| `projects.<id>.code: true` | Allowed for the languages whose server was there at the change, and for TypeScript. A language added later asks. The key stays as it was, for an older Hive |
| Plugins from a folder, Git or `dev` | Kept with their grants. One whose Git URL and id are in the list is joined to its entry at its next update |

- The change runs once, is recorded in `plugins.json`, and writes `settings.json` as any save does (#47). If it fails, nothing is changed and it is tried at the next start.
- An older Hive opened afterwards finds servers and refusals as they were.
- **Settings:** the "Language servers" table goes away. "Code intelligence" becomes "Code": allowed projects, limits, own servers, and "Open Plugins…". The "Plugins" section becomes that one line, so the search still finds it.

## 10. When something fails

| Where | What | What the user sees and can do |
|---|---|---|
| The list | No connection, timeout, too large, not JSON | The copy on disk, its date, the reason, Try again |
| | Bad signature, lower `serial` | The copy on disk: "The new list is not signed by Hive, so it was not used" |
| | Nothing matches the search | It says so, and that a folder or Git address can still be used |
| Install | The list cannot be read anew | "Hive could not check that Rust is still in its list." Nothing is installed; Try again |
| | No connection, HTTP error, stalled | The sentence, the system's words, Try again |
| | Wrong size or hash | "The download is not the file Hive's list names. It was deleted." Try again, Report it |
| | Refused archive | The same, with the rule it broke |
| | Disk full, folder not writable | The system's words and the space needed |
| | No build for this computer | No Install button; the page says which platforms exist |
| | Needs a newer Hive | "Needs Hive 0.45"; the update button if one waits |
| | Hive closed meanwhile | Nothing half installed; the page shows Install again |
| Update | Any of the above | The old version keeps running |
| Start | Program missing or damaged | "Rust's files are damaged", Install again |
| | The sandbox fails | "macOS could not limit Python's server", then the question of §6.5 |
| | Toolchain missing | §7 |
| | Crashes, too much memory | As today, with Restart and Show log |
| Permissions | One turned off that the plugin needs | It keeps running and is refused; the page marks the permission as used and refused |
| Withdrawn | | §5 |
| Remove | A file could not be deleted | Listed as removed with "40 MB could not be deleted"; tried again at the next start |
| Remote | Link lost while sending | The host deletes the partial file; Try again |

An install that ends while its window and file are not in view shows one toast. There is no toast for an update that waits.

## 11. Safety review of this design

### 11.1 Attackers

| Who | What they could do | What stops it, and what is left |
|---|---|---|
| Author of a listed plugin | Ship something harmful in a later version | Versions are pinned to a commit and a hash, and each passes a review. Left: a reviewer can miss it; withdrawal is the remedy |
| Someone who takes over a server's GitHub project | Replace a release's file | The hash in the signed list. rust-analyzer's releases can be changed after publishing, so this matters |
| Someone with write access to the list's repository | Add an entry, or change the workflow that signs | Protected `main`, reviewed workflows, a job that only signs, the difference shown before the approval (§5). Left: a stolen account of the human's; the answer is a new Hive release and the offline key |
| Author of a pull request | Attack through CI, which runs their code | No secret, no write token, no shared cache |
| The network | Change or replay a list or a download | `https`, the signature, `serial`, the hash. Left: it can hide a newer list; the date shows |
| A cloned repository | Get code run, or your files read, by being opened | `project` servers ask first; `read` servers start only in the sandbox; the project's own TypeScript counts as project code. Left: a bug in a `read` server, contained by the sandbox, and §6.4's open line |
| An allowed repository | Everything the user can do | Nothing: that is what the question says |
| A cloned repository | Choose a server with a marker or a look-alike path | A marker only chooses among installed or listed plugins; it never names a program |
| A remote host | Get the Mac to install something | It can only report "missing" for a language id; the click, the list and the hash are the Mac's |
| A teammate (guest) | Install, allow or read the list of another's plugins | Every new message is the owner's only, refused by default in `daemon/roles.rs` |
| Another program of the same user | Change `~/.hive/servers` | Nothing: it could change the user's own programs too. Not a boundary here |

### 11.2 `security-reviewer`'s checklist

| Point | Answer |
|---|---|
| Untrusted input | The list, manifests, archives and the host's answers are bounded and parsed into errors; property tests for the archive and the list readers |
| Paths | Ids and hashes make the folder names; archive paths are checked before anything is written; no link is followed |
| Processes | Separate arguments; the program is an absolute path Hive built; the URL is one argument after `--`; the sandbox's paths are parameters, never text in the profile |
| Environment | `read` servers get a short fixed environment. `project` servers get today's |
| Permissions on disk | 0700, 0400 and 0500, set at creation |
| Logs | The plugin's id, version and outcome. Never a URL with a query, nor a server's output |
| Tauri | No new capability: the webview asks the service, which checks the id against the list |
| Concurrency | One lock for each plugin and platform; the rename is the commit point; a removal waits for a download to be cancelled |
| Removed checks | "Never downloaded" is replaced by §6.1; `code.off`'s rule for plugins follows the switch (§9); a stored refusal keeps stopping every server; `existing` keeps today's `process` grant (§4.2) |

### 11.3 `sharp-edges`

| Edge | Answer |
|---|---|
| Choice of algorithm | None: SHA-256 and one signature scheme. The key is not named by the file it signs |
| Empty or zero | `sha256: ""`, `size: 0`, a missing `access` or an empty platform table are errors, tested |
| Dangerous switches | No "skip check", no "trust all projects", no custom list address |
| Silent failure | A refused list, a failed sandbox and a lost migration each have a sentence |
| Precedence | Written in §3.4 and tested: own settings, marker, files |
| Text that lies | Every permission sentence is Hive's, and no manifest key can add one; names are bounded, and two entries cannot share an id or a name that looks the same |
| Lazy path | The easy way to install is the reviewed, pinned one; Git and folder are further away and say nobody looked at them |
| Update as escalation | More permissions, or `read` to `project`, are never in "Update all" |

### 11.4 Not solved here

- The runtime for plugin code still has no sandbox of its own (R32.5.15). §6.4's profile could serve it later.
- A `project` server can do whatever the user can, in an allowed project. That is today's rule.
- Hive verifies that a file is the one the list names, and who signed it where the publisher signs. Never that it is harmless.

### 11.5 The security review, 2026-12-27

Twelve points, each checked again before it was accepted; those that can be run were run (§3.2, §6.4).

| Point | What changed |
|---|---|
| 1. ty can run `uv` | §3.2, the page, the questions, CI's test |
| 2. Reads were not limited | A sandbox that denies by default, printed and tried (§6.4) |
| 3. The project's own TypeScript still ran `npm` | The setting, for every TypeScript 7 server (§2; 37.21) |
| 4. One answer covered every language, in the author's words | One answer for each language, Hive's sentences (§6.5) |
| 5. A stored refusal | Wins over everything (§6.4, §6.5) |
| 6. Withdrawal | Read anew at each Install; Git and remote hosts settled (§5) |
| 7. The signing key | Protected workflow, a job that only signs, an offline second key (§5) |
| 8 to 12 | §9, §4.2, §6.1, §8, and the tasks in §13 |

## 12. Decisions it changes

`docs/hive.md` is the human's to update.

| Decision | Today | Proposed |
|---|---|---|
| **28.15 §6.1; `plugins.md` §5.3** | A server is never downloaded or installed by Hive | Downloaded by a click, pinned and checked (§6) |
| **`plugins.md` §7.3, Q2** | No catalogue at 1.0 | A signed list in a GitHub repository (§5) |
| `plugins.md` §4.7, Q7 | Nothing of a plugin is uploaded | A language's server is, by a click (§8) |
| #14 "Sem rede", as `plugins.md` §10 changed it | Outbound requests only for a granted plugin or a Git install | Also the list and a server's download, from `hive-plugins`; still nothing listens |
| **28.15 Q4** | Every server waits for the project's permission; one answer for all languages | One answer for each language. **If question 3 is yes, TypeScript and Python start in a project never asked about**, on macOS, in the sandbox |
| #47 | `code.off`; one `code` answer for each project | The plugin's switch, which writes `code.off`; a new key `code_languages` |
| 31.2i | Plugins are managed in Settings, with an install dialog | A window of their own; the page replaces the dialog |

**Kept:** #37 (every rule here is the service's; the app shows and sends clicks), "Hive only observes" (no message to an agent), manual updates, permissions granted by name, no plugin code in the window, no server of Hive's.

## 13. The work: 38.21 in tasks

| Task | What | Needs | Pts |
|---|---|---|---|
| **a. Servers store** | `hive-plugins fetch` (the host checked on every redirect), the checks, unpacking from the hashed file with no repeated or case-colliding name, Team ID, the folder, cancel, update, removal, cleaning; hostile archives. Tries the quarantine mark | | 8 |
| **b. `languages` in the manifest** | API 1.1, today's table as built-in manifests, markers, §3.4's order, `access`; `existing` needs the `process` grant and `read` is refused outside the list | | 5 |
| **b2. The sandbox, and changes on disk** | §6.4's profile and its table as tests on macOS, a cache for each project, the fallback to asking; `didChangeWatchedFiles` from Hive's watcher for every server | b | 5 |
| **c. TypeScript with Hive** | The bundled archives in `release.yml`, **first a notarized trial build with them inside**, licences, removed stays removed, the older-TypeScript rule | a, b2 | 3 |
| **d. The editor's line and the permission** | The states of §7, offered once, the palette's entries; `code_languages`, refusals, §6.5's sentences | a, b | 5 |
| **e. Python, Rust, Deno, Go, and the change of today's settings** | Their manifests; §9, with a test that no 1.0 plugin and no older Hive turns on what was off or refused | a, b2, d | 5 |
| **f. The list** | The file, its signature and limits, read anew at each Install, the copy with the app, withdrawal; the repository: CI for strangers' pull requests, the signing job, protected workflows, the offline key | | 8 |
| **g. The Plugins window** | List, page, install, update, problems, 640 × 500; Settings' two sections reduced; mock, e2e, axe | a, d, f | 8 |
| **h. Remote hosts** | Sending with the id and platform in the input, the host's checks and unpacking, its own question, withdrawal, cleaning | a, d, f | 5 |
| **i. Hostile suite and docs** | A bad list, archive, host and repository; `docs/plugins.md`, `architecture.md`, README; `security-reviewer` on the whole path | all | 3 |
| | | **Total** | **55** |

- **Two deliveries.** Languages first: a, b, b2, c, d, e = **31 points**. The human's rule about languages is met, with the pins inside the app, in today's Settings → Plugins. Then f, g, h, i = **24 points**: the list, the window, remote hosts.
- a, b and f can start together. 37.21 comes before all of it. The security review added 9 points: the sandbox and changes on disk, one permission for each language, the signing workflow, the host's checks.
- **No new package is certain.** `flate2`, `tar`, `zip`, `sha2` and `minisign-verify` are in the lockfile already, but would be new direct dependencies of `hive` or `hive-plugins`: rule 3 asks for the human's word when 38.21 is split.
- 38.21 says "before 38.15", which walks the flows: only the first delivery needs to be.

## 14. Questions for the human

In order of importance.

| # | Question | Recommended |
|---|---|---|
| **Q1** | **May Hive download a language's server when you click Install?** It changes "never downloaded". Only from npm and GitHub, only the exact file named by a list you signed. The server is a program that runs on your Mac; the hash proves it is the file you approved, not that it is harmless | **Yes.** Without it there is no language in one click |
| **Q2** | **May there be a list of plugins?** It changes "no catalogue at 1.0". A public repository, `hive-ade/plugins`; anyone proposes, only you merge and approve the signature. The signing key would be nearly as sensitive as the app updater's: whoever steals it can offer you a harmful plugin, which still needs your click. You would keep a second key offline | **Yes** |
| **Q3** | **May TypeScript and Python start in a project you were never asked about?** This changes your rule that nothing starts in a project you did not allow. **On your Mac**, inside a macOS sandbox, the server could read every file of that project, secrets such as `.env` included, but not your other files. It could not start a program, use the network or change the project. One hole stays: if the project broke into the server through a bug, it could read your other programs' environment, though I found no way for it to send that out. **Anywhere else** (a remote host, or if the sandbox fails) nothing holds these servers: they can read any file you can, and a Python project's settings can make its server run `uv`. There they **always ask**. A project you refused starts nothing, anywhere. Tried with both real servers from a shell, not yet from Hive itself | **Yes**, for a project never asked, only on macOS, only Hive's own copy, only in this sandbox, and only once task b2's tests pass from inside Hive. With "no", TypeScript and Python ask once in each project and the rest of the design stays |
| **Q4** | **55 points, not 21** (46 before the security review). Deliver languages first (31) and the list, window and remote hosts after (24)? | **Yes:** the first in Stage 38, the second in Stage 39 |
| **Q5** | **The app's download grows by 22.3 MB** (52.1 to 74.4) to carry TypeScript for both kinds of Mac. Only Apple silicon would be 10.7 MB, and an Intel Mac would need a click | **Both**, as your rule says it works on opening |
| **Q6** | **May Hive read the list once a day by itself?** It downloads nothing. It is how you learn that a plugin was withdrawn or has an update without opening the window | **Yes**, with the app's own update check |
| **Q7** | **Python by `ty`, and Go without a download?** `ty` needs no Node. It does run `uv` when a project's settings ask for it, so only the sandbox or your permission makes it safe; I did not compare its type errors with pyright's. Who already uses pyright keeps it. After these, is your SQL Postgres? | **Yes to both**; Postgres next, if it is |
| **Q8** | **On a remote host, may the Mac download the server and send it over ssh**, as it sends `hive`? Nothing limits a server there, so every language asks for each project | **Yes**, by its own click for each host |

## 15. Not verified

- No server was compared for how right its errors are, and none was run on Linux or on an Intel Mac.
- §3.2 is one or two runs for each server, with small projects; only TypeScript also ran on this repository. What makes ty run `uv sync` was not looked for, and the switch that stops `typescript-language-server` and `vtsls` from calling `npm` was not tried.
- The sandbox was tried with `sandbox-exec` from a shell, not from Hive's service or the signed app, on one Mac.
- Notarization of an app with these archives inside, and Gatekeeper's view of a downloaded server.
- Whether SQL here is Postgres, and which TypeScript version each project uses: I counted file names only.
- The bundle's growth is computed from the archives' sizes; no build was made.
- The page is a drawing with a working prototype, not Hive's components.
