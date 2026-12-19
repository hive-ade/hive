# Spike 33.17: updating without quitting Hive by hand

Parts (1) and (2) of task 33.17 (`TODO.md`, ⏸ checkpoint: nothing is built before the human picks). Written 2026-12-19 against `main` at `8881c978` (v0.37.1). The human's request (2026-12-11): "elaborar uma forma melhor para o sistema atualizar, atualmente eu preciso fechar e abrir o aplicativo para ele reiniciar atualizado, isso quebra muito a UX". Read: #29 (updates), #18 (terminals end with the app; the question before closing), risk 9 ("Agentes morrem com o app", the task's "#9"), #37, 4.12 (sessions back after a restart), 4.19 and 19.11 (the update button and the saved download), 17.10 (translocation), 26.15–26.18 (a remote service keeps its terminals; Q8), 28.27 (back to where you were), 32.8q2 (the check's log lines).

Evidence was read, never written, on the human's Mac: the installed bundle, `~/Library/Logs/Hive/`, the timestamps of `~/.hive/bin/`, the process list and macOS's unified log (`log show`, which still holds 2026-12-11 and 2026-12-14). The installed Hive was not launched, quit or updated.

## 1. In one paragraph

**The update's restart works; what fails is everything before it.** A click on the title bar's button installs the new bundle, restarts Hive on it and starts a new service of the new version: seen twice in the Mac's log, each time in about a second (§3). But Hive looks for a new release **only when it starts** and says **nothing** while it looks and downloads. A Hive that stays open for days (the installed one has now run for five) never offers an update, so the human quits and reopens it to make it look, and quits again when nothing shows: seven times on 2026-12-14 alone, twice installing the `.dmg` by hand in between. **Recommended (option B, §5): Hive looks every 30 minutes while it runs, the title bar says what it is doing, and the click can wait for the agents:** "Update when they finish" restarts Hive by itself at the first moment no agent is in the middle of a turn. Keeping the terminals alive through an update (option C) is possible but is a new subsystem with a lasting cost; not recommended for Stage 33.

## 2. Today, from the click to the new version

1. **Looking.** The page asks once, right after it connects (`src/main.tsx:24`: `connect().then(() => transport.checkUpdate())`). The only other trigger is the app menu's "Check for Updates…" (17.13). Nothing looks again while Hive runs.
2. **Downloading.** `Hive::check_update` (`src-tauri/src/lib.rs`) asks GitHub's `latest.json`, downloads the installer at once, checks its signature and saves it in the app's cache folder (19.11). The UI hears nothing until it is saved: then `update_ready {version}`. A failed check or download says nothing in the UI unless the menu asked (since v0.37.1 the app's log says why, 32.8q2); a failed save says nothing even then.
3. **The button.** "Restart to update to vX" in the title bar, left of the bell. With an agent at risk (#18's states) the click asks first ("Update Hive?" → "Update and restart"); a translocated app explains how to move itself instead (17.10).
4. **Installing.** `Hive::install_update` runs the Tauri updater: the new bundle is unpacked beside the old one and swapped with it in one step (`renamex_np`, `RENAME_SWAP`), about a second. The button reads "Restarting…".
5. **Restarting.** `request_restart` (Tauri 2.12.5): the event loop ends, `on_run_event` closes the service connection (`Hive::shutdown`, at most 2 s), Hive's single-instance socket is let go, `/usr/bin/open -n /Applications/Hive.app` starts the new version, the old process exits.
6. **The service.** The local service lives exactly as long as the app's connection (#18): it lets go of its socket, saves the open sessions (4.12), ends every terminal (SIGHUP, 2 s, SIGKILL) and only then frees its lock. The new app's bridge copies the bundled `hive` to `~/.hive/bin/hive` and starts a new service, which waits for that lock (`daemon::lock`, 5 s). So app and service are the same version again with no handshake refusal (#29).
7. **Back.** As any launch: the window's size, position and full screen (17.18); the sidebar and panel; the space and place selected, each worktree's last tab, open files, pairs, diff bases and trees (28.27); every Claude session that ran in a Hive terminal, resumed with `claude --resume` (4.12). **Not back:** plain terminals and what ran in them, scrollback, a turn that was in progress (the resumed session waits for the human), unsaved edits in the editor. A remote host keeps its terminals (26.15), but its service is now the older version: its link is refused until the human restarts that service, which ends them (Q8).
8. **Quitting with a download waiting** installs it on the way out (`install_pending`), so the next launch is the new version.

## 3. Why the human still quits and reopens

### What the Mac's log shows

Times are local (-03). "Bundle" is `/Applications/Hive.app`. The two numbers in RunningBoard's name for each Hive process are the bundle folder's and the executable's inode (checked on today's bundle: 424470140 and 424470153, the process running now), so a replaced bundle shows as new numbers.

| When | What happened | Read as |
|---|---|---|
| 12-11 12:29:22 | Hive exits 0; 2.5 s later a new Hive, same bundle (0.35.0) | Quit and reopened by hand |
| 12-11 12:29:54.7 | That Hive runs `open`; the bundle's date becomes 12:29:54; 0.1 s later a process of the new bundle (0.36.0); the old one exits 0 | **Update installed and restarted by itself**, 30 s after the launch |
| 12-14 12:26:50 → 12:28:39 | Quit, reopen (32 s), quit, reopen (31 s), quit. The bundle never changes | Reopened twice to get 0.37.0, published about then (between 12:25 and 12:27); nothing was offered either time |
| 12-14 12:30:35 | The bundle is replaced by a copy that keeps its build date (12:23:22); the next two launches are ended by the system (`launchd (9, 8, 9)`), the third runs | **0.37.0 installed by hand from the `.dmg`**, with Gatekeeper's block of a quarantined app's first launch (README, macOS) |
| 12-14 15:50:50 → 15:51:44 | Quit, reopen (34 s), quit, reopen (10 s), quit | Reopened twice to get 0.37.1, which was only published about 15:59 (its bundle was built at 15:57) |
| 12-14 15:55:09 | The bundle is replaced by a copy dated 12:23:22 again; one launch ended by Gatekeeper (`GKQuarantineResolver` in the log), the next runs | **The 0.37.0 `.dmg` installed again**: it was still the latest release |
| 12-14 16:01:25 → 16:01:29 | Quit, reopen | By hand, a third time |
| 12-14 16:01:38.87 | That Hive runs `open` (pid 90756); bundle date 12:23:22 → 16:01:38; 16:01:39.05 a process of the new bundle (pid 90757); 16:01:39.13 the old one exits 0 | **Update installed and restarted by itself**, 9 s after the launch |
| 12-14 16:01:40 → 16:01:45 | `~/.hive/bin/hive` replaced (byte for byte the bundle's 0.37.1 `hive`); new service (pid 90805, child of the new app's bridge), `daemon.log` rotated; first terminals | New service, same version; no refusal. Three terminals start 4 s later: the sessions that were open, resumed (4.12) |
| 12-19 | pid 90757 still runs, with about 20 terminals | Five days without a launch, so without a check |

The release workflow takes about an hour from the tag to `publish` (`scripts/ci.sh jobs`: 47, 57 and 64 minutes for v0.36.0, v0.37.0, v0.37.1), and `latest.json` exists only after it.

### The three candidates the task names: ruled out

| Candidate | Evidence against |
|---|---|
| The restart does not happen | Both in-app updates in the log end with `open` run by the exiting Hive and a new process within 0.2 s (12-11 12:29:54, 12-14 16:01:38). Covered by `an_installed_update_restarts_the_app` and `a_downloaded_update_is_offered_then_installed_once_and_restarts` (`src-tauri/src/tests.rs`). `request_restart` ends the loop with `stop:`, not `terminate:`, so macOS's quit question (`should_quit`) is not asked again |
| It reopens the old bundle | The new process's bundle inode is the new bundle's (409230210 on 12-11; 424470140 on 12-14, whose `Info.plist` says 0.37.1) |
| The app comes back to the old service | The old service ended with the old app; the new bridge installed the new `hive` and started a new service 2 s after the restart. The service frees its lock last and the next one waits for it. Covered by `a_bridge_started_while_the_service_ends_gets_a_new_service` (`crates/hive/tests/integration/bridge.rs`) |

### The causes

**C1. Hive looks for an update only when it starts.** `src/main.tsx:24` is the only automatic check. Every in-app update in the log starts with a quit and a reopen by hand seconds before it; the Hive running now has not looked since 12-14. This is the request's "preciso fechar e abrir o aplicativo para ele reiniciar atualizado": the restart is automatic, getting Hive to notice is not.

**C2. Between the launch and the button Hive shows nothing.** No "checking", no "downloading", no "nothing new". After reopening, the human cannot tell an update on its way from none at all, so he quits again after 10 to 34 s (four times on 12-14) and falls back to the `.dmg` (twice, once reinstalling the version he already had). Why the two launches at 12:27 and 12:28 offered nothing is not recorded: 0.36.0 logged nothing about a check. The release had just been published; GitHub's `latest` may not have pointed at it yet, the check may have failed, or the download (tens of MB, silent) had not finished when Hive was quit: from launch to restart the 12-11 update took 30 s, the 12-14 one 9 s. On the screen all three look the same.

**C3 (makes both worse). A release exists about an hour after its tag,** so "I just released, reopen Hive" finds nothing for an hour, with nothing saying so.

### Tests that fail first

Not committed: each fix changes when or how #29's check runs, so it waits for the human's pick (§8, Q1–Q2). Part (3) writes them first.

- **T1 (C1, Rust, `src-tauri/src/tests.rs`, with the existing stand-in for GitHub):** an app whose release server first offers nothing and later a newer version, under a paused clock: once the check interval passes, the UI gets `update_ready {version}` with no `check_update` from the page. Today nothing arrives.
- **T2 (C1):** a second interval that finds the version already downloaded does not fetch the installer again (the stand-in counts one download), and a newer one replaces it. Today a check that was not asked from the menu downloads the same installer again.
- **T3 (C2, Rust and bun):** the UI gets `update_downloading {version, percent}` before `update_ready`, and the title bar shows it; a check from the menu that cannot save the download answers `update_checked {error}`. Today the UI hears nothing in between, and a failed save answers nothing.
- **T4 (e2e, mock transport, `?mock=update`):** from the menu's check to the button, the click, the question with an agent working, and the restart.

## 4. What an update costs today, even when it works

One click, about a second without a window, the service back two seconds later and the sessions resumed about six seconds after the restart (measured once, on 12-14, with three sessions open). What the restart ends is the real cost: **every local terminal**. Each agent in the middle of a turn stops and waits to be told to continue; each plain terminal (a dev server, a build) is gone. The human's Hive has about 20 terminals open, and he updates several times a week. The question before the click names the agents, as #18's does; it does not help him find a moment when nothing is lost.

One thing has never been seen in use: the restart with many terminals open, because the human always quit first (three sessions were open on 12-14). The new service waits at most 5 s for the old one's lock, while the old one may spend 3 s ending terminals plus its language servers and plugins. The integration test covers one terminal that ignores SIGHUP. Part (3)'s hand check does it with many (§7).

## 5. The flow: three options

| | A. Hive notices by itself | B. A, and the update can wait for the agents (recommended) | C. B, and the terminals survive |
|---|---|---|---|
| **Looking** | At start, every 30 minutes while running, on waking from sleep, and from the menu. **Changes #29** ("ao abrir" becomes "ao abrir e enquanto roda") | As A | As A |
| **Title bar while it works** | `Downloading v0.38.0… 42%` (text) → `Restart to update to v0.38.0` (the button) → `Restarting…`. After a check from the menu also `Checking for updates…` | As A, plus `Updating when 3 agents finish` (a button: update now, or not yet) and `Restarting to update in 10 s` | As A; no waiting state is needed |
| **Before the click** | Today's question when an agent is at risk: "Updating restarts Hive, which ends every terminal and the agents in them" | The same question with a third answer: **Update when they finish** (first), Update now, Cancel (focused, 32.18). **Changes #29** (the click may wait; the restart then needs no second click) and adds an answer to #18's question for an update | No question: nothing ends. Only when the new version cannot take the terminals over does today's question come back, saying so |
| **The service and its terminals** | As today: the service ends with the app, a new one of the new version starts; every local terminal ends; Claude sessions are resumed (4.12) | As today, but at a moment when no agent is mid-turn: nothing in progress is cut. Plain terminals still end, as the question says | The old service hands its PTYs to the new version's service and the app reattaches them as it does a remote host's (26.16): shells, agents and their turns keep running. **Changes #18 and risk 9** (terminals no longer end with an update) **and #29** (a service of the previous version hands over instead of being refused) |
| **What comes back** | §2 item 7, plus a notice "Hive updated to v0.38.0" | As A | Everything, scrollback's last 1 MiB included; unsaved editor edits still not |
| **Cost** | About 3 points | About 8 points in all (the task's estimate) | About 21 more, after a spike of its own; Unix only (not the native Windows service) |
| **Risks** | Low. A check every 30 minutes is one small request to GitHub | A restart the human is not watching: typed but unsent text is lost (hence the countdown), a plain terminal's job ends later than the click. The relaunch must not take the focus from another app | High. A failed hand-over ends every terminal at once, unannounced. Version N's sessions keep calling `hive hook` and the status line of N+1, so those, and the hand-over format, become a contract between releases, tested on every release. The first update after it ships still ends the terminals |

**Recommendation: B.** A alone fixes what the request describes: nobody quits Hive to make it look. B adds the one thing that makes the click cheap for someone who always has agents running: click once when the button shows, and Hive updates at the first moment that costs nothing, also when he is away. C is the only option that never interrupts anything, but it turns a restart into a hand-over between two versions of the service, and most of Hive's logic lives there (#37): a candidate for after 1.0, with its own spike, not for the stage that polishes 1.0.

Left out on purpose: letting the new app talk to the old service when only the app changed (it would keep the terminals for free, but #29's "same version on both sides" goes, and an update would leave the old logic running, since the logic is the service's); and restarting with no click at all when nobody is at risk (§8, Q5).

## 6. Option B, step by step

1. **Hive looks** at start, then every 30 minutes, and when the Mac wakes if 30 minutes have passed. The timer is the app's (Rust, #37), not the page's; one check at a time. A check from the menu works as today. A failed background check says nothing in the UI and its reason in the app's log (32.8q2, unchanged).
2. **A newer release is found:** the title bar's update slot shows `Downloading v0.38.0… 42%`, plain text (no percent when GitHub gives no length). A version already downloaded is not fetched again; a newer one replaces it.
3. **Saved and verified:** the slot becomes the button, `Restart to update to v0.38.0`. No toast, no dialog: it waits for the human. Quitting Hive installs it on the way out, as today.
4. **The click, nobody at risk:** `Restarting…`, the install, the restart. As today.
5. **The click, agents at risk:** "Update Hive?" says what ends (today's text) and offers **Update when they finish**, **Update now** and **Cancel**.
6. **Waiting:** the slot reads `Updating when 3 agents finish`; a click on it offers "Update now" and "Don't update yet". The app side decides the moment (#37; it already follows the agents' states for the quit question): no agent working, with subagents, or waiting for a permission, a plan or an answer. An agent waiting for the human's next message does not hold it: its session resumes where it stopped.
7. **The moment comes:** a notice and the slot count down, `Restarting to update in 10 s`, with "Not now" (back to step 3). An agent starting a turn meanwhile goes back to step 6. Then the install and the restart; when Hive was not the front app, the new one opens without taking the focus.
8. **Back:** the same place (§2 item 7), the sessions resumed, and one notice: "Hive updated to v0.38.0".
9. **A failure** at any step: "Update failed: <reason>" as today, and the button is back.

Nothing in the service or its protocol changes: every new message is between the app's Rust side and the page (`update_downloading`, `update_waiting`; `install_update {when}`, `cancel_update`).

### Design checklist (`sharp-edges`)

- **Zero, missing:** the 30 minutes and the 10 seconds are constants, not settings: no `0` to define. A download with no length shows no percent.
- **Bounds:** one check and one download at a time; a tick during one is skipped. The version shown comes from `latest.json` (HTTPS; the installer's signature is checked, the manifest's text is not): shown cut to a short length.
- **Precedence:** "Update now" always wins over a waiting update; quitting installs whatever is downloaded.
- **Dangerous switches:** none added. No setting turns the question off beyond today's `confirm_close`.
- **Silent failure:** a failed save now answers a check from the menu; a background failure stays in the log by 32.8q2's decision.
- **Paths, environment:** nothing new. The relaunch is `/usr/bin/open` with fixed arguments and the app's own bundle path.

## 7. What part (3) needs

- **App (Rust, `src-tauri`):** the check timer and the wake hook; the download's progress; skip a version already downloaded; the waiting state and its moment from the agents' states the app already tracks; the countdown; a relaunch that does not take the focus when Hive is not in front (its own `open -n -g`, as Tauri's restart always activates); a failed save answered.
- **UI:** the title bar slot's states; the question's third answer; the notices; the mock's `update` scenario with the new messages. The "updated to" notice needs the last version the page ran (its `localStorage`, UI state only).
- **Docs:** the message catalog in `docs/architecture.md`; the README's update note.
- **Tests:** T1–T4 (§3) first; bun for the slot and the dialog; e2e on the mock from the check to the restart.
- **33.15's hand check gains:** with vN running and N+1 published, wait for the button without touching Hive (or use the menu) and watch the download; click with an agent working, choose "Update when they finish", let it finish, watch the countdown and the restart; the notice, the place and the sessions after it; the same restart with 20 terminals open, timed; quit with the button showing and reopen on N+1; a remote host across the update.
- **No new dependency.**

## 8. Questions for the human

1. **Which flow: A, B or C?** *Recommended: B.*
2. **How often does a running Hive look?** *Recommended: every 30 minutes, and on waking from sleep; a constant, not a setting.* Changes #29's "ao abrir".
3. **(B) What does "when they finish" wait for?** *Recommended: no agent in the middle of a turn (working, with subagents, waiting for a permission, a plan or an answer). Agents waiting for your next message do not hold it;* waiting for those too would rarely ever come with many agents open.
4. **(B) How does the unattended restart announce itself?** *Recommended: a 10 s countdown in the title bar and a notice with "Not now"; it opens without taking the focus when you are in another app.*
5. **With nobody at risk, does Hive still wait for the click?** *Recommended: yes.* A window that restarts unasked while you read a diff is worse than a button that waits, and quitting installs the update anyway.
6. **Is the download shown for a check Hive made by itself, or only for one from the menu?** *Recommended: always: one rule, and it lasts seconds.*
7. **After the restart, does Hive say "Hive updated to vX"?** *Recommended: yes, one notice in the status bar,* so a restart that worked is not mistaken for one that did not.
8. **Unsaved edits in the editor are lost by the update's restart, and by quitting, without a word** (closing a tab asks, 8.20). **Should both questions name them?** *Recommended: yes, one more line ("2 files have unsaved changes"), as a task of its own;* it adds to #18's question.
9. **A remote host after an update** is refused until its service restarts, asked only after the fact (Q8, 26.17). **Should the update's question ask it before the click** ("devbox: restart its service too, which ends 3 terminals")? *Recommended: yes if you use remote hosts daily, otherwise leave Q8 as it is;* about 2 points, and it moves Q8's question.
