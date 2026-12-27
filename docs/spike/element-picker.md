# Spike 37.17: point at an element in the preview

Status: **proposal**, for the human at Stage 37's ⏸ checkpoint; 38.14 builds it, or is dropped. No product code. Written 2026-12-27 from `main` at `5835f8ed`: Tauri 2.13.1, wry 0.58.2, webview2-com 0.39.1, `objc2-web-kit` 0.3.2, WebKit's `main` branch, and headless experiments (§8). Idea 28: Orca's Design Mode and Claude Desktop's element selection.

Each claim is marked where it matters: **[run]** seen in an experiment, **[source]** read in source code, **[docs]** read in primary documentation, **[not verified]** reasoned only.

## 1. Recommendation

**Yes, on macOS, with one condition: a check in a real WKWebView comes first (§6, step 0).** Nothing is injected into the page ahead of time and the page never receives the click.

1. The user presses **Point at an element** in the preview's bar. Hive's own page puts a transparent layer over the frame, so the pointer and the keyboard stay in Hive.
2. For the point under the mouse, the app asks WebKit to run a small fixed script **in that frame, in Hive's own content world** (`evaluateJavaScript:inFrame:inContentWorld:`, macOS 11 and later). It returns the element's box, tag, selector and text. Hive draws the outline on its own layer.
3. On the click, a second script in the page's world reads the framework's debug fields as a **hint** of the component and its file. The service keeps the hint only when it names a real file of the worktree.
4. The user sees the reference, adds a note and picks the agent. It is pasted without Enter, as review comments are (#52).

This leaves the sandbox, the CSP, the navigation guard and the IPC guard as they are, and touches no project file. It needs no new dependency and no port.

**What it cannot promise is the source file and line.** The selector, the text and usually the component's name are reliable for an honest page. The file is often there in development, and an exact line only sometimes (§5). Source maps should stay out of the first version.

## 2. What exists today

- **The preview** is an iframe in the Scripts tab: `src="http://localhost:<port>/"`, `sandbox="allow-scripts allow-same-origin allow-forms"` (`src/shell/ScriptsView.tsx:222-228`). It is another origin than the app, so the app's JavaScript cannot read it. A remote host's worktree has no preview (26.18).
- **Navigation:** `dev_server_url` admits only `http://localhost` at ports 20000–29999, and `frame_navigation` keeps the main frame and file previews out of it (`src-tauri/src/lib.rs:372-396`). On macOS `guard_frames` checks each frame's navigation natively, and so already receives the frame's `WKFrameInfo` (`src-tauri/src/macos.rs`, `frame_admits`).
- **IPC:** Tauri's scripts go to the main frame only, and `guard_ipc` drops any message that is not from the app's top document.
- **CSP** of the app: `script-src 'self'`, `frame-src … http://localhost:*`. The app has no `message` listener (`docs/review/security.md`, R32.5.19), and this design adds none.
- **Still open:** R32.5.19, a dev-server frame may navigate to `tauri://localhost`. `frame_navigation` still admits it. 38.14 should close it (small), since it starts running code in that frame.

**The threat.** The page is the repository's own code and everything it loads: a dependency, an ad, a user's comment shown by the app. It may be hostile. It must not gain access to Hive, make a pick the user did not make, or slip instructions or files into the agent's prompt unseen.

## 3. The options

| | WKWebView (macOS) | WebView2 (Windows) | WebKitGTK (Linux) | Isolation from the page | Project files | Effort |
|---|---|---|---|---|---|---|
| **A. Ask the frame on demand, in Hive's own world** (recommended) | Yes, public API | Yes in the page's world; own world only through CDP | Main frame only: needs B | Best | Untouched | 13 pts, macOS |
| B. A script injected into all frames | Yes | Yes, page's world | Yes | Good in an own world, poor in the page's | Untouched | 10–13 pts |
| C. A child webview for the preview | Yes | Yes | Weak | Changes the boundary; still needs A or B | Untouched | 20+ pts |
| D. A proxy in the service adding a script | Yes | Yes | Yes | Poor | Untouched | 15–20 pts |
| E. A snippet or dev-server plugin | Yes | Yes | Yes | Poor | **Changed** | 3–5 pts |
| F. The webview's own inspector | By hand only | CDP has a picker | By hand only | Good | Untouched | 1–2 pts by hand |
| G. A Chrome driven over CDP | Another window | Another window | Another window | Good | Untouched | 13–20 pts |

### A. Ask the frame on demand

- **WKWebView.** `evaluateJavaScript:inFrame:inContentWorld:completionHandler:` is public since macOS 11. **[docs, WebKit's header]** A named `WKContentWorld` shares the DOM with the page but not its JavaScript objects. A frame that is gone gives an error (`WKErrorJavaScriptInvalidFrameTarget`), not a run elsewhere. WebKit finds the frame by the id inside the `WKFrameInfo` **[source, `WKWebView.mm`]**. The header also calls that object "transient" and says it does not identify a frame across delegate calls, so keeping one from the last navigation relies on behaviour the contract does not promise. That is why step 0 exists.
- **Tauri and wry** do not expose this: `eval` runs in the main frame. Hive would send the message itself through `with_webview`, as `macos.rs` does for its guards. `macos.rs` already builds Objective-C blocks by hand, so no crate is needed.
- **WebView2.** `CoreWebView2Frame.ExecuteScript` runs a script in a frame (SDK 1.0.1108.44 **[docs]**) and webview2-com 0.39.1 binds it **[source]**. It has no parameter for a world, and I found no isolated-world API outside CDP. `Page.createIsolatedWorld` through `CallDevToolsProtocolMethodForSession` (SDK 1.0.1185.39) reaches another origin's frame. **[docs; not verified]**
- **WebKitGTK.** `webkit_web_view_evaluate_javascript` takes a world name but only the main frame. **[source]** Linux would need B.
- **The page's CSP, cookies, HMR and service workers** are untouched: the page is served and loaded exactly as before, at its own origin. The probe ran in the own world of a page whose CSP allows only a nonce **[run, Playwright]**; the same in WKWebView is **[not verified]**.
- **One risk to check.** `evaluateJavaScript` runs with a forced user gesture, which newer WebKit takes back afterwards for some apps **[source]**. If it does not for Hive, a hostile page could use that moment for what needs a gesture: writing the clipboard, opening a file chooser. Step 0 tests it.

### B. A script injected into all frames

- **wry and Tauri expose it:** `WebviewWindowBuilder::initialization_script_for_all_frames` becomes a `WKUserScript` with `forMainFrameOnly: false`, and WebKitGTK's `AllFrames`. **[source]** WebView2's `AddScriptToExecuteOnDocumentCreated` always runs in child frames too, whatever the option. **[source, docs]**
- **But always in the page's world.** wry calls `initWithSource:injectionTime:forMainFrameOnly:`, never the variant with a world. **[source]** An own world needs a direct call (WKWebView), or `webkit_user_script_new_for_world` (WebKitGTK 2.22 **[docs]**).
- **It has to answer somehow.** In the page's world the page can call the same handler, so it can invent picks. A `postMessage` to the parent has the same fault and needs the app to start listening to messages.
- It runs in every frame, all the time, including file previews (`hive-file:`), for a feature used now and then. If it listens for clicks itself, it also races the page's own listeners.
- Best kept as the fallback for Linux, and for macOS if step 0 finds the kept frame unreliable: a message from an own-world script brings a fresh `WKFrameInfo`.

### C. A child webview for the preview

- Tauri's `Window::add_child` is behind the `unstable` feature. **[source]** The child is a native view drawn over the page: Hive's dialogs, palette and menus would go under it, and its size must follow the panel. **[not verified, known behaviour of native child views]**
- The dev server would become a **main frame**. Tauri puts its internals and the invoke key into every webview's main frame **[source, `manager/webview.rs:163-206`]**, so untrusted code would hold the key and only the checks behind it would remain. `guard_ipc` keeps only the first webview's handlers, and its own comment warns about having more than one.
- It gains real top-level behaviour (pages that refuse frames) and still needs A or B to pick anything. Worth its own task only if the preview becomes a real browser.

### D. A proxy in the service

- It opens a TCP port, which #14 excludes; any site in the user's browser could then talk to it.
- The page moves to another origin: `localStorage`, service workers, OAuth redirects and CORS lists change, while cookies on `localhost` are shared between ports.
- The proxy must rewrite HTML and loosen the page's CSP to admit its script, so the preview is no longer the user's page. The script runs in the page's world and can be spoofed as in B.
- HMR needs WebSocket forwarding: Vite's client connects to the host and port its module came from, then falls back to the real server **[source, Vite 8.4.6 client]**. Each dev server has its own version of this.

### E. A snippet or dev-server plugin

- Tools of this kind (vite-plugin-vue-inspector, code-inspector, react-grab) give the best source locations, since the build marks each element.
- It changes the project's files or dependencies, which the task rules out, and works only where someone installed it. Messages from it are the page's word.
- **Worth keeping from it:** if a project already has such marks as attributes, Hive's script can read them later at almost no cost.

### F. The webview's own inspector

- WebKit's inspector picks elements, but has no public way to tell the app which one. The user would copy the selector by hand. Release builds of Tauri also leave it out (the `devtools` feature).
- On WebView2, CDP's `Overlay.setInspectMode` with `Overlay.inspectNodeRequested` is a ready-made picker (an experimental domain **[docs]**). It covers Windows only, and says nothing of the source file.

### G. A Chrome driven over CDP

- It gives a full picker with real Chrome behaviour, but in a second window outside Hive, with its own profile: since Chrome 136 the debugging switches are ignored on the default one. **[docs]** The user must have Chrome.
- With `--remote-debugging-port`, any local process can drive that browser; `--remote-debugging-pipe` avoids it. Hive would become a browser's owner, a large new job for one click.

## 4. What the page can still do under A

| The page tries to… | Result |
|---|---|
| see the click, or swallow it | It cannot. With listeners for four pointer events on `window`, a click on Hive's layer reached Hive and the page counted 0 events. **[run]** |
| start a pick, or send one | It cannot. There is no handler or listener to call; only Hive asks. |
| replace `elementFromPoint`, `getBoundingClientRect`, `JSON.stringify` | No effect in the own world, in both engines. In the page's world the same page returned the wrong element. **[run]** |
| confuse the script through the DOM | It can: a form with inputs named `id`, `tagName` and `getAttribute` hides those properties **in every world** **[run]**. The script must call the prototypes' own getters; written so, it returned the right element. |
| lie about the content | It can, always. Text, classes and ids are the page's, and an invisible element can lie over another. The outline and the shown reference are the user's check. |
| lie about the component or file | It can: that hint comes from the page's world. A false one can only name a real file of the worktree. |
| read anything of Hive's | It cannot. The script holds no secret and changes no DOM. The page learns nothing of the note or the agent. |
| put instructions into the prompt | It can put **words** there, as any quoted page can. §7 limits and marks them, and the user presses Enter. |

## 5. From the element to its file: what is real

Measured with Vite 8.4.6 in development, in Chromium 161 and Playwright's WebKit 27.2. All these fields are JavaScript properties on the element. The own world does not see them **[run]**, so they need the second script, in the page's world.

| | What a development build gives | File | Line |
|---|---|---|---|
| **Svelte 5** (5.63) | `element.__svelte_meta.loc`: `{"file":"src/Card.svelte","line":6,"column":2}` **[run]** | Yes | **Yes, exact** |
| **Vue 3** (3.5) | `element.__vueParentComponent.type.__file`: the component's absolute path **[run]** | Yes | No |
| **React 19.1 and later** (19.3.1) | No `_debugSource`. The fiber's `_debugStack` is an `Error` whose stack names the served module **[run]** | Usually, from the URL | Only through the source map |
| **React 19.0** | Neither field in `react-dom` 19.0.0 **[source]** | No | No |
| **React 18** | `_debugSource` in `react-dom` 18.3.1 **[source]**, when the JSX transform fills it | Yes | Yes **[not verified]** |
| **Any production build** | React's build has no `_debugStack`; Vue sets its field only in development or with a devtools flag **[source]** | No | No |
| **Plain HTML, server templates** | Nothing | No | No |

**React in WebKit loses more than in Chrome.** For `<button>` returned by `Button`, Chromium's stack has the frame `Button … Card.jsx:7:25`. WebKit's has **no frame of `Button` at all**: only React's own. The same held for every element that is what its component returns, while elements nested inside kept their frame. **[run]** The likely cause is that JavaScriptCore drops the frame of a tail call (`return jsxDEV(…)`). The owner's stack is still there, but it says where `<Button>` is **used** (`Card`, line 28 as served), not where it is written. So on macOS, for the outermost element of a component, Hive can honestly say "in component `Button`, used in `src/Card.jsx`".

**Source maps** do work: Vite's inline map turned the served `7:25` into line 6 and `28:20` into line 17, both right. **[run]** But the served line without the map is wrong (28 for 17), so it must never be shown. Reading maps means fetching modules the page controls and decoding them, for one framework, and in WebKit not for the outermost elements. Not worth it in the first version.

**What is only a guess:**
- Bundlers whose URLs are chunks and not files (webpack, Turbopack, Next.js) should give the component's name and no file. Not tested.
- React keeps real stacks only for about the first 10 000 elements it creates each second **[source]**, so a large page may give none.
- A `src/Card.jsx` in the URL is relative to the dev server's root, not the worktree's. In a monorepo several files may match. The service then gives no file.
- These are private fields. React's maintainers say the fiber's structure can break in any release, so every read must be allowed to fail quietly.

## 6. What 38.14 would build (13 points, macOS)

**Step 0, before anything else: a real WKWebView.** Playwright's WebKit is the same engine family, but not the same API, so four things must be seen in a real one:
1. the frame kept from `guard_frames` still answers after a reload, a navigation and HMR;
2. the own world runs under a strict CSP;
3. no user gesture is left behind for the page;
4. one question answers quickly enough to follow the mouse.

Agents may not open windows on the human's Mac. The check is a test in `macos.yml` with a webview that has no window, if that proves possible, else a two-minute check by the human. If (1) fails, use B in an own world to get the frame. If (3) fails, ask only on the click and not while hovering, and put the question back to the human.

| Part | What | Points |
|---|---|---|
| App, macOS | Keep the preview frame's `WKFrameInfo`; one typed command that takes a point (never a script); time limit; one question at a time; close R32.5.19 | 4 |
| The two scripts | Own world: element at the point, box, selector, text, and parent/child/sibling steps. Page's world: component and file hint. Fixed text in the app's binary | 3 |
| Service | Validate, clean and limit the answer; find the hinted file in the worktree; build the reference's text (#37). `docs/architecture.md`, the mock, `roles.rs` (a guest: no) | 2 |
| Frontend | The button, the layer and outline, keyboard, the note and agent picker (`SendButton`, `target.ts`), every state | 3 |
| Tests | The scripts in e2e, Chromium and WebKit, against honest, hostile and very large pages | 1 |

**The reference**, pasted and not sent:

```
In the preview of http://localhost:20001/settings, this element (quoted from the page):
- selector: section.card > button#save.primary
- text: "Save"
- component: Button, used in @src/Card.jsx
Note: make it full width
```

**The selector** climbs to the nearest `id`, with at most three classes per step, and says how many elements match. Without an `:nth-of-type` step, a cell of a large grid gave a selector matching all 20 000 of them **[run]**, so that step is needed when there is more than one match.

**Keyboard** (D36.3): ↑ parent, ↓ first child, ← → siblings, Enter picks, Esc leaves. A palette command, and no default shortcut (#35).

**Said plainly in the UI:** no server answering, a page that moved on during the pick, nothing under the pointer.

**Left out:** source maps; a frame inside the page (the frame element itself is named); closed shadow roots; screenshots and computed styles, which Orca can add; editing styles; remote hosts (no preview there). To reach something further down, the user scrolls before starting. Windows and Linux are Stage 40's (D35.1), so the button is not shown there.

## 7. Security rules for 38.14

1. **Only Hive asks.** No script stays in the page, no message handler, no `message` listener, no change to the sandbox, CSP, capabilities or IPC guard.
2. **The command takes numbers.** The frontend sends a point or a step (`parent`, `child`…); the scripts are constants. Nothing from the page or the frontend is ever joined into a script.
3. **Only the preview's frame.** Rust checks that the kept frame's URL passes `dev_server_url` before asking, and that the answer's `location.origin` is the port shown. Never the main frame, never `hive-file:`. A frame that is gone is an error, never a fallback to the main frame: passing nil means the main frame.
4. **The own world decides what was picked.** The page's world only gives the component and file hint, and can change nothing else.
5. **The answer is untrusted.** At most 16 KiB; a strict shape; selector 512, text 200, component 80 characters; `adapter::invisible` characters out and every whitespace run made one space, so no page text starts a new line or ends the paste.
6. **No `@` from the page.** Claude Code reads `@path` in a prompt as a file to attach, so a page showing `@.env` could pull that file in. Page text and selectors have `@` replaced; only the service writes one, for a file it checked.
7. **The file is checked.** Relative to the worktree, a regular file inside it through links, never in `.git`, exactly one match; otherwise no file is named. The page's absolute path is never pasted.
8. **Form values stay out.** The text comes from the element's text, never an input's value, so a typed password is never read.
9. **The user sees and sends.** The whole reference is shown before it is pasted, marked as quoted from the page, with no Enter (#52).
10. Nothing of the page is logged. `security-reviewer` runs on the task.

## 8. How this was checked

Throwaway pages in a scratch folder: Vite 8.4.6 with React 19.3.1, Vue 3.5.48 and Svelte 5.63, shown in an iframe with the preview's own `sandbox` value, from a parent at another port. Headless Playwright 1.66.1, Chromium 161 and WebKit 27.2. No window was opened, Hive's app was not run, and nothing was installed in the repository.

**Where this differs from the app:**
- Playwright's own world is reached through its selector engines (`contentScript: true`), not `WKContentWorld`.
- It is Playwright's build of WebKit, not macOS's.
- The parent was an `http:` page, not `tauri://`.

**Speed.** On a page with 20 000 elements, building the selector and counting its matches took 1.2 ms in Chromium. WebKit's clock reported 0, being too coarse to tell. The trip between the app and WebKit was not measured.

**Not verified:** anything in a real WKWebView, WebView2 or WebKitGTK; frames under WebKit's site isolation; Next.js, webpack and Turbopack; the React Compiler's effect on stacks; how Claude Code treats `@` inside quotes (rule 6 assumes the worst); the cookie, service worker and OAuth effects of option D, which come from how origins work and not from a test.

**Sources:**
- WebKit: `WKWebView.h`, `WKWebView.mm`, `WKFrameInfo.h` and `WebKitWebView.cpp` (`github.com/WebKit/WebKit`, `main`, 2026-12-27); [`webkit_user_script_new_for_world`](https://webkitgtk.org/reference/webkit2gtk/stable/ctor.UserScript.new_for_world.html).
- WebView2: [frames](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/frames), [`ICoreWebView2Frame2`](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2frame2), [`ICoreWebView2_11`](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_11), [`AddScriptToExecuteOnDocumentCreated`](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2).
- Tauri, wry and the bindings: the crates' source at the versions above.
- React: [the removal of `_debugSource`](https://github.com/facebook/react/issues/29092) (read as a search summary), and `react-dom` 18.3.1, 19.0.0, 19.1.0 and 19.3.1 as published.
- Chrome: [the debugging switches since 136](https://developer.chrome.com/blog/remote-debugging-port); the protocol's `browser_protocol.json`.
- Others' versions: [Orca's Design Mode](https://orca.dev/docs/browser/design-mode) sends the selector, text and note, and the source file only "when a dev source map is available". [Claude Desktop](https://code.claude.com/docs/en/desktop) has a shortcut to select an element; the part of its page that was read does not say what is sent.

## 9. Questions for the human

- **Q1. Build it (38.14, 13 points), knowing the file is a hint and the line is usually missing?** *Recommendation: yes*, on macOS, if step 0 passes. The selector, text, component name and your note are what the agent needs to find the code. If an exact file and line is the point of the feature for you, the answer is no.
- **Q2. Leave source maps out of the first version?** *Recommendation: yes.* They would add React's exact line only for some elements in WebKit, and mean decoding files the page controls. Reading marks a project's own inspector plugin already leaves is a cheaper next step.
- **Q3. What goes in the reference: only the selector, text, component, file and note, or also the element's HTML and styles, as Orca can?** *Recommendation: only the short one.* It is readable before you press Enter, and brings less of an untrusted page into the prompt.
- **Q4. If step 0 cannot run on CI without a window, will you do the check by hand (about two minutes, with written steps)?** *Recommendation: yes*, before the rest of 38.14 is built.
