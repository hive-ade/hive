<div align="center">

<img src="src-tauri/icons/icon.png" alt="Hive logo" width="112" height="112">

# Hive

**A fast desktop companion for running many [Claude Code](https://code.claude.com) agents in parallel.**

See every agent's state, subagents, worktree and changes at a glance, while you keep working in real terminals.

[![Latest release](https://img.shields.io/github/v/release/hive-ade/hive?label=release&color=f5a623)](https://github.com/hive-ade/hive/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/hive-ade/hive/ci.yml?branch=main&label=ci)](https://github.com/hive-ade/hive/actions/workflows/ci.yml)
[![macOS](https://img.shields.io/github/actions/workflow/status/hive-ade/hive/macos.yml?branch=main&label=macos)](https://github.com/hive-ade/hive/actions/workflows/macos.yml)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows-lightgrey)
![Built with](https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%20%2B%20React-b7410e)
![Coverage](https://img.shields.io/badge/line%20coverage-100%25-brightgreen)

[**Download**](https://github.com/hive-ade/hive/releases/latest) · [Features](#features) · [Installation](#installation) · [Quick start](#quick-start) · [How it works](#how-it-works) · [Development](#development)

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/hive-light.png">
  <img src="docs/images/hive-dark.png" alt="Hive: the project tree with agents in every state on the left, a file's diff in the middle, the worktree's changes and commit box on the right">
</picture>

## Why Hive

You run the interactive `claude` in Hive's embedded terminals, and Hive shows what every agent is doing: its **state**, its **subagents**, its **worktree** and the **files it changed**. It is built for running many agents side by side, each in its own git worktree, without losing track of which one needs you.

- **Observe, never control.** Hive watches agents through Claude Code hooks. It never drives them or talks to them: every interaction with an agent happens in its terminal. For convenience it can type a `claude` command into a new terminal (start, resume or fork a session).
- **Light with dozens of terminals.** Tools like [Orca](https://github.com/stablyai/orca) (Electron + TypeScript) felt heavy with many terminals open. Hive is a Tauri app (the system WebView, no bundled Chromium) with all the work done by a Rust service.
- **Your setup stays yours.** Your global Claude Code settings are never touched, and `claude` outside Hive is unaffected.
- **Local, remote or shared.** Agents run on your machine, on a remote Linux host over ssh, or on a teammate's shared Hive.

## Features

### Every agent's state, at a glance

<img src="docs/images/agent-states.png" alt="The sidebar: projects, worktrees and agents, each with its state, subagents and context usage" width="300" align="right">

The sidebar tree is **Project → Worktree → Agent**. Each live subagent is one small, dim line under its agent: its state, its type, what it is doing and for how long (its own worktree, if any, as the tooltip). An agent's background commands are listed the same way. States come from Claude Code hooks, and each has its own hexagonal cell. In Hive's own themes color means one thing: **amber** needs you, **red** failed, and the rest stays neutral (One Dark and One Light use more colors).

| State | Cell | Meaning |
|---|---|---|
| waiting for permission | amber, a bar | a permission prompt is waiting for you |
| waiting for plan approval | amber, two lines | a plan is waiting for your approval (`ExitPlanMode`) |
| waiting for your answer | amber, "?" | a question is waiting for your answer (`AskUserQuestion`, an MCP form) |
| error | red, broken by a cross | the turn failed (`StopFailure`) |
| waiting for you | amber, half filled | the turn ended, you interrupted it, or the terminal went silent (5 s by default, in **Settings → Agents**) |
| running subagents | neutral, three cores | the agent has subagents running |
| working | neutral, a breathing core | a prompt or a tool call is running |
| idle | neutral, empty | the session started and nothing has happened yet |
| ended | a dash | the session ended |

The most urgent state wins: a subagent waiting for permission puts its agent in that state. A collapsed project or worktree shows the most urgent state inside it.

**Pending bell.** Waiting for permission, a plan or an answer, error and waiting for you count as pending. The bell in the title bar shows how many pending agents you have not seen yet; clicking it opens the list of pending agents and past alerts. After 10 minutes or more without the focus (Settings → Notifications), the list also has one summary, "While you were away": who finished, who failed, who waits for you and which pull requests ended. **F8** (also **⇧⌘J** on macOS) jumps to the most urgent pending agent, the one waiting longest first, and pressed again to the next one; **Ctrl+Shift+R** (**⇧⌘R**) goes back to where you were before the jumps.

**Jumping between agents.** **Ctrl+Shift+E** (**⇧⌘E**) lists the agents you visited last, in any worktree or space; Enter goes to the previous one, so the same keys go back and forth. An agent can also be put in one of nine numbered places, with **Ctrl+Alt+1–9** (**⌃⌥⌘1–9**) while it shows or from its row's menu, and **Ctrl+Shift+1–9** (**⌃⌘1–9**) goes to it from anywhere; its row in the sidebar shows the number. Its own number again takes it out. After such a jump **Ctrl+Shift+R** (**⇧⌘R**) goes back to where you were just before it, and **F8** starts again from the most urgent agent.

**Notifications.** A short tone when an agent enters a pending state, and an OS notification when it finishes its turn or needs an answer from you. A long command that ends in a terminal alerts too. Interrupting an agent yourself never alerts. No notification (and no pending count) when Hive has focus and that agent's terminal is the one you are looking at. On macOS the Dock icon and a menu bar icon also show what is pending.

**Plan usage.** A ring in the status bar shows how much of the Claude plan's 5-hour window the space's account has used; its tooltip adds the weekly one.

<br clear="right">

### Terminals and worktrees

**Embedded terminals.** xterm.js tabs, grouped per worktree: the tab bar shows the selected worktree's terminals and open files, and two can sit side by side in a split. A tab running Claude shows the agent's state and the session name Claude gave it. Any number of terminals; only visible ones use WebGL. Pin a tab (its right-click menu, or **Pin the tab** in the command palette) so it is not closed by accident: a pin replaces its ×, and ⌘W, the palette and its menu leave it open until you unpin it. Pinned chats and files stay pinned after a restart. When the shell marks its commands (fish 4 does, and Hive sets zsh up to), a command's whole output can be copied, opened to read, or pasted into an agent, from the bar beside its prompt or the palette.

**Worktrees.** Create one from any local or remote branch. Hive follows Claude Code's convention (`.claude/worktrees/<name>/`, branch `worktree-<name>`, the same as `claude -w <name>`) and copies the files listed in `.worktreeinclude`. The new worktree can open a terminal with `claude` already started. Worktrees created by `claude -w` or by subagents in Hive's terminals go through Hive too, and disappear from the sidebar when Claude removes them. Right-click a worktree to open a terminal there, run a script, push it, review it in a new worktree, copy its path, open its folder, rename it or delete it.

**Projects.** A project is a git repository, a folder holding several repositories (shown as a group), or a plain folder without git. Hive can also create a new one.

**Scripts and ports.** The Scripts view runs the project's scripts and those of its `package.json`, `Taskfile` or `Makefile`, each in a terminal. Every worktree gets its own block of ports (`PORT` and `HIVE_PORT` in its terminals), so dev servers do not collide, and the view can preview the running server. On macOS, point at an element of the previewed page to paste its reference (selector, text, a guess of its file, your note) into an agent's terminal. A project can also have a setup script, run in each new worktree, and an archive script, run before one is deleted.

**Jujutsu.** In a colocated jj repository (`.jj/` beside `.git`), whose main worktree jj keeps detached, worktrees are compared with the first of the `main`, `master` or `trunk` branches jj exports, and the main worktree's commit box notes that jj rewrites git's index there: commit with jj. Hive never runs `jj`.

**Sessions restored.** Terminals and agents end when Hive closes (it asks first if an agent is busy). The Claude sessions that were open come back with `claude --resume` the next time Hive starts.

**Session history.** The Sessions tab lists the Claude sessions of the shown worktree, including sessions run outside Hive, with their state. Resume one, fork it into a new session, copy its resume command or ID, open its log, or delete it.

### Review what the agents changed

**Files, diff and editor.** The side panel (Files | Diff | Comments | Scripts | References | PRs | Actions | Sessions) shows the worktree's files and git changes, updated live while the agent works. Files open in CodeMirror 6; a changed one opens as a read-only diff, and **Edit** switches it to editable text. A save is refused if the file changed on disk since you opened it, and a clean buffer reloads by itself. Search files by name or content. Markdown and HTML have a preview, images and PDFs open in the app, and CSV, TSV and Excel or OpenDocument sheets open as tables.

**Compare with what matters.** Diff against `HEAD`, where the branch left the main branch, an agent's last turn, or any commit. Mark files as **seen** as you go: a file that changes afterwards is unseen again.

**Comments for the agent.** Select lines and press **Ctrl+Shift+M** (**⇧⌘M**) to leave a review comment. Comments follow their lines as the file changes; send one, or all the open ones, to an agent of that worktree. Hive pastes them into its terminal and you press Enter. **Ctrl+Shift+L** (**⇧⌘L**) types just a reference to the lines, such as `@src/checkout/validators.ts (lines 44–46)`.

**Review worktrees.** **Review in a new worktree…** opens a branch's work in a worktree of its own, where you can try and fix things without touching the original, then bring the changes back or discard them.

**Who wrote this line?** Right-click a line's gutter to see which agent session wrote it, as far as Hive recorded.

**Commit and push.** Stage files, commit and push from the Diff view. It happens only when you click: Hive never asks an agent to commit or push.

**Code intelligence.** Hover, completion, diagnostics, go to definition, references and symbols, from the project's own language server. See [Code intelligence](#code-intelligence).

### Pull requests and GitHub Actions

<p align="center">
  <img src="docs/images/pull-requests.png" alt="The PRs view: your pull requests and those waiting for your review, with their checks" width="49%">
  <img src="docs/images/command-palette.png" alt="The command palette with every command and its shortcut" width="49%">
</p>

**Pull requests and Actions.** The side panel's PRs view lists your pull requests and those waiting for your review, through the GitHub CLI (`gh`) with the space's account: details, checks, reviews, ready, merge, close, check out into a new worktree, or create one from a worktree's branch (pushing it first if needed). The Actions view lists the latest workflow runs, their jobs and the end of a failed job's log, re-runs or cancels a run, and starts a workflow that can be run by hand. The sidebar shows each worktree's pull request and latest run.

**Command palette.** Every command, agent, worktree and text in files is one shortcut away (**⇧⌘P** / **Ctrl+Shift+P**); `@` lists the open file's symbols.

### And more

- **Spaces.** Group projects into spaces (work, personal), each with its own identity for the terminals opened in it: Claude account, git name and email, GitHub account.
- **Claude accounts.** Keep several accounts logged in at once and choose one per space. Every account can share your `~/.claude/CLAUDE.md`.
- **Remote hosts.** On macOS, run agents on remote Linux machines over ssh, beside your local ones; they keep running when the link drops. See [Remote hosts](#remote-hosts).
- **Sharing.** Share a remote host's Hive with named teammates, with Owner, Collaborator and Viewer roles. See [Sharing a remote Hive](#sharing-a-remote-hive).
- **Add project with a folder browser.** With the service in WSL you can pick a WSL folder or a Windows one (under `/mnt/c`; slower, and without live file updates); with it on Windows, any Windows folder (`C:\...`).
- **Auto-update.** Hive finds and downloads new releases by itself, and restarts when you say so. See [Updates](#updates).
- **Your shortcuts.** Change any of them in **Settings → Keyboard**.
- **Themes.** Hive Dark and Hive Light, or One Dark and One Light, following the system or chosen in the settings, with a color-blind diff palette; or your own, a small JSON file applied as you save it. See [Themes](docs/themes.md).
- **Plugins.** Add languages, themes, language servers, commands, views, status bar items and layout changes; a plugin's code is a WebAssembly component that gets only the permissions you grant it, and runs in the macOS app only. See [Plugins](docs/plugins.md) to write one.

## Platforms and requirements

| | Windows, service in WSL | Windows, service on Windows | macOS |
|---|---|---|---|
| OS | Windows 10/11 with WSL2 | Windows 10/11, WSL not needed | macOS 12 or later, Apple Silicon or Intel |
| Where the service runs | inside the **default** WSL distribution | natively | natively |
| Terminal shell | **fish**, installed in WSL | PowerShell (`pwsh` when installed), Command Prompt or Git Bash, chosen in the settings | your login shell (`$SHELL`, zsh by default) |
| Also needed | `git` and Claude Code installed in WSL | Git for Windows and Claude Code for Windows | `git` and Claude Code |

On Windows, Hive runs its service on Windows when WSL is not installed, without asking. With WSL it asks on the first run where the service should run; **Settings → Terminal → Service** switches later (every open terminal ends). Each place keeps its own projects, spaces and settings.

With the service in WSL, your projects should live in the WSL file system for the best performance (Windows folders work, but are slower and not watched live).

Nothing else is needed: the service ships inside the app, so there is no `cargo`, Rust or Node to install.

## Installation

Download the latest release from [GitHub Releases](https://github.com/hive-ade/hive/releases).

### Windows

1. Run `Hive_<version>_x64-setup.exe`.
2. The installer is not signed, so SmartScreen may block it: click **More info → Run anyway**.
3. On first launch Hive asks where its service runs if WSL is installed (see above), then starts it: in WSL it copies it to `~/.hive/bin/hive`, on Windows to `%LOCALAPPDATA%\hive\bin\hive.exe`. There is nothing to install by hand.

If Hive shows **"The app and the hive service versions differ"**, an old service is still running. Stop it, then click **Reconnect**. In WSL:

```sh
pkill -f 'hive daemon'
```

With the service on Windows, in PowerShell or Command Prompt:

```
taskkill /F /IM hive.exe
```

### macOS

1. Download the `.dmg`, open it and drag Hive to **Applications**. Open Hive from Applications, not from the `.dmg` or Downloads.
2. The app is not notarized (no Apple Developer account), so on macOS 15 and 26 the first open is blocked ("Hive" cannot be opened / Apple could not verify it; Control-click → Open no longer bypasses it). Click **Done**, then go to **System Settings → Privacy & Security**, scroll to **Security**, click **Open Anyway** next to the message about Hive, confirm with **Open Anyway** and your password (or Touch ID). macOS remembers the choice; later opens and updates need nothing.
3. If Hive says it runs from a temporary read-only copy, macOS "translocated" it: it was opened where it was downloaded, and updates cannot install there. Quit Hive, move it to Applications and run, in Terminal:

   ```
   xattr -dr com.apple.quarantine /Applications/Hive.app
   ```

   then open it from Applications. The same command usually fixes a Hive that macOS reports as "damaged".

### Updates

Hive looks for a newer release when it opens, every 30 minutes while it runs, when your Mac wakes, and from **Hive → Check for Updates…**. It downloads it at once (the title bar shows `Downloading vX… 42%`), then shows **Restart to update to vX**. Click it: Hive installs the update and restarts. If agents are running (they end with the restart) it asks first: **Update when they finish** waits until no agent is in the middle of a turn, then restarts by itself after a 10-second countdown you can stop with **Not now**; **Update now** restarts at once. Files with unsaved edits are named in that question, and in the one Hive asks before closing or quitting, so you can save them first (Hive saves nothing for you): while any is unsaved, the update waits (**Update when saved**). When another app is in front, the updated Hive opens without taking the focus; it says "Hive updated to vX" once. Quitting Hive with an update downloaded installs it on the way out. On macOS the update installs only when Hive runs from Applications (step 3 above); otherwise the button explains the move.

### Uninstalling

On macOS, **Hive → Uninstall Hive…** lists everything it will remove and moves it to the Trash; you can keep your settings, spaces and accounts. If the app no longer opens, `~/.hive/bin/hive uninstall` does the same from a terminal. On Windows, use the system's uninstaller, and with the service in WSL run `~/.hive/bin/hive uninstall` there too.

### Computer Use and screen recording

A program in Hive's terminals, such as Claude Code's Computer Use, gets its macOS privacy permissions through Hive: macOS asks about Hive, not about the program, and only you can allow it.

1. Open **Settings → Terminal → macOS permissions** (macOS only). It shows whether Hive holds Screen Recording and Accessibility, each with a button to its System Settings pane. It only reads them: Hive never asks by itself.
2. In the pane, turn Hive on. If it is not listed, press **+** and choose `/Applications/Hive.app`.
3. After granting Screen Recording, restart Hive. Its terminals close with it: the service lives as long as the app.

**Updates:** a release signed with Hive's certificate keeps these grants, and your folders', across updates, since macOS ties them to the certificate. The first release signed that way changes Hive's identity once, and its notes say so: allow Hive one last time. A build signed ad-hoc, as any local development build, loses them with every new build.

**On in System Settings but "Not granted" in Hive:** the entry is for an older build. Remove Hive from the list with **−**, add it again and restart Hive.

## Quick start

The shortcuts below are Windows'; on macOS **Ctrl+Shift** is **⇧⌘**.

1. **Add a project**: **Ctrl+Shift+O**, then pick the repository folder (with the service in WSL, choose `WSL` or `Windows` in the selector first).
2. **Create a worktree**: **Ctrl+Shift+N**, give it a name (`^[a-z0-9][a-z0-9._-]*$`), pick the base branch and keep "Start claude in the terminal" ticked.
3. **Work in the terminal** as usual. The agent appears in the sidebar under its worktree, with its state.
4. **Press F8** (or **⇧⌘J** on macOS) whenever the bell shows something pending.

| Action | Windows | macOS |
|---|---|---|
| Next pending agent, the most urgent first | F8 | ⇧⌘J or F8 |
| Back to where you were before visiting agents | Ctrl+Shift+R | ⇧⌘R |
| Switch to an agent visited lately | Ctrl+Shift+E | ⇧⌘E |
| Go to the agent in place 1–9 | Ctrl+Shift+1 … 9 | ⌃⌘1 … ⌃⌘9 |
| Put the agent shown in place 1–9 | Ctrl+Alt+1 … 9 | ⌃⌥⌘1 … ⌃⌥⌘9 |
| Command palette | Ctrl+Shift+P | ⇧⌘P |
| Worktree picker → new terminal | Ctrl+Shift+T | ⇧⌘T |
| Split terminal | Ctrl+Shift+D | ⇧⌘D |
| New terminal in this worktree | — | ⌘T |
| Close the tab | — | ⌘W |
| Search the terminal | Ctrl+Shift+F | ⌘F or ⇧⌘F |
| New worktree | Ctrl+Shift+N | ⌘N or ⇧⌘N |
| Show or hide the side panel's view | Ctrl+Shift+B | ⇧⌘B |
| Add project | Ctrl+Shift+O | ⇧⌘O |
| Paste the selected lines' reference into the agent | Ctrl+Shift+L | ⇧⌘L |
| Comment on the selected lines | Ctrl+Shift+M | ⇧⌘M |
| Settings / keyboard shortcuts | Ctrl+, / Ctrl+Shift+/ | ⌘, / ⌘/ |
| Copy / paste in the terminal | Ctrl+Shift+C / Ctrl+Shift+V | ⌘C / ⌘V |
| Open a file whose path a terminal printed (`src/a.ts:42`), at its line | Ctrl+click | ⌘-click |
| Save (in the editor) | Ctrl+S | ⌘S |
| Next / previous occurrence of the symbol under the cursor (in the editor) | F7 / Shift+F7 | F7 / ⇧F7 |
| Go to definition / find all references (in the editor; or Ctrl+click / ⌘-click a name) | F12 / Shift+F12 | F12 / ⇧F12 |
| Next / previous diagnostic (in the editor) | Alt+F8 / Alt+Shift+F8 | ⌥F8 / ⌥⇧F8 |
| Show completions (in the editor; they also open as you type) | Ctrl+Space | ⌃Space |
| Move in the tree | ↑ ↓ ← → Enter | ↑ ↓ ← → Enter |

These are the defaults; **Settings → Keyboard** lists every command and changes its keys. Every other key goes to the terminal untouched.

## Remote hosts

On macOS, Hive can also run its service on remote Linux machines over ssh: the terminals, the agents, git, the worktrees and the files then live on the remote host, and Hive shows them beside your local ones. Only the macOS app links to remote hosts.

**What the remote host needs:**

- **Linux on x86_64 or aarch64.** Hive refuses every other host, macOS included ("gpu-box runs macOS; Hive connects only to Linux hosts"), and uploads nothing to it.
- `/bin/sh`, `uname` and `sha256sum` (coreutils), and `git`.
- **Claude Code installed and logged in on the remote** (run `claude` there once). Hive never copies credentials: agents on the host use the host's own `claude` login, git config and `gh`.
- Nothing else: the app carries a static Linux build of its service and uploads it to `~/.hive/bin/hive` on the host the first time, and again after each Hive update. The upload is checked on the host by its size and SHA-256 before it runs, then by its version. Terminals run your `$SHELL` there as a login shell (`/bin/sh` when it cannot run).

**Adding a host.**

1. Give the host an alias in your `~/.ssh/config` (`Host`, `HostName`, `User`, `Port`, `IdentityFile`, `ProxyJump` and the rest are yours; Hive reads none of them and only passes the alias to `/usr/bin/ssh`).
2. **Load the key into your ssh agent.** Hive runs `ssh` with `BatchMode=yes`, so it never asks for a password or a passphrase: a host that asks is refused with "gpu-box asked for a password or passphrase; add the key to your ssh agent". With a passphrase on the key, run `ssh-add --apple-use-keychain ~/.ssh/<key>` once; `AddKeysToAgent yes` and `UseKeychain yes` under the host in `~/.ssh/config` load it again after a restart. A key without a passphrase works as is.
3. **Accept the host key once** by running `ssh <alias>` in a terminal and checking the fingerprint. Hive runs `ssh` with `StrictHostKeyChecking=yes` and never adds an unknown host to `known_hosts` (OpenSSH's `UpdateHostKeys` may still add new keys of a host you already trust): an unknown or changed host key is refused ("Run `ssh gpu-box` once in a terminal to check and accept its key"), whatever your config says.
4. In **Settings → Hosts**, type the alias and click **Add host**. The status bar's host item sums up the links ("1 host", "1 of 3 hosts down"); click it for each host's state, Reconnect and Settings → Hosts. **Test** tries the link again now; the × removes the host.
5. The space switcher lists each host's spaces under its name, and the space shown names its host ("Default · gpu-box"); **New space…** asks where to make it: this Mac or a host. A space belongs to one host; each host keeps its own spaces, projects and settings in its `~/.hive`.

Hive uses your config as it is, including `ControlMaster` (it does not set it). It adds `ServerAliveInterval=10` and `ServerAliveCountMax=3`, so a dead link is noticed in about 30 s, `ClearAllForwardings=yes`, so a `LocalForward` in your config does not get in the way, and `ForwardAgent=no`, `ForwardX11=no` and `ForwardX11Trusted=no`, so neither your agent nor your display is ever forwarded to the host.

**When the link drops, the agents keep running.** A Wi-Fi switch, a closed lid or a dropped connection leaves the host's terminals and agents running. The status bar counts the host as down and its popover says "reconnecting since …", the host's terminals show "Reconnecting to gpu-box…" and take no input, and Hive tries again after 1, 2, 5, 10 and 30 s, then every 30 s while the host holds terminals, and at once when the Mac wakes. Once back, each terminal gets the output it missed (up to its last 1 MiB) and Claude Code draws its screen again. A host key, login, platform or version problem is not retried: fix it and click **Reconnect**.

**The keep time.** A host keeps its terminals and agents with no Hive attached for **24 hours** by default: **Settings → Hosts → Keep remote terminals (minutes)**, from 1 minute to 7 days (10080). After that they end, as local ones do when Hive quits, and their Claude sessions stay in the host's Sessions view to resume. **Quitting Hive** with agents at work on a host asks "Keep N agents running on gpu-box?", ticked by default; untick it to end them. When Hive opens again, the kept terminals come back as tabs under their worktrees.

**After a Hive update** (its restart keeps the hosts' agents without asking) the host gets the new `hive` on the next connect. If the old service still holds terminals, the chip shows both versions and offers **Restart the remote service**, which ends those terminals; until you choose it, the host stays disconnected and its terminals keep running for the keep time.

**Off in a remote space**, because the files are not on this Mac: Open with Default App, Reveal in Finder, the external editor, the session menu's Open Log, Reveal Log and Open Working Directory, Open settings file, the shared folder's Open folder, and the dev-server preview are hidden. Files dropped from Finder on a remote terminal type nothing and show a message. The viewer does not show a remote's images and PDFs. Settings, Claude accounts and Diagnostics are this Mac's.

> **`ForwardAgent` warning.** Hive never forwards your ssh agent: it runs `ssh` with `ForwardAgent=no`, which wins over a `ForwardAgent yes` in your config. Your own `ssh <alias>` sessions still follow your config: with `ForwardAgent yes`, anyone who controls the remote host (root there, or a compromised account) can use your keys while such a session is open. Avoid it for a host you add to Hive.

**Sharing** a host's Hive with teammates: see [Sharing a remote Hive](#sharing-a-remote-hive).

Not supported for now: other operating systems as hosts, passwords and other interactive logins, port forwarding (so no dev-server preview), and two Macs on one host at the same time (except two of the owner's while the host's Hive is shared). One terminal flooding output on a host slows the echo of that host's other terminals, since they share one ssh connection.

## Sharing a remote Hive

A remote Linux host's Hive can be shared with named teammates. Each teammate logs in to that host as **their own Unix user**, over **their own ssh**, and their app joins the owner's Hive there: they see the spaces the owner shares, watch and drive its terminals, see where everyone is, and review together. **Everything still runs as the owner**: terminals, agents, git and the `claude` login. There is no Hive server, account or port: the owner's service opens one more Unix socket on the host, and the kernel says who connects to it. Sharing is **off by default**, and a Mac's own Hive is never shared.

**What the host's admin sets up.** Hive creates no users or groups:

1. A Unix user for each person (the owner too), each with their own ssh key, set up as in [Remote hosts](#remote-hosts) on each person's Mac (their alias, their key in their ssh agent, the host key accepted).
2. A Unix group holding the owner and the teammates, e.g. `groupadd hive-team`, then `usermod -aG hive-team alice` for the owner and each teammate. Group changes count from a new login: if the owner's Hive was already running on the host, it sees the group once its service starts again.

Only people on the owner's **Sharing list** get in: being in the group lets the kernel connect someone to the socket, and the service then refuses anyone not listed. Removing a person from the group stops their new connections; removing them from the list ends their connections at once.

**Sharing (the owner).** In **Settings → Sharing**, pick the host, tick **Share this Hive**, pick the **Unix group** (one of your own groups there), tick the **Spaces teammates see**, and **Add person** for each teammate: their login name on the host, a display name, the git name and email their commits get, and their role. **Save**. The service then makes `/tmp/hive-shared-<your uid>/` (mode `0710`, the group's) with its socket `hive.sock` (`0660`), and removes them when sharing is turned off or the service ends. A folder already there that is not yours is refused ("Not shared: …"). Saving a change that removes someone, changes their role or changes the shared spaces closes their connections, and their app joins again with what they may see now. While shared, the owner may have two apps on the host (two Macs), and at most 8 teammates' apps are connected, 2 per person.

**Join someone's Hive (a teammate).** In **Settings → Hosts → Join someone's Hive**, type your alias of their host (your own login there) and their login name, then **Join**. Your app installs your own `hive` on the host, as for your own hosts, and connects through it to theirs: the host's row says "connected as Bob (Collaborator)", and the status bar "Bob · Collaborator on alice's Hive". What can go wrong is said on that row:

- "alice's Hive is not running on gpu-box": the link tries again until it is (a teammate never starts the owner's Hive).
- Not in the group, or not on the Sharing list ("alice's Hive on gpu-box refused you: bob is not on alice's Sharing list"): not retried; ask the owner, then **Reconnect**.
- "alice's Hive is 0.33.0, yours is 0.34.0; ask alice to update": every app and the owner's service must be the same version. Restarting the owner's service is the owner's alone.

When a teammate's link drops, it comes back on its own as any host's does; the others see them as reconnecting for 30 s. The terminals they opened end with the dropped connection, with their agents. A terminal someone else handed to them keeps running with nobody typing in it, and is theirs again when they watch it again, if they are still a Collaborator; else it goes back to its opener. Their watched tabs show as ended: click the terminal in the sidebar to watch it again.

**Roles.** The service checks every request against the role, and the app hides what the role cannot do:

| | Owner | Collaborator | Viewer |
|---|---|---|---|
| See the shared spaces: their projects, files, changes, commits, agents' states, sessions, pull requests and runs; watch their terminals | ✓ | ✓ | ✓ |
| Presence and Follow; their own seen marks; comments (add, resolve, reopen, edit and delete their own) and `@name` mentions | ✓ | ✓ | ✓ |
| Open terminals and chats (they run as the owner, on the owner's `claude` login, with the collaborator as git author), drive a terminal handed over, resume sessions | ✓ | ✓ | — |
| Save, create, rename, move and delete files; create, rename and remove worktrees; run project scripts; stage and commit | ✓ | ✓ | — |
| Push, pull requests, runs and workflows (the owner's `gh`); projects and spaces; settings, accounts, usage and diagnostics; delete or move sessions; delete anyone's comment; take any terminal back; end the service | ✓ | — | — |

- **Terminals.** Each shared space's terminals are listed under their worktree in everyone's sidebar, tagged with who opened them; clicking one watches it read-only, at its driver's size, scaled down to fit. Only its **driver** types: at first whoever opened it. The driver can **Hand over** to a Collaborator watching it, who may **Ask to drive**; the opener and the owner **Take back** at once, and the driver gives it back to its opener the same way. The tab says who is typing ("Bob is typing").
- **Presence.** The title bar shows a chip for each other person connected, and their marks on the worktree, file or terminal they are on (only inside the shared spaces); click a chip, or use the palette's "Follow <name>", to follow them until you click, type or scroll.
- **Review.** Seen marks are each person's own, with the others' counts in the diff's header; comments name their writer; `@Bob` or `@bob` in a comment puts a mention in Bob's inbox, at once or when he next joins.
- **Alerts.** An agent alerts its terminal's driver and whoever follows the driver; everyone else sees its state only. The bell's menu has "Alert me for every shared agent".

**What is not prevented.** Say it to your team plainly:

- A Collaborator runs code as the owner: their terminals and agents can do anything the owner's account can do on that host. That is what the role is.
- The host's root, and anyone who can become the owner, sees everything.
- A teammate with their own shell on the host sees what Unix lets them see: any file the owner made readable to the group or to everyone.
- A watcher sees everything a terminal shows from then on, even after a `cd` out of the shared project. Only what it printed before its space was shared stays the owner's.
- **Not yet prevented** (pending the decision of TODO 29.18.1): a teammate who can also **write** in a shared worktree through Unix (the owner made it group-writable) can swap a folder for a link between Hive's check of a path and its use. Plain reads and saves are safe (they open with `O_NOFOLLOW` from the worktree's real folder); git-backed reads (a file's base, blame, changes, search), folder listings, and creating, renaming, moving or deleting by path are not. For a Viewer this means reading files outside the shared spaces; a Collaborator already runs code as the owner. Keep shared worktrees writable by the owner only.

**Your Claude plan.** Every agent on a shared Hive, a teammate's included, runs on the **owner's** `claude` login. Check that your plan allows that: consumer plans are for one person, and a team may need a Team or Enterprise seat, or an API key, on the owner's account. A team that wants agents on a team login makes the owner a dedicated account (e.g. `hive-team`) that someone logs in to once to start its Hive. Hive never chooses, copies or stores credentials.

## Code intelligence

The editor asks the project's language server about the names in a file. Hive looks for one in the project and on your login `PATH`. The macOS app comes with TypeScript's own server for TypeScript and JavaScript: in a project you were not asked about it starts by itself, inside a macOS sandbox that lets it read that project and nothing else of yours, start no program and use no network. For Rust, Python and Deno, when there is no server, Hive offers once to download it, from its publisher and checked against the SHA-256 Hive has for it; nothing is downloaded without your click, and the command palette's **Install language support** does it later; Python's downloaded server starts in that sandbox too. Go publishes no ready-made server, so Hive shows the command that installs it, to copy. Any other server can run the project's code and any program, as you, so Hive asks once for each project and language before it starts one; Settings → Plugins changes the answers. Without a server, the editor falls back to text matches.

| Language | Server Hive looks for |
|---|---|
| TypeScript, JavaScript | TypeScript 7's own (`tsc --lsp`, in the project's `node_modules` only), else `typescript-language-server` or `vtsls` |
| Rust | `rust-analyzer` (its rustup component), else Hive's download, which needs `cargo` and `rustc` |
| Python | `basedpyright-langserver` or `pyright-langserver`, the project's `.venv` first, else Hive's download, `ty` |
| Go | `gopls`, on the `PATH` or in `~/go/bin` |
| Deno, in a folder with a `deno.json` or `deno.jsonc` and below it | `deno`, else Hive's download |

Settings → Code intelligence lists what was found, turns a language off, and sets the limits (servers at once, memory, idle time). Another language's server goes in the settings file's `code.servers`.

## How it works

```
Windows                         WSL (or natively on Windows and macOS)
┌────────────┐  wsl.exe   ┌──────────────┐  Unix socket  ┌──────────────────────────────┐
│ Tauri app  │◄──stdio───►│ hive bridge  │◄─────────────►│ hive daemon                  │
│ React UI   │  (frames)  └──────────────┘               │  terminals (PTYs)            │
└────────────┘                                           │  worktrees, git, files       │
                                                         │  agent states                │
             claude in a Hive terminal                   │                              │
             └─ hooks ─► hive hook <event> ─────────────►└──────────────────────────────┘
```

- One Rust binary, `hive`, is the service (`hive daemon`), the stdio relay the app runs (`hive bridge`), the hook receiver (`hive hook <event>`), a worktree CLI (`hive worktree create | list | remove`, `list --json`), `hive badge <text>` (a label on the terminal's tab and agent), `hive edit <file>` (what Claude Code's Ctrl+G runs in Hive's terminals: the prompt in a tab of the app, any other file in your own editor), `hive plugin check | dev` for plugin authors, `hive uninstall`, and a read-only `hive agents [--json]` listing the live agents for scripts and status bars (exit code 3 when no service runs; shapes in [docs/architecture.md](docs/architecture.md#cli-output-2810)).
- The app starts `hive bridge` (through `wsl.exe` with the service in WSL, `hive.exe` directly with it on Windows, where a named pipe replaces the Unix socket and terminals are Windows pseudoconsoles, `/bin/sh` on macOS). The bridge starts the daemon if needed; a version handshake refuses a mismatched pair. The daemon lives as long as the app connection: when the app closes, every terminal ends.
- On macOS the app can also link to remote Linux hosts: it runs `ssh <alias>` with a fixed command that starts `~/.hive/bin/hive bridge --remote` there, one link per host, and the service on the host owns that host's terminals and agents and outlives a dropped link for the keep time (see [Remote hosts](#remote-hosts)).
- Hive's terminals put a small `claude` wrapper first on `PATH`. It runs the real `claude` with `--settings <hive-hooks.json>`, which merges Hive's hooks with yours. Your global Claude Code settings are never touched, and `claude` outside Hive is unaffected.
- Plugins' code runs in a second binary, `hive-plugins`, one process per plugin, never in the service or the window.
- All domain logic is in Rust; the React frontend only renders what the service sends.

Details: [`docs/architecture.md`](docs/architecture.md). Decisions: [`docs/hive.md`](docs/hive.md) (Portuguese).

## Development

### Layout

| Path | What |
|---|---|
| `crates/hive` | The `hive` binary: daemon, bridge, hooks, terminals, worktrees, git, files, sessions |
| `crates/hive-protocol` | Frame codec, control messages, handshake, event model; shared with the app |
| `crates/hive-plugin` | The guest crate plugins' code is written with (see [Plugins](docs/plugins.md)) |
| `crates/hive-plugins` | The `hive-plugins` binary: runs plugins' WebAssembly, checked against their permissions |
| `plugins` | Example plugins |
| `src-tauri` | The Tauri app (`hive-app`): spawns the bridge, relays frames to the UI, updater |
| `src` | React + TypeScript UI; `src/transport/mock.ts` is an in-browser fake service |
| `e2e` | Playwright specs against the mock transport |
| `scripts` | `mac-dev.sh` (and its `mac-dev-runner.sh`), `gates.sh`, `ci.sh`, `release.sh`, `macos-bundle.sh`, `energy.sh` (what a running Hive costs); `win-dev.sh` (Windows, frozen) |
| `docs` | Decisions, architecture, themes, plugins, UI reference, reviews, design spikes, history, prototype |

### Prerequisites

- Rust stable (`rustup`), [bun](https://bun.sh) and git.
- For the gates: `cargo-llvm-cov` (with the `llvm-tools-preview` component), `cargo-mutants`, `cargo-nextest` (mutants run under it), `cargo-deny`, `cargo-machete`.

### macOS setup

The main development host is an Apple Silicon Mac. With [Homebrew](https://brew.sh) and [bun](https://bun.sh) installed, from the repository:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path   # --no-modify-path: add ~/.cargo/bin to PATH yourself
export PATH=$HOME/.cargo/bin:$PATH                       # fish: fish_add_path ~/.cargo/bin
rustup component add llvm-tools-preview                  # for cargo llvm-cov
cargo install --locked cargo-llvm-cov cargo-mutants cargo-nextest cargo-deny cargo-machete
bun install --frozen-lockfile
bunx playwright install webkit chromium                  # e2e browsers
brew install fontforge                                   # only for scripts/build-terminal-font.sh
```

Code behind a Linux-only `cfg` is checked by [`ci.yml`](.github/workflows/ci.yml) and Windows code by [`windows.yml`](.github/workflows/windows.yml), not on the Mac.

### Running

- **macOS app:** `scripts/mac-dev.sh` builds `target/debug/hive`, points the app's bridge at it (`HIVE_BRIDGE`) and runs `bun run tauri dev` (Vite on port 1420, hot reload); an edit under `crates/hive` rebuilds the service and restarts the app on it (`scripts/mac-dev-runner.sh`, the `--runner` of `tauri dev`). The dev service gets its own Hive folder (`~/.hive-dev`, or `HIVE_DEV_DIR`) and runtime folder (under `$TMPDIR`), through `HIVE_HOME` and `XDG_RUNTIME_DIR`, so it runs beside an installed Hive without sharing its service, settings, projects or hooks, and never takes the installed Hive's files. Its terminals inherit both variables.
- **UI in a browser:** `bun run dev`, then open `http://localhost:1420`. Outside Tauri the mock transport stands in for the service. Scenarios: `?mock=empty`, `?mock=states` (every agent state), `?mock=mismatch`, `?mock=disconnected`, `?mock=remote` (a remote host), `?mock=guest` (a teammate's shared Hive), `?mock=choose` (the first run on Windows with WSL), `?mock=update`, `?mock=load` (20-terminal load test).
- **Service only:** `cargo build -p hive` gives `target/debug/hive`.

### Windows (frozen, D17.0)

Windows keeps building and its tests run in CI ([`windows.yml`](.github/workflows/windows.yml)), but no Windows-only work is added. Building and running the Windows app by hand needs a Windows machine with WSL, which this Mac setup does not cover. `scripts/win-dev.sh` is kept for that case: from WSL it cross-compiles the app with `cargo xwin`, builds `target/debug/hive`, points the app's bridge at it (`HIVE_BRIDGE`, `HIVE_WSL_DISTRO`), starts Vite on port 1420 (hot reload) and launches the app through PowerShell. It needs, in WSL, `sudo apt install clang lld llvm`, `rustup target add x86_64-pc-windows-msvc` and `cargo install cargo-xwin --locked`.

### Tests and quality gates

Every change must pass these (see `CLAUDE.md`):

```sh
# Rust (scripts/gates.sh runs them all, then the mutants; MUTANTS=0 skips those, BASE=<rev> sets their diff base)
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings   # --locked: also the lockfile check
cargo deny check
cargo machete
cargo test --workspace --doc --locked   # the doctests; llvm-cov below runs every other test
cargo llvm-cov --workspace --locked --fail-under-lines 100 --ignore-filename-regex 'src-tauri/src/main\.rs|crates/hive/src/macos\.rs|crates/hive/src/windows[^/]*\.rs|crates/hive-plugin/src/native_bindings\.rs'
cargo mutants --in-diff <(git diff main -- '*.rs')    # not required: CI runs it after the merge

# Frontend
bun install --frozen-lockfile
bun run lint && bun run typecheck
bun test --coverage     # 100% line threshold in bunfig.toml
bun run e2e             # Playwright, Chromium and WebKit, on macOS or Linux (below)
```

E2E runs natively on macOS and on Linux (CI). The specs press the host's keys and expect its labels (`e2e/host.ts`: ⌘ and ⇧⌘O on a Mac, Ctrl elsewhere); off a Mac, WebKit gets a non-Mac user agent so Hive takes the same keys as the host. Screenshot baselines are kept per platform (`*-darwin.png`, `*-linux.png`). To reproduce CI's Linux run on a Mac, use Playwright's Linux container from the checkout, with Docker (a Linux `node_modules` in a volume, so the Mac's is untouched; `load` and `tree-perf` measure timing and are left to CI):

```sh
docker volume create hive-e2e-bun && docker volume create hive-e2e-nm
docker run --rm -v hive-e2e-bun:/opt/bun --entrypoint cp oven/bun:1.5.0 /usr/local/bin/bun /opt/bun/bun
docker run --rm --ipc=host -v "$PWD":/work -v hive-e2e-nm:/work/node_modules -v hive-e2e-bun:/opt/bun \
  -w /work -e E2E_PORT=1777 mcr.microsoft.com/playwright:v1.66.1-noble \
  bash -c 'export PATH=/opt/bun:$PATH; bun install --frozen-lockfile && xvfb-run -a bun run e2e --project ui --project webkit'
```

On a Linux host whose Chromium lacks `libnss3`/`libnspr4`, prefix `LD_LIBRARY_PATH` with a folder holding them.

- 100% line coverage in Rust and in the frontend, plus mutation testing of the changed code after it reaches `main`: it blocks no merge and no release, and each surviving mutant becomes a task. Excluded files are listed with their reasons in [`COVERAGE_EXCLUSIONS.md`](COVERAGE_EXCLUSIONS.md).
- Integration tests run the real `hive` with a temporary `HOME`/`XDG_*` and a stand-in `claude`; they never touch your environment.
- CI: [`ci.yml`](.github/workflows/ci.yml) runs the gates a push needs (none for a docs-only branch). [`mutants-new.yml`](.github/workflows/mutants-new.yml) tests the mutants of what is new on `main` after each push, in shards ([`mutants.yml`](.github/workflows/mutants.yml)); [`mutants-full.yml`](.github/workflows/mutants-full.yml) tests the mutants of some files of `main` each week, the longest untested first, and keeps an issue open until clean runs in a row have tested every file. [`macos.yml`](.github/workflows/macos.yml) runs on every push to `main` and `task/*` branches (clippy, coverage of the macOS-only code too, `bun test`, and a release bundle when the change can affect it). [`audit.yml`](.github/workflows/audit.yml) looks for known vulnerabilities in the dependencies weekly. [`release.yml`](.github/workflows/release.yml) runs on `v*` tags.

### Releasing

```sh
scripts/release.sh 0.41.0         # bumps every manifest, commits and tags v0.41.0
scripts/ci.sh push v0.41.0        # pushes main and the tag, which starts release.yml
```

The release workflow first checks that the `ci` and `macos` runs of the tagged commit (or of its parent, for the version bump) are green (`scripts/ci.sh green main` checks the same before tagging; `windows` is optional). It then builds the Linux `hive` and bundles it into the Windows NSIS installer, then builds the macOS `.dmg` with the macOS `hive` inside, and beside it `hive-linux-x86_64` and `hive-linux-aarch64`, the static musl `hive` a remote Linux host runs (`.github/workflows/linux-remote.yml`: built with `cargo zigbuild`, each run by `scripts/linux-smoke.sh` in a `debian:10` container; `ci.yml` and `macos.yml` do the same on every branch), signs the updater artifacts and publishes them with `latest.json`. The release and `latest.json` carry the same notes, from `scripts/release-notes.sh`: the `feat`, `fix`, `perf` and breaking commits since the previous tag, then the first-launch link, so a commit's subject is what users read. It needs the `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) repository secrets; the matching public key is in `src-tauri/tauri.conf.json`.

The macOS app and the `hive` inside it are signed with Hive's self-signed certificate when the `release` environment holds its three secrets (below), and otherwise ad-hoc, with a warning on the run, since each update then loses what macOS allowed Hive; local development builds stay ad-hoc. All six Developer ID secrets come first, and make the workflow sign both with that identity (hardened runtime), notarize and staple the app, and check it with `spctl`: `APPLE_CERTIFICATE` (the "Developer ID Application" certificate and key, a `.p12` in base64), `APPLE_CERTIFICATE_PASSWORD` (its export password), `APPLE_SIGNING_IDENTITY` (e.g. `Developer ID Application: Name (TEAMID)`), and an App Store Connect API key for the notary service: `APPLE_API_ISSUER` (issuer ID), `APPLE_API_KEY` (key ID) and `APPLE_API_KEY_P8` (the `.p8` file's contents). A partial set of either fails the release. Hive has never been notarized: whoever first adds the Developer ID secrets must first see Apple notarize a trial build, since the app carries TypeScript's archives with programs signed by Microsoft inside (38.21c). `scripts/macos-bundle.sh check` is the bundle check `macos.yml` and the release run. The app and its `hive` are universal (Apple Silicon and Intel, `universal-apple-darwin`): one `.dmg` and one updater tarball for both, which `latest.json` offers under the `darwin-aarch64` and `darwin-x86_64` keys. The release also carries `Hive_universal.dSYM.zip`, the dSYMs of the app and its `hive` (line tables, both architectures; `scripts/macos-bundle.sh dsyms` checks their UUIDs are the shipped binaries'), for reading a crash report: `atos -arch <arm64 or x86_64> -o hive-app.dSYM -l <load address> <address>`. Logs on macOS: `~/Library/Logs/Hive/daemon.log` and `app.log`, the previous run's as `.1`.

The last job, `homebrew`, writes the cask of the published `.dmg` (`scripts/homebrew-cask.sh`) and pushes it to the tap [`hive-ade/homebrew-tap`](https://github.com/hive-ade/homebrew-tap), which `brew install --cask hive-ade/tap/hive` reads. It needs the secret `HOMEBREW_TAP_TOKEN` in the `release` environment: a fine-grained personal access token with access to that repository only and the permission **Contents: Read and write**. Without the secret the job says so on the run and changes nothing; the tap stays at the version it had. The release is out before this job starts, so a failure in it (an expired token) leaves only the tap behind: fix it and run the job again.

#### Signing with Hive's certificate

Done once. The certificate is Hive's identity for macOS: its designated requirement names the certificate rather than one build's `cdhash`, so what the user allowed survives updates. A new certificate is a new identity, so keep these files safe.

1. Make it, on a Mac (the folder must not exist yet; no keychain is touched):

   ```sh
   scripts/macos-bundle.sh new-certificate ~/hive-certificate
   ```

   It prints the certificate's SHA-1 and leaves `certificate.p12` and `password` in the folder, readable only by you.
2. Before adding any secret, restrict the `release` environment to release tags (GitHub: Settings → Environments → release → Deployment branches and tags → Selected branches and tags → add the tag rule `v*`). Without this, any pushed branch could add `environment: release` to a workflow, or dispatch its own `release.yml`, and read a key that is valid for twenty years. The rule also protects the updater's signing key, which lives in the same environment.
3. Add three secrets to the `release` environment:
   - `HIVE_CERTIFICATE`: the `.p12` in base64, `base64 -i ~/hive-certificate/certificate.p12 | pbcopy`
   - `HIVE_CERTIFICATE_PASSWORD`: `pbcopy < ~/hive-certificate/password`
   - `HIVE_CERTIFICATE_SHA1`: the SHA-1 it printed
4. Move the folder to a safe place, such as a password manager, and delete it here.

The next release signs with it (its run shows no ad-hoc warning, and `scripts/macos-bundle.sh check --self-signed` verifies the signature is this certificate's) and its notes tell users to allow Hive one last time. To see it on an installed app: `codesign -d -r- /Applications/Hive.app` names `certificate root` or `certificate leaf` with that SHA-1.

### Dependencies

Only through the package managers' CLIs, never by editing manifests or lockfiles: `cargo add -p <crate> <dep>` / `cargo remove` for Rust, and **bun only** (`bun add`, `bun add -d`, `bun remove`, `bunx`) for the frontend. No npm, pnpm, yarn or npx.

## Status

A personal project in active development (see the [releases](https://github.com/hive-ade/hive/releases)): expect rough edges. Bug reports and ideas are welcome in [issues](https://github.com/hive-ade/hive/issues); [CONTRIBUTING.md](CONTRIBUTING.md) says how to send a change.

## License

Hive is licensed under either of

- the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- the MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/license/mit>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

The emoji in the terminal and the editor are [Twemoji](https://github.com/twitter/twemoji), © Twitter, Inc and other contributors, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), in [Mozilla's font](https://github.com/mozilla/twemoji-colr), whose variation selector Hive gives no width. The app carries its fonts' licences in its `licenses` resource folder.
