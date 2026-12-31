use super::commands::*;
use super::*;

use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tokio::io::{AsyncWriteExt, DuplexStream};

const WAIT: Duration = Duration::from_secs(5);

async fn next<T>(rx: &mut mpsc::UnboundedReceiver<T>) -> T {
    tokio::time::timeout(WAIT, rx.recv())
        .await
        .unwrap()
        .unwrap()
}

/// Where a push of branch `b` goes: `origin`'s `refs/heads/b` (27.6).
fn push_at() -> PushAt {
    PushAt {
        remote: "origin".into(),
        merge: "refs/heads/b".into(),
    }
}

/// A failed job's log to paste into an agent (38.10).
fn failed_job() -> Quote {
    Quote::JobLog {
        job: "test".into(),
        workflow: "CI".into(),
        run: 9,
        branch: "main".into(),
        event: "push".into(),
        url: "https://github.com/o/r/actions/runs/9/job/4".into(),
        log: "1 fail".into(),
    }
}

/// A UI control channel and what it received.
fn ui() -> (Channel<Value>, mpsc::UnboundedReceiver<Value>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let channel = Channel::new(move |body| {
        let InvokeResponseBody::Json(json) = body else {
            panic!("control messages are JSON")
        };
        tx.send(serde_json::from_str(&json).unwrap()).unwrap();
        Ok(())
    });
    (channel, rx)
}

/// A terminal output channel and the bytes it received.
fn output() -> (
    Channel<InvokeResponseBody>,
    mpsc::UnboundedReceiver<Vec<u8>>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    let channel = Channel::new(move |body| {
        let InvokeResponseBody::Raw(bytes) = body else {
            panic!("terminal output is raw bytes")
        };
        tx.send(bytes).unwrap();
        Ok(())
    });
    (channel, rx)
}

/// The service end of an in-memory connection.
pub(crate) struct Service {
    reader: FramedRead<DuplexStream, FrameCodec>,
    writer: FramedWrite<DuplexStream, FrameCodec>,
}

impl Service {
    async fn next(&mut self) -> Frame {
        tokio::time::timeout(WAIT, self.reader.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    }

    pub(crate) async fn control(&mut self) -> (u32, Control) {
        let frame = self.next().await;
        (frame.channel, frame.to_control().unwrap())
    }

    pub(crate) async fn send(&mut self, channel: u32, message: Control) {
        self.writer
            .send(Frame::control(channel, &message))
            .await
            .unwrap();
    }
}

/// A `Hive` whose bridge cannot start, so a spawn would show up as `disconnected`.
fn hive() -> Hive {
    Hive::new("/nonexistent/hive-test".into(), vec![])
}

pub(crate) fn attach(hive: &Hive, reason: &'static str) -> Service {
    // One pipe per direction, so each side can close them separately.
    let (reader, writer) = tokio::io::duplex(1 << 16);
    let (to_service, from_app) = tokio::io::duplex(1 << 16);
    hive.attach(reader, to_service, async move { reason.to_owned() });
    Service {
        reader: FramedRead::new(from_app, FrameCodec),
        writer: FramedWrite::new(writer, FrameCodec),
    }
}

/// A connected `Hive` after a successful handshake.
async fn welcomed() -> (Hive, Service, mpsc::UnboundedReceiver<Value>) {
    let hive = hive();
    let (channel, mut rx) = ui();
    hive.link().ui = Some(channel);
    let mut service = attach(&hive, "bridge gone");
    assert_eq!(
        service.control().await,
        (0, Control::hello(Role::App, VERSION))
    );
    let welcome = Control::Welcome {
        version: VERSION.into(),
        distro: Some("Ubuntu".into()),
        warning: None,
        you: None,
        shared: false,
    };
    service.send(0, welcome).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "welcome", "version": VERSION, "distro": "Ubuntu", "warning": null, "channel": 0})
    );
    // The projects are requested right after the handshake.
    assert_eq!(service.control().await, (0, Control::ListProjects));
    (hive, service, rx)
}

#[test]
fn the_webview_navigates_only_within_the_app() {
    let url = |text: &str| tauri::Url::parse(text).unwrap();
    let outside = [
        "https://example.com/",
        "http://localhost:1420/",
        "tauri://evil.com/",
        "http://tauri.localhost.evil.com/",
        "http://tauri.localhost:8080/",
        "tauri://localhost:8080/",
        "file:///etc/passwd",
        "about:blank",
        "javascript:alert(1)",
    ];
    // Each platform's own origin only: Tauri does not serve the app from the other ones there.
    let platforms = [
        (
            true,
            "tauri://localhost/index.html#x",
            ["http://tauri.localhost/", "https://tauri.localhost/"],
        ),
        (
            false,
            "http://tauri.localhost/assets/a.js",
            ["tauri://localhost/", "https://tauri.localhost/"],
        ),
    ];
    for (macos, inside, others) in platforms {
        assert!(app_url(&url(inside), macos, None), "{inside}");
        for text in outside.iter().chain(&others) {
            assert!(!app_url(&url(text), macos, None), "{text} (macos: {macos})");
        }
    }
    // The dev server, when given, only on its own origin.
    let dev = url("http://localhost:1420");
    assert!(app_url(
        &url("http://localhost:1420/src/main.tsx"),
        false,
        Some(&dev)
    ));
    assert!(app_url(&url("http://tauri.localhost/"), false, Some(&dev)));
    for text in [
        "http://localhost:1421/",
        "https://localhost:1420/",
        "http://127.0.0.1:1420/",
    ] {
        assert!(!app_url(&url(text), false, Some(&dev)), "{text}");
    }
}

#[test]
fn only_the_apps_own_origin_reaches_the_ipc() {
    // A frame's URL (`postMessage`) or an `Origin` header (`fetch` of `ipc://`).
    for text in ["tauri://localhost", "tauri://localhost/index.html#x"] {
        assert!(ipc_from_app(text, true, None), "{text}");
    }
    let dev = tauri::Url::parse("http://localhost:1420").unwrap();
    assert!(ipc_from_app("http://localhost:1420", true, Some(&dev)));
    // A sandboxed frame's `null`, the files' scheme, a dev server, another platform's origin.
    for text in [
        "null",
        "",
        "hive-file://localhost",
        "hive-file://localhost/token/page.html",
        "http://hive-file.localhost",
        "http://localhost:5173",
        "http://localhost:20000",
        "http://tauri.localhost",
        "about:srcdoc",
    ] {
        assert!(!ipc_from_app(text, true, Some(&dev)), "{text}");
    }
}

#[test]
fn a_file_s_frame_stays_in_the_scheme_and_only_the_scripts_frame_reaches_a_dev_server() {
    let page = "hive-file://localhost/t/page.html";
    let app = "tauri://localhost/index.html";
    let dev = "http://localhost:20001/";
    for (main, current, source, to, admitted) in [
        // A previewed page: its own files only, whoever asks.
        (
            false,
            page,
            page,
            "hive-file://localhost/t/other.html",
            true,
        ),
        (false, page, page, dev, false),
        (false, page, page, "http://localhost:20001/evil.html", false),
        (false, page, page, "https://evil.com/", false),
        (false, page, page, "about:blank", false),
        (false, "", page, dev, false),
        (false, page, app, dev, false),
        (false, page, app, "https://evil.com/", false),
        (false, "", page, "https://evil.com/", false),
        // The Scripts tab's frame: its first load, then within the dev servers.
        (false, "", app, dev, true),
        (false, "about:blank", app, dev, true),
        // A fresh frame a page made (an `about:blank` child, its script run there): not the app's.
        (false, "about:blank", "about:blank", dev, false),
        (false, "", "", dev, false),
        (false, "", "https://evil.com/", dev, false),
        (false, dev, dev, "http://localhost:20003/", true),
        (false, "http://localhost:5173/", app, dev, false),
        (false, app, app, dev, false),
        // The main frame never goes to a dev server; the rest is the navigation guard's.
        (true, app, app, dev, false),
        (true, "", "", dev, false),
        (true, app, app, "tauri://localhost/other", true),
        (false, "", app, page, true),
        (true, app, app, "https://evil.com/", true),
        // Any other frame: a file or a dev server as above, a blank page, and nothing else.
        (false, "", app, "https://evil.com/", false),
        (false, "not a url", "", "also not", false),
        (false, "", app, "about:blank", true),
        (false, dev, dev, "about:blank", true),
        // Never the app itself, in a dev server's frame or one inside it (R32.5.19), nor a file.
        (false, dev, dev, "tauri://localhost/", false),
        (false, "", dev, "tauri://localhost/", false),
        (false, "", app, "tauri://localhost/", false),
        (false, dev, dev, page, false),
        (false, "", dev, page, false),
        (false, dev, app, page, false),
        // A blank frame inside a dev server's page, driven by its script.
        (false, "about:blank", "about:blank", page, false),
        (false, "", "", page, false),
    ] {
        assert_eq!(
            frame_navigation(main, current, source, to, None),
            admitted,
            "{main} {current:?} {source:?} → {to}"
        );
    }
    // A development build's app is at its dev server.
    let vite = tauri::Url::parse("http://localhost:1420").unwrap();
    let from_vite = "http://localhost:1420/index.html";
    assert!(frame_navigation(false, "", from_vite, dev, Some(&vite)));
    assert!(!frame_navigation(false, "", from_vite, dev, None));
}

#[test]
fn a_frame_loads_a_worktree_s_dev_server_on_localhost_at_a_block_s_port() {
    let url = |text: &str| tauri::Url::parse(text).unwrap();
    for text in ["http://localhost:20000/", "http://localhost:29999/a?b#c"] {
        assert!(dev_server_url(&url(text)), "{text}");
    }
    for text in [
        "http://localhost:19999/",
        "http://localhost:30000/",
        "http://localhost/",
        "https://localhost:20000/",
        "ws://localhost:20000/",
        "http://127.0.0.1:20000/",
        "http://localhost.evil.com:20000/",
        "http://evil.com:20000/",
    ] {
        assert!(!dev_server_url(&url(text)), "{text}");
    }
}

#[tokio::test]
async fn only_a_path_the_service_sent_opens_and_only_once() {
    let (hive, mut service, mut rx) = welcomed().await;
    let refused = |path: &str| Err(format!("Hive opens only a path the service sent: {path}"));
    // No opener given (`main.rs` gives one): an approved path still cannot open.
    let file = "\\\\wsl.localhost\\Ubuntu\\r\\a.ts";
    let target = |windows_path: Option<&str>| Control::EditorTarget {
        worktree: "/r".into(),
        path: "a.ts".into(),
        reveal: false,
        windows_path: windows_path.map(Into::into),
        error: None,
    };
    service.send(0, target(Some(file))).await;
    next(&mut rx).await;
    assert_eq!(
        hive.open_path(file.into(), false),
        Err("this app cannot open paths".into())
    );

    let (tx, opened) = std::sync::mpsc::channel();
    let opener = move |reveal| {
        let tx = tx.clone();
        move |path: &str| {
            tx.send((path.to_owned(), reveal)).unwrap();
            match path {
                "C:\\gone" => Err("no app for it"),
                _ => Ok(()),
            }
        }
    };
    let hive = hive.with_open(opener(false), opener(true));
    assert_eq!(hive.open_path(file.into(), false), refused(file)); // Taken by the try above.
    let log = "\\\\wsl.localhost\\Ubuntu\\home\\you\\.claude\\projects\\p\\s.jsonl";
    let located = Control::SessionLocated {
        id: "s".into(),
        target: SessionTarget::Log,
        windows_path: Some(log.into()),
        error: None,
    };
    for message in [target(Some(file)), target(None), located] {
        service.send(0, message).await;
        next(&mut rx).await;
    }
    assert_eq!(
        hive.open_path("C:\\evil.bat".into(), false),
        refused("C:\\evil.bat")
    );
    assert_eq!(hive.open_path(log.into(), true), Ok(()));
    assert_eq!(hive.open_path(file.into(), false), Ok(()));
    assert_eq!(hive.open_path(file.into(), false), refused(file));
    let calls: Vec<_> = opened.try_iter().collect();
    assert_eq!(calls, [(log.into(), true), (file.into(), false)]);

    // Only the newest paths wait: the oldest goes past the limit.
    let paths: Vec<String> = (0..=APPROVED_LIMIT).map(|i| format!("C:\\{i}")).collect();
    for path in &paths {
        service.send(0, target(Some(path))).await;
        next(&mut rx).await;
    }
    assert_eq!(hive.open_path(paths[0].clone(), false), refused(&paths[0]));
    for path in &paths[1..] {
        assert_eq!(hive.open_path(path.clone(), false), Ok(()), "{path}");
    }
    assert_eq!(opened.try_iter().count(), APPROVED_LIMIT);

    // The opener's error reaches the UI, and the path is used up all the same.
    service.send(0, target(Some("C:\\gone"))).await;
    next(&mut rx).await;
    let gone = || hive.open_path("C:\\gone".into(), false);
    assert_eq!(gone(), Err("no app for it".into()));
    assert_eq!(gone(), refused("C:\\gone"));

    // A path checked only to be revealed (D19.1) never opens; one checked to open may be
    // revealed too.
    let bundle = "/r/Shop.app";
    let revealed = Control::EditorTarget {
        worktree: "/r".into(),
        path: "Shop.app".into(),
        reveal: true,
        windows_path: Some(bundle.into()),
        error: None,
    };
    for message in [revealed, target(Some(file))] {
        service.send(0, message).await;
        next(&mut rx).await;
    }
    // The refused open does not use the approval up.
    assert_eq!(hive.open_path(bundle.into(), false), refused(bundle));
    assert_eq!(hive.open_path(bundle.into(), true), Ok(()));
    assert_eq!(hive.open_path(file.into(), true), Ok(()));
    let calls: Vec<_> = opened.try_iter().skip(1).collect(); // After "C:\gone".
    assert_eq!(calls, [(bundle.into(), true), (file.into(), true)]);
}

#[test]
fn the_built_config_has_the_csp_and_builds_its_own_window() {
    let config: tauri::utils::config::Config =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let security = &config.app.security;
    let csp = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
               img-src 'self' data: hive-file: http://hive-file.localhost; \
               frame-src hive-file: http://hive-file.localhost http://localhost:*; \
               font-src 'self' data:; connect-src ipc: http://ipc.localhost";
    assert_eq!(security.csp.as_ref().unwrap().to_string(), csp);
    // The dev CSP adds the Vite hot-reload socket. Tauri applies a CSP only to the pages it
    // serves itself, so on desktop not to the dev server's.
    let dev = security.dev_csp.as_ref().unwrap().to_string();
    assert!(
        dev.ends_with("connect-src ipc: http://ipc.localhost ws://localhost:1420"),
        "{dev}"
    );
    // `main.rs` builds the window, with the navigation guard; a window per platform config.
    assert!(config.app.windows.iter().all(|window| !window.create));
    let macos: Value = serde_json::from_str(include_str!("../tauri.macos.conf.json")).unwrap();
    let windows = macos["app"]["windows"].as_array().unwrap();
    assert!(windows.iter().all(|window| window["create"] == false));
    // The webview opens nothing itself: paths go through `open_path`, links through
    // `open_url` (26.19).
    let capability: Value =
        serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
    let opener: Vec<_> = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|permission| permission.to_string().contains("opener:"))
        .collect();
    assert!(opener.is_empty(), "{opener:?}");
}

/// The licences of the bundled fonts (their OFL, and CC BY 4.0's credit for the emoji, 36.8)
/// reach the user inside the app: each file beside the fonts is a resource, and nothing else is.
/// The release configs' own resources are merged with these.
#[test]
fn the_bundle_carries_the_licence_of_every_font() {
    let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let listed: std::collections::BTreeMap<String, String> =
        serde_json::from_value(config["bundle"]["resources"].clone()).unwrap();
    let fonts = "../src/assets/fonts";
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(fonts);
    let licences: std::collections::BTreeMap<String, String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("LICENSE-") || name.starts_with("README-"))
        .map(|name| (format!("{fonts}/{name}"), format!("licenses/{name}")))
        .collect();
    assert!(licences.contains_key("../src/assets/fonts/LICENSE-Twemoji.txt"));
    assert_eq!(listed, licences);
}

#[test]
fn bridge_runs_a_constant_script_without_a_shell_config() {
    let (program, args, bundled) = bridge_command(false, &|_| None, None);
    assert!(!bundled);
    assert_eq!(program, "wsl.exe");
    assert_eq!(
        args,
        ["--exec", "/bin/sh", "-c", BRIDGE_SCRIPT, "sh", "", ""].map(OsString::from)
    );
}

#[test]
fn bridge_overrides_are_separate_arguments() {
    let bundled = std::env::current_exe().unwrap();
    let (_, args, runs_bundled) = bridge_command(
        false,
        &|key| match key {
            "HIVE_WSL_DISTRO" => Some("Ubuntu".into()),
            "HIVE_BRIDGE" => Some("/src/hive; rm -rf ~".into()),
            _ => None,
        },
        Some(bundled.clone()),
    );
    let expected = [
        "-d".into(),
        "Ubuntu".into(),
        "--exec".into(),
        "/bin/sh".into(),
        "-c".into(),
        BRIDGE_SCRIPT.into(),
        "sh".into(),
        "/src/hive; rm -rf ~".into(),
        bundled.into_os_string(),
    ];
    assert_eq!(args, expected);
    // `HIVE_BRIDGE` wins over the bundled `hive`: a development build.
    assert!(!runs_bundled);
}

#[test]
fn on_macos_the_same_script_runs_in_sh_without_wsl() {
    let bundled = std::env::current_exe().unwrap();
    let (program, args, _) = bridge_command(
        true,
        &|key| match key {
            "HIVE_WSL_DISTRO" => Some("Ubuntu".into()),
            "HIVE_BRIDGE" => Some("/src/hive".into()),
            _ => None,
        },
        Some(bundled.clone()),
    );
    assert_eq!(program, "/bin/sh");
    let expected = [
        "-c".into(),
        BRIDGE_SCRIPT.into(),
        "sh".into(),
        "/src/hive".into(),
        bundled.into_os_string(),
    ];
    assert_eq!(args, expected);
}

#[test]
fn empty_overrides_and_a_missing_bundle_are_ignored() {
    let missing = std::env::temp_dir().join("hive-no-such-bundle");
    assert_eq!(
        bridge_command(false, &|_| Some("".into()), Some(missing)),
        bridge_command(false, &|_| None, None)
    );
}

#[test]
fn an_installed_app_runs_its_bundled_hive() {
    let bundled = std::env::current_exe().unwrap();
    for macos in [false, true] {
        let (_, args, runs_bundled) = bridge_command(macos, &|_| None, Some(bundled.clone()));
        assert!(runs_bundled);
        assert_eq!(args.last(), Some(&bundled.clone().into_os_string()));
    }
}

#[test]
fn natively_the_bundled_hive_exe_runs_else_the_override_else_the_one_on_path() {
    let bundled = std::env::current_exe().unwrap();
    let over = |key: &str| (key == "HIVE_BRIDGE").then(|| OsString::from(r"C:\dev\hive.exe"));
    let bridge = || vec![OsString::from("bridge")];
    assert_eq!(
        native_bridge(&over, Some(bundled.clone())),
        (bundled.into_os_string(), bridge(), true)
    );
    let missing = std::env::temp_dir().join("hive-no-such-bundle.exe");
    assert_eq!(
        native_bridge(&over, Some(missing)),
        (r"C:\dev\hive.exe".into(), bridge(), false)
    );
    assert_eq!(
        native_bridge(&|_| Some("".into()), None),
        ("hive.exe".into(), bridge(), false)
    );
}

/// `wsl.exe -l -q`'s output: `stdout`, exiting 0 when `success`, else 1.
fn listed(success: bool, stdout: Vec<u8>) -> std::io::Result<Output> {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;
    let status = std::process::ExitStatus::from_raw(if success { 0 } else { 256 });
    Ok(Output {
        status,
        stdout,
        stderr: Vec::new(),
    })
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn wsl_counts_only_when_it_lists_a_distribution() {
    assert!(has_wsl(listed(true, utf16("Ubuntu\r\ndocker-desktop\r\n"))));
    // `WSL_UTF8=1` makes it print UTF-8.
    assert!(has_wsl(listed(true, b"Ubuntu\n".to_vec())));
    assert!(!has_wsl(listed(true, utf16("\r\n"))));
    assert!(!has_wsl(listed(true, Vec::new())));
    // WSL without a distribution, or not installed: a message and a failure.
    let none = utf16("Windows Subsystem for Linux has no installed distributions.");
    assert!(!has_wsl(listed(false, none)));
    assert!(!has_wsl(Err(std::io::ErrorKind::NotFound.into())));
    // No answer in time: WSL may be there.
    assert!(has_wsl(Err(std::io::ErrorKind::TimedOut.into())));
}

#[test]
fn a_wsl_that_never_answers_keeps_the_saved_mode_or_asks() {
    let dir = Temp::new("wedged");
    let native = native_bridge(&|_| None, None);
    let wedged = || shell("exec sleep 30");
    // Nothing saved: the first run asks.
    let modes = Modes::new(dir.mode(), wedged, native.clone());
    assert!(modes.wsl);
    assert_eq!(modes.start(), None);
    // WSL saved: it stays WSL, never moved to Windows.
    modes.save(Mode::Wsl).unwrap();
    let modes = Modes::new(dir.mode(), wedged, native);
    assert_eq!(modes.start(), Some(Mode::Wsl));
}

#[test]
fn the_modes_know_whether_wsl_is_there() {
    let native = native_bridge(&|_| None, None);
    let file = std::path::PathBuf::from("/nonexistent/mode");
    let modes = Modes::new(file.clone(), || shell("echo Ubuntu"), native.clone());
    assert!(modes.wsl);
    assert_eq!(modes.file, file);
    assert_eq!(modes.native, native);
    let modes = Modes::new(file.clone(), || shell("exit 1"), native.clone());
    assert!(!modes.wsl);
    // Windows saved: WSL is not asked, so a wedged one cannot hold up the start.
    let dir = Temp::new("saved-native");
    let modes = Modes {
        file: dir.mode(),
        wsl: true,
        native: native.clone(),
    };
    modes.save(Mode::Native).unwrap();
    let wedged = || panic!("wsl.exe is not listed with Windows saved");
    let modes = Modes::new(dir.mode(), wedged, native.clone());
    assert!(modes.wsl);
    assert_eq!(modes.start(), Some(Mode::Native));
    // WSL saved: it is listed.
    modes.save(Mode::Wsl).unwrap();
    let modes = Modes::new(dir.mode(), || shell("exit 1"), native);
    assert!(!modes.wsl);
}

fn shell(script: &str) -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", script]);
    command
}

#[test]
fn a_listing_that_hangs_is_killed_after_its_time_limit() {
    let listed = output_within(&mut shell("echo Ubuntu"), Duration::from_secs(10), reader).unwrap();
    assert!(listed.status.success());
    assert_eq!(listed.stdout, b"Ubuntu\n");
    let started = std::time::Instant::now();
    let mut sleep = std::process::Command::new("sleep");
    sleep.arg("30");
    let error = output_within(&mut sleep, Duration::from_millis(100), reader).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let waited = started.elapsed();
    assert!(waited < Duration::from_secs(5), "{waited:?}");
    // It exits at once, but what it left running keeps its output open.
    let started = std::time::Instant::now();
    let mut held = shell("echo Ubuntu; sleep 30 &");
    let error = output_within(&mut held, Duration::from_millis(300), reader).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let waited = started.elapsed();
    assert!(waited < Duration::from_secs(5), "{waited:?}");
    let mut missing = std::process::Command::new("/nonexistent/wsl.exe");
    let error = output_within(&mut missing, Duration::from_secs(1), reader).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    // No thread for the reader: the error as it is, before anything runs.
    let no_thread: Start = |_| Err(std::io::ErrorKind::WouldBlock.into());
    let error = output_within(&mut missing, Duration::from_secs(1), no_thread).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
}

/// A temporary folder, removed on drop.
struct Temp(std::path::PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("hive-mode-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    /// Where `choosing` keeps the mode.
    fn mode(&self) -> std::path::PathBuf {
        self.0.join("config/mode")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_mode_is_asked_for_until_one_is_saved() {
    let dir = Temp::new("store");
    let modes = Modes {
        file: dir.mode(),
        wsl: true,
        native: native_bridge(&|_| None, None),
    };
    assert_eq!(modes.start(), None);
    modes.save(Mode::Native).unwrap();
    assert_eq!(std::fs::read_to_string(dir.mode()).unwrap(), "native");
    assert_eq!(modes.start(), Some(Mode::Native));
    modes.save(Mode::Wsl).unwrap();
    assert_eq!(modes.start(), Some(Mode::Wsl));
    std::fs::write(dir.mode(), "native\r\n").unwrap();
    assert_eq!(modes.start(), Some(Mode::Native));
    std::fs::write(dir.mode(), "linux").unwrap();
    assert_eq!(modes.start(), None);
    // At most 16 bytes are read: a longer file holds no mode.
    std::fs::write(dir.mode(), format!("native{}", " ".repeat(10))).unwrap();
    assert_eq!(modes.start(), Some(Mode::Native));
    std::fs::write(dir.mode(), format!("native{}", " ".repeat(11))).unwrap();
    assert_eq!(modes.start(), None);
    std::fs::write(dir.mode(), format!("native{}", " ".repeat(1 << 20))).unwrap();
    assert_eq!(modes.start(), None);
    // Without WSL, always Windows, whatever was saved.
    std::fs::write(dir.mode(), "wsl").unwrap();
    let modes = Modes {
        wsl: false,
        ..modes
    };
    assert_eq!(modes.start(), Some(Mode::Native));
}

/// A `Hive` offering the choice, with WSL present and its mode file in `dir`: the WSL bridge is
/// `sh -c <wsl>`, the Windows one `sh -c <native>` (the bundled `hive.exe`).
fn choosing(dir: &Temp, wsl: &str, native: &str) -> Hive {
    let native = ("sh".into(), ["-c", native].map(OsString::from).into(), true);
    let modes = Modes {
        file: dir.mode(),
        wsl: true,
        native,
    };
    sh(wsl).with_modes(modes)
}

fn app_mode(mode: Option<&str>) -> Value {
    json!({"type": "app_mode", "mode": mode, "wsl": true})
}

fn disconnected_by(reason: &str, bundled: bool) -> Value {
    json!({"type": "disconnected", "reason": reason, "bundled": bundled})
}

#[tokio::test]
async fn the_first_run_asks_for_a_mode_before_starting_a_service() {
    let dir = Temp::new("first-run");
    let hive = choosing(&dir, "echo wsl >&2", "echo native >&2");
    let (channel, mut rx) = ui();
    hive.connect(channel.clone());
    assert_eq!(next(&mut rx).await, app_mode(None));
    assert!(hive.link().reader.is_none(), "no bridge started");
    // A reloaded UI is asked again.
    hive.connect(channel);
    assert_eq!(next(&mut rx).await, app_mode(None));
    hive.choose_mode("native").unwrap();
    assert_eq!(std::fs::read_to_string(dir.mode()).unwrap(), "native");
    hive.reconnect().await;
    assert_eq!(next(&mut rx).await, app_mode(Some("native")));
    assert_eq!(next(&mut rx).await, disconnected_by("native", true));
}

#[tokio::test]
async fn without_wsl_the_service_runs_on_windows_without_asking() {
    let dir = Temp::new("no-wsl");
    std::fs::create_dir_all(dir.mode().parent().unwrap()).unwrap();
    // A saved WSL mode, WSL since removed.
    std::fs::write(dir.mode(), "wsl").unwrap();
    let native = (
        "sh".into(),
        ["-c", "echo native >&2"].map(OsString::from).into(),
        true,
    );
    let modes = Modes::new(dir.mode(), || shell("exit 1"), native);
    let hive = sh("echo wsl >&2").with_modes(modes);
    let (channel, mut rx) = ui();
    hive.connect(channel);
    let mode = json!({"type": "app_mode", "mode": "native", "wsl": false});
    assert_eq!(next(&mut rx).await, mode);
    assert_eq!(next(&mut rx).await, disconnected_by("native", true));
}

#[tokio::test]
async fn switching_modes_ends_one_service_and_starts_the_other() {
    let dir = Temp::new("switch");
    std::fs::create_dir_all(dir.mode().parent().unwrap()).unwrap();
    std::fs::write(dir.mode(), "wsl").unwrap();
    // Each bridge stays until its stdin closes.
    let hive = choosing(
        &dir,
        "cat >/dev/null; echo wsl ended >&2",
        "cat >/dev/null; echo native ended >&2",
    );
    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(next(&mut rx).await, app_mode(Some("wsl")));
    hive.choose_mode("native").unwrap();
    hive.reconnect().await;
    assert_eq!(next(&mut rx).await, disconnected_by("wsl ended", false));
    assert_eq!(next(&mut rx).await, app_mode(Some("native")));
    hive.choose_mode("wsl").unwrap();
    hive.reconnect().await;
    assert_eq!(next(&mut rx).await, disconnected_by("native ended", true));
    assert_eq!(next(&mut rx).await, app_mode(Some("wsl")));
    hive.shutdown(WAIT).await;
    assert_eq!(next(&mut rx).await, disconnected_by("wsl ended", false));
}

#[tokio::test]
async fn two_mode_switches_at_once_run_one_after_the_other() {
    let dir = Temp::new("twice");
    std::fs::create_dir_all(dir.mode().parent().unwrap()).unwrap();
    std::fs::write(dir.mode(), "wsl").unwrap();
    let hive = choosing(
        &dir,
        "cat >/dev/null; echo wsl ended >&2",
        "cat >/dev/null; echo native ended >&2",
    );
    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(next(&mut rx).await, app_mode(Some("wsl")));
    // A double click: the second switch waits for the first, so it ends the bridge the first
    // started, and only its own stays.
    hive.choose_mode("native").unwrap();
    tokio::join!(hive.reconnect(), hive.reconnect());
    assert_eq!(next(&mut rx).await, disconnected_by("wsl ended", false));
    assert_eq!(next(&mut rx).await, app_mode(Some("native")));
    assert_eq!(next(&mut rx).await, disconnected_by("native ended", true));
    assert_eq!(next(&mut rx).await, app_mode(Some("native")));
    assert!(hive.link().frames.is_some(), "the last connection is live");
    hive.shutdown(WAIT).await;
    assert_eq!(next(&mut rx).await, disconnected_by("native ended", true));
}

#[tokio::test]
async fn without_a_ui_reconnecting_only_ends_the_service() {
    let dir = Temp::new("no-ui");
    let hive = choosing(&dir, "", "");
    hive.reconnect().await;
    assert!(hive.link().reader.is_none());
}

#[test]
fn a_mode_is_chosen_only_where_offered_and_once_saved() {
    let error = "Hive offers no choice of service here".to_owned();
    assert_eq!(hive().choose_mode("wsl"), Err(error));
    let dir = Temp::new("choose");
    let hive = choosing(&dir, "", "");
    let error = "unknown service mode: linux".to_owned();
    assert_eq!(hive.choose_mode("linux"), Err(error));
    assert_eq!(hive.link().mode, None);
    // A folder where the file goes: the mode cannot be saved, so it is not chosen.
    std::fs::create_dir_all(dir.mode()).unwrap();
    let error = hive.choose_mode("wsl").unwrap_err();
    assert!(
        error.starts_with("cannot save the service mode: "),
        "{error}"
    );
    assert_eq!(hive.link().mode, None);
}

#[test]
fn without_wsl_the_wsl_mode_is_refused() {
    let dir = Temp::new("refuse-wsl");
    let native = ("sh".into(), vec![], true);
    let modes = Modes::new(dir.mode(), || shell("exit 1"), native);
    let hive = sh("").with_modes(modes);
    let error = "WSL has no distribution: Hive runs on Windows".to_owned();
    assert_eq!(hive.choose_mode("wsl"), Err(error));
    assert!(!dir.mode().exists(), "no mode saved");
    assert_eq!(hive.link().mode, Some(Mode::Native));
}

#[tokio::test]
async fn set_mode_saves_the_mode_then_reconnects() {
    let dir = Temp::new("command");
    let hive = choosing(&dir, "", "echo native >&2");
    let (channel, mut rx) = ui();
    hive.link().ui = Some(channel);
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![set_mode])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let unknown = invoke(&webview, "set_mode", json!({"mode": "linux"}));
    assert_eq!(unknown, Err(json!("unknown service mode: linux")));
    let chosen = invoke(&webview, "set_mode", json!({"mode": "native"}));
    assert_eq!(chosen, Ok(Value::Null));
    assert_eq!(std::fs::read_to_string(dir.mode()).unwrap(), "native");
    assert_eq!(next(&mut rx).await, app_mode(Some("native")));
    assert_eq!(next(&mut rx).await, disconnected_by("native", true));
}

#[tokio::test]
async fn the_bridge_tells_whether_it_runs_the_bundled_hive() {
    for bundled in [false, true] {
        let (channel, mut rx) = ui();
        sh("exit 3").with_bundled(bundled).connect(channel);
        let reason = "the hive bridge exited";
        assert_eq!(next(&mut rx).await, disconnected_by(reason, bundled));
    }
}

/// A temporary `HOME` with a fake `wslpath` (prints its path argument) and a bundled `hive`
/// that prints what ran it. Removed on drop.
struct ScriptHome(std::path::PathBuf);

impl ScriptHome {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("hive-bridge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("fakebin")).unwrap();
        let home = Self(root);
        home.write("fakebin/wslpath", "#!/bin/sh\nprintf '%s\\n' \"$2\"\n");
        home.write("bundle/hive", "#!/bin/sh\necho \"v1 $0 $*\"\n");
        home
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::program::write_program(&path, text);
    }

    /// Runs the bridge script as `wsl.exe` would, with the given `$1` and `$2`.
    fn run(&self, over: &str, bundled: &str) -> String {
        self.run_with(over, bundled, &[])
    }

    /// [`ScriptHome::run`] with `vars` in its environment too.
    fn run_with(&self, over: &str, bundled: &str, vars: &[(&str, &str)]) -> String {
        let path = format!("{}:/usr/bin:/bin", self.0.join("fakebin").display());
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", BRIDGE_SCRIPT, "sh", over, bundled])
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", path)
            .envs(vars.iter().copied())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn installed(&self) -> std::path::PathBuf {
        self.0.join(".hive/bin/hive")
    }
}

impl Drop for ScriptHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// The inode check (`MetadataExt::ino`) exists only on Unix, where the bridge script runs.
#[cfg(unix)]
#[test]
fn the_bridge_script_installs_the_bundled_hive_once_per_version() {
    use std::os::unix::fs::MetadataExt;
    let home = ScriptHome::new("install");
    let installed = home.installed();
    // Windows gives a verbatim (`\\?\`) path; wslpath gets it without that prefix. There is no
    // `xattr` on WSL's PATH: the install goes on without it.
    let bundled = format!(r"\\?\{}", home.0.join("bundle/hive").display());
    assert_eq!(
        home.run("", &bundled),
        format!("v1 {} bridge\n", installed.display())
    );
    // Into Hive's folder (22.1), made private.
    assert_eq!(installed, home.0.join(".hive/bin/hive"));
    let mode = std::fs::metadata(home.0.join(".hive")).unwrap().mode();
    assert_eq!(mode & 0o777, 0o700);
    let inode = std::fs::metadata(&installed).unwrap().ino();
    home.run("", &bundled);
    assert_eq!(
        std::fs::metadata(&installed).unwrap().ino(),
        inode,
        "same file: no copy"
    );

    home.write("bundle/hive", "#!/bin/sh\necho \"v2 $*\"\n");
    assert_eq!(home.run("", &bundled), "v2 bridge\n");
    assert!(!installed.with_extension("new").exists());
}

#[test]
fn the_bridge_script_takes_a_posix_bundle_as_is_and_unquarantines_the_copy() {
    let home = ScriptHome::new("posix");
    home.write("fakebin/wslpath", "#!/bin/sh\nexit 1\n");
    // A failing `xattr` (no quarantine to remove) does not stop the install.
    home.write(
        "fakebin/xattr",
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/xattr.log\"\nexit 1\n",
    );
    let installed = home.installed();
    let bundled = home.0.join("bundle/hive").display().to_string();
    assert_eq!(
        home.run("", &bundled),
        format!("v1 {} bridge\n", installed.display())
    );
    assert_eq!(
        std::fs::read_to_string(home.0.join("xattr.log")).unwrap(),
        format!("-d\ncom.apple.quarantine\n{}.new\n", installed.display())
    );
}

// The inode check (`MetadataExt::ino`) exists only on Unix, where the bridge script runs.
#[cfg(unix)]
#[test]
fn the_bridge_script_installs_hive_plugins_beside_hive_when_the_bundle_has_it() {
    use std::os::unix::fs::MetadataExt;
    let home = ScriptHome::new("plugins");
    home.write(
        "fakebin/xattr",
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/xattr.log\"\n",
    );
    let bundled = home.0.join("bundle/hive").display().to_string();
    let plugins = home.0.join(".hive/bin/hive-plugins");
    // None in the bundle (Windows, WSL): none installed.
    home.run("", &bundled);
    assert!(!plugins.exists());
    home.write("bundle/hive-plugins", "#!/bin/sh\necho p1\n");
    home.run("", &bundled);
    assert_eq!(
        std::fs::read_to_string(&plugins).unwrap(),
        "#!/bin/sh\necho p1\n"
    );
    let mode = std::fs::metadata(&plugins).unwrap().mode();
    assert_eq!(mode & 0o777, 0o755);
    let xattr = std::fs::read_to_string(home.0.join("xattr.log")).unwrap();
    let unquarantined = format!("-d\ncom.apple.quarantine\n{}.new\n", plugins.display());
    assert!(xattr.ends_with(&unquarantined), "{xattr}");
    // The same again: no copy.
    let inode = std::fs::metadata(&plugins).unwrap().ino();
    home.run("", &bundled);
    assert_eq!(std::fs::metadata(&plugins).unwrap().ino(), inode);
    // A new version: copied over, through a temporary file.
    home.write("bundle/hive-plugins", "#!/bin/sh\necho p2\n");
    home.run("", &bundled);
    assert_eq!(
        std::fs::read_to_string(&plugins).unwrap(),
        "#!/bin/sh\necho p2\n"
    );
    assert!(!home.0.join(".hive/bin/hive-plugins.new").exists());
}

#[cfg(unix)]
#[test]
fn the_bridge_script_links_the_apps_server_archives_beside_hive() {
    let home = ScriptHome::new("servers");
    let link = home.0.join(".hive/bin/servers");
    let bundled = |folder: &str| home.0.join(folder).join("hive").display().to_string();
    // None in the bundle (Windows, WSL, a development build): no link.
    home.run("", &bundled("bundle"));
    assert!(link.symlink_metadata().is_err());
    // The app's, then the app moved; the same again changes nothing.
    for folder in ["bundle", "moved app", "moved app"] {
        let hive = std::fs::read_to_string(home.0.join("bundle/hive")).unwrap();
        home.write(&format!("{folder}/hive"), &hive);
        home.write(
            &format!("{folder}/servers/typescript-darwin-arm64.tgz"),
            "a",
        );
        home.run("", &bundled(folder));
        let servers = home.0.join(folder).join("servers");
        assert_eq!(std::fs::read_link(&link).unwrap(), servers);
    }
    // An app without them.
    std::fs::remove_dir_all(home.0.join("bundle/servers")).unwrap();
    home.run("", &bundled("bundle"));
    assert!(link.symlink_metadata().is_err());
    // What is not a link is not Hive's to change.
    std::fs::create_dir(&link).unwrap();
    home.run("", &bundled("moved app"));
    assert_eq!(std::fs::read_dir(&link).unwrap().count(), 0);
}

// The inode check (`MetadataExt::ino`) exists only on Unix, where the bridge script runs.
#[cfg(unix)]
#[test]
fn the_bridge_script_compares_the_files_only_when_a_copy_s_stamp_no_longer_matches() {
    use std::os::unix::fs::MetadataExt;
    let home = ScriptHome::new("stamp");
    // A `cmp` that notes each comparison.
    home.write(
        "fakebin/cmp",
        "#!/bin/sh\necho \"$2\" >> \"$HOME/cmp.log\"\nexec /usr/bin/cmp \"$@\"\n",
    );
    let bundled = home.0.join("bundle/hive").display().to_string();
    let installed = home.installed();
    let stamp = home.0.join(".hive/bin/hive.stamp");
    let compared = || {
        let log = std::fs::read_to_string(home.0.join("cmp.log")).unwrap_or_default();
        log.lines().count()
    };
    let inode = || std::fs::metadata(&installed).unwrap().ino();
    // Set apart (`touch`), so two writes in one tick of the file system's clock still differ.
    let touch = |path: &str, at: &str| {
        let status = std::process::Command::new("touch")
            .args(["-m", "-t", at])
            .arg(home.0.join(path))
            .status();
        assert!(status.unwrap().success());
    };
    let v1 = format!("v1 {} bridge\n", installed.display());
    assert_eq!(home.run("", &bundled), v1);
    assert_eq!(compared(), 1);
    // The bundled file's size and time, then the copy's.
    let len = std::fs::metadata(&installed).unwrap().len().to_string();
    let stamped = std::fs::read_to_string(&stamp).unwrap();
    let fields: Vec<_> = stamped.split(' ').collect();
    assert_eq!(fields[0], len, "{stamped}");
    assert_eq!(fields.iter().filter(|field| **field == len).count(), 2);
    // Unchanged: no comparison at all.
    let first = inode();
    for _ in 0..2 {
        assert_eq!(home.run("", &bundled), v1);
    }
    assert_eq!(compared(), 1);
    // The bundled file's time changed, its bytes did not: compared once, not copied.
    touch("bundle/hive", "202001010000");
    assert_eq!(home.run("", &bundled), v1);
    assert_eq!(home.run("", &bundled), v1);
    assert_eq!((compared(), inode()), (2, first));
    // Another build of the same size: copied.
    home.write("bundle/hive", "#!/bin/sh\necho \"v2 $0 $*\"\n");
    touch("bundle/hive", "202101010000");
    let v2 = format!("v2 {} bridge\n", installed.display());
    assert_eq!(home.run("", &bundled), v2);
    assert_eq!(compared(), 3);
    // The copy changed in place (32.5 §6): copied over again.
    home.write(".hive/bin/hive", "#!/bin/sh\necho \"v3 $0 $*\"\n");
    touch(".hive/bin/hive", "202201010000");
    assert_eq!(home.run("", &bundled), v2);
    assert_eq!(home.run("", &bundled), v2);
    assert_eq!(compared(), 4);
    // Another size: copied.
    home.write("bundle/hive", "#!/bin/sh\necho \"v10 $0 $*\"\n");
    assert_eq!(home.run("", &bundled), v1.replace("v1", "v10"));
    assert_eq!(compared(), 5);
    // No stamp: compared again, and stamped. No copy: copied.
    std::fs::remove_file(&stamp).unwrap();
    let kept = inode();
    home.run("", &bundled);
    assert_eq!((compared(), inode()), (6, kept));
    assert!(stamp.exists());
    std::fs::remove_file(&installed).unwrap();
    assert_eq!(home.run("", &bundled), v1.replace("v1", "v10"));
    assert_eq!(compared(), 7);
    home.run("", &bundled);
    assert_eq!(compared(), 7);
}

#[test]
fn the_bridge_script_installs_into_an_absolute_hive_home_only() {
    let home = ScriptHome::new("hive-home");
    let bundled = home.0.join("bundle/hive").display().to_string();
    let dev = home.0.join("dev");
    let vars = [("HIVE_HOME", dev.to_str().unwrap())];
    assert_eq!(
        home.run_with("", &bundled, &vars),
        format!("v1 {} bridge\n", dev.join("bin/hive").display())
    );
    assert!(!home.installed().exists());
    // A relative one is ignored, as the service ignores it.
    let installed = home.installed();
    assert_eq!(
        home.run_with("", &bundled, &[("HIVE_HOME", "rel")]),
        format!("v1 {} bridge\n", installed.display())
    );
}

#[test]
fn the_bridge_script_prefers_the_override_then_cargo_install() {
    let home = ScriptHome::new("override");
    home.write("dev/hive", "#!/bin/sh\necho \"dev $*\"\n");
    home.write(".cargo/bin/hive", "#!/bin/sh\necho \"cargo $*\"\n");
    let bundled = home.0.join("bundle/hive").display().to_string();
    let dev = home.0.join("dev/hive").display().to_string();
    assert_eq!(home.run(&dev, &bundled), "dev bridge\n");
    assert_eq!(home.run("", ""), "cargo bridge\n");
    assert!(!home.installed().exists());
}

/// What each of terminals 1 and 2 received, one entry per send, after `pump` read `frames`,
/// all already buffered, to their end.
async fn pumped(frames: Vec<Frame>) -> [Vec<Vec<u8>>; 2] {
    let mut writer = FramedWrite::new(Vec::new(), FrameCodec);
    for frame in frames {
        writer.send(frame).await.unwrap();
    }
    let bytes = writer.into_inner();
    let link = Mutex::new(Link::default());
    let mut outputs = [1, 2].map(|channel| {
        let (output, rx) = output();
        let term = Term::new(channel, Some(output), "/w".into());
        lock(&link).terminals.insert(channel, term);
        rx
    });
    let end = pump(
        &link,
        FramedRead::new(Box::new(bytes.as_slice()), FrameCodec),
    )
    .await;
    assert!(matches!(end, End::Closed));
    outputs.each_mut().map(|rx| {
        let mut sent = Vec::new();
        while let Ok(bytes) = rx.try_recv() {
            sent.push(bytes);
        }
        sent
    })
}

#[tokio::test]
async fn buffered_terminal_output_reaches_the_ui_in_one_send_per_channel() {
    let frames = (0..10)
        .map(|n| Frame::terminal(1, format!("{n}")))
        .collect();
    assert_eq!(pumped(frames).await, [vec![b"0123456789".to_vec()], vec![]]);

    // Two channels stay apart, each in order.
    let frames = vec![
        Frame::terminal(1, "a"),
        Frame::terminal(2, "x"),
        Frame::terminal(1, "b"),
        Frame::terminal(2, "y"),
    ];
    assert_eq!(
        pumped(frames).await,
        [vec![b"ab".to_vec()], vec![b"xy".to_vec()]]
    );

    // A control frame ends the burst: output before it is sent before it is handled.
    let frames = vec![
        Frame::terminal(1, "a"),
        Frame::control(2, &Control::TerminalExited { code: None }),
        Frame::terminal(1, "b"),
        Frame::terminal(2, "late"),
    ];
    assert_eq!(
        pumped(frames).await,
        [vec![b"a".to_vec(), b"b".to_vec()], vec![]]
    );
}

#[tokio::test]
async fn terminal_output_goes_at_once_without_waiting_for_more() {
    let link = Mutex::new(Link::default());
    let (output, mut rx) = output();
    let term = Term::new(1, Some(output), "/w".into());
    lock(&link).terminals.insert(1, term);
    let (reader, writer) = tokio::io::duplex(1 << 16);
    let mut writer = FramedWrite::new(writer, FrameCodec);
    let service = async move {
        writer.send(Frame::terminal(1, "a")).await.unwrap();
        // Sent while the connection stays open, with nothing more to read.
        assert_eq!(next(&mut rx).await, b"a");
    };
    let (end, ()) = tokio::join!(
        pump(&link, FramedRead::new(Box::new(reader), FrameCodec)),
        service
    );
    assert!(matches!(end, End::Closed));
}

#[tokio::test]
async fn a_burst_of_terminal_output_is_bounded() {
    let frames = vec![Frame::terminal(1, "x"); BURST_FRAMES + 1];
    let sent = pumped(frames).await;
    assert_eq!(sent[0], [vec![b'x'; BURST_FRAMES], vec![b'x']]);

    // The bytes bound is checked before each further frame.
    let rest = vec![b'y'; BURST_BYTES - 1];
    let frames = vec![
        Frame::terminal(1, "y"),
        Frame::terminal(1, rest),
        Frame::terminal(1, "z"),
    ];
    let sent = pumped(frames).await;
    assert_eq!(sent[0], [vec![b'y'; BURST_BYTES], b"z".to_vec()]);
    assert_eq!((BURST_FRAMES, BURST_BYTES), (64, 262_144));
}

/// 32.8q: a resume opens its terminal on a new channel; the service's answer comes there, and a
/// failure leaves the channel taking nothing more.
#[tokio::test]
async fn a_resume_goes_on_a_terminals_channel_and_a_failure_closes_it() {
    let (hive, mut service, mut rx) = welcomed().await;
    let resume = |id: &str, account| Resume {
        id: id.into(),
        fork: true,
        typed: true,
        account,
        cwd: "/w".into(),
        cols: 80,
        rows: 24,
    };
    let (channel, mut bytes) = output();
    let account = Some(AccountDir { config_dir: None });
    assert_eq!(
        hive.resume_session(resume("s", account.clone()), channel),
        Ok(1)
    );
    let asked = Control::ResumeSession {
        id: "s".into(),
        fork: true,
        account,
        typed: true,
        cols: 80,
        rows: 24,
    };
    assert_eq!(service.control().await, (1, asked));
    let opened = Control::TerminalOpened {
        worktree: Some("/w".into()),
        account: "Default".into(),
    };
    service.send(1, opened).await;
    service.writer.send(Frame::terminal(1, "$ ")).await.unwrap();
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "terminal_opened", "channel": 1, "worktree": "/w", "account": "Default"})
    );
    assert_eq!(next(&mut bytes).await, b"$ ");
    // Refused: the UI hears why, and nothing more of that channel reaches it.
    let (channel, _bytes) = output();
    assert_eq!(hive.resume_session(resume("t", None), channel), Ok(2));
    let (_, asked) = service.control().await;
    assert!(
        matches!(asked, Control::ResumeSession { account: None, .. }),
        "{asked:?}"
    );
    let failed = Control::ResumeSessionFailed {
        id: "t".into(),
        message: "m".into(),
    };
    service.send(2, failed).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "resume_session_failed", "channel": 2, "id": "t", "message": "m"})
    );
    service
        .send(2, Control::TerminalExited { code: None })
        .await;
    let deleted = Control::SessionDeleted { id: "t".into() };
    service.send(0, deleted).await;
    let after = next(&mut rx).await;
    assert_eq!(after["type"], "session_deleted", "{after}");
}

#[tokio::test]
async fn terminal_messages_and_bytes_travel_on_their_channel() {
    let (hive, mut service, mut rx) = welcomed().await;
    let (channel, mut bytes) = output();
    let account = Some(AccountDir {
        config_dir: Some("/c".into()),
    });
    let opened = hive.open_terminal("/w".into(), 80, 24, account.clone(), channel);
    assert_eq!(opened, Ok(1));
    let open = Control::OpenTerminal {
        cwd: "/w".into(),
        cols: 80,
        rows: 24,
        account,
    };
    assert_eq!(service.control().await, (1, open));

    let opened = Control::TerminalOpened {
        worktree: Some("/w".into()),
        account: "Work".into(),
    };
    service.send(1, opened).await;
    service.writer.send(Frame::terminal(1, "$ ")).await.unwrap();
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "terminal_opened", "channel": 1, "worktree": "/w", "account": "Work"})
    );
    assert_eq!(next(&mut bytes).await, b"$ ");

    hive.write_terminal(1, "ls\r").unwrap();
    assert_eq!(service.next().await, Frame::terminal(1, "ls\r"));
    hive.resize_terminal(1, 100, 30).unwrap();
    let resize = Control::Resize {
        cols: 100,
        rows: 30,
    };
    assert_eq!(service.control().await, (1, resize));
    hive.close_terminal(1).unwrap();
    assert_eq!(service.control().await, (1, Control::CloseTerminal));
    hive.ack_terminal(1, 4096).unwrap();
    assert_eq!(service.control().await, (1, Control::Ack { bytes: 4096 }));

    // Nothing reaches the UI for a channel it did not open; channel 0 always does.
    service.writer.send(Frame::terminal(7, "x")).await.unwrap();
    let stray = Control::TerminalOpened {
        worktree: None,
        account: String::new(),
    };
    service.send(7, stray.clone()).await;
    // Channel 0 is no terminal: nothing is kept for it.
    service.send(0, stray).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "terminal_opened", "channel": 0, "worktree": null, "account": ""})
    );
    let error = Control::Error {
        message: "m".into(),
    };
    service.send(0, error).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "error", "message": "m", "channel": 0})
    );

    service
        .send(1, Control::TerminalExited { code: Some(0) })
        .await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "terminal_exited", "code": 0, "channel": 1})
    );
    // The exited terminal's channel is released.
    service
        .writer
        .send(Frame::terminal(1, "late"))
        .await
        .unwrap();
    service.send(0, Control::UnhookedAgent).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "unhooked_agent", "channel": 0})
    );
    assert!(bytes.try_recv().is_err());

    let (channel, _bytes) = output();
    assert_eq!(
        hive.open_terminal("/w".into(), 80, 24, None, channel),
        Ok(2)
    );
}

#[tokio::test]
async fn project_requests_go_to_the_service_and_answers_to_the_ui() {
    let (hive, mut service, mut rx) = welcomed().await;
    hive.list_projects().unwrap();
    assert_eq!(service.control().await, (0, Control::ListProjects));
    hive.add_project("/r/sub".into()).unwrap();
    let add = Control::AddProject {
        path: "/r/sub".into(),
    };
    assert_eq!(service.control().await, (0, add));
    hive.list_branches("/r".into()).unwrap();
    let branches = Control::ListBranches {
        project: "/r".into(),
    };
    assert_eq!(service.control().await, (0, branches));
    hive.validate_worktree_name("/r".into(), "x".into())
        .unwrap();
    let validate = Control::ValidateWorktreeName {
        project: "/r".into(),
        name: "x".into(),
    };
    assert_eq!(service.control().await, (0, validate));
    hive.create_worktree("/r".into(), "x".into(), Some("main".into()))
        .unwrap();
    let create = Control::CreateWorktree {
        project: "/r".into(),
        name: "x".into(),
        base: Some("main".into()),
    };
    assert_eq!(service.control().await, (0, create));
    hive.create_issue_worktree("/r".into(), 42, None).unwrap();
    let issue = Control::CreateIssueWorktree {
        project: "/r".into(),
        number: 42,
        base: None,
    };
    assert_eq!(service.control().await, (0, issue));
    hive.remove_worktree("/r/w".into(), true).unwrap();
    let remove = Control::RemoveWorktree {
        path: "/r/w".into(),
        force: true,
    };
    assert_eq!(service.control().await, (0, remove));
    hive.rename_worktree("/r/w".into(), "x".into()).unwrap();
    let rename = Control::RenameWorktree {
        path: "/r/w".into(),
        name: "x".into(),
    };
    assert_eq!(service.control().await, (0, rename));
    hive.create_review("/r/w".into()).unwrap();
    let review = Control::CreateReview {
        path: "/r/w".into(),
    };
    assert_eq!(service.control().await, (0, review));
    hive.plan_bring_back("/r/v".into()).unwrap();
    let plan = Control::PlanBringBack {
        path: "/r/v".into(),
    };
    assert_eq!(service.control().await, (0, plan));
    hive.bring_back("/r/v".into(), "b".into(), "cd".into(), "ab".into())
        .unwrap();
    let bring = Control::BringBack {
        path: "/r/v".into(),
        into: "b".into(),
        base: "cd".into(),
        tip: "ab".into(),
    };
    assert_eq!(service.control().await, (0, bring));
    hive.discard_review("/r/v".into(), true).unwrap();
    let discard = Control::DiscardReview {
        path: "/r/v".into(),
        force: true,
    };
    assert_eq!(service.control().await, (0, discard));
    hive.watch_worktree("/r".into(), DiffBase::Branch).unwrap();
    let watch = Control::WatchWorktree {
        path: "/r".into(),
        base: DiffBase::Branch,
    };
    assert_eq!(service.control().await, (0, watch));
    hive.unwatch_worktree().unwrap();
    assert_eq!(service.control().await, (0, Control::UnwatchWorktree));
    hive.expand_ignored("/r".into(), vec!["target".into()])
        .unwrap();
    let expand = Control::ExpandIgnored {
        path: "/r".into(),
        folders: vec!["target".into()],
    };
    assert_eq!(service.control().await, (0, expand));
    hive.set_view(Some(2), (true, false), ViewAt::default())
        .unwrap();
    let view = Control::View {
        terminal: Some(2),
        focused: true,
        visible: false,
        worktree: None,
        tab: None,
        line: None,
        following: None,
    };
    assert_eq!(service.control().await, (0, view));
    // Where the UI is, for presence (29.15), as it is.
    let at = ViewAt {
        worktree: Some("/r".into()),
        tab: Some(hive_protocol::multiplayer::ViewTab::Diff {
            path: "a.rs".into(),
        }),
        line: Some(7),
        following: Some(hive_protocol::multiplayer::Following {
            name: "bob".into(),
            app: "a1".into(),
        }),
    };
    hive.set_view(None, (false, true), at).unwrap();
    let view = Control::View {
        terminal: None,
        focused: false,
        visible: true,
        worktree: Some("/r".into()),
        tab: Some(hive_protocol::multiplayer::ViewTab::Diff {
            path: "a.rs".into(),
        }),
        line: Some(7),
        following: Some(hive_protocol::multiplayer::Following {
            name: "bob".into(),
            app: "a1".into(),
        }),
    };
    assert_eq!(service.control().await, (0, view));
    hive.list_changes("/r".into(), DiffBase::Branch).unwrap();
    let changes = Control::ListChanges {
        path: "/r".into(),
        base: DiffBase::Branch,
    };
    assert_eq!(service.control().await, (0, changes));
    hive.list_commits("/r".into()).unwrap();
    let commits = Control::ListCommits { path: "/r".into() };
    assert_eq!(service.control().await, (0, commits));
    hive.list_turns("/r".into()).unwrap();
    let turns = Control::ListTurns { path: "/r".into() };
    assert_eq!(service.control().await, (0, turns));
    let from = RestoreFrom::Turn {
        session: "s".into(),
        n: Some(2),
    };
    hive.plan_restore("/r".into(), from.clone(), Some("a".into()))
        .unwrap();
    let plan = Control::PlanRestore {
        path: "/r".into(),
        from: from.clone(),
        file: Some("a".into()),
    };
    assert_eq!(service.control().await, (0, plan));
    hive.restore("/r".into(), from.clone(), None, "t".into())
        .unwrap();
    let restore = Control::Restore {
        path: "/r".into(),
        from,
        file: None,
        token: "t".into(),
    };
    assert_eq!(service.control().await, (0, restore));
    hive.undo_restore("/r".into(), 7).unwrap();
    let undo = Control::UndoRestore {
        path: "/r".into(),
        save: 7,
    };
    assert_eq!(service.control().await, (0, undo));
    hive.plan_archive("/r".into()).unwrap();
    let plan = Control::PlanArchive { path: "/r".into() };
    assert_eq!(service.control().await, (0, plan));
    hive.archive_worktree("/r".into(), "t".into(), vec![ArchiveRisk::Script])
        .unwrap();
    let archive = Control::ArchiveWorktree {
        path: "/r".into(),
        token: "t".into(),
        accepted: vec![ArchiveRisk::Script],
    };
    assert_eq!(service.control().await, (0, archive));
    hive.list_archives().unwrap();
    assert_eq!(service.control().await, (0, Control::ListArchives));
    hive.plan_archive_restore(7).unwrap();
    let plan = Control::PlanArchiveRestore { id: 7 };
    assert_eq!(service.control().await, (0, plan));
    hive.restore_archive(7, "/r".into(), Some("b".into()))
        .unwrap();
    let restore = Control::RestoreArchive {
        id: 7,
        path: "/r".into(),
        branch: Some("b".into()),
    };
    assert_eq!(service.control().await, (0, restore));
    hive.delete_archive(7).unwrap();
    assert_eq!(
        service.control().await,
        (0, Control::DeleteArchive { id: 7 })
    );
    hive.measure_worktrees("/r".into()).unwrap();
    let measure = Control::MeasureWorktrees {
        project: "/r".into(),
    };
    assert_eq!(service.control().await, (0, measure));
    hive.stop_measuring().unwrap();
    assert_eq!(service.control().await, (0, Control::StopMeasuring));
    hive.mark_seen(
        "/r".into(),
        DiffBase::Head,
        vec!["a".into()],
        true,
        Some("1-a".into()),
    )
    .unwrap();
    let mark = Control::MarkSeen {
        path: "/r".into(),
        base: DiffBase::Head,
        files: vec!["a".into()],
        seen: true,
        shown: Some("1-a".into()),
    };
    assert_eq!(service.control().await, (0, mark));
    hive.list_comments("/r".into()).unwrap();
    let comments = Control::ListComments { path: "/r".into() };
    assert_eq!(service.control().await, (0, comments));
    hive.add_comment("/r".into(), "a".into(), (2, 3), "why?".into())
        .unwrap();
    let add = Control::AddComment {
        path: "/r".into(),
        file: "a".into(),
        from: 2,
        to: 3,
        body: "why?".into(),
    };
    assert_eq!(service.control().await, (0, add));
    hive.resolve_comment("/r".into(), 4, true).unwrap();
    let resolve = Control::ResolveComment {
        path: "/r".into(),
        id: 4,
        resolved: true,
    };
    assert_eq!(service.control().await, (0, resolve));
    hive.delete_comment("/r".into(), 4).unwrap();
    let delete = Control::DeleteComment {
        path: "/r".into(),
        id: 4,
    };
    assert_eq!(service.control().await, (0, delete));
    hive.edit_comment("/r".into(), 4, "b2".into()).unwrap();
    let edited = Control::EditComment {
        path: "/r".into(),
        id: 4,
        body: "b2".into(),
    };
    assert_eq!(service.control().await, (0, edited));
    hive.read_mention("7".into()).unwrap();
    let read = Control::ReadMention { id: "7".into() };
    assert_eq!(service.control().await, (0, read));
    hive.alert_for(true).unwrap();
    let every = Control::AlertFor { every: true };
    assert_eq!(service.control().await, (0, every));
    let mark = AgentMark::Remind { at_ms: 9 };
    hive.mark_agent("s".into(), mark).unwrap();
    let marked = Control::MarkAgent {
        id: "s".into(),
        mark,
    };
    assert_eq!(service.control().await, (0, marked));
    let silence = Some(hive_protocol::Silence {
        until_ms: Some(9),
        except_actions: true,
    });
    hive.silence_space("w".into(), silence).unwrap();
    let id = "w".to_owned();
    let silenced = Control::SilenceSpace { id, silence };
    assert_eq!(service.control().await, (0, silenced));
    hive.list_scripts("/r".into()).unwrap();
    let scripts = Control::ListScripts { path: "/r".into() };
    assert_eq!(service.control().await, (0, scripts));
    hive.list_sessions().unwrap();
    assert_eq!(service.control().await, (0, Control::ListSessions));
    hive.locate_session("s".into(), SessionTarget::Log).unwrap();
    let locate = Control::LocateSession {
        id: "s".into(),
        target: SessionTarget::Log,
    };
    assert_eq!(service.control().await, (0, locate));
    hive.delete_session("s".into()).unwrap();
    let delete = Control::DeleteSession { id: "s".into() };
    assert_eq!(service.control().await, (0, delete));
    hive.who_wrote(
        "/r".into(),
        "a.rs".into(),
        3,
        LineSide::Base,
        DiffBase::Branch,
    )
    .unwrap();
    let who = Control::WhoWrote {
        worktree: "/r".into(),
        path: "a.rs".into(),
        line: 3,
        side: LineSide::Base,
        base: DiffBase::Branch,
    };
    assert_eq!(service.control().await, (0, who));
    hive.get_moved("/r".into(), "a.rs".into(), DiffBase::Branch)
        .unwrap();
    let moved = Control::GetMoved {
        worktree: "/r".into(),
        path: "a.rs".into(),
        base: DiffBase::Branch,
    };
    assert_eq!(service.control().await, (0, moved));
    hive.list_session_files("s".into()).unwrap();
    let files = Control::ListSessionFiles { id: "s".into() };
    assert_eq!(service.control().await, (0, files));
    hive.get_resume_card("s".into()).unwrap();
    let card = Control::GetResumeCard { id: "s".into() };
    assert_eq!(service.control().await, (0, card));
    hive.get_usage_history(vec![1, 2], true).unwrap();
    let usage = Control::GetUsageHistory {
        days: vec![1, 2],
        all_accounts: true,
    };
    assert_eq!(service.control().await, (0, usage));
    hive.watch_timeline("s".into(), Some(3)).unwrap();
    let watch = Control::WatchTimeline {
        id: "s".into(),
        turn: Some(3),
    };
    assert_eq!(service.control().await, (0, watch));
    hive.unwatch_timeline().unwrap();
    assert_eq!(service.control().await, (0, Control::UnwatchTimeline));
    hive.watch_resources().unwrap();
    assert_eq!(service.control().await, (0, Control::WatchResources));
    hive.unwatch_resources().unwrap();
    assert_eq!(service.control().await, (0, Control::UnwatchResources));
    hive.end_process(7, 8).unwrap();
    let end = Control::EndProcess { pid: 7, started: 8 };
    assert_eq!(service.control().await, (0, end));
    let target = NoteTarget::Worktree { path: "/r".into() };
    hive.set_note(target.clone(), "n".into()).unwrap();
    let text = "n".into();
    let note = Control::SetNote { target, text };
    assert_eq!(service.control().await, (0, note));
    hive.set_prompt("1".into(), "a".into()).unwrap();
    let (prompt, content) = ("1".to_owned(), "a".to_owned());
    let typed = Control::SetPrompt { prompt, content };
    assert_eq!(service.control().await, (0, typed));
    hive.close_prompt("1".into(), None).unwrap();
    let (prompt, content) = ("1".to_owned(), None);
    let closed = Control::ClosePrompt { prompt, content };
    assert_eq!(service.control().await, (0, closed));
    hive.move_session("s".into(), Some("/w".into())).unwrap();
    let moved = Control::MoveSession {
        id: "s".into(),
        config_dir: Some("/w".into()),
    };
    assert_eq!(service.control().await, (0, moved));
    hive.search_files("/r".into(), "q".into()).unwrap();
    let search = Control::SearchFiles {
        worktree: "/r".into(),
        query: "q".into(),
    };
    assert_eq!(service.control().await, (0, search));
    // Code intelligence (30.2a).
    hive.code_open("/r".into(), "a.rs".into(), "fn".into())
        .unwrap();
    let open = Control::CodeOpen {
        worktree: "/r".into(),
        path: "a.rs".into(),
        text: "fn".into(),
    };
    assert_eq!(service.control().await, (0, open));
    let change = hive_protocol::CodeChange {
        from: 0,
        to: 1,
        text: "x".into(),
    };
    hive.code_edit("/r".into(), "a.rs".into(), 2, vec![change.clone()])
        .unwrap();
    let edit = Control::CodeEdit {
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
        changes: vec![change],
    };
    assert_eq!(service.control().await, (0, edit));
    hive.code_close("/r".into(), "a.rs".into()).unwrap();
    let close = Control::CodeClose {
        worktree: "/r".into(),
        path: "a.rs".into(),
    };
    assert_eq!(service.control().await, (0, close));
    hive.restart_code_server("/r".into(), "rust".into())
        .unwrap();
    let restart = Control::RestartCodeServer {
        worktree: "/r".into(),
        language: "rust".into(),
    };
    assert_eq!(service.control().await, (0, restart));
    hive.show_code_errors("/r".into(), "typescript".into())
        .unwrap();
    let show = Control::ShowCodeErrors {
        worktree: "/r".into(),
        language: "typescript".into(),
    };
    assert_eq!(service.control().await, (0, show));
    hive.trust_project("/r".into(), Some("rust".into()), true)
        .unwrap();
    let trust = Control::TrustProject {
        project: "/r".into(),
        language: Some("rust".into()),
        allowed: true,
    };
    assert_eq!(service.control().await, (0, trust));
    hive.dismiss_code_offer("rust".into()).unwrap();
    let dismiss = Control::DismissCodeOffer {
        language: "rust".into(),
    };
    assert_eq!(service.control().await, (0, dismiss));
    hive.list_code_languages().unwrap();
    assert_eq!(service.control().await, (0, Control::ListCodeLanguages));
    hive.get_code_log("/r".into(), "rust".into()).unwrap();
    let log = Control::GetCodeLog {
        worktree: "/r".into(),
        language: "rust".into(),
    };
    assert_eq!(service.control().await, (0, log));
    hive.list_code_servers().unwrap();
    assert_eq!(service.control().await, (0, Control::ListCodeServers));
    hive.hover(4, "/r".into(), "a.rs".into(), 2, 9).unwrap();
    let hover = Control::Hover {
        id: 4,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
        at: 9,
    };
    assert_eq!(service.control().await, (0, hover));
    hive.complete(5, ("/r".into(), "a.rs".into()), 2, (9, true))
        .unwrap();
    let complete = Control::Complete {
        id: 5,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
        at: 9,
        explicit: true,
    };
    assert_eq!(service.control().await, (0, complete));
    hive.resolve_completion(6, ("/r".into(), "a.rs".into()), 2, (5, 1))
        .unwrap();
    let resolve = Control::ResolveCompletion {
        id: 6,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
        completion: 5,
        index: 1,
    };
    assert_eq!(service.control().await, (0, resolve));
    hive.find_occurrences(4, ("/r".into(), "a.rs".into()), 2, 7)
        .unwrap();
    let find = Control::FindOccurrences {
        id: 4,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
        at: 7,
    };
    assert_eq!(service.control().await, (0, find));
    hive.cancel_query(4).unwrap();
    assert_eq!(service.control().await, (0, Control::CancelQuery { id: 4 }));
    let place = ("/r".to_owned(), "a.rs".to_owned());
    hive.find_references(5, place.clone(), 2, (7, "show".into()))
        .unwrap();
    let find = Control::FindReferences {
        id: 5,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
        at: 7,
        symbol: "show".into(),
    };
    assert_eq!(service.control().await, (0, find));
    hive.find_definition(6, place, 3, 8).unwrap();
    let find = Control::FindDefinition {
        id: 6,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 3,
        at: 8,
    };
    assert_eq!(service.control().await, (0, find));
    hive.outline(3, "/r".into(), "a.rs".into(), 2).unwrap();
    let outline = Control::Outline {
        id: 3,
        worktree: "/r".into(),
        path: "a.rs".into(),
        seq: 2,
    };
    assert_eq!(service.control().await, (0, outline));
    hive.list_dirs("C:\\".into(), true, true).unwrap();
    let dirs = Control::ListDirs {
        path: "C:\\".into(),
        windows: true,
        hidden: true,
    };
    assert_eq!(service.control().await, (0, dirs));
    for since_seen in [false, true] {
        hive.open_file("/r".into(), "a".into(), DiffBase::Head, since_seen)
            .unwrap();
        let open = Control::OpenFile {
            worktree: "/r".into(),
            path: "a".into(),
            base: DiffBase::Head,
            since_seen,
        };
        assert_eq!(service.control().await, (0, open));
    }
    hive.open_table("/r".into(), "a.csv".into()).unwrap();
    let table = Control::OpenTable {
        worktree: "/r".into(),
        path: "a.csv".into(),
    };
    assert_eq!(service.control().await, (0, table));
    let edit = TableEdit::InsertRow { at: 1 };
    hive.edit_table("/r".into(), "a.csv".into(), "x".into(), Some(edit.clone()))
        .unwrap();
    let edit_table = Control::EditTable {
        worktree: "/r".into(),
        path: "a.csv".into(),
        content: "x".into(),
        edit: Some(edit),
    };
    assert_eq!(service.control().await, (0, edit_table));
    hive.save_file("/r".into(), "a".into(), "x".into(), Some("v".into()))
        .unwrap();
    let save = Control::SaveFile {
        worktree: "/r".into(),
        path: "a".into(),
        content: "x".into(),
        version: Some("v".into()),
    };
    assert_eq!(service.control().await, (0, save));
    hive.create_file("/r".into(), "d".into(), "a".into())
        .unwrap();
    let create = Control::CreateFile {
        worktree: "/r".into(),
        folder: "d".into(),
        name: "a".into(),
    };
    assert_eq!(service.control().await, (0, create));
    hive.rename_file("/r".into(), "d/a".into(), "b".into())
        .unwrap();
    let rename = Control::RenameFile {
        worktree: "/r".into(),
        path: "d/a".into(),
        name: "b".into(),
    };
    assert_eq!(service.control().await, (0, rename));
    hive.move_file("/r".into(), "d/b".into(), "e".into())
        .unwrap();
    let moving = Control::MoveFile {
        worktree: "/r".into(),
        path: "d/b".into(),
        folder: "e".into(),
    };
    assert_eq!(service.control().await, (0, moving));
    hive.delete_file("/r".into(), "e/b".into()).unwrap();
    let delete = Control::DeleteFile {
        worktree: "/r".into(),
        path: "e/b".into(),
    };
    assert_eq!(service.control().await, (0, delete));
    hive.create_folder("/r".into(), "d".into(), "e".into())
        .unwrap();
    let folder = Control::CreateFolder {
        worktree: "/r".into(),
        folder: "d".into(),
        name: "e".into(),
    };
    assert_eq!(service.control().await, (0, folder));
    for reveal in [false, true] {
        hive.open_in_editor("/r".into(), "a".into(), reveal)
            .unwrap();
        let editor = Control::OpenInEditor {
            worktree: "/r".into(),
            path: "a".into(),
            reveal,
        };
        assert_eq!(service.control().await, (0, editor));
    }
    hive.get_settings().unwrap();
    assert_eq!(service.control().await, (0, Control::GetSettings));
    let mut settings = Settings::default();
    settings.notifications.volume = 0;
    hive.set_settings(settings.clone()).unwrap();
    let set = Control::SetSettings { settings };
    assert_eq!(service.control().await, (0, set));
    hive.create_account("Work".into()).unwrap();
    let create = Control::CreateAccount {
        name: "Work".into(),
    };
    assert_eq!(service.control().await, (0, create));
    hive.list_uninstall(true, false).unwrap();
    let list = Control::ListUninstall {
        keep_data: true,
        accounts: false,
        app: None,
    };
    assert_eq!(service.control().await, (0, list));
    hive.uninstall(false, true).unwrap();
    let uninstall = Control::Uninstall {
        keep_data: false,
        accounts: true,
        app: None,
    };
    assert_eq!(service.control().await, (0, uninstall));
    hive.remove_account("/w".into(), true).unwrap();
    let remove = Control::RemoveAccount {
        config_dir: "/w".into(),
        delete_folder: true,
    };
    assert_eq!(service.control().await, (0, remove));
    let env = SpaceEnv {
        git_name: Some("Me".into()),
        ..SpaceEnv::default()
    };
    hive.create_space("Work".into(), env.clone()).unwrap();
    let create = Control::CreateSpace {
        name: "Work".into(),
        env: env.clone(),
    };
    assert_eq!(service.control().await, (0, create));
    hive.update_space("w".into(), "Job".into(), env.clone())
        .unwrap();
    let update = Control::UpdateSpace {
        id: "w".into(),
        name: "Job".into(),
        env,
    };
    assert_eq!(service.control().await, (0, update));
    hive.delete_space("w".into()).unwrap();
    let delete = Control::DeleteSpace { id: "w".into() };
    assert_eq!(service.control().await, (0, delete));
    hive.remove_project("/r".into()).unwrap();
    let remove = Control::RemoveProject { id: "/r".into() };
    assert_eq!(service.control().await, (0, remove));
    hive.init_git("/f".into()).unwrap();
    let init = Control::InitGit { id: "/f".into() };
    assert_eq!(service.control().await, (0, init));
    hive.create_project("/p".into(), "n".into(), true).unwrap();
    let create = Control::CreateProject {
        parent: "/p".into(),
        name: "n".into(),
        git: true,
    };
    assert_eq!(service.control().await, (0, create));
    hive.create_dir("/p".into(), "d".into()).unwrap();
    let dir = Control::CreateDir {
        parent: "/p".into(),
        name: "d".into(),
    };
    assert_eq!(service.control().await, (0, dir));
    hive.select_space("w".into()).unwrap();
    let select = Control::SelectSpace { id: "w".into() };
    assert_eq!(service.control().await, (0, select));
    hive.list_claude_logins().unwrap();
    let list = Control::ListClaudeLogins;
    assert_eq!(service.control().await, (0, list));
    hive.list_gh_accounts(Some("/g".into())).unwrap();
    let list = Control::ListGhAccounts {
        gh_config_dir: Some("/g".into()),
    };
    assert_eq!(service.control().await, (0, list));
    let account = GhAccount {
        host: "github.com".into(),
        login: "me".into(),
    };
    hive.switch_gh_account(None, account.clone()).unwrap();
    let switch = Control::SwitchGhAccount {
        gh_config_dir: None,
        account: account.clone(),
    };
    assert_eq!(service.control().await, (0, switch));
    hive.get_gh_identity(Some("/g".into()), account.clone())
        .unwrap();
    let get = Control::GetGhIdentity {
        gh_config_dir: Some("/g".into()),
        account,
    };
    assert_eq!(service.control().await, (0, get));
    hive.list_pulls("/r".into(), true).unwrap();
    let list = Control::ListPulls {
        project: "/r".into(),
        force: true,
    };
    assert_eq!(service.control().await, (0, list));
    hive.open_pull("/r".into(), 7).unwrap();
    let open = Control::OpenPull {
        project: "/r".into(),
        number: 7,
    };
    assert_eq!(service.control().await, (0, open));
    hive.act_on_pull("/r".into(), 7, PullAction::Close).unwrap();
    let act = Control::ActOnPull {
        project: "/r".into(),
        number: 7,
        action: PullAction::Close,
    };
    assert_eq!(service.control().await, (0, act));
    hive.create_pull(
        "/r/w".into(),
        "t".into(),
        "b".into(),
        "main".into(),
        (true, Some(push_at())),
    )
    .unwrap();
    let create = Control::CreatePull {
        worktree: "/r/w".into(),
        title: "t".into(),
        body: "b".into(),
        base: "main".into(),
        draft: true,
        push: Some(push_at()),
    };
    assert_eq!(service.control().await, (0, create));
    hive.stage_files("/r/w".into(), vec!["a".into()], false)
        .unwrap();
    let stage = Control::StageFiles {
        worktree: "/r/w".into(),
        paths: vec!["a".into()],
        staged: false,
    };
    assert_eq!(service.control().await, (0, stage));
    hive.list_hunks("/r/w".into(), "a".into()).unwrap();
    let list = Control::ListHunks {
        worktree: "/r/w".into(),
        path: "a".into(),
    };
    assert_eq!(service.control().await, (0, list));
    let ask = HunkAsk {
        action: hive_protocol::HunkAction::Unstage,
        id: 1,
        version: Some("v".into()),
        index: "i".into(),
    };
    hive.apply_hunk("/r/w".into(), "a".into(), ask.clone())
        .unwrap();
    let apply = Control::ApplyHunk {
        worktree: "/r/w".into(),
        path: "a".into(),
        ask,
    };
    assert_eq!(service.control().await, (0, apply));
    hive.commit("/r/w".into(), "m".into()).unwrap();
    let commit = Control::Commit {
        worktree: "/r/w".into(),
        message: "m".into(),
    };
    assert_eq!(service.control().await, (0, commit));
    hive.get_push_target("/r/w".into()).unwrap();
    let target = Control::GetPushTarget {
        worktree: "/r/w".into(),
    };
    assert_eq!(service.control().await, (0, target));
    hive.push("/r/w".into(), "b".into(), push_at()).unwrap();
    let push = Control::Push {
        worktree: "/r/w".into(),
        branch: "b".into(),
        at: push_at(),
    };
    assert_eq!(service.control().await, (0, push));
    hive.list_workflows("/r".into(), "/r/w".into()).unwrap();
    let workflows = Control::ListWorkflows {
        project: "/r".into(),
        worktree: "/r/w".into(),
    };
    assert_eq!(service.control().await, (0, workflows));
    let inputs = vec![WorkflowValue {
        name: "n".into(),
        value: "v".into(),
    }];
    hive.run_workflow("/r".into(), "ci.yml".into(), "b".into(), inputs.clone())
        .unwrap();
    let run = Control::RunWorkflow {
        project: "/r".into(),
        workflow: "ci.yml".into(),
        branch: "b".into(),
        inputs,
    };
    assert_eq!(service.control().await, (0, run));
    hive.list_runs("/r".into(), Some("b".into()), true).unwrap();
    let list = Control::ListRuns {
        project: "/r".into(),
        branch: Some("b".into()),
        force: true,
    };
    assert_eq!(service.control().await, (0, list));
    hive.open_run("/r".into(), 9).unwrap();
    let open = Control::OpenRun {
        project: "/r".into(),
        run: 9,
    };
    assert_eq!(service.control().await, (0, open));
    hive.open_job_log("/r".into(), 4).unwrap();
    let log = Control::OpenJobLog {
        project: "/r".into(),
        job: 4,
    };
    assert_eq!(service.control().await, (0, log));
    let rerun = RunAction::Rerun { failed: true };
    hive.act_on_run("/r".into(), 9, rerun.clone(), None)
        .unwrap();
    let act = Control::ActOnRun {
        project: "/r".into(),
        run: 9,
        action: rerun,
        branch: None,
    };
    assert_eq!(service.control().await, (0, act));
    hive.open_settings_file().unwrap();
    assert_eq!(service.control().await, (0, Control::OpenSettingsFile));
    hive.get_diagnostics().unwrap();
    assert_eq!(service.control().await, (0, Control::GetDiagnostics));
    hive.get_shared().unwrap();
    assert_eq!(service.control().await, (0, Control::GetShared));
    hive.import_instructions("/w".into()).unwrap();
    let import = Control::ImportInstructions {
        config_dir: "/w".into(),
    };
    assert_eq!(service.control().await, (0, import));
    hive.open_shared().unwrap();
    assert_eq!(service.control().await, (0, Control::OpenShared));
    hive.list_themes().unwrap();
    assert_eq!(service.control().await, (0, Control::ListThemes));
    hive.create_theme("dusk".into(), "Dusk".into(), "one-dark".into())
        .unwrap();
    let create = Control::CreateTheme {
        id: "dusk".into(),
        name: "Dusk".into(),
        extends: "one-dark".into(),
    };
    assert_eq!(service.control().await, (0, create));
    hive.open_theme("dusk".into()).unwrap();
    let open = Control::OpenTheme { id: "dusk".into() };
    assert_eq!(service.control().await, (0, open));
    hive.open_themes_folder().unwrap();
    assert_eq!(service.control().await, (0, Control::OpenThemesFolder));
    let from = hive_protocol::plugin::PluginFrom::Folder { path: "/p".into() };
    hive.plugin_install(from.clone()).unwrap();
    assert_eq!(
        service.control().await,
        (0, Control::PluginInstall { from })
    );
    hive.plugin_confirm(3).unwrap();
    assert_eq!(
        service.control().await,
        (0, Control::PluginConfirm { review: 3 })
    );
    hive.plugin_cancel(4).unwrap();
    assert_eq!(
        service.control().await,
        (0, Control::PluginCancel { review: 4 })
    );
    hive.plugin_remove("dusk".into()).unwrap();
    let remove = Control::PluginRemove { id: "dusk".into() };
    assert_eq!(service.control().await, (0, remove));
    hive.plugin_enable("dusk".into(), false).unwrap();
    let enable = Control::PluginEnable {
        id: "dusk".into(),
        enabled: false,
    };
    assert_eq!(service.control().await, (0, enable));
    let network = hive_protocol::plugin::PluginPermission::Network;
    hive.plugin_grant("dusk".into(), network, true).unwrap();
    let grant = Control::PluginGrant {
        id: "dusk".into(),
        permission: network,
        granted: true,
    };
    assert_eq!(service.control().await, (0, grant));
    hive.plugin_check_updates().unwrap();
    assert_eq!(service.control().await, (0, Control::PluginCheckUpdates));
    hive.get_plugin_log("dusk".into()).unwrap();
    let log = Control::GetPluginLog { id: "dusk".into() };
    assert_eq!(service.control().await, (0, log));
    // Hive's list (39.12f).
    let why = hive_protocol::plugin::list::ListRead::Opened;
    hive.read_plugin_list(why).unwrap();
    let read = Control::ReadPluginList { why };
    assert_eq!(service.control().await, (0, read));
    hive.install_listed("zig".into(), "0f".into()).unwrap();
    let install = Control::InstallListed {
        id: "zig".into(),
        shown: "0f".into(),
    };
    assert_eq!(service.control().await, (0, install));
    hive.cancel_listed("zig".into()).unwrap();
    let cancel = Control::CancelListed { id: "zig".into() };
    assert_eq!(service.control().await, (0, cancel));
    // The servers' store (38.21a).
    hive.list_stored_servers().unwrap();
    assert_eq!(service.control().await, (0, Control::ListStoredServers));
    let plugin = || "rust".to_owned();
    hive.install_server(plugin()).unwrap();
    let install = Control::InstallServer { plugin: plugin() };
    assert_eq!(service.control().await, (0, install));
    hive.cancel_server(plugin()).unwrap();
    let cancel = Control::CancelServer { plugin: plugin() };
    assert_eq!(service.control().await, (0, cancel));
    hive.remove_server(plugin()).unwrap();
    let remove = Control::RemoveServer { plugin: plugin() };
    assert_eq!(service.control().await, (0, remove));
    // A plugin's command (31.2d) goes with its context.
    let (host, worktree) = (Some("gpu".to_owned()), Some("/r".to_owned()));
    hive.run_plugin_command("docker".into(), "restart".into(), host, worktree)
        .unwrap();
    let run = Control::RunPluginCommand {
        plugin: "docker".into(),
        command: "restart".into(),
        host: Some("gpu".into()),
        worktree: Some("/r".into()),
    };
    assert_eq!(service.control().await, (0, run));
    // The plugin views shown, and an action on one (31.2h), with their context.
    let shown = hive_protocol::plugin::view::ShownView {
        plugin: "docker".into(),
        view: "list".into(),
        host: None,
        worktree: Some("/r".into()),
    };
    hive.show_plugin_views(vec![shown.clone()]).unwrap();
    let views = Control::ShowPluginViews { shown: vec![shown] };
    assert_eq!(service.control().await, (0, views));
    let acted = ("docker".to_owned(), "list".to_owned(), "stop".to_owned());
    hive.plugin_action(acted, Some("gpu".into()), Some("/r".into()))
        .unwrap();
    let act = Control::PluginAction {
        plugin: "docker".into(),
        view: "list".into(),
        action: "stop".into(),
        host: Some("gpu".into()),
        worktree: Some("/r".into()),
    };
    assert_eq!(service.control().await, (0, act));
    service
        .send(0, Control::Projects { projects: vec![] })
        .await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "projects", "projects": [], "channel": 0})
    );
}

#[tokio::test]
async fn input_up_to_one_frame_goes_whole_and_more_is_refused_whole_with_a_toast() {
    let (hive, mut service, mut rx) = welcomed().await;
    // One frame, as much as a terminal's input holds (Q17): sent as it is.
    hive.write_terminal(3, &"a".repeat(MAX_PAYLOAD)).unwrap();
    assert_eq!(service.next().await.payload.len(), MAX_PAYLOAD);
    // One byte more: nothing of it is sent (32.8p), the UI is told on that terminal.
    hive.write_terminal(3, &"a".repeat(MAX_PAYLOAD + 1))
        .unwrap();
    let refused = json!({"type": "error", "channel": 3, "message": INPUT_TOO_BIG});
    assert_eq!(next(&mut rx).await, refused);
    hive.write_terminal(3, "x").unwrap();
    assert_eq!(service.next().await, Frame::terminal(3, "x"));
}

#[tokio::test]
async fn a_message_over_the_frame_limit_is_refused_and_the_link_keeps_working() {
    let (hive, mut service, _rx) = welcomed().await;
    let pasted = "a".repeat(MAX_PAYLOAD);
    let refused = hive.save_file("/w".into(), "a".into(), pasted, None);
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.starts_with("frame payload of ")),
        "{refused:?}"
    );
    hive.write_terminal(1, "x").unwrap();
    assert_eq!(service.next().await, Frame::terminal(1, "x"));
}

#[tokio::test]
async fn channel_numbers_run_out_instead_of_wrapping() {
    let (hive, _service, _rx) = welcomed().await;
    hive.link().ids.store(u32::MAX, SeqCst);
    let (channel, _bytes) = output();
    assert_eq!(
        hive.open_terminal("/".into(), 80, 24, None, channel),
        Err("no terminal channel left".into())
    );
}

#[tokio::test]
async fn a_reloaded_ui_gets_welcome_again_and_its_old_terminals_close() {
    let (hive, mut service, _old) = welcomed().await;
    let (channel, _bytes) = output();
    hive.open_terminal("/w".into(), 80, 24, None, channel)
        .unwrap();
    service.control().await;

    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "welcome", "version": VERSION, "distro": "Ubuntu", "warning": null, "channel": 0})
    );
    assert_eq!(service.control().await, (1, Control::CloseTerminal));
    // The new UI gets the settings and the projects again.
    assert_eq!(service.control().await, (0, Control::GetSettings));
    assert_eq!(service.control().await, (0, Control::ListProjects));
    // And the live agents.
    assert_eq!(service.control().await, (0, Control::Resync));
    // The old terminal's exit is not reported to the new UI.
    service
        .send(1, Control::TerminalExited { code: None })
        .await;
    service.send(0, Control::UnhookedAgent).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "unhooked_agent", "channel": 0})
    );
}

#[tokio::test]
async fn a_terminals_own_requests_go_on_its_channel() {
    let (hive, mut service, _ui) = welcomed().await;
    for id in [1, 2] {
        let (channel, _bytes) = output();
        assert_eq!(
            hive.open_terminal("/w".into(), 80, 24, None, channel),
            Ok(id)
        );
        service.control().await;
    }
    let find = Control::FindPaths {
        query: 8,
        texts: vec!["a.rs:4".into()],
    };
    let quote = Control::QuoteForAgent {
        id: 3,
        quote: failed_job(),
    };
    for (id, request) in [(2, find), (1, Control::TakeBack), (2, quote)] {
        hive.terminal_request(id, &request).unwrap();
        assert_eq!(service.control().await, (id, request));
    }
}

#[tokio::test]
async fn a_ui_reloaded_after_a_web_content_crash_keeps_its_terminals() {
    let (hive, mut service, mut old) = welcomed().await;
    for cwd in ["/w", "/v"] {
        let (channel, _bytes) = output();
        hive.open_terminal(cwd.into(), 80, 24, None, channel)
            .unwrap();
        service.control().await;
    }
    let opened = Control::TerminalOpened {
        worktree: Some("/r".into()),
        account: "Work".into(),
    };
    service.send(1, opened).await;
    assert_eq!(next(&mut old).await["type"], "terminal_opened");
    // And a shared service's terminal it watches, read-only (29.14a).
    let watched = hive.watch_terminal(9, "/s".into(), output().0).unwrap();
    let watch = Control::WatchTerminal {
        terminal: 9,
        from: 0,
    };
    assert_eq!(service.control().await, (watched, watch));
    // The CPU and memory dialog is open (37.7).
    hive.watch_resources().unwrap();
    assert_eq!(service.control().await, (0, Control::WatchResources));

    hive.web_content_terminated();
    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(next(&mut rx).await["type"], "welcome");
    // Each terminal, in order, with where it runs and its account (21.7).
    let kept = |channel: u32, cwd: &str, worktree: Value, account: Value| json!({"type": "terminal_kept", "channel": channel, "cwd": cwd, "worktree": worktree, "account": account});
    let work = json!("Work");
    assert_eq!(next(&mut rx).await, kept(1, "/w", json!("/r"), work));
    assert_eq!(next(&mut rx).await, kept(2, "/v", Value::Null, Value::Null));
    // The watched one stays read-only.
    let mut read_only = kept(watched, "/s", Value::Null, Value::Null);
    read_only["watched"] = json!(9);
    assert_eq!(next(&mut rx).await, read_only);
    // The dead page's dialog is gone: the service measures no more.
    assert_eq!(service.control().await, (0, Control::UnwatchResources));
    // None closes: the settings, the projects and the live agents come again.
    assert_eq!(service.control().await, (0, Control::GetSettings));
    assert_eq!(service.control().await, (0, Control::ListProjects));
    assert_eq!(service.control().await, (0, Control::Resync));

    // The new page takes the output, and what the dead one never acknowledged is.
    let (channel, mut bytes) = output();
    hive.attach_terminal(1, channel).unwrap();
    let all = Control::Ack { bytes: u32::MAX };
    assert_eq!(service.control().await, (1, all));
    service.writer.send(Frame::terminal(1, "x")).await.unwrap();
    assert_eq!(next(&mut bytes).await, b"x");
    assert_eq!(
        hive.attach_terminal(4, output().0),
        Err("no such terminal".into())
    );

    // The next reload is an ordinary one: it closes them.
    let (channel, _rx) = ui();
    hive.connect(channel);
    let mut closed = [
        service.control().await,
        service.control().await,
        service.control().await,
    ];
    closed.sort_by_key(|(channel, _)| *channel);
    let close = |channel| (channel, Control::CloseTerminal);
    // The watched one is unwatched: a watch never closes its driver's terminal (29.14a).
    let unwatch = (watched, Control::UnwatchTerminal);
    assert_eq!(closed, [close(1), close(2), unwatch]);
}

/// 36.20: a closed terminal is held by the service, and Undo attaches it again after what the
/// UI received; meanwhile a reloaded UI is not told of it.
#[tokio::test]
async fn a_held_terminal_is_taken_back_after_what_the_ui_received_and_hidden_from_a_reload() {
    let (hive, mut service, _rx) = welcomed().await;
    let (channel, mut bytes) = output();
    let id = hive.open_terminal("/w".into(), 80, 24, None, channel);
    assert_eq!(id, Ok(1));
    service.control().await;
    service
        .writer
        .send(Frame::terminal(1, "abc"))
        .await
        .unwrap();
    assert_eq!(next(&mut bytes).await, b"abc");
    hive.hold_terminal(1).unwrap();
    assert_eq!(service.control().await, (1, Control::HoldTerminal));
    // Its output goes on to its screen.
    service.writer.send(Frame::terminal(1, "de")).await.unwrap();
    assert_eq!(next(&mut bytes).await, b"de");
    // The page dies and reloads: the held terminal is not among its own.
    let kept = |rx: &mut mpsc::UnboundedReceiver<Value>| {
        let mut kept = Vec::new();
        while let Ok(message) = rx.try_recv() {
            if message["type"] == "terminal_kept" {
                kept.push(message["channel"].clone());
            }
        }
        kept
    };
    let reload = || {
        hive.web_content_terminated();
        let (channel, mut rx) = ui();
        hive.connect(channel);
        kept(&mut rx)
    };
    assert_eq!(reload(), Vec::<Value>::new());
    hive.undo_close(1).unwrap();
    assert_eq!(reload(), [json!(1)]);
    let taken = loop {
        match service.control().await {
            (1, message) => break message,
            _ => continue,
        }
    };
    assert_eq!(taken, Control::AttachTerminal { from: 5 });
    assert_eq!(hive.hold_terminal(4), Err("no such terminal".into()));
    assert_eq!(hive.undo_close(4), Err("no such terminal".into()));
}

/// A terminal of the service's `terminals_kept` (26.16).
fn kept_terminal(channel: u32, offset: u64) -> hive_protocol::KeptTerminal {
    hive_protocol::KeptTerminal {
        channel,
        cwd: "/r/src".into(),
        worktree: Some("/r".into()),
        account: "Work".into(),
        offset,
    }
}

#[tokio::test]
async fn kept_terminals_the_app_does_not_have_open_from_the_ring() {
    let (hive, mut service, mut rx) = welcomed().await;
    let terminals = vec![kept_terminal(4, 9000), kept_terminal(7, 10)];
    service.send(0, Control::TerminalsKept { terminals }).await;
    // The UI opens each one's tab; nothing is asked of the service until it takes the output.
    let kept = |channel: u32| json!({"type": "terminal_kept", "channel": channel, "cwd": "/r/src", "worktree": "/r", "account": "Work"});
    assert_eq!(next(&mut rx).await, kept(4));
    assert_eq!(next(&mut rx).await, kept(7));
    let (channel, mut bytes) = output();
    hive.attach_terminal(7, channel).unwrap();
    assert_eq!(
        service.control().await,
        (7, Control::AttachTerminal { from: 0 })
    );
    // Its ring, after a reset: the screen is cleared first, in order with it.
    service.send(7, Control::TerminalReset { offset: 30 }).await;
    service
        .writer
        .send(Frame::terminal(7, "ring"))
        .await
        .unwrap();
    assert_eq!(next(&mut bytes).await, CLEAR_SCREEN);
    assert_eq!(next(&mut bytes).await, b"ring");
    assert_eq!(hive.link().terminals[&7].received, 34);
    // Its messages reach the UI, the service's own ones excepted.
    service.send(7, Control::UnhookedAgent).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "unhooked_agent", "channel": 7})
    );
    assert!(rx.try_recv().is_err());
    // A new terminal's channel is above every kept one.
    assert_eq!(
        hive.open_terminal("/w".into(), 80, 24, None, output().0),
        Ok(8)
    );
    // A terminal the UI did not take yet (4) gets nothing, and counts nothing, a reset
    // included: its replay starts from what the UI got.
    service
        .writer
        .send(Frame::terminal(4, "abc"))
        .await
        .unwrap();
    service.send(0, Control::UnhookedAgent).await;
    assert_eq!(next(&mut rx).await["channel"], 0);
    assert_eq!(hive.link().terminals[&4].received, 0);
    service.send(4, Control::TerminalReset { offset: 2 }).await;
    // One for a terminal the app does not have does nothing.
    service.send(99, Control::TerminalReset { offset: 2 }).await;
    service.send(0, Control::UnhookedAgent).await;
    assert_eq!(next(&mut rx).await["channel"], 0);
    assert_eq!(hive.link().terminals[&4].received, 0);
    assert!(!hive.link().terminals.contains_key(&99));
    assert!(bytes.try_recv().is_err());
    // A reset to the last offset there is, and output after it: no overflow.
    service
        .send(7, Control::TerminalReset { offset: u64::MAX })
        .await;
    service.writer.send(Frame::terminal(7, "x")).await.unwrap();
    assert_eq!(next(&mut bytes).await, CLEAR_SCREEN);
    assert_eq!(next(&mut bytes).await, b"x");
    assert_eq!(hive.link().terminals[&7].received, u64::MAX);
    // On a link back (26.17), a channel that is the last id given (another link's terminal
    // has it) gets the next one.
    hive.link().after_welcome = true;
    (hive.link().ids).store(20, std::sync::atomic::Ordering::SeqCst);
    let got = told(&mut service, &mut rx, vec![kept_terminal(20, 1)]).await;
    assert_eq!(got[0]["channel"], 21);
    assert_eq!(hive.link().terminals[&20].ui, 21);
    // The one waiting for the UI (4) is not told again, and one that needs an id once none is
    // left is left out.
    hive.link().after_welcome = true;
    (hive.link().ids).store(u32::MAX, std::sync::atomic::Ordering::SeqCst);
    let terminals = vec![kept_terminal(4, 1), kept_terminal(9, 1)];
    let got = told(&mut service, &mut rx, terminals).await;
    assert_eq!(got, Vec::<Value>::new());
    assert!(hive.link().terminals.contains_key(&4));
    assert!(!hive.link().terminals.contains_key(&9));
    // Once the connection ends, no terminal is left.
    disconnected(&mut hive.link(), "gone".into());
    assert!(hive.link().terminals.is_empty());
}

/// Sends `terminals_kept` with `terminals`, then a mark, and returns what the UI got before it.
async fn told(
    service: &mut Service,
    rx: &mut mpsc::UnboundedReceiver<Value>,
    terminals: Vec<hive_protocol::KeptTerminal>,
) -> Vec<Value> {
    service.send(0, Control::TerminalsKept { terminals }).await;
    service.send(0, Control::UnhookedAgent).await;
    let mut got = Vec::new();
    loop {
        let message = next(rx).await;
        if message["type"] == "unhooked_agent" {
            return got;
        }
        got.push(message);
    }
}

#[tokio::test]
async fn a_remote_services_kept_terminals_are_checked_before_they_are_taken() {
    let (hive, mut service, mut rx) = welcomed().await;
    let long = "x".repeat(4097);
    let mut terminals = vec![
        // The control channel, and channels no app run gets to.
        kept_terminal(0, 1),
        kept_terminal(u32::MAX, 1),
        kept_terminal((1 << 20) + 1, 1),
    ];
    for field in 0..3 {
        let mut kept = kept_terminal(2, 1);
        match field {
            0 => kept.cwd.clone_from(&long),
            1 => kept.worktree = Some(long.clone()),
            _ => kept.account.clone_from(&long),
        }
        terminals.push(kept);
    }
    // Given twice, told once; the highest channel there may be is fine.
    terminals.extend([kept_terminal(3, 1), kept_terminal(3, 1)]);
    terminals.push(kept_terminal(1 << 20, 1));
    // Texts of the longest length there may be are fine.
    let mut longest = kept_terminal(4, 1);
    longest.cwd = "x".repeat(4096);
    terminals.push(longest);
    let got = told(&mut service, &mut rx, terminals).await;
    let channels: Vec<_> = got.iter().map(|m| m["channel"].clone()).collect();
    // Each is shown by its channel while that is past every id given (26.17); 4, after
    // 1 << 20, gets the next id.
    assert_eq!(channels, [json!(3), json!(1 << 20), json!((1 << 20) + 1)]);
    let cwd = got[2]["cwd"].as_str().unwrap();
    assert_eq!(cwd.len(), 4096);
    // Only right after `welcome`: a later one is ignored.
    let got = told(&mut service, &mut rx, vec![kept_terminal(5, 1)]).await;
    assert_eq!(got, Vec::<Value>::new());
    assert!(!hive.link().terminals.contains_key(&5));
    // A second `welcome` is ignored and never opens the window again.
    let welcome = Control::Welcome {
        version: VERSION.into(),
        distro: None,
        warning: None,
        you: None,
        shared: false,
    };
    service.send(0, welcome).await;
    let got = told(&mut service, &mut rx, vec![kept_terminal(6, 1)]).await;
    assert_eq!(got, Vec::<Value>::new());
    assert!(!hive.link().terminals.contains_key(&6));
    assert_eq!(hive.link().welcome.as_ref().unwrap()["distro"], "Ubuntu");

    // Any frame closes the window: a data frame between `welcome` and `terminals_kept`.
    let (hive, mut service, mut rx) = welcomed().await;
    service.writer.send(Frame::data(9, "x")).await.unwrap();
    let got = told(&mut service, &mut rx, vec![kept_terminal(5, 1)]).await;
    assert_eq!(got, Vec::<Value>::new());
    assert!(!hive.link().terminals.contains_key(&5));

    // At most 256 of them; a `u32::MAX` one never takes the channels new terminals need.
    let (hive, mut service, mut rx) = welcomed().await;
    let mut terminals = vec![kept_terminal(u32::MAX, 1)];
    terminals.extend((1..=300).map(|channel| kept_terminal(channel, 1)));
    let got = told(&mut service, &mut rx, terminals).await;
    assert_eq!(got.len(), 255);
    assert_eq!(
        hive.open_terminal("/w".into(), 80, 24, None, output().0),
        Ok(256)
    );

    // One this side cannot read is left out, and it was the one taken.
    let (hive, mut service, mut rx) = welcomed().await;
    let unreadable = br#"{"type":"terminals_kept","terminals":7}"#;
    let frame = Frame {
        kind: FrameType::Control,
        channel: 0,
        payload: unreadable.to_vec().into(),
    };
    service.writer.send(frame).await.unwrap();
    let got = told(&mut service, &mut rx, vec![kept_terminal(5, 1)]).await;
    assert_eq!(got, Vec::<Value>::new());
    assert!(hive.link().terminals.is_empty());

    // On a terminal's channel, even right after `welcome`: ignored.
    let (hive, mut service, mut rx) = welcomed().await;
    let id = (hive.open_terminal("/w".into(), 80, 24, None, output().0)).unwrap();
    service.control().await;
    let terminals = vec![kept_terminal(5, 1)];
    service.send(id, Control::TerminalsKept { terminals }).await;
    service.send(0, Control::UnhookedAgent).await;
    assert_eq!(next(&mut rx).await["type"], "unhooked_agent");
    assert!(!hive.link().terminals.contains_key(&5));
}

#[tokio::test]
async fn kept_terminals_the_ui_shows_are_attached_after_what_they_received() {
    let (hive, mut service, mut rx) = welcomed().await;
    let (channel, mut bytes) = output();
    let id = hive
        .open_terminal("/w".into(), 80, 24, None, channel)
        .unwrap();
    service.control().await;
    service
        .writer
        .send(Frame::terminal(id, "hello"))
        .await
        .unwrap();
    assert_eq!(next(&mut bytes).await, b"hello");
    // The output closed the window; a link back (26.17) opens it with its `welcome`.
    assert!(!hive.link().after_welcome);
    hive.link().after_welcome = true;
    // Given twice: attached once.
    let terminals = vec![kept_terminal(id, 900), kept_terminal(id, 900)];
    service.send(0, Control::TerminalsKept { terminals }).await;
    assert_eq!(
        service.control().await,
        (id, Control::AttachTerminal { from: 5 })
    );
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "terminal_reattached", "channel": id})
    );
    service.send(0, Control::UnhookedAgent).await;
    assert_eq!(next(&mut rx).await["type"], "unhooked_agent");
    let _ = hive.close_terminal(id);
    assert_eq!(service.control().await, (id, Control::CloseTerminal));
}

/// 36.20: a terminal whose tab closed as its link dropped, or while it was down, never comes
/// back hidden from a link that is up again and still lists it: it ends.
#[tokio::test]
async fn a_terminal_closed_around_a_drop_ends_once_linked_again() {
    for down in [true, false] {
        let (hive, mut service, mut rx) = welcomed().await;
        let id = hive.open_terminal("/w".into(), 80, 24, None, output().0);
        assert_eq!(id, Ok(1));
        service.control().await;
        let frames = down.then(|| hive.link().frames.take());
        let hold = hive.hold_terminal(1);
        if let Some(frames) = frames {
            assert_eq!(hold, Err(NOT_CONNECTED.into()));
            hive.link().frames = frames;
        } else {
            assert_eq!(hold, Ok(()));
            assert_eq!(service.control().await, (1, Control::HoldTerminal));
        }
        hive.link().after_welcome = true;
        // Not told as reattached, nor attached.
        let got = told(&mut service, &mut rx, vec![kept_terminal(1, 9)]).await;
        assert_eq!(got, Vec::<Value>::new());
        assert_eq!(service.control().await, (1, Control::CloseTerminal));
        let exited = Control::TerminalExited { code: None };
        service.send(1, exited).await;
        assert_eq!(next(&mut rx).await["type"], "terminal_exited");
        assert!(hive.link().terminals.is_empty());
    }
}

#[tokio::test]
async fn a_ui_reloaded_during_the_handshake_waits_for_welcome() {
    let hive = hive();
    let mut service = attach(&hive, "");
    service.control().await;
    let (channel, mut rx) = ui();
    hive.connect(channel);
    service
        .send(
            0,
            Control::Welcome {
                version: VERSION.into(),
                distro: None,
                warning: None,
                you: None,
                shared: false,
            },
        )
        .await;
    assert_eq!(next(&mut rx).await["type"], "welcome");
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn welcome_waits_for_a_ui_that_connects_later() {
    let hive = hive();
    let mut service = attach(&hive, "");
    service.control().await;
    let welcome = Control::Welcome {
        version: VERSION.into(),
        distro: Some("Ubuntu".into()),
        warning: None,
        you: None,
        shared: false,
    };
    service.send(0, welcome).await;
    let stored = async {
        while hive.link().welcome.is_none() {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(WAIT, stored).await.unwrap();
    let (channel, mut rx) = ui();
    hive.connect(channel);
    let message = next(&mut rx).await;
    assert_eq!(message["type"], "welcome");
}

#[tokio::test]
async fn bridge_exit_ends_terminals_then_disconnects() {
    let (hive, mut service, mut rx) = welcomed().await;
    let (channel, _bytes) = output();
    hive.open_terminal("/w".into(), 80, 24, None, channel)
        .unwrap();
    service.control().await;
    // A path sent but not opened before the connection ends.
    let located = Control::SessionLocated {
        id: "s".into(),
        target: SessionTarget::Log,
        windows_path: Some("C:\\s.jsonl".into()),
        error: None,
    };
    service.send(0, located).await;
    next(&mut rx).await;
    drop(service);
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "terminal_exited", "channel": 1, "code": null})
    );
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "disconnected", "reason": "bridge gone", "bundled": false})
    );
    let hive = hive.with_open(|_| Ok::<_, String>(()), |_| Ok(()));
    let unasked = "Hive opens only a path the service sent: C:\\s.jsonl";
    assert_eq!(
        hive.open_path("C:\\s.jsonl".into(), false),
        Err(unasked.into())
    );
    let not_connected = Err(NOT_CONNECTED.to_owned());
    assert_eq!(hive.write_terminal(1, "x"), not_connected);
    assert_eq!(hive.resize_terminal(1, 1, 1), not_connected);
    assert_eq!(hive.close_terminal(1), not_connected);
    assert_eq!(hive.ack_terminal(1, 1), not_connected);
    assert_eq!(hive.list_projects(), not_connected);
    assert_eq!(hive.add_project("/r".into()), not_connected);
    assert_eq!(hive.list_branches("/r".into()), not_connected);
    assert_eq!(
        hive.validate_worktree_name("/r".into(), "x".into()),
        not_connected
    );
    assert_eq!(
        hive.create_worktree("/r".into(), "x".into(), None),
        not_connected
    );
    assert_eq!(
        hive.create_issue_worktree("/r".into(), 1, None),
        not_connected
    );
    assert_eq!(
        hive.watch_worktree("/r".into(), DiffBase::Head),
        not_connected
    );
    assert_eq!(hive.unwatch_worktree(), not_connected);
    assert_eq!(hive.expand_ignored("/r".into(), vec![]), not_connected);
    assert_eq!(
        hive.set_view(None, (false, true), ViewAt::default()),
        not_connected
    );
    assert_eq!(
        hive.list_changes("/r".into(), DiffBase::Head),
        not_connected
    );
    assert_eq!(hive.list_commits("/r".into()), not_connected);
    assert_eq!(hive.list_turns("/r".into()), not_connected);
    let from = RestoreFrom::Save { id: 7 };
    let planned = hive.plan_restore("/r".into(), from.clone(), None);
    assert_eq!(planned, not_connected);
    let restored = hive.restore("/r".into(), from, None, "t".into());
    assert_eq!(restored, not_connected);
    assert_eq!(hive.undo_restore("/r".into(), 7), not_connected);
    assert_eq!(hive.plan_archive("/r".into()), not_connected);
    let archived = hive.archive_worktree("/r".into(), "t".into(), vec![ArchiveRisk::Script]);
    assert_eq!(archived, not_connected);
    assert_eq!(hive.list_archives(), not_connected);
    assert_eq!(hive.plan_archive_restore(7), not_connected);
    let restored = hive.restore_archive(7, "/r".into(), None);
    assert_eq!(restored, not_connected);
    assert_eq!(hive.delete_archive(7), not_connected);
    assert_eq!(hive.measure_worktrees("/r".into()), not_connected);
    assert_eq!(hive.stop_measuring(), not_connected);
    assert_eq!(
        hive.mark_seen("/r".into(), DiffBase::Head, vec![], true, None),
        not_connected
    );
    assert_eq!(hive.list_comments("/r".into()), not_connected);
    assert_eq!(
        hive.add_comment("/r".into(), "a".into(), (1, 1), "b".into()),
        not_connected
    );
    assert_eq!(hive.resolve_comment("/r".into(), 1, false), not_connected);
    assert_eq!(hive.delete_comment("/r".into(), 1), not_connected);
    assert_eq!(hive.edit_comment("/r".into(), 1, "b".into()), not_connected);
    assert_eq!(hive.read_mention("1".into()), not_connected);
    assert_eq!(hive.alert_for(false), not_connected);
    assert_eq!(hive.mark_agent("s".into(), AgentMark::Keep), not_connected);
    assert_eq!(hive.silence_space("w".into(), None), not_connected);
    assert_eq!(hive.list_scripts("/r".into()), not_connected);
    assert_eq!(
        hive.open_file("/r".into(), "a".into(), DiffBase::Head, false),
        not_connected
    );
    assert_eq!(hive.open_table("/r".into(), "a".into()), not_connected);
    assert_eq!(
        hive.edit_table("/r".into(), "a".into(), "x".into(), None),
        not_connected
    );
    assert_eq!(
        hive.save_file("/r".into(), "a".into(), "x".into(), None),
        not_connected
    );
    assert_eq!(
        hive.create_file("/r".into(), "".into(), "a".into()),
        not_connected
    );
    assert_eq!(
        hive.rename_file("/r".into(), "a".into(), "b".into()),
        not_connected
    );
    assert_eq!(
        hive.move_file("/r".into(), "a".into(), "d".into()),
        not_connected
    );
    assert_eq!(hive.delete_file("/r".into(), "a".into()), not_connected);
    assert_eq!(
        hive.create_folder("/r".into(), "".into(), "d".into()),
        not_connected
    );
    assert_eq!(
        hive.open_in_editor("/r".into(), "a".into(), true),
        not_connected
    );
    assert_eq!(hive.get_settings(), not_connected);
    assert_eq!(hive.set_settings(Settings::default()), not_connected);
    assert_eq!(hive.create_account("W".into()), not_connected);
    assert_eq!(hive.list_uninstall(false, false), not_connected);
    assert_eq!(hive.uninstall(false, false), not_connected);
    assert_eq!(hive.remove_account("/w".into(), false), not_connected);
    let env = SpaceEnv::default();
    assert_eq!(hive.create_space("W".into(), env.clone()), not_connected);
    assert_eq!(
        hive.update_space("w".into(), "W".into(), env),
        not_connected
    );
    assert_eq!(hive.delete_space("w".into()), not_connected);
    assert_eq!(hive.remove_project("/r".into()), not_connected);
    assert_eq!(hive.init_git("/f".into()), not_connected);
    assert_eq!(
        hive.create_project("/p".into(), "n".into(), false),
        not_connected
    );
    assert_eq!(hive.create_dir("/p".into(), "d".into()), not_connected);
    assert_eq!(hive.select_space("w".into()), not_connected);
    assert_eq!(hive.list_claude_logins(), not_connected);
    assert_eq!(hive.get_sharing(), not_connected);
    assert_eq!(hive.set_sharing(Default::default()), not_connected);
    assert_eq!(hive.list_gh_accounts(None), not_connected);
    let account = GhAccount {
        host: "h".into(),
        login: "l".into(),
    };
    assert_eq!(hive.get_gh_identity(None, account.clone()), not_connected);
    assert_eq!(hive.switch_gh_account(None, account), not_connected);
    assert_eq!(hive.list_pulls("/r".into(), false), not_connected);
    assert_eq!(hive.open_pull("/r".into(), 1), not_connected);
    assert_eq!(
        hive.act_on_pull("/r".into(), 1, PullAction::Ready),
        not_connected
    );
    let flags = (false, None);
    let create = hive.create_pull("/r".into(), "t".into(), String::new(), "m".into(), flags);
    assert_eq!(create, not_connected);
    let stage = hive.stage_files("/r".into(), vec!["a".into()], true);
    assert_eq!(stage, not_connected);
    assert_eq!(hive.commit("/r".into(), "m".into()), not_connected);
    assert_eq!(hive.get_push_target("/r".into()), not_connected);
    let push = hive.push("/r".into(), "b".into(), push_at());
    assert_eq!(push, not_connected);
    assert_eq!(hive.list_workflows("/r".into(), "/r".into()), not_connected);
    let run = hive.run_workflow("/r".into(), "ci.yml".into(), "b".into(), Vec::new());
    assert_eq!(run, not_connected);
    assert_eq!(hive.list_runs("/r".into(), None, false), not_connected);
    assert_eq!(hive.open_run("/r".into(), 1), not_connected);
    assert_eq!(hive.open_job_log("/r".into(), 1), not_connected);
    let cancel = hive.act_on_run("/r".into(), 1, RunAction::Cancel, None);
    assert_eq!(cancel, not_connected);
    assert_eq!(hive.open_settings_file(), not_connected);
    assert_eq!(hive.list_themes(), not_connected);
    let create = hive.create_theme("d".into(), "D".into(), "one-dark".into());
    assert_eq!(create, not_connected);
    assert_eq!(hive.open_theme("d".into()), not_connected);
    assert_eq!(hive.open_themes_folder(), not_connected);
    let from = hive_protocol::plugin::PluginFrom::Folder { path: "/p".into() };
    assert_eq!(hive.plugin_install(from), not_connected);
    assert_eq!(hive.plugin_confirm(1), not_connected);
    assert_eq!(hive.plugin_cancel(1), not_connected);
    assert_eq!(hive.plugin_remove("d".into()), not_connected);
    assert_eq!(hive.plugin_enable("d".into(), true), not_connected);
    let files = hive_protocol::plugin::PluginPermission::Files;
    assert_eq!(hive.plugin_grant("d".into(), files, true), not_connected);
    assert_eq!(hive.plugin_check_updates(), not_connected);
    assert_eq!(hive.get_plugin_log("d".into()), not_connected);
    let why = hive_protocol::plugin::list::ListRead::Again;
    assert_eq!(hive.read_plugin_list(why), not_connected);
    assert_eq!(hive.install_listed("d".into(), "0".into()), not_connected);
    assert_eq!(hive.cancel_listed("d".into()), not_connected);
    assert_eq!(hive.list_stored_servers(), not_connected);
    assert_eq!(hive.install_server("d".into()), not_connected);
    assert_eq!(hive.cancel_server("d".into()), not_connected);
    assert_eq!(hive.remove_server("d".into()), not_connected);
    let run = hive.run_plugin_command("d".into(), "r".into(), None, None);
    assert_eq!(run, not_connected);
    assert_eq!(hive.show_plugin_views(Vec::new()), not_connected);
    let acted = ("d".to_owned(), "v".to_owned(), "a".to_owned());
    assert_eq!(hive.plugin_action(acted, None, None), not_connected);
    assert_eq!(hive.get_diagnostics(), not_connected);
    assert_eq!(hive.search_files("/r".into(), "q".into()), not_connected);
    assert_eq!(
        hive.code_open("/r".into(), "a".into(), String::new()),
        not_connected
    );
    assert_eq!(
        hive.code_edit("/r".into(), "a".into(), 1, vec![]),
        not_connected
    );
    assert_eq!(hive.code_close("/r".into(), "a".into()), not_connected);
    assert_eq!(
        hive.restart_code_server("/r".into(), "rust".into()),
        not_connected
    );
    assert_eq!(
        hive.show_code_errors("/r".into(), "rust".into()),
        not_connected
    );
    assert_eq!(hive.trust_project("/r".into(), None, false), not_connected);
    assert_eq!(hive.dismiss_code_offer("rust".into()), not_connected);
    assert_eq!(hive.list_code_languages(), not_connected);
    assert_eq!(hive.get_code_log("/r".into(), "rust".into()), not_connected);
    assert_eq!(hive.list_code_servers(), not_connected);
    assert_eq!(
        hive.find_occurrences(1, ("/r".into(), "a".into()), 0, 0),
        not_connected
    );
    assert_eq!(hive.cancel_query(1), not_connected);
    assert_eq!(hive.hover(1, "/r".into(), "a".into(), 0, 0), not_connected);
    let place = || ("/r".to_owned(), "a".to_owned());
    assert_eq!(hive.complete(1, place(), 0, (0, false)), not_connected);
    assert_eq!(
        hive.resolve_completion(1, place(), 0, (1, 0)),
        not_connected
    );
    let place = ("/r".to_owned(), "a".to_owned());
    assert_eq!(
        hive.find_references(1, place.clone(), 0, (0, "a".into())),
        not_connected
    );
    assert_eq!(hive.find_definition(1, place, 0, 0), not_connected);
    assert_eq!(hive.outline(1, "/r".into(), "a".into(), 0), not_connected);
    assert_eq!(hive.list_dirs(String::new(), false, false), not_connected);
    assert_eq!(hive.list_sessions(), not_connected);
    assert_eq!(
        hive.locate_session("s".into(), SessionTarget::Folder),
        not_connected
    );
    assert_eq!(hive.delete_session("s".into()), not_connected);
    let who = hive.who_wrote(
        "/r".into(),
        "a".into(),
        1,
        LineSide::Worktree,
        DiffBase::Head,
    );
    assert_eq!(who, not_connected);
    let moved = hive.get_moved("/r".into(), "a".into(), DiffBase::Head);
    assert_eq!(moved, not_connected);
    assert_eq!(hive.list_session_files("s".into()), not_connected);
    assert_eq!(hive.get_resume_card("s".into()), not_connected);
    assert_eq!(hive.get_usage_history(vec![1, 2], false), not_connected);
    assert_eq!(hive.watch_timeline("s".into(), None), not_connected);
    assert_eq!(hive.unwatch_timeline(), not_connected);
    assert_eq!(hive.watch_resources(), not_connected);
    assert_eq!(hive.unwatch_resources(), not_connected);
    assert_eq!(hive.end_process(7, 8), not_connected);
    let target = NoteTarget::Session { id: "s".into() };
    assert_eq!(hive.set_note(target, "n".into()), not_connected);
    assert_eq!(hive.set_prompt("1".into(), "a".into()), not_connected);
    assert_eq!(hive.close_prompt("1".into(), None), not_connected);
    assert_eq!(hive.move_session("s".into(), None), not_connected);
    assert_eq!(hive.remove_worktree("/r/w".into(), false), not_connected);
    assert_eq!(
        hive.rename_worktree("/r/w".into(), "x".into()),
        not_connected
    );
    let (channel, _bytes) = output();
    assert_eq!(
        hive.open_terminal("/".into(), 1, 1, None, channel),
        Err(NOT_CONNECTED.into())
    );
}

#[tokio::test]
async fn version_mismatch_is_final_and_not_a_disconnect() {
    let hive = hive();
    let (channel, mut rx) = ui();
    // As `connect` sets it for a bundled bridge (`the_bridge_tells_whether_it_runs_...`).
    hive.link().bundled = true;
    hive.link().ui = Some(channel);
    let mut service = attach(&hive, "bridge gone");
    service.control().await;
    let refused = Control::VersionMismatch {
        protocol: 9,
        version: "9.9.9".into(),
        terminals: Some(2),
    };
    service.send(0, refused).await;
    assert_eq!(
        next(&mut rx).await,
        json!({
            "type": "version_mismatch",
            "protocol": 9,
            "version": "9.9.9",
            "terminals": 2,
            "app_version": VERSION,
            "app_protocol": PROTOCOL_VERSION,
            "bundled": true,
            "channel": 0
        })
    );
    assert_eq!(hive.write_terminal(1, "x"), Err(NOT_CONNECTED.into()));
    drop(service);
    assert!(tokio::time::timeout(Duration::from_millis(200), rx.recv())
        .await
        .is_err());
}

#[tokio::test]
async fn a_connection_after_a_refused_one_gets_its_own_handshake() {
    let (hive, mut service, mut rx) = welcomed().await;
    let got = told(&mut service, &mut rx, vec![kept_terminal(4, 1)]).await;
    assert_eq!(got[0]["channel"], 4);
    let id = (hive.open_terminal("/w".into(), 80, 24, None, output().0)).unwrap();
    assert_eq!(id, 5);
    service.control().await;
    let refused = Control::VersionMismatch {
        protocol: 9,
        version: "9.9.9".into(),
        terminals: None,
    };
    service.send(0, refused).await;
    assert_eq!(next(&mut rx).await["type"], "version_mismatch");
    // Nothing of the refused connection is kept: its terminals end, without `disconnected`
    // (the UI shows the refusal).
    let exited =
        |channel: u32| json!({"type": "terminal_exited", "channel": channel, "code": null});
    assert_eq!(next(&mut rx).await, exited(4));
    assert_eq!(next(&mut rx).await, exited(5));
    {
        let link = hive.link();
        assert!(link.terminals.is_empty());
        assert!(link.welcome.is_none() && link.frames.is_none());
        assert!(!link.after_welcome && link.unconfirmed.is_empty());
    }
    assert!(rx.try_recv().is_err());
    drop(service);
    // The next connection's `welcome` is its first: the UI gets it, the projects are asked
    // for and its `terminals_kept` is taken.
    let mut service = attach(&hive, "bridge gone");
    service.control().await;
    let welcome = Control::Welcome {
        version: VERSION.into(),
        distro: None,
        warning: None,
        you: None,
        shared: false,
    };
    service.send(0, welcome).await;
    assert_eq!(next(&mut rx).await["type"], "welcome");
    assert_eq!(service.control().await, (0, Control::ListProjects));
    let got = told(&mut service, &mut rx, vec![kept_terminal(4, 1)]).await;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["type"], "terminal_kept");
    // The new connection holds only its own: a refused one adds nothing each time.
    assert_eq!(hive.link().terminals.len(), 1);
}

#[tokio::test]
async fn a_malformed_stream_disconnects_with_the_protocol_error() {
    let (_hive, mut service, mut rx) = welcomed().await;
    service
        .writer
        .get_mut()
        .write_all(&[9, 0, 0, 0, 0, 0, 0, 0, 0])
        .await
        .unwrap();
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "disconnected", "reason": "unknown frame type 9", "bundled": false})
    );
}

#[tokio::test]
async fn a_limit_from_the_local_service_ends_nothing() {
    // Only a shared remote service drops a teammate's app with `limit` (29.13a); one from the
    // local service is no link's end: the link stays and passes it on as any message.
    let (_hive, mut service, mut rx) = welcomed().await;
    let limit = Control::Limit {
        message: "left more than 1024 messages unread".into(),
    };
    service.send(0, limit).await;
    service.send(0, Control::ListSessions).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "limit", "message": "left more than 1024 messages unread", "channel": 0})
    );
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "list_sessions", "channel": 0})
    );
}

#[tokio::test]
async fn a_control_message_it_cannot_read_is_skipped() {
    let (_hive, mut service, mut rx) = welcomed().await;
    for payload in [&b"{"[..], b"[1]", br#"{"type":7}"#] {
        let frame = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: payload.to_vec().into(),
        };
        service.writer.send(frame).await.unwrap();
    }
    // The connection stays up and the next message arrives as the service sent it, even one
    // this side does not know.
    service.send(0, Control::ListSessions).await;
    let raw = Frame {
        kind: FrameType::Control,
        channel: 0,
        payload: br#"{"type":"newer","n":1}"#.to_vec().into(),
    };
    service.writer.send(raw).await.unwrap();
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "list_sessions", "channel": 0})
    );
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "newer", "n": 1, "channel": 0})
    );
}

/// A `Hive` whose bridge is `sh -c <script>`.
fn sh(script: &str) -> Hive {
    Hive::new("sh".into(), ["-c", script].map(OsString::from).into())
}

async fn disconnect_reason(hive: &Hive) -> Value {
    let (channel, mut rx) = ui();
    hive.connect(channel);
    let message = next(&mut rx).await;
    assert_eq!(message["type"], "disconnected");
    message["reason"].clone()
}

#[tokio::test]
async fn the_bridge_stderr_explains_a_disconnect() {
    let reason = disconnect_reason(&sh("echo 'the hive service did not start' >&2")).await;
    assert_eq!(reason, "the hive service did not start");
    let reason = disconnect_reason(&sh("exit 3")).await;
    assert_eq!(reason, "the hive bridge exited");
}

#[tokio::test]
async fn the_bridge_reads_the_hello_frame_on_stdin() {
    let hello = Frame::control(0, &Control::hello(Role::App, VERSION));
    let size = 9 + hello.payload.len();
    let hive = sh(&format!(
        "[ $(head -c {size} | wc -c) -eq {size} ] && echo hello read >&2"
    ));
    assert_eq!(disconnect_reason(&hive).await, "hello read");
}

#[test]
fn a_missing_pipe_is_an_error() {
    assert_eq!(pipe(Some(1)).unwrap(), 1);
    let error = pipe::<()>(None).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
}

#[tokio::test]
async fn a_bridge_that_cannot_start_disconnects_at_once() {
    let reason = disconnect_reason(&hive()).await;
    let reason = reason.as_str().unwrap();
    assert!(
        reason.starts_with("cannot start the hive bridge: "),
        "{reason}"
    );
}

#[tokio::test]
async fn a_service_that_stops_reading_fails_later_writes() {
    let (hive, service, _rx) = welcomed().await;
    drop(service.reader);
    let failed = async {
        while hive.write_terminal(1, "x").is_ok() {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(WAIT, failed).await.unwrap();
}

/// Calls a command through the IPC layer, as the UI does (argument names in camelCase).
fn invoke(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, Value> {
    get_ipc_response(
        webview,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|body| body.deserialize::<Value>().unwrap())
}

#[test]
fn commands_reach_the_managed_hive() {
    // A stand-in bridge that stays up and reads its stdin.
    let app = mock_builder()
        .manage(sh("cat >/dev/null"))
        .invoke_handler(tauri::generate_handler![
            connect,
            reconnect_host,
            restart_remote,
            bye_hosts,
            open_terminal,
            resume_session,
            attach_terminal,
            write_terminal,
            resize_terminal,
            close_terminal,
            hold_terminal,
            undo_close,
            watch_terminal,
            unwatch_terminal,
            hand_over,
            take_back,
            ask_to_drive,
            find_paths,
            ack_terminal,
            list_projects,
            add_project,
            list_branches,
            validate_worktree_name,
            create_worktree,
            create_issue_worktree,
            remove_worktree,
            rename_worktree,
            create_review,
            plan_bring_back,
            bring_back,
            discard_review,
            watch_worktree,
            unwatch_worktree,
            expand_ignored,
            set_view,
            list_changes,
            list_commits,
            list_turns,
            plan_restore,
            restore,
            undo_restore,
            plan_archive,
            archive_worktree,
            list_archives,
            plan_archive_restore,
            restore_archive,
            delete_archive,
            measure_worktrees,
            stop_measuring,
            mark_seen,
            list_comments,
            add_comment,
            resolve_comment,
            delete_comment,
            edit_comment,
            read_mention,
            alert_for,
            mark_agent,
            silence_space,
            list_scripts,
            open_file,
            open_table,
            edit_table,
            search_files,
            code_open,
            code_edit,
            code_close,
            restart_code_server,
            show_code_errors,
            trust_project,
            get_code_log,
            list_code_servers,
            dismiss_code_offer,
            list_code_languages,
            find_occurrences,
            cancel_query,
            hover,
            complete,
            resolve_completion,
            find_references,
            find_definition,
            outline,
            list_dirs,
            list_sessions,
            locate_session,
            delete_session,
            who_wrote,
            get_moved,
            list_session_files,
            get_resume_card,
            get_usage_history,
            watch_timeline,
            unwatch_timeline,
            watch_resources,
            unwatch_resources,
            end_process,
            set_note,
            set_prompt,
            close_prompt,
            move_session,
            save_file,
            create_file,
            rename_file,
            move_file,
            delete_file,
            create_folder,
            open_in_editor,
            open_path,
            get_settings,
            set_settings,
            create_account,
            list_uninstall,
            uninstall,
            remove_account,
            create_space,
            update_space,
            delete_space,
            remove_project,
            init_git,
            create_project,
            create_dir,
            select_space,
            list_claude_logins,
            get_sharing,
            set_sharing,
            list_gh_accounts,
            switch_gh_account,
            get_gh_identity,
            list_pulls,
            open_pull,
            quote_for_agent,
            show_quote,
            act_on_pull,
            create_pull,
            list_runs,
            open_run,
            open_job_log,
            act_on_run,
            list_workflows,
            run_workflow,
            stage_files,
            list_hunks,
            apply_hunk,
            commit,
            get_push_target,
            push,
            open_settings_file,
            get_diagnostics,
            get_shared,
            import_instructions,
            open_shared,
            list_themes,
            create_theme,
            open_theme,
            open_themes_folder,
            plugin_install,
            plugin_confirm,
            plugin_cancel,
            plugin_remove,
            plugin_enable,
            plugin_grant,
            plugin_check_updates,
            get_plugin_log,
            read_plugin_list,
            install_listed,
            cancel_listed,
            list_stored_servers,
            install_server,
            cancel_server,
            remove_server,
            run_plugin_command,
            show_plugin_views,
            plugin_action
        ])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let open = json!({"cwd": "/", "cols": 80, "rows": 24, "onData": "__CHANNEL__:2"});
    let resume = json!({"cwd": "/", "id": "s", "fork": false, "cols": 80, "rows": 24});
    let resume = json!({"resume": resume, "onData": "__CHANNEL__:2"});
    let account = json!({"config_dir": null});
    let with_account =
        json!({"cwd": "/", "cols": 80, "rows": 24, "account": account, "onData": "__CHANNEL__:2"});
    let write = json!({"id": 1, "data": "x"});
    let resize = json!({"id": 1, "cols": 80, "rows": 24});
    let close = json!({"id": 1});
    let ack = json!({"id": 1, "bytes": 4096});

    let not_connected = Err(json!(NOT_CONNECTED));
    assert_eq!(
        invoke(&webview, "open_terminal", open.clone()),
        not_connected
    );
    assert_eq!(
        invoke(&webview, "resume_session", resume.clone()),
        not_connected
    );
    assert_eq!(
        invoke(&webview, "write_terminal", write.clone()),
        not_connected
    );
    assert_eq!(
        invoke(&webview, "resize_terminal", resize.clone()),
        not_connected
    );
    assert_eq!(
        invoke(&webview, "close_terminal", close.clone()),
        not_connected
    );
    for held in ["hold_terminal", "undo_close"] {
        let none = Err("no such terminal".into());
        assert_eq!(invoke(&webview, held, close.clone()), none);
    }
    assert_eq!(invoke(&webview, "ack_terminal", ack.clone()), not_connected);
    let spectate = json!({"terminal": 7, "cwd": "/r", "onData": "__CHANNEL__:2"});
    let unwatch = json!({"id": 1});
    assert_eq!(
        invoke(&webview, "watch_terminal", spectate.clone()),
        not_connected
    );
    assert_eq!(
        invoke(&webview, "unwatch_terminal", unwatch.clone()),
        not_connected
    );
    // Who drives (29.14b): nothing to ask while not connected.
    let over = json!({"id": 1, "to": "bob", "app": null});
    assert_eq!(invoke(&webview, "hand_over", over), not_connected);
    let one = json!({"id": 1});
    assert_eq!(invoke(&webview, "take_back", one.clone()), not_connected);
    assert_eq!(invoke(&webview, "ask_to_drive", one), not_connected);
    let texts = json!({"id": 1, "query": 8, "texts": ["a.rs:4"]});
    assert_eq!(invoke(&webview, "find_paths", texts.clone()), not_connected);
    let quote = json!({"id": 1, "query": 3, "quote": failed_job()});
    assert_eq!(
        invoke(&webview, "quote_for_agent", quote.clone()),
        not_connected
    );
    let attach = json!({"id": 1, "onData": "__CHANNEL__:2"});
    assert_eq!(
        invoke(&webview, "attach_terminal", attach),
        Err(json!("no such terminal"))
    );
    // A WebContent crash (18.21) marks the next connect as its reload.
    web_content_terminated(webview.as_ref());
    assert!(app.state::<Hive>().link().crashed);
    assert_eq!(invoke(&webview, "list_projects", json!({})), not_connected);
    let add = json!({"path": "/r"});
    assert_eq!(invoke(&webview, "add_project", add.clone()), not_connected);
    let branches = json!({"project": "/r"});
    let validate = json!({"project": "/r", "name": "x"});
    let create = json!({"project": "/r", "name": "x", "base": null});
    let issue = json!({"project": "/r", "number": 42, "base": "main"});
    let remove = json!({"path": "/r/w", "force": false});
    let rename = json!({"path": "/r/w", "name": "x"});
    let review = json!({"path": "/r/w"});
    let plan = json!({"path": "/r/v"});
    let bring = json!({"path": "/r/v", "into": "b", "base": "cd", "tip": "ab"});
    let discard = json!({"path": "/r/v", "force": true});
    let watch = json!({"path": "/r", "base": "branch"});
    let expand = json!({"path": "/r", "folders": ["target"]});
    let view = json!({"terminal": 1, "focused": true, "visible": true});
    let changes = json!({"path": "/r", "base": "head"});
    let mark_seen = json!({"path": "/r", "base": "head", "files": ["a"], "seen": true});
    let list_comments = json!({"path": "/r"});
    let add_comment = json!({"path": "/r", "file": "a", "from": 1, "to": 2, "body": "b"});
    let resolve_comment = json!({"path": "/r", "id": 1, "resolved": true});
    let delete_comment = json!({"path": "/r", "id": 1});
    let edit_comment = json!({"path": "/r", "id": 1, "body": "b"});
    let read_mention = json!({"id": "1"});
    let alert_for = json!({"every": true});
    let mark_agent = json!({"id": "s", "mark": {"kind": "remind", "at_ms": 9}});
    let silence = json!({"id": "w", "silence": {"until_ms": null, "except_actions": true}});
    let scripts = json!({"path": "/r"});
    let file = json!({"worktree": "/r", "path": "a", "base": "head", "sinceSeen": true});
    let table = json!({"worktree": "/r", "path": "a.csv"});
    let edit_table = json!({
        "worktree": "/r",
        "path": "a.csv",
        "content": "a\n",
        "edit": {"op": "remove_row", "at": 0},
    });
    let editor = json!({"worktree": "/r", "path": "a", "reveal": true});
    let search = json!({"worktree": "/r", "query": "q"});
    let code_open = json!({"worktree": "/r", "path": "a.rs", "text": "fn"});
    let code_edit = json!({"worktree": "/r", "path": "a.rs", "seq": 1, "changes": [{"from": 0, "to": 0, "text": "x"}]});
    let code_close = json!({"worktree": "/r", "path": "a.rs"});
    let outline = json!({"id": 1, "worktree": "/r", "path": "a.rs", "seq": 0});
    let code_server = json!({"worktree": "/r", "language": "rust"});
    let hover = json!({"id": 1, "worktree": "/r", "path": "a.rs", "seq": 0, "at": 2});
    let complete =
        json!({"id": 1, "worktree": "/r", "path": "a.rs", "seq": 0, "cursor": [2, false]});
    let resolve = json!({"id": 2, "worktree": "/r", "path": "a.rs", "seq": 0, "item": [1, 0]});
    let trust = json!({"project": "/r", "language": "rust", "allowed": true});
    let dismiss = json!({"language": "rust"});
    let find = json!({"id": 1, "worktree": "/r", "path": "a.rs", "seq": 0, "at": 0});
    let references = json!({"id": 1, "worktree": "/r", "path": "a.rs", "seq": 0, "word": [0, "a"]});
    let query = json!({"id": 1});
    let dirs = json!({"path": "", "windows": false, "hidden": false});
    let locate = json!({"id": "s", "target": "log"});
    let delete = json!({"id": "s"});
    let usage_history = json!({"days": [1, 2], "allAccounts": true});
    let who = json!({"worktree": "/r", "path": "a", "line": 2, "side": "base", "base": "head"});
    let move_session = json!({"id": "s", "configDir": "/w"});
    let plan_restore = json!({"path": "/r", "from": {"save": {"id": 7}}, "file": null});
    let restore = json!({"path": "/r", "from": {"turn": {"session": "s", "n": 1}}, "file": "a",
        "token": "t"});
    let undo_restore = json!({"path": "/r", "save": 7});
    let archive = json!({"path": "/r", "token": "t", "accepted": ["running", "script"]});
    let archived = json!({"id": 7});
    let restore_archive = json!({"id": 7, "path": "/r", "branch": null});
    let note = json!({"target": {"kind": "session", "id": "s"}, "text": "n"});
    let save = json!({"worktree": "/r", "path": "a", "content": "x", "version": null});
    let create_file = json!({"worktree": "/r", "folder": "", "name": "a"});
    let rename_file = json!({"worktree": "/r", "path": "a", "name": "b"});
    let move_file = json!({"worktree": "/r", "path": "a", "folder": "d"});
    let create_folder = json!({"worktree": "/r", "folder": "", "name": "d"});
    let settings = json!({"settings": {"notifications": {"volume": 0}}});
    let new_space = json!({"name": "W", "env": {}});
    let update = json!({"id": "w", "name": "W", "env": {"git_name": "Me"}});
    let space = json!({"id": "w"});
    let new_project = json!({"parent": "/p", "name": "n", "git": true});
    let new_dir = json!({"parent": "/p", "name": "d"});
    let switch_gh = json!({"account": {"host": "h", "login": "me"}});
    let list_pulls = json!({"project": "/r", "force": false});
    let open_pull = json!({"project": "/r", "number": 7});
    let act_on_pull = json!({"project": "/r", "number": 7, "action": {"kind": "checkout"}});
    let list_runs = json!({"project": "/r", "branch": "b", "force": false});
    let open_run = json!({"project": "/r", "run": 9});
    let show_quote = json!({"id": 3, "quote": failed_job()});
    let open_job_log = json!({"project": "/r", "job": 4});
    let act_on_run =
        json!({"project": "/r", "run": 9, "action": {"kind": "cancel"}, "branch": null});
    let form = json!({"title": "t", "body": "", "base": "main", "draft": false});
    let create_pull = json!({"worktree": "/r/w", "form": form});
    let list_workflows = json!({"project": "/r", "worktree": "/r/w"});
    let run_workflow = json!({"project": "/r", "workflow": "ci.yml", "branch": "b", "inputs": [{"name": "n", "value": "v"}]});
    let stage_files = json!({"worktree": "/r/w", "paths": ["a"], "staged": true});
    let list_hunks = json!({"worktree": "/r/w", "path": "a"});
    let ask = json!({"action": "stage", "id": 1, "version": "v", "index": "i"});
    let apply_hunk = json!({"worktree": "/r/w", "path": "a", "ask": ask});
    let commit = json!({"worktree": "/r/w", "message": "m"});
    let worktree = json!({"worktree": "/r/w"});
    let at = json!({"remote": "origin", "merge": "refs/heads/b"});
    let push = json!({"worktree": "/r/w", "branch": "b", "at": at});
    for (cmd, args) in [
        ("list_branches", &branches),
        ("validate_worktree_name", &validate),
        ("create_worktree", &create),
        ("create_issue_worktree", &issue),
        ("remove_worktree", &remove),
        ("rename_worktree", &rename),
        ("create_review", &review),
        ("plan_bring_back", &plan),
        ("bring_back", &bring),
        ("discard_review", &discard),
        ("watch_worktree", &watch),
        ("unwatch_worktree", &json!({})),
        ("expand_ignored", &expand),
        ("set_view", &view),
        ("list_changes", &changes),
        ("list_commits", &scripts),
        ("list_turns", &scripts),
        ("plan_restore", &plan_restore),
        ("restore", &restore),
        ("undo_restore", &undo_restore),
        ("plan_archive", &scripts),
        ("archive_worktree", &archive),
        ("list_archives", &json!({})),
        ("plan_archive_restore", &archived),
        ("restore_archive", &restore_archive),
        ("delete_archive", &archived),
        ("measure_worktrees", &json!({"project": "/r"})),
        ("stop_measuring", &json!({})),
        ("mark_seen", &mark_seen),
        ("list_comments", &list_comments),
        ("add_comment", &add_comment),
        ("resolve_comment", &resolve_comment),
        ("delete_comment", &delete_comment),
        ("edit_comment", &edit_comment),
        ("read_mention", &read_mention),
        ("alert_for", &alert_for),
        ("mark_agent", &mark_agent),
        ("silence_space", &silence),
        ("list_scripts", &scripts),
        ("open_file", &file),
        ("open_table", &table),
        ("edit_table", &edit_table),
        ("search_files", &search),
        ("code_open", &code_open),
        ("code_edit", &code_edit),
        ("code_close", &code_close),
        ("restart_code_server", &code_server),
        ("show_code_errors", &code_server),
        ("trust_project", &trust),
        ("get_code_log", &code_server),
        ("list_code_servers", &json!({})),
        ("dismiss_code_offer", &dismiss),
        ("list_code_languages", &json!({})),
        ("find_occurrences", &find),
        ("cancel_query", &query),
        ("hover", &hover),
        ("complete", &complete),
        ("resolve_completion", &resolve),
        ("find_references", &references),
        ("find_definition", &find),
        ("outline", &outline),
        ("list_dirs", &dirs),
        ("list_sessions", &json!({})),
        ("locate_session", &locate),
        ("delete_session", &delete),
        ("who_wrote", &who),
        ("get_moved", &file),
        ("list_session_files", &delete),
        ("get_resume_card", &delete),
        ("get_usage_history", &usage_history),
        ("watch_timeline", &json!({"id": "s", "turn": 3})),
        ("unwatch_timeline", &json!({})),
        ("watch_resources", &json!({})),
        ("unwatch_resources", &json!({})),
        ("end_process", &json!({"pid": 7, "started": 8})),
        ("set_note", &note),
        ("set_prompt", &json!({"prompt": "1", "content": "a"})),
        ("close_prompt", &json!({"prompt": "1", "content": null})),
        ("move_session", &move_session),
        ("save_file", &save),
        ("create_file", &create_file),
        ("rename_file", &rename_file),
        ("move_file", &move_file),
        ("delete_file", &file),
        ("create_folder", &create_folder),
        ("open_in_editor", &editor),
        ("get_settings", &json!({})),
        ("set_settings", &settings),
        ("create_account", &json!({"name": "Work"})),
        (
            "list_uninstall",
            &json!({"keepData": false, "accounts": true}),
        ),
        ("uninstall", &json!({"keepData": true, "accounts": false})),
        (
            "remove_account",
            &json!({"configDir": "/w", "deleteFolder": true}),
        ),
        ("create_space", &new_space),
        ("update_space", &update),
        ("delete_space", &space),
        ("remove_project", &space),
        ("init_git", &space),
        ("create_project", &new_project),
        ("create_dir", &new_dir),
        ("select_space", &space),
        ("list_claude_logins", &json!({})),
        ("get_sharing", &json!({})),
        (
            "set_sharing",
            &json!({"sharing": {"on": false, "group": "", "spaces": [], "people": []}}),
        ),
        ("list_gh_accounts", &json!({"ghConfigDir": null})),
        ("switch_gh_account", &switch_gh),
        ("get_gh_identity", &switch_gh),
        ("list_pulls", &list_pulls),
        ("open_pull", &open_pull),
        ("act_on_pull", &act_on_pull),
        ("create_pull", &create_pull),
        ("list_runs", &list_runs),
        ("open_run", &open_run),
        ("show_quote", &show_quote),
        ("open_job_log", &open_job_log),
        ("act_on_run", &act_on_run),
        ("list_workflows", &list_workflows),
        ("run_workflow", &run_workflow),
        ("stage_files", &stage_files),
        ("list_hunks", &list_hunks),
        ("apply_hunk", &apply_hunk),
        ("commit", &commit),
        ("get_push_target", &worktree),
        ("push", &push),
        ("open_settings_file", &json!({})),
        ("get_diagnostics", &json!({})),
        ("get_shared", &json!({})),
        ("import_instructions", &json!({"configDir": "/w"})),
        ("open_shared", &json!({})),
        ("list_themes", &json!({})),
        (
            "create_theme",
            &json!({"id": "dusk", "name": "Dusk", "extends": "one-dark"}),
        ),
        ("open_theme", &json!({"id": "dusk"})),
        ("open_themes_folder", &json!({})),
        (
            "plugin_install",
            &json!({"from": {"kind": "git", "url": "https://x.com/d", "ref": null}}),
        ),
        ("plugin_confirm", &json!({"review": 1})),
        ("plugin_cancel", &json!({"review": 1})),
        ("plugin_remove", &json!({"id": "dusk"})),
        ("plugin_enable", &json!({"id": "dusk", "enabled": true})),
        (
            "plugin_grant",
            &json!({"id": "dusk", "permission": "notify", "granted": false}),
        ),
        ("plugin_check_updates", &json!({})),
        ("get_plugin_log", &json!({"id": "dusk"})),
        ("read_plugin_list", &json!({"why": "opened"})),
        ("install_listed", &json!({"id": "zig", "shown": "0f"})),
        ("cancel_listed", &json!({"id": "zig"})),
        ("list_stored_servers", &json!({})),
        ("install_server", &json!({"plugin": "rust"})),
        ("cancel_server", &json!({"plugin": "rust"})),
        ("remove_server", &json!({"plugin": "rust"})),
        (
            "run_plugin_command",
            &json!({"plugin": "docker", "command": "restart", "shownHost": null, "worktree": "/r"}),
        ),
        (
            "show_plugin_views",
            &json!({"shown": [{"plugin": "docker", "view": "list", "host": null, "worktree": "/r"}]}),
        ),
        (
            "plugin_action",
            &json!({"plugin": "docker", "view": "list", "action": "stop", "shownHost": null, "worktree": "/r"}),
        ),
    ] {
        assert_eq!(invoke(&webview, cmd, args.clone()), not_connected, "{cmd}");
    }

    // The managed `Hive` links to no remote host.
    let none = Err(json!("this app links to no remote host"));
    let host = json!({"host": "gpu"});
    assert_eq!(invoke(&webview, "reconnect_host", host.clone()), none);
    assert_eq!(invoke(&webview, "restart_remote", host), none);
    let bye = json!({"byes": [["gpu", true]]});
    let unlinked = Err(json!("no link to the host gpu"));
    assert_eq!(invoke(&webview, "bye_hosts", bye), unlinked);

    let path = json!({"path": "C:\\x.bat", "reveal": false});
    let unasked = json!("Hive opens only a path the service sent: C:\\x.bat");
    assert_eq!(invoke(&webview, "open_path", path), Err(unasked));

    let refused = invoke(&webview, "connect", json!({})).unwrap_err();
    assert!(refused.as_str().unwrap().contains("onMessage"), "{refused}");
    let connect = json!({"onMessage": "__CHANNEL__:1"});
    assert_eq!(invoke(&webview, "connect", connect), Ok(Value::Null));

    assert_eq!(
        invoke(&webview, "open_terminal", open.clone()),
        Ok(json!(1))
    );
    assert_eq!(
        invoke(&webview, "open_terminal", with_account),
        Ok(json!(2))
    );
    assert_eq!(invoke(&webview, "resume_session", resume), Ok(json!(3)));
    assert_eq!(invoke(&webview, "write_terminal", write), Ok(Value::Null));
    assert_eq!(invoke(&webview, "resize_terminal", resize), Ok(Value::Null));
    assert_eq!(invoke(&webview, "close_terminal", close), Ok(Value::Null));
    assert_eq!(
        invoke(&webview, "hold_terminal", json!({"id": 1})),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(&webview, "undo_close", json!({"id": 1})),
        Ok(Value::Null)
    );
    assert_eq!(invoke(&webview, "ack_terminal", ack), Ok(Value::Null));
    assert_eq!(invoke(&webview, "watch_terminal", spectate), Ok(json!(4)));
    assert_eq!(
        invoke(&webview, "unwatch_terminal", json!({"id": 4})),
        Ok(Value::Null)
    );
    let over = json!({"id": 1, "to": "bob", "app": null});
    assert_eq!(invoke(&webview, "hand_over", over), Ok(Value::Null));
    assert_eq!(
        invoke(&webview, "take_back", json!({"id": 1})),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(&webview, "ask_to_drive", json!({"id": 1})),
        Ok(Value::Null)
    );
    assert_eq!(invoke(&webview, "find_paths", texts), Ok(Value::Null));
    assert_eq!(invoke(&webview, "quote_for_agent", quote), Ok(Value::Null));
    assert_eq!(
        invoke(&webview, "list_projects", json!({})),
        Ok(Value::Null)
    );
    assert_eq!(invoke(&webview, "add_project", add), Ok(Value::Null));
    for (cmd, args) in [
        ("list_branches", branches),
        ("validate_worktree_name", validate),
        ("create_worktree", create),
        ("create_issue_worktree", issue),
        ("remove_worktree", remove),
        ("rename_worktree", rename),
        ("create_review", review),
        ("plan_bring_back", plan),
        ("bring_back", bring),
        ("discard_review", discard),
        ("watch_worktree", watch),
        ("unwatch_worktree", json!({})),
        ("expand_ignored", expand),
        ("set_view", view),
        ("list_changes", changes),
        ("mark_seen", mark_seen),
        ("list_comments", list_comments),
        ("add_comment", add_comment),
        ("resolve_comment", resolve_comment),
        ("delete_comment", delete_comment),
        ("edit_comment", edit_comment),
        ("read_mention", read_mention),
        ("alert_for", alert_for),
        ("mark_agent", mark_agent),
        ("silence_space", silence),
        ("list_scripts", scripts),
        ("open_file", file.clone()),
        ("open_table", table),
        ("edit_table", edit_table),
        ("search_files", search),
        ("code_open", code_open),
        ("code_edit", code_edit),
        ("code_close", code_close),
        ("restart_code_server", code_server.clone()),
        ("show_code_errors", code_server.clone()),
        ("trust_project", trust),
        ("get_code_log", code_server),
        ("list_code_servers", json!({})),
        ("dismiss_code_offer", dismiss),
        ("list_code_languages", json!({})),
        ("find_occurrences", find.clone()),
        ("cancel_query", query),
        ("hover", hover),
        ("complete", complete),
        ("resolve_completion", resolve),
        ("find_references", references),
        ("find_definition", find),
        ("outline", outline),
        ("list_dirs", dirs),
        ("list_sessions", json!({})),
        ("locate_session", locate),
        ("delete_session", delete.clone()),
        ("who_wrote", who),
        ("get_moved", file.clone()),
        ("list_session_files", delete.clone()),
        ("get_resume_card", delete),
        ("get_usage_history", usage_history),
        ("watch_timeline", json!({"id": "s"})),
        ("unwatch_timeline", json!({})),
        ("watch_resources", json!({})),
        ("unwatch_resources", json!({})),
        ("end_process", json!({"pid": 7, "started": 8})),
        ("set_note", note),
        ("set_prompt", json!({"prompt": "1", "content": "a"})),
        ("close_prompt", json!({"prompt": "1", "content": null})),
        ("move_session", move_session),
        ("save_file", save),
        ("create_file", create_file),
        ("rename_file", rename_file),
        ("move_file", move_file),
        ("delete_file", file.clone()),
        ("create_folder", create_folder),
        ("open_in_editor", editor),
        ("get_settings", json!({})),
        ("set_settings", settings),
        ("create_space", new_space),
        ("update_space", update),
        ("delete_space", space.clone()),
        ("remove_project", space.clone()),
        ("init_git", space.clone()),
        ("create_project", new_project),
        ("create_dir", new_dir),
        ("select_space", space),
        ("list_pulls", list_pulls),
        ("open_pull", open_pull),
        ("act_on_pull", act_on_pull),
        ("create_pull", create_pull),
        ("list_runs", list_runs),
        ("open_run", open_run),
        ("show_quote", show_quote),
        ("open_job_log", open_job_log),
        ("act_on_run", act_on_run),
        ("list_workflows", list_workflows),
        ("run_workflow", run_workflow),
        ("stage_files", stage_files),
        ("list_hunks", list_hunks),
        ("apply_hunk", apply_hunk),
        ("commit", commit),
        ("get_push_target", worktree.clone()),
        ("push", push),
    ] {
        assert_eq!(invoke(&webview, cmd, args), Ok(Value::Null), "{cmd}");
    }
}

#[tokio::test]
async fn shutdown_closes_the_bridge_stdin_and_waits_for_the_bridge_to_end() {
    let (hive, mut service, mut rx) = welcomed().await;
    let shutdown = hive.shutdown(WAIT);
    let service_side = async {
        // The app's side closed: the bridge would exit, closing its stdout.
        let end = tokio::time::timeout(WAIT, service.reader.next()).await;
        assert!(end.unwrap().is_none());
        drop(service.writer);
    };
    tokio::join!(shutdown, service_side);
    // The connection had fully ended before `shutdown` returned.
    assert_eq!(
        rx.try_recv().unwrap(),
        json!({"type": "disconnected", "reason": "bridge gone", "bundled": false})
    );
    assert_eq!(hive.list_projects(), Err(NOT_CONNECTED.to_owned()));
    // Nothing is left to end.
    tokio::time::timeout(WAIT, hive.shutdown(WAIT))
        .await
        .unwrap();
}

/// Whether the process is gone (or a zombie waiting to be reaped).
fn gone(pid: &str) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    stat.trim().is_empty() || stat.trim_start().starts_with('Z')
}

#[tokio::test]
async fn shutdown_kills_a_bridge_that_does_not_end() {
    let pid_file = std::env::temp_dir().join(format!("hive-app-test-{}", std::process::id()));
    let _ = std::fs::remove_file(&pid_file);
    // Never reads its stdin, so closing it changes nothing.
    let script = r#"echo $$ > "$0"; exec sleep 60"#;
    let args = vec!["-c".into(), script.into(), pid_file.clone().into()];
    let hive = Hive::new("sh".into(), args);
    let (channel, _rx) = ui();
    hive.connect(channel);
    let read_pid = async {
        loop {
            match std::fs::read_to_string(&pid_file) {
                Ok(pid) if pid.ends_with('\n') => return pid.trim().to_owned(),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    };
    let pid = tokio::time::timeout(WAIT, read_pid).await.unwrap();
    std::fs::remove_file(&pid_file).unwrap();
    assert!(!gone(&pid));
    tokio::time::timeout(WAIT, hive.shutdown(Duration::from_millis(100)))
        .await
        .unwrap();
    let killed = async {
        while !gone(&pid) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(WAIT, killed).await.unwrap();
}

#[test]
fn the_app_exit_ends_the_connection() {
    let app = mock_builder()
        .manage(sh("cat >/dev/null").with_remote("/nonexistent/ssh".into(), "/nonexistent".into()))
        .invoke_handler(tauri::generate_handler![connect, list_projects])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let connect = json!({"onMessage": "__CHANNEL__:1"});
    assert_eq!(invoke(&webview, "connect", connect), Ok(Value::Null));
    on_run_event(app.handle(), RunEvent::Ready);
    assert_eq!(
        invoke(&webview, "list_projects", json!({})),
        Ok(Value::Null)
    );
    on_run_event(app.handle(), RunEvent::Exit);
    assert_eq!(
        invoke(&webview, "list_projects", json!({})),
        Err(json!(NOT_CONNECTED))
    );
    assert!(app.state::<Hive>().link().reader.is_none());
}

/// A GitHub stand-in: serves `/latest.json` announcing `version`, with an installer on this
/// server that carries no valid signature, until the test process ends. Returns its URL.
fn release_server(version: &str) -> String {
    counted_release_server(version).0
}

/// `release_server`, also returning how many times its installer was downloaded.
fn counted_release_server(version: &str) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let server = ReleaseServer::new(version);
    (server.url.clone(), server.downloads)
}

/// A GitHub stand-in whose announced version can change (`set`), counting the checks
/// (`manifests`) and the installer's downloads (`downloads`).
struct ReleaseServer {
    url: String,
    version: Arc<Mutex<String>>,
    /// While true, a check (`hold`), or a download (`hold_downloads`), is counted but not
    /// answered until `release`.
    held: Arc<(Mutex<(bool, bool)>, std::sync::Condvar)>,
    manifests: Arc<std::sync::atomic::AtomicUsize>,
    downloads: Arc<std::sync::atomic::AtomicUsize>,
}

impl ReleaseServer {
    fn new(version: &str) -> Self {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (manifests, downloads) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let version = Arc::new(Mutex::new(version.to_owned()));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (announced, checks, fetches) = (version.clone(), manifests.clone(), downloads.clone());
        let held = Arc::new((Mutex::new((false, false)), std::sync::Condvar::new()));
        let holding = held.clone();
        let installer = format!("{base}/hive-setup");
        std::thread::spawn(move || {
            for mut socket in listener.incoming().map_while(Result::ok) {
                let mut request = [0; 4096];
                let read = socket.read(&mut request).unwrap_or(0);
                let body = if request[..read].starts_with(b"GET /latest.json ") {
                    checks.fetch_add(1, Ordering::SeqCst);
                    let (lock, released) = &*holding;
                    drop(
                        released
                            .wait_while(lock.lock().unwrap(), |held| held.0)
                            .unwrap(),
                    );
                    let platform = json!({"url": installer, "signature": "not signed"});
                    json!({
                        "version": *announced.lock().unwrap(),
                        "platforms": {"linux-x86_64": platform, "darwin-aarch64": platform}
                    })
                    .to_string()
                } else {
                    fetches.fetch_add(1, Ordering::SeqCst);
                    let (lock, released) = &*holding;
                    drop(
                        released
                            .wait_while(lock.lock().unwrap(), |held| held.1)
                            .unwrap(),
                    );
                    "not an installer".to_owned()
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(format!("{head}{body}").as_bytes());
            }
        });
        Self {
            url: format!("{base}/latest.json"),
            version,
            held,
            manifests,
            downloads,
        }
    }

    /// Counts the next checks but answers none until [`ReleaseServer::release`].
    fn hold(&self) {
        self.held.0.lock().unwrap().0 = true;
    }

    /// Counts the next downloads but answers none until [`ReleaseServer::release`].
    fn hold_downloads(&self) {
        self.held.0.lock().unwrap().1 = true;
    }

    fn release(&self) {
        *self.held.0.lock().unwrap() = (false, false);
        self.held.1.notify_all();
    }

    /// Waits until `n` checks reached it.
    async fn checked(&self, n: usize) {
        let reached = async {
            while self.manifests() < n {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(WAIT, reached).await.unwrap();
    }

    /// Announces `version` from now on.
    fn set(&self, version: &str) {
        *self.version.lock().unwrap() = version.to_owned();
    }

    fn manifests(&self) -> usize {
        self.manifests.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn downloads(&self) -> usize {
        self.downloads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// An app with the updater plugin reading `endpoint`, managing `hive`.
fn updater_app(endpoint: &str, hive: Hive) -> tauri::App<tauri::test::MockRuntime> {
    let mut context = mock_context(noop_assets());
    let updater = json!({"endpoints": [endpoint], "pubkey": "not a key"});
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), updater);
    mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(hive)
        .invoke_handler(tauri::generate_handler![
            check_update,
            install_update,
            cancel_update,
            unsaved_edits
        ])
        .build(context)
        .unwrap()
}

/// A `Hive` without a service whose UI messages arrive on the receiver.
fn hive_with_ui() -> (Hive, mpsc::UnboundedReceiver<Value>) {
    let hive = hive();
    let (channel, rx) = ui();
    hive.link().ui = Some(channel);
    (hive, rx)
}

/// The update a check against a release server announcing 99.0.0 finds.
async fn newer_update(app: &tauri::App<tauri::test::MockRuntime>) -> Update {
    use tauri_plugin_updater::UpdaterExt;
    app.updater().unwrap().check().await.unwrap().unwrap()
}

/// A cache folder of its own for a downloaded update.
fn update_dir() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    scratch(&format!("update-{n}"))
}

/// A `Hive` whose installer records the bytes it gets and answers `result`.
fn hive_installing(
    result: Result<(), String>,
) -> (
    Hive,
    mpsc::UnboundedReceiver<Value>,
    std::sync::mpsc::Receiver<Vec<u8>>,
) {
    let (hive, rx) = hive_with_ui();
    let (tx, installed) = std::sync::mpsc::channel();
    let hive = hive.with_update_dir(update_dir());
    let hive = hive.with_install(move |_, bytes| {
        tx.send(bytes.to_vec()).unwrap();
        result.clone()
    });
    (hive, rx, installed)
}

#[tokio::test]
async fn an_unsigned_release_is_neither_offered_nor_installed() {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let (endpoint, downloads) = counted_release_server("99.0.0");
    let app = updater_app(&endpoint, hive);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    use tauri_plugin_updater::UpdaterExt;
    app.state::<Hive>().check_update(app.updater(), false).await;
    // Downloaded at once, its progress shown, but its signature fails the check: the title
    // bar's slot empties again.
    assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 1);
    let unsigned = [
        json!({"type": "update_downloading", "version": "99.0.0", "percent": null}),
        json!({"type": "update_downloading", "version": "99.0.0", "percent": 100}),
        json!({"type": "update_cleared"}),
    ];
    for message in &unsigned {
        assert_eq!(&next(&mut rx).await, message);
    }
    assert_eq!(invoke(&webview, "check_update", json!({})), Ok(Value::Null));
    // The command checks in the background: it downloads the release again.
    for message in &unsigned {
        assert_eq!(&next(&mut rx).await, message);
    }
    assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(
        invoke(&webview, "install_update", json!({})),
        Ok(Value::Null)
    );
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "update_failed", "error": "no update to install"})
    );
    assert!(installed.try_recv().is_err());
    // "Not now" with nothing waiting says nothing.
    assert_eq!(
        invoke(&webview, "cancel_update", json!({})),
        Ok(Value::Null)
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_failed_update_check_is_said_in_the_log_and_none_found_says_nothing() {
    assert_eq!(update::check_note(None), "");
    assert_eq!(
        update::check_note(Some("offline")),
        "hive-app: update check failed: offline\n"
    );
}

#[tokio::test]
async fn no_newer_release_or_a_failed_check_offers_nothing() {
    use tauri_plugin_updater::UpdaterExt;
    let (hive, mut rx) = hive_with_ui();
    let endpoint = release_server("0.0.1");
    let app = updater_app(&endpoint, hive_with_ui().0);
    hive.check_update(app.updater(), false).await;
    // Asked from the menu, it says so.
    hive.check_update(app.updater(), true).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "update_checked", "error": null})
    );
    // Anything but `/latest.json` answers the installer, which is not JSON: the check fails.
    let broken = vec![endpoint
        .replace("latest.json", "broken.json")
        .parse()
        .unwrap()];
    let builder = || app.updater_builder().endpoints(broken.clone()).unwrap();
    hive.check_update(builder().build(), false).await;
    hive.check_update(builder().build(), true).await;
    let failed = next(&mut rx).await;
    assert_eq!(failed["type"], "update_checked");
    assert!(failed["error"].as_str().is_some_and(|e| !e.is_empty()));
    hive.install_update(false).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "update_failed", "error": "no update to install"})
    );
}

#[tokio::test]
async fn an_uninstalled_app_installs_no_update_when_it_quits() {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    next(&mut rx).await;
    // Another message keeps it.
    hive.link()
        .follow(&json!({"type": "agent_removed", "id": "a"}));
    assert!(hive.link().update.is_some());
    hive.link()
        .follow(&json!({"type": "uninstalled", "failed": []}));
    assert_eq!(hive.install_pending(), None);
    assert!(installed.try_recv().is_err());
}

#[tokio::test]
async fn a_downloaded_update_is_offered_then_installed_once_and_restarts() {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let (tx, restarted) = std::sync::mpsc::channel();
    let hive = hive.with_restart(move || tx.send(()).unwrap());
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "update_ready", "version": "99.0.0"})
    );
    // Kept on disk, not in memory, until installed; then removed.
    let saved = hive.update_dir.clone().unwrap().join(download::FILE);
    assert_eq!(std::fs::read(&saved).unwrap(), b"setup");
    hive.install_update(false).await;
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
    assert!(!saved.exists());
    // The exit after the restart has nothing left to install.
    assert_eq!(hive.install_pending(), None);
    assert!(installed.try_recv().is_err());
}

#[tokio::test]
async fn a_newer_download_replaces_the_saved_one() {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    hive.downloaded(newer_update(&app).await, Ok(b"newer".to_vec()), false)
        .await;
    next(&mut rx).await;
    next(&mut rx).await;
    assert_eq!(hive.install_pending(), Some(Ok(())));
    assert_eq!(installed.try_recv(), Ok(b"newer".to_vec()));
}

#[tokio::test]
async fn an_update_that_cannot_be_saved_or_read_back_is_not_installed() {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let dir = hive.update_dir.clone().unwrap();
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    // Changed on disk after the download: refused, and removed.
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    next(&mut rx).await;
    std::fs::write(dir.join(download::FILE), "other").unwrap();
    hive.install_update(false).await;
    let failed = next(&mut rx).await;
    assert_eq!(failed["type"], "update_failed");
    assert!(installed.try_recv().is_err());
    assert!(!dir.join(download::FILE).exists());
    // A cache folder that is a file: nothing saved, nothing offered.
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    assert_eq!(hive.install_pending(), None);
    // An app with no cache folder keeps no download either.
    let (bare, mut bare_rx) = hive_with_ui();
    bare.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    assert_eq!(bare.install_pending(), None);
    assert!(rx.try_recv().is_err());
    assert!(bare_rx.try_recv().is_err());
}

#[test]
fn an_installer_left_by_an_earlier_run_is_removed_at_start() {
    let dir = update_dir();
    std::fs::write(dir.join(download::FILE), "stale").unwrap();
    let _hive = hive().with_update_dir(dir.clone());
    assert!(!dir.join(download::FILE).exists());
}

#[test]
fn translocation_is_told_from_the_app_path() {
    let path = |p: &str| Some(std::path::PathBuf::from(p));
    let moved =
        "/private/var/folders/x1/abc/T/AppTranslocation/1F2E-AB/d/Hive.app/Contents/MacOS/hive-app";
    assert!(translocated(true, path(moved)));
    for installed in [
        "/Applications/Hive.app/Contents/MacOS/hive-app",
        "/Users/me/AppTranslocationNotes/Hive.app/Contents/MacOS/hive-app",
        "/Users/me/Downloads/AppTranslocation.app/Contents/MacOS/hive-app",
        "",
    ] {
        assert!(!translocated(true, path(installed)), "{installed}");
    }
    // Only macOS translocates; an executable path the OS cannot give is not translocated.
    assert!(!translocated(false, path(moved)));
    assert!(!translocated(true, None));
}

#[test]
fn the_app_bundle_is_told_from_the_app_path() {
    let exe = |p: &str| Some(std::path::PathBuf::from(p));
    let installed = exe("/Applications/Hive.app/Contents/MacOS/hive-app");
    let bundle = Some("/Applications/Hive.app".to_owned());
    assert_eq!(app_bundle(true, installed.as_deref()), bundle);
    for other in [
        "/Users/me/src/hive/target/debug/hive-app",
        "/Applications/Hive.app/Contents/Resources/hive-app",
        "/Applications/Hive.app/Other/MacOS/hive-app",
        "/Applications/Hive/Contents/MacOS/hive-app",
        "/hive-app",
        "",
    ] {
        assert_eq!(app_bundle(true, exe(other).as_deref()), None, "{other}");
    }
    assert_eq!(app_bundle(false, installed.as_deref()), None);
    assert_eq!(app_bundle(true, None), None);
}

#[tokio::test]
async fn a_bundled_app_names_its_bundle_to_the_service() {
    let hive = hive().with_app_bundle(Some("/A/Hive.app".into()));
    let (channel, _rx) = ui();
    hive.link().ui = Some(channel);
    let mut service = attach(&hive, "bridge gone");
    assert_eq!(
        service.control().await,
        (0, Control::hello(Role::App, VERSION))
    );
    hive.uninstall(true, false).unwrap();
    let uninstall = Control::Uninstall {
        keep_data: true,
        accounts: false,
        app: Some("/A/Hive.app".into()),
    };
    assert_eq!(service.control().await, (0, uninstall));
    hive.list_uninstall(false, false).unwrap();
    let list = Control::ListUninstall {
        keep_data: false,
        accounts: false,
        app: Some("/A/Hive.app".into()),
    };
    assert_eq!(service.control().await, (0, list));
}

#[tokio::test]
async fn a_translocated_app_tells_every_ui_and_opens_the_notice_once() {
    let hive = sh("exit 3").with_translocated(true);
    for notice in [true, false] {
        let (channel, mut rx) = ui();
        hive.connect(channel);
        let told = json!({"type": "translocated", "notice": notice});
        assert_eq!(next(&mut rx).await, told);
        assert_eq!(next(&mut rx).await["type"], "disconnected");
    }
    // An app that is not translocated says nothing about it.
    let (channel, mut rx) = ui();
    sh("exit 3").connect(channel);
    assert_eq!(next(&mut rx).await["type"], "disconnected");
}

#[tokio::test]
async fn a_translocated_app_does_not_run_the_installer() {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let (tx, restarted) = std::sync::mpsc::channel();
    let hive = hive
        .with_translocated(true)
        .with_restart(move || tx.send(()).unwrap());
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    next(&mut rx).await;
    hive.install_update(false).await;
    let failed = json!({"type": "update_failed", "error": TRANSLOCATED});
    assert_eq!(next(&mut rx).await, failed);
    assert!(installed.try_recv().is_err());
    assert!(restarted.try_recv().is_err());
}

#[tokio::test]
async fn a_failed_download_offers_nothing() {
    let (hive, mut rx, _installed) = hive_installing(Ok(()));
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Err("offline".into()), false)
        .await;
    assert_eq!(hive.install_pending(), None);
    assert!(rx.try_recv().is_err());
    // Asked from the menu, it says why.
    hive.downloaded(newer_update(&app).await, Err("offline".into()), true)
        .await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "update_checked", "error": "offline"})
    );
}

#[tokio::test]
async fn a_failed_install_says_why_and_does_not_restart() {
    let (hive, mut rx, _installed) = hive_installing(Err("installer refused".into()));
    let (tx, restarted) = std::sync::mpsc::channel();
    let hive = hive.with_restart(move || tx.send(()).unwrap());
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    next(&mut rx).await;
    hive.install_update(false).await;
    assert_eq!(
        next(&mut rx).await,
        json!({"type": "update_failed", "error": "installer refused"})
    );
    assert!(restarted.try_recv().is_err());
}

#[tokio::test]
async fn a_downloaded_update_is_installed_when_the_app_exits() {
    let (hive, _rx, installed) = hive_installing(Ok(()));
    let app = updater_app(&release_server("99.0.0"), hive);
    let update = newer_update(&app).await;
    app.state::<Hive>()
        .downloaded(update, Ok(b"setup".to_vec()), false)
        .await;
    // `on_run_event` blocks on the runtime, which a Tokio test cannot do from its own thread.
    let handle = app.handle().clone();
    std::thread::spawn(move || on_run_event(&handle, RunEvent::Exit))
        .join()
        .unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
}

#[tokio::test]
async fn an_installed_update_restarts_the_app() {
    let (hive, mut rx) = hive_with_ui();
    let (tx, restarted) = std::sync::mpsc::channel();
    let hive = hive.with_restart(move || tx.send(()).unwrap());
    hive.installed(Ok(())).await;
    assert_eq!(restarted.try_recv(), Ok(()));
    assert!(rx.try_recv().is_err());
}

// 33.17: looking while the app runs, the download's progress, the wait for the agents, the
// countdown and the restart behind another app (`docs/spike/smooth-update.md` §3, T1–T3).

/// The local service's state for agent `id`.
fn agent(id: &str, state: &str) -> Value {
    json!({"type": "agent_state", "id": id, "state": state})
}

/// `update_downloading` for `version`.
fn downloading(version: &str, percent: Option<u8>) -> Value {
    json!({"type": "update_downloading", "version": version, "percent": percent})
}

/// `update_waiting` for 99.0.0, with no unsaved edits.
fn waiting(agents: usize, seconds: Option<u8>) -> Value {
    saving(agents, 0, seconds)
}

/// `update_waiting` for 99.0.0, with `unsaved` open files that have unsaved edits.
fn saving(agents: usize, unsaved: usize, seconds: Option<u8>) -> Value {
    json!({
        "type": "update_waiting",
        "version": "99.0.0",
        "agents": agents,
        "unsaved": unsaved,
        "seconds": seconds,
    })
}

/// The countdown's messages, from `COUNTDOWN` seconds down to the restart's 0.
async fn counts_down(rx: &mut mpsc::UnboundedReceiver<Value>) {
    for seconds in (0..=update::COUNTDOWN).rev() {
        assert_eq!(next(rx).await, waiting(0, Some(seconds)));
    }
}

/// The messages up to the first that is not a countdown's, which it returns.
async fn past_countdown(rx: &mut mpsc::UnboundedReceiver<Value>) -> Value {
    loop {
        let message = next(rx).await;
        let counting = message["seconds"].as_u64().is_some_and(|s| s > 0);
        if !(message["type"] == "update_waiting" && message["agents"] == 0 && counting) {
            return message;
        }
    }
}

/// A `Hive` with version 99.0.0 downloaded and offered, a countdown second of `tick`, its
/// installs recorded and its restarts counted.
async fn offering(
    tick: Duration,
) -> (
    Arc<Hive>,
    mpsc::UnboundedReceiver<Value>,
    std::sync::mpsc::Receiver<Vec<u8>>,
    std::sync::mpsc::Receiver<()>,
) {
    let (hive, rx, installed, restarted) = offered(tick).await;
    (Arc::new(hive), rx, installed, restarted)
}

/// [`offering`]'s `Hive`, not yet shared.
async fn offered(
    tick: Duration,
) -> (
    Hive,
    mpsc::UnboundedReceiver<Value>,
    std::sync::mpsc::Receiver<Vec<u8>>,
    std::sync::mpsc::Receiver<()>,
) {
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let (tx, restarted) = std::sync::mpsc::channel();
    let mut hive = hive.with_restart(move || tx.send(()).unwrap());
    hive.tick = tick;
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    (hive, rx, installed, restarted)
}

/// `install_update {when_idle: true}` on its own task.
fn wait_to_install(hive: &Arc<Hive>) -> tokio::task::JoinHandle<()> {
    let hive = hive.clone();
    tokio::spawn(async move { hive.install_update(true).await })
}

/// A page's `check_update` (a page that connects or reloads, the menu): the slot again, then
/// the check.
async fn page_checks(hive: &Hive, app: &tauri::App<tauri::test::MockRuntime>, manual: bool) {
    use tauri_plugin_updater::UpdaterExt;
    hive.show_update_again();
    hive.check_update(app.updater(), manual).await;
}

#[tokio::test]
async fn a_running_app_looks_for_an_update_again_unasked() {
    // T1: an app whose release server offers nothing, then a newer version, gets it with no
    // check from the page once the interval passes.
    let server = ReleaseServer::new("0.0.1");
    let (mut hive, mut rx) = hive_with_ui();
    hive.check_every = Duration::from_millis(50);
    let app = updater_app(&server.url, hive);
    use tauri_plugin_updater::UpdaterExt;
    let state = app.state::<Hive>();
    let looking = state.check_regularly(|| app.updater());
    let checks = async {
        // Nothing newer: the looks say nothing.
        while server.manifests() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(rx.try_recv().is_err());
        server.set("99.0.0");
        assert_eq!(next(&mut rx).await, downloading("99.0.0", None));
        assert_eq!(next(&mut rx).await, downloading("99.0.0", Some(100)));
        // Unsigned: nothing offered, the slot empties again.
        assert_eq!(next(&mut rx).await, json!({"type": "update_cleared"}));
    };
    tokio::select! {
        () = looking => unreachable!("it looks until the app ends"),
        looked = tokio::time::timeout(WAIT, checks) => looked.unwrap(),
    }
    assert!(server.downloads() >= 1);
}

/// Hive's list of plugins (39.12f): the service is asked with each look, and says itself whether a
/// day went by.
#[tokio::test]
async fn each_look_for_an_update_asks_for_the_daily_read_of_the_list() {
    let server = ReleaseServer::new("0.0.1");
    let (mut hive, mut service, _rx) = welcomed().await;
    hive.check_every = Duration::from_millis(50);
    let app = updater_app(&server.url, hive);
    use tauri_plugin_updater::UpdaterExt;
    let state = app.state::<Hive>();
    let looking = state.check_regularly(|| app.updater());
    let asked = async {
        let why = hive_protocol::plugin::list::ListRead::Daily;
        // Once for the connection.
        for _ in 0..3 {
            let read = Control::ReadPluginList { why };
            assert_eq!(service.control().await, (0, read));
        }
    };
    tokio::select! {
        () = looking => unreachable!("it looks until the app ends"),
        asked = tokio::time::timeout(WAIT, asked) => asked.unwrap(),
    }
    assert!(server.manifests() >= 2);
}

/// Hive may be open for less than the time between two looks, each day.
#[tokio::test]
async fn a_connection_asks_for_the_daily_read_of_the_list_at_once() {
    let server = ReleaseServer::new("0.0.1");
    let (mut hive, mut service, _rx) = welcomed().await;
    hive.check_every = Duration::from_secs(3600);
    let app = updater_app(&server.url, hive);
    use tauri_plugin_updater::UpdaterExt;
    let state = app.state::<Hive>();
    let looking = state.check_regularly(|| app.updater());
    let why = hive_protocol::plugin::list::ListRead::Daily;
    tokio::select! {
        () = looking => unreachable!("it looks until the app ends"),
        asked = tokio::time::timeout(WAIT, service.control()) => {
            assert_eq!(asked.unwrap(), (0, Control::ReadPluginList { why }));
        }
    }
    assert_eq!(server.manifests(), 0);
}

#[tokio::test]
async fn waking_looks_for_an_update_once_the_interval_passed() {
    let server = ReleaseServer::new("0.0.1");
    let (mut hive, _rx) = hive_with_ui();
    hive.check_every = Duration::from_secs(3600);
    let app = updater_app(&server.url, hive);
    let looking = update::check_regularly(app.handle().clone());
    // Nothing before the interval passed.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(server.manifests(), 0);
    let server = &server;
    let looked = |n: usize| async move {
        while server.manifests() < n {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    // Waking before any check looks at once.
    assert!(!woke(app.handle()));
    tokio::time::timeout(WAIT, looked(1)).await.unwrap();
    // Right after one, it does not look again.
    woke(app.handle());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server.manifests(), 1);
    // An hour later by the wall clock (a computer that slept), it does.
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    app.state::<Hive>().checks.lock().unwrap().last = Some(hour_ago);
    woke(app.handle());
    tokio::time::timeout(WAIT, looked(2)).await.unwrap();
    // The app ends: so does the looking.
    app.state::<Hive>().end_checks();
    tokio::time::timeout(WAIT, looking).await.unwrap().unwrap();
    woke(app.handle());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(server.manifests(), 2);
}

#[tokio::test]
async fn a_version_already_downloaded_is_not_fetched_again_and_shows_again() {
    // T2.
    let server = ReleaseServer::new("99.0.0");
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let app = updater_app(&server.url, hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    // A page that looks again (a reload) sees the button again; the release is the same one.
    page_checks(&hive, &app, false).await;
    assert_eq!(next(&mut rx).await, ready);
    assert_eq!((server.manifests(), server.downloads()), (2, 0));
    // A newer one downloads; unsigned, the slot goes back to the one saved.
    server.set("100.0.0");
    page_checks(&hive, &app, false).await;
    assert_eq!(next(&mut rx).await, ready);
    assert_eq!(next(&mut rx).await, downloading("100.0.0", None));
    assert_eq!(next(&mut rx).await, downloading("100.0.0", Some(100)));
    assert_eq!(next(&mut rx).await, ready);
    assert_eq!(server.downloads(), 1);
    // The menu's check offers the saved one at once, asking nothing.
    page_checks(&hive, &app, true).await;
    assert_eq!(next(&mut rx).await, ready);
    assert_eq!(server.manifests(), 3);
    assert!(rx.try_recv().is_err());
    assert_eq!(hive.install_pending(), Some(Ok(())));
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
}

#[tokio::test]
async fn a_download_that_cannot_be_saved_answers_the_menu_and_empties_the_slot() {
    // T3: a check from the menu that cannot save the download says why.
    let (hive, mut rx, _installed) = hive_installing(Ok(()));
    let dir = hive.update_dir.clone().unwrap();
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.link().slot.shown = Some(downloading("99.0.0", Some(100)));
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), true)
        .await;
    assert_eq!(next(&mut rx).await, json!({"type": "update_cleared"}));
    let answer = next(&mut rx).await;
    assert_eq!(answer["type"], "update_checked");
    let error = answer["error"].as_str().unwrap();
    assert!(error.starts_with("cannot save the update: "), "{error}");
    // Without a cache folder (a development run) the menu hears it too.
    let (bare, mut bare_rx) = hive_with_ui();
    bare.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), true)
        .await;
    let none =
        json!({"type": "update_checked", "error": "cannot save the update: no cache folder"});
    assert_eq!(next(&mut bare_rx).await, none);
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_downloads_progress_is_a_whole_percent_of_its_length() {
    assert_eq!(update::percent(0, Some(200)), Some(0));
    assert_eq!(update::percent(1, Some(200)), Some(0));
    assert_eq!(update::percent(99, Some(200)), Some(49));
    assert_eq!(update::percent(200, Some(200)), Some(100));
    // More than announced is all of it; without a length there is no percent.
    assert_eq!(update::percent(300, Some(200)), Some(100));
    assert_eq!(update::percent(5, None), None);
    assert_eq!(update::percent(5, Some(0)), None);
    assert_eq!(update::percent(u64::MAX, Some(u64::MAX)), Some(100));
    assert_eq!(update::percent(u64::MAX / 2, Some(u64::MAX)), Some(49));
}

#[test]
fn a_download_shows_its_percent_again_only_once_it_changed() {
    let mut progress = update::Progress::default();
    // Without a length: nothing past the first `update_downloading`.
    assert_eq!(progress.step(10, None), None);
    let mut progress = update::Progress::default();
    assert_eq!(progress.step(5, Some(1000)), Some(Some(0)));
    assert_eq!(progress.step(4, Some(1000)), None);
    assert_eq!(progress.step(1, Some(1000)), Some(Some(1)));
    assert_eq!(progress.step(410, Some(1000)), Some(Some(42)));
    assert_eq!(progress.step(580, Some(1000)), Some(Some(100)));
    assert_eq!(progress.step(1, Some(1000)), None);
}

#[test]
fn the_app_looks_every_half_hour_and_counts_ten_seconds_down() {
    // The human's answers (33.17, Q2 and Q4).
    assert_eq!(update::CHECK_EVERY, Duration::from_secs(1800));
    assert_eq!(update::COUNTDOWN, 10);
    assert_eq!(update::TICK, Duration::from_secs(1));
}

#[test]
fn a_releases_version_is_shown_cut_short() {
    assert_eq!(update::shown_version("0.38.0"), "0.38.0");
    let long = format!("1.0.0-{}", "é".repeat(40));
    let shown = update::shown_version(&long);
    assert_eq!(shown.chars().count(), update::VERSION_SHOWN);
    assert!(long.starts_with(&shown));
}

#[test]
fn a_check_from_the_menu_joins_the_running_one_which_then_answers() {
    let hive = hive();
    assert!(hive.begin_check(false));
    assert!(!hive.asked());
    assert!(!hive.begin_check(false));
    assert!(!hive.asked());
    assert!(!hive.begin_check(true));
    assert!(hive.asked());
}

#[tokio::test]
async fn a_check_while_another_runs_starts_none() {
    let server = ReleaseServer::new("99.0.0");
    let (hive, mut rx) = hive_with_ui();
    let app = updater_app(&server.url, hive_with_ui().0);
    assert!(hive.begin_check(false));
    use tauri_plugin_updater::UpdaterExt;
    hive.check_update(app.updater(), true).await;
    assert_eq!(server.manifests(), 0);
    assert!(rx.try_recv().is_err());
    assert!(hive.asked());
}

#[tokio::test]
async fn an_update_waits_for_the_agents_mid_turn_then_counts_down_and_restarts() {
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    hive.link().follow(&agent("c", "waiting_permission"));
    // Waiting for the next message does not hold it.
    hive.link().follow(&agent("b", "waiting_you"));
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(2, None));
    // Still two mid-turn: nothing new to say.
    hive.link().follow(&agent("c", "working"));
    hive.link().follow(&agent("a", "waiting_you"));
    assert_eq!(next(&mut rx).await, waiting(1, None));
    hive.link()
        .follow(&json!({"type": "agent_removed", "id": "c"}));
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn an_agent_starting_a_turn_during_the_countdown_is_waited_for_again() {
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(100)).await;
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(0, Some(update::COUNTDOWN)));
    hive.link().follow(&agent("a", "working"));
    assert_eq!(past_countdown(&mut rx).await, waiting(1, None));
    assert!(restarted.try_recv().is_err());
    // Again, in its last second.
    hive.link().follow(&agent("a", "idle"));
    while next(&mut rx).await != waiting(0, Some(1)) {}
    hive.link().follow(&agent("a", "working"));
    assert_eq!(next(&mut rx).await, waiting(1, None));
    assert!(restarted.try_recv().is_err());
    hive.link().follow(&agent("a", "idle"));
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
}

#[tokio::test]
async fn unsaved_edits_hold_the_countdown_until_they_are_saved() {
    // 33.18: the unattended restart would lose them; the wait says why.
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(5)).await;
    hive.unsaved_edits(2);
    hive.link().follow(&agent("a", "working"));
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, saving(1, 2, None));
    // The agent finishes: the files still hold it.
    hive.link().follow(&agent("a", "idle"));
    assert_eq!(next(&mut rx).await, saving(0, 2, None));
    hive.unsaved_edits(1);
    assert_eq!(next(&mut rx).await, saving(0, 1, None));
    // The same count again says nothing new.
    hive.unsaved_edits(1);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rx.try_recv().is_err());
    assert!(restarted.try_recv().is_err());
    hive.unsaved_edits(0);
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
}

#[tokio::test]
async fn an_unsaved_edit_during_the_countdown_is_waited_for() {
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(100)).await;
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(0, Some(update::COUNTDOWN)));
    hive.unsaved_edits(1);
    assert_eq!(past_countdown(&mut rx).await, saving(0, 1, None));
    // Again, in its last second.
    hive.unsaved_edits(0);
    while next(&mut rx).await != waiting(0, Some(1)) {}
    hive.unsaved_edits(3);
    assert_eq!(next(&mut rx).await, saving(0, 3, None));
    assert!(restarted.try_recv().is_err());
    assert!(installed.try_recv().is_err());
    hive.unsaved_edits(0);
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
}

#[tokio::test]
async fn the_page_tells_the_unsaved_edits_by_a_command() {
    let (hive, mut rx, installed, _restarted) = offered(Duration::from_millis(5)).await;
    let app = updater_app(&release_server("99.0.0"), hive);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let told = invoke(&webview, "unsaved_edits", json!({"count": 4}));
    assert_eq!(told, Ok(Value::Null));
    assert_eq!(app.state::<Hive>().link().unsaved, 4);
    let asked = invoke(&webview, "install_update", json!({"whenIdle": true}));
    assert_eq!(asked, Ok(Value::Null));
    assert_eq!(next(&mut rx).await, saving(0, 4, None));
    assert!(installed.try_recv().is_err());
    // A count that is not a number is refused, and changes nothing.
    assert!(invoke(&webview, "unsaved_edits", json!({"count": -1})).is_err());
    assert_eq!(app.state::<Hive>().link().unsaved, 4);
    app.state::<Hive>().cancel_update();
}

#[tokio::test]
async fn not_now_stops_the_countdown_and_offers_the_update_again() {
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(50)).await;
    // Nothing waits: nothing to say.
    hive.cancel_update();
    assert!(rx.try_recv().is_err());
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(0, Some(update::COUNTDOWN)));
    hive.cancel_update();
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(past_countdown(&mut rx).await, ready);
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert!(rx.try_recv().is_err());
    assert!(installed.try_recv().is_err());
    assert!(restarted.try_recv().is_err());
    // Still offered: a click installs it.
    hive.install_update(false).await;
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
}

#[tokio::test]
async fn the_install_command_waits_for_the_agents_when_asked() {
    let (hive, mut rx, installed, restarted) = offered(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    let app = updater_app(&release_server("99.0.0"), hive);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let asked = invoke(&webview, "install_update", json!({"whenIdle": true}));
    assert_eq!(asked, Ok(Value::Null));
    assert_eq!(next(&mut rx).await, waiting(1, None));
    assert!(installed.try_recv().is_err());
    // Not now: the button again.
    assert_eq!(
        invoke(&webview, "cancel_update", json!({})),
        Ok(Value::Null)
    );
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    assert!(installed.try_recv().is_err());
    // Update now: at once.
    let asked = invoke(&webview, "install_update", json!({"whenIdle": false}));
    assert_eq!(asked, Ok(Value::Null));
    let installed = tokio::task::spawn_blocking(move || installed.recv_timeout(WAIT));
    assert_eq!(installed.await.unwrap(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.recv_timeout(WAIT), Ok(()));
}

#[tokio::test]
async fn a_reconnect_keeps_looking_for_updates() {
    // Switching between WSL and native (12.5.4) reconnects: the timer goes on.
    let server = ReleaseServer::new("0.0.1");
    let mut hive = hive();
    hive.check_every = Duration::from_millis(50);
    let app = updater_app(&server.url, hive);
    let looking = update::check_regularly(app.handle().clone());
    server.checked(1).await;
    app.state::<Hive>().reconnect().await;
    let seen = server.manifests();
    server.checked(seen + 2).await;
    app.state::<Hive>().end_checks();
    tokio::time::timeout(WAIT, looking).await.unwrap().unwrap();
}

#[tokio::test]
async fn an_update_found_once_a_wait_began_is_not_downloaded() {
    let server = ReleaseServer::new("100.0.0");
    let app = updater_app(&server.url, hive_with_ui().0);
    let (hive, mut rx, installed, _restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    server.hold();
    use tauri_plugin_updater::UpdaterExt;
    let looking = hive.check_update(app.updater(), false);
    let mut wait = None;
    let waits = async {
        server.checked(1).await;
        // "Update when they finish" while the check runs.
        wait = Some(wait_to_install(&hive));
        assert_eq!(next(&mut rx).await, waiting(1, None));
        server.release();
    };
    tokio::join!(looking, waits);
    let wait = wait.unwrap();
    // Neither downloaded nor shown: the slot keeps the wait.
    assert_eq!(server.downloads(), 0);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rx.try_recv().is_err());
    // A download that ends during a wait is not kept: the wait installs the one it has.
    hive.downloaded(newer_update(&app).await, Ok(b"newer".to_vec()), true)
        .await;
    assert_eq!(next(&mut rx).await, waiting(1, None));
    hive.link().follow(&agent("a", "idle"));
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
}

#[tokio::test]
async fn a_download_running_when_a_wait_begins_shows_no_more_progress() {
    let server = ReleaseServer::new("100.0.0");
    let app = updater_app(&server.url, hive_with_ui().0);
    let (hive, mut rx, _installed, _restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    server.hold_downloads();
    use tauri_plugin_updater::UpdaterExt;
    let looking = hive.check_update(app.updater(), false);
    let mut wait = None;
    let waits = async {
        assert_eq!(next(&mut rx).await, downloading("100.0.0", None));
        let reached = async {
            while server.downloads() < 1 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(WAIT, reached).await.unwrap();
        wait = Some(wait_to_install(&hive));
        assert_eq!(next(&mut rx).await, waiting(1, None));
        server.release();
    };
    tokio::join!(looking, waits);
    let wait = wait.unwrap();
    // The rest of the download shows nothing: the slot keeps the wait.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rx.try_recv().is_err());
    hive.cancel_update();
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_menu_check_that_joined_one_finding_the_saved_version_is_answered() {
    let server = ReleaseServer::new("99.0.0");
    let app = updater_app(&server.url, hive_with_ui().0);
    let (hive, mut rx, _installed, _restarted) = offering(Duration::from_millis(5)).await;
    server.hold();
    use tauri_plugin_updater::UpdaterExt;
    let looking = hive.check_update(app.updater(), false);
    let joins = async {
        server.checked(1).await;
        // The menu's check joins the running one.
        hive.check_update(app.updater(), true).await;
        server.release();
    };
    tokio::join!(looking, joins);
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    assert!(rx.try_recv().is_err());
    assert_eq!(server.downloads(), 0);
}

#[tokio::test]
async fn a_page_that_reloads_during_a_check_sees_the_slot_again() {
    let (hive, mut rx, _installed, _restarted) = offered(Duration::from_millis(5)).await;
    let app = updater_app(&release_server("99.0.0"), hive);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    // A check runs (the timer's).
    assert!(app.state::<Hive>().begin_check(false));
    assert_eq!(invoke(&webview, "check_update", json!({})), Ok(Value::Null));
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn an_installed_update_is_told_to_the_first_page_of_the_next_start() {
    let dir = scratch("update-told");
    // The install notes the version it installs.
    let (hive, _rx, installed, _restarted) = offered(Duration::from_millis(5)).await;
    let mut hive = hive;
    hive.update_dir = Some(dir.clone());
    assert_eq!(hive.install_pending(), Some(Ok(())));
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    let note = dir.join(download::INSTALLED);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "99.0.0");
    // A start on another version says nothing.
    let hive = sh("exit 3").with_update_dir(dir.clone());
    assert!(!note.exists());
    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(next(&mut rx).await["type"], "disconnected");
    // A start on the version installed says so, to the first page only.
    download::mark(&dir, env!("CARGO_PKG_VERSION"));
    let hive = sh("exit 3").with_update_dir(dir);
    let told = json!({"type": "update_installed", "version": env!("CARGO_PKG_VERSION")});
    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(next(&mut rx).await, told);
    assert_eq!(next(&mut rx).await["type"], "disconnected");
    let (channel, mut rx) = ui();
    hive.connect(channel);
    assert_eq!(next(&mut rx).await["type"], "disconnected");
}

#[tokio::test]
async fn a_newer_wait_ends_the_older_one_and_installs_once() {
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    let older = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(1, None));
    let newer = wait_to_install(&hive);
    // The older one ends with the agent still at work.
    tokio::time::timeout(WAIT, older).await.unwrap().unwrap();
    assert_eq!(next(&mut rx).await, waiting(1, None));
    hive.link().follow(&agent("a", "idle"));
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, newer).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
    assert!(installed.try_recv().is_err());
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn update_now_ends_a_wait_and_installs_once() {
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(1, None));
    // A change that leaves as many agents mid-turn says nothing; another one more does.
    hive.link().follow(&agent("b", "idle"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(rx.try_recv().is_err());
    hive.link().follow(&agent("b", "working"));
    assert_eq!(next(&mut rx).await, waiting(2, None));
    hive.install_update(false).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
    assert!(installed.try_recv().is_err());
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn a_wait_ends_with_the_update_and_goes_on_without_the_service() {
    // Hive uninstalled: no update, no wait.
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(1, None));
    hive.link()
        .follow(&json!({"type": "uninstalled", "failed": []}));
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    // The slot no longer says it waits.
    assert_eq!(next(&mut rx).await, json!({"type": "update_cleared"}));
    assert!(installed.try_recv().is_err());
    assert!(restarted.try_recv().is_err());
    // Without a slot shown nothing is said.
    hive.link()
        .follow(&json!({"type": "uninstalled", "failed": []}));
    assert!(rx.try_recv().is_err());
    // The service gone, its agents end with it: nothing holds the update.
    let (hive, mut rx, installed, restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    let wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(1, None));
    dropped(&mut hive.link());
    counts_down(&mut rx).await;
    tokio::time::timeout(WAIT, wait).await.unwrap().unwrap();
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(restarted.try_recv(), Ok(()));
}

#[tokio::test]
async fn a_wait_without_an_update_fails_and_a_page_looking_during_one_sees_it() {
    let (hive, mut rx) = hive_with_ui();
    hive.install_update(true).await;
    let failed = json!({"type": "update_failed", "error": "no update to install"});
    assert_eq!(next(&mut rx).await, failed);
    // During a wait a check fetches nothing and shows the wait again.
    let server = ReleaseServer::new("100.0.0");
    let app = updater_app(&server.url, hive_with_ui().0);
    let (hive, mut rx, _installed, _restarted) = offering(Duration::from_millis(5)).await;
    hive.link().follow(&agent("a", "working"));
    let _wait = wait_to_install(&hive);
    assert_eq!(next(&mut rx).await, waiting(1, None));
    for manual in [false, true] {
        page_checks(&hive, &app, manual).await;
        assert_eq!(next(&mut rx).await, waiting(1, None));
    }
    assert_eq!(server.manifests(), 0);
}

#[tokio::test]
async fn an_update_installed_behind_another_app_relaunches_it_in_the_background() {
    let file = scratch("relaunch").join("args");
    let (hive, mut rx, installed) = hive_installing(Ok(()));
    let (tx, restarted) = std::sync::mpsc::channel();
    let (end, exited) = std::sync::mpsc::channel();
    let mut hive = hive
        .with_restart(move || tx.send(()).unwrap())
        .with_exit(move || end.send(()).unwrap())
        .with_front(|| false)
        .with_app_bundle(Some("/A/Hive.app".into()));
    let script = r#"printf '%s\n' "$@" > "$0""#;
    let args = ["-c", script, file.to_str().unwrap()].map(OsString::from);
    hive.relaunch = ("sh".into(), args.into());
    let app = updater_app(&release_server("99.0.0"), hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    next(&mut rx).await;
    assert!(!hive.relaunching());
    hive.install_update(false).await;
    assert_eq!(installed.try_recv(), Ok(b"setup".to_vec()));
    assert_eq!(exited.try_recv(), Ok(()));
    assert!(restarted.try_recv().is_err());
    assert!(hive.relaunching());
    assert_eq!(hive.relaunch(), None);
    let ran = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        ran,
        format!("/A/Hive.app\n--args\n{}\n", update::BACKGROUND)
    );
}

#[tokio::test]
async fn an_update_restarts_in_front_when_hive_is_or_cannot_relaunch_itself() {
    let bundle = || Some("/A/Hive.app".to_owned());
    // In front; behind with no bundle; behind with no way to end the app.
    for (front, bundle, exits) in [
        (true, bundle(), true),
        (false, None, true),
        (false, bundle(), false),
    ] {
        let (tx, restarted) = std::sync::mpsc::channel();
        let (end, exited) = std::sync::mpsc::channel();
        let hive = hive()
            .with_restart(move || tx.send(()).unwrap())
            .with_front(move || front)
            .with_app_bundle(bundle);
        let hive = if exits {
            hive.with_exit(move || end.send(()).unwrap())
        } else {
            hive
        };
        hive.installed(Ok(())).await;
        assert_eq!(restarted.try_recv(), Ok(()));
        assert!(exited.try_recv().is_err());
        assert!(!hive.relaunching());
    }
}

#[test]
fn a_relaunch_that_fails_says_why_and_one_without_a_bundle_runs_nothing() {
    let mut failing = hive().with_app_bundle(Some("/A/Hive.app".into()));
    let refused = ["-c", "echo refused >&2; exit 3"].map(OsString::from);
    failing.relaunch = ("sh".into(), refused.into());
    let note = failing.relaunch().unwrap();
    assert!(
        note.starts_with("hive-app: cannot relaunch the updated app ("),
        "{note}"
    );
    assert!(note.ends_with("): refused"), "{note}");
    failing.relaunch = ("/nonexistent/open".into(), Vec::new());
    let note = failing.relaunch().unwrap();
    assert!(
        note.starts_with("hive-app: cannot relaunch the updated app: "),
        "{note}"
    );
    let file = scratch("relaunch-bare").join("ran");
    let mut bare = hive();
    let args = ["-c", "touch \"$0\"", file.to_str().unwrap()].map(OsString::from);
    bare.relaunch = ("sh".into(), args.into());
    assert_eq!(bare.relaunch(), None);
    assert!(!file.exists());
}

#[test]
fn the_exit_of_an_update_behind_another_app_relaunches_it() {
    let dir = scratch("relaunch-exit");
    let exit = |relaunching: bool| {
        let file = dir.join(relaunching.to_string());
        let mut hive = hive().with_app_bundle(Some("/A/Hive.app".into()));
        let args = ["-c", "touch \"$0\"", file.to_str().unwrap()].map(OsString::from);
        hive.relaunch = ("sh".into(), args.into());
        hive.relaunching.store(relaunching, SeqCst);
        let app = mock_builder()
            .manage(hive)
            .build(mock_context(noop_assets()))
            .unwrap();
        on_run_event(app.handle(), RunEvent::Exit);
        file.exists()
    };
    assert!(!exit(false));
    assert!(exit(true));
}

#[test]
fn an_app_relaunched_in_the_background_is_told_by_its_arguments() {
    let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert!(update::background_launch(args(&[
        "hive-app",
        "--background"
    ])));
    assert!(update::background_launch(args(&[
        "hive-app",
        "-x",
        "--background"
    ])));
    assert!(!update::background_launch(args(&["hive-app"])));
    assert!(!update::background_launch(args(&["--background"])));
}

#[test]
fn a_notification_shows_as_the_installed_app_or_borrows_one_in_development() {
    assert_eq!(
        notifier(false, "com.lucas.hive", "Terminal"),
        "com.lucas.hive"
    );
    assert_eq!(notifier(true, "com.lucas.hive", "Terminal"), "Terminal");
}

#[test]
fn a_notification_click_names_its_agent_to_the_ui_with_or_without_the_window() {
    let (tx, shown) = std::sync::mpsc::channel::<(String, String, Click)>();
    let (channel, mut rx) = ui();
    let hive = hive().with_notify(move |title, body, click| {
        tx.send((title.into(), body.into(), click)).unwrap();
        Ok(())
    });
    hive.link().ui = Some(channel);
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![show_notification])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    // Control characters go: a Windows toast's XML refuses them.
    let title = "fix\u{7} login finished\n";
    let args = json!({"title": title, "body": "shop ·\u{1b} main", "agent": "a1"});
    assert_eq!(invoke(&webview, "show_notification", args), Ok(Value::Null));
    let (title, body, click) = shown.try_recv().unwrap();
    assert_eq!(
        (title.as_str(), body.as_str()),
        ("fix login finished", "shop · main")
    );
    assert!(
        rx.try_recv().is_err(),
        "nothing goes to the UI before the click"
    );
    // A title past 256 characters and a body past 1024 are cut (26.19: a remote's text).
    let (long_title, long_body) = ("t".repeat(257), "b".repeat(1025));
    let args = json!({"title": long_title, "body": long_body, "agent": "a2"});
    assert_eq!(invoke(&webview, "show_notification", args), Ok(Value::Null));
    let (title, body, _) = shown.try_recv().unwrap();
    assert_eq!((title, body), ("t".repeat(256), "b".repeat(1024)));
    // The window comes up too; the mock runtime keeps no window state to check it with.
    click();
    let clicked = json!({"type": "notification_clicked", "agent": "a1"});
    assert_eq!(rx.try_recv().unwrap(), clicked);
    // With the window gone, a click still reaches the UI (a reload brings it back).
    webview.destroy().unwrap();
    click();
    assert_eq!(rx.try_recv().unwrap(), clicked);
}

#[test]
fn a_webview_crash_without_the_service_state_only_reloads() {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    web_content_terminated(webview.as_ref());
    assert!(app.try_state::<Hive>().is_none());
}

#[test]
fn a_notification_fails_without_a_notifier_or_when_the_os_refuses_it() {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let none = hive().show_notification(app.handle(), "t", "b", "a1".into());
    assert_eq!(none, Err("this app cannot show notifications".into()));
    let refused = hive().with_notify(|_, _, _| Err("toasts are off".into()));
    let shown = refused.show_notification(app.handle(), "t", "b", "a1".into());
    assert_eq!(shown, Err("toasts are off".into()));
}

/// The `(identifier, title, body)` of each notification posted.
type Posted = Arc<Mutex<Vec<[String; 3]>>>;

/// An [`identified_notifier`] whose posts go to the returned list, and a click that sends `i`.
fn identified() -> (Box<Notifier>, Box<Clicked>, Posted) {
    let posted = Arc::new(Mutex::new(Vec::new()));
    let list = Arc::clone(&posted);
    let (notify, clicked) = identified_notifier(move |id, title, body| {
        list.lock()
            .unwrap()
            .push([id.into(), title.into(), body.into()]);
        Ok(())
    });
    (notify, clicked, posted)
}

#[test]
fn a_click_on_a_notification_runs_its_own_click_once() {
    let (notify, clicked, posted) = identified();
    let (tx, clicks) = std::sync::mpsc::channel();
    let click = |i: usize| -> Click {
        let tx = tx.clone();
        Box::new(move || tx.send(i).unwrap())
    };
    assert_eq!(
        notify("fix login finished", "shop · main", click(1)),
        Ok(())
    );
    assert_eq!(notify("t", "b", click(2)), Ok(()));
    let posted = posted.lock().unwrap().clone();
    assert_eq!(posted[0][1..], ["fix login finished", "shop · main"]);
    let ids = [posted[0][0].clone(), posted[1][0].clone()];
    assert_ne!(ids[0], ids[1], "each has its own identifier");
    assert!(clicks.try_recv().is_err(), "nothing runs before a click");
    clicked(&ids[1]);
    assert_eq!(clicks.try_recv(), Ok(2));
    clicked(&ids[1]);
    clicked("someone else's");
    assert!(clicks.try_recv().is_err(), "once, and only its own");
    clicked(&ids[0]);
    assert_eq!(clicks.try_recv(), Ok(1));
}

#[test]
fn only_the_last_clicks_notifications_keep_their_click() {
    let (notify, clicked, posted) = identified();
    let (tx, clicks) = std::sync::mpsc::channel();
    for i in 0..=CLICKS {
        let tx = tx.clone();
        notify("t", "b", Box::new(move || tx.send(i).unwrap())).unwrap();
    }
    let ids: Vec<String> = posted
        .lock()
        .unwrap()
        .iter()
        .map(|p| p[0].clone())
        .collect();
    clicked(&ids[0]);
    assert!(clicks.try_recv().is_err(), "the oldest is dropped");
    clicked(&ids[1]);
    assert_eq!(clicks.try_recv(), Ok(1));
    clicked(&ids[CLICKS]);
    assert_eq!(clicks.try_recv(), Ok(CLICKS));
}

#[test]
fn a_click_on_another_runs_notification_finds_nothing() {
    let (first, _, first_posts) = identified();
    let (second, clicked, second_posts) = identified();
    let (tx, clicks) = std::sync::mpsc::channel();
    first("t", "b", Box::new(|| {})).unwrap();
    second("t", "b", Box::new(move || tx.send(()).unwrap())).unwrap();
    clicked(&first_posts.lock().unwrap()[0][0]);
    assert!(clicks.try_recv().is_err());
    clicked(&second_posts.lock().unwrap()[0][0]);
    assert_eq!(clicks.try_recv(), Ok(()));
}

/// What [`bundle_notifier`] did for `exe`, the delegate taking the clicks or not (`delegate`),
/// once one notification ("t", "b") was shown and the delegate (if set) clicked it.
#[derive(Debug, PartialEq)]
struct Chosen {
    /// The center's posts, as `[identifier, title, body]`.
    posted: Vec<[String; 3]>,
    /// The titles the plugin showed.
    shown: Vec<String>,
    /// How many times the delegate was given the clicks.
    delegates: usize,
    /// Whether the notification's click ran.
    clicked: bool,
    /// What it said.
    log: String,
}

fn notifier_for(exe: Option<&str>, delegate: bool) -> Chosen {
    let shown = Arc::new(Mutex::new(Vec::new()));
    let plugin_shown = Arc::clone(&shown);
    let plugin = move || -> Box<Notifier> {
        Box::new(move |title: &str, _: &str, _: Click| {
            plugin_shown.lock().unwrap().push(title.to_owned());
            Ok(())
        })
    };
    let posted = Posted::default();
    let list = Arc::clone(&posted);
    let post = move |id: &str, title: &str, body: &str| {
        let post = [id.into(), title.into(), body.into()];
        list.lock().unwrap().push(post);
        Ok(())
    };
    let receivers = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&receivers);
    let receive = move |clicked: Box<Clicked>| {
        kept.lock().unwrap().push(clicked);
        delegate
    };
    let mut log = Vec::new();
    let notify = bundle_notifier(exe.map(Path::new), plugin, post, receive, &mut log);
    let (tx, clicks) = std::sync::mpsc::channel();
    let click = Box::new(move || tx.send(()).unwrap());
    assert_eq!(notify("t", "b", click), Ok(()));
    let posted = posted.lock().unwrap().clone();
    for clicked in receivers.lock().unwrap().iter() {
        clicked(&posted[0][0]);
    }
    let delegates = receivers.lock().unwrap().len();
    let shown = shown.lock().unwrap().clone();
    let (clicked, log) = (clicks.try_recv().is_ok(), String::from_utf8(log).unwrap());
    Chosen {
        posted,
        shown,
        delegates,
        clicked,
        log,
    }
}

#[test]
fn only_an_app_run_from_its_bundle_notifies_through_the_center() {
    let bundled = Some("/Applications/Hive.app/Contents/MacOS/hive-app");
    let center = notifier_for(bundled, true);
    assert_eq!(center.posted.len(), 1);
    assert_eq!(center.posted[0][1..], ["t", "b"]);
    // Its delegate set once, and its click on the notification runs the notification's click.
    let want = Chosen {
        posted: center.posted.clone(),
        shown: vec![],
        delegates: 1,
        clicked: true,
        log: String::new(),
    };
    assert_eq!(center, want);
    // A delegate that could not be set leaves the center's notifications, and says so.
    let refused = notifier_for(bundled, false);
    assert_eq!(refused.posted.len(), 1);
    let log = "hive-app: notification clicks cannot reach Hive\n";
    assert_eq!((refused.delegates, refused.log.as_str()), (1, log));
    // A development build, or no path: the plugin's, never the center nor its delegate.
    for exe in [Some("/src/hive/target/debug/hive-app"), None] {
        let want = Chosen {
            posted: vec![],
            shown: vec!["t".into()],
            delegates: 0,
            clicked: false,
            log: String::new(),
        };
        assert_eq!(notifier_for(exe, true), want, "{exe:?}");
    }
}

#[test]
fn the_wsl_listing_is_wsl_exe_list_quiet() {
    let command = list_wsl();
    assert_eq!(command.get_program(), "wsl.exe");
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(args, ["-l", "-q"]);
}

#[test]
fn a_refused_notification_says_why() {
    let (notify, _) = identified_notifier(|_, _, _| Err("not allowed".into()));
    assert_eq!(notify("t", "b", Box::new(|| {})), Err("not allowed".into()));
}

#[test]
fn the_title_bar_double_click_follows_the_macos_setting() {
    assert_eq!(double_click_action(Some("Minimize\n")), "minimize");
    assert_eq!(double_click_action(Some("None")), "none");
    for zoom in [Some("Maximize"), Some("Fill"), Some("Other"), None] {
        assert_eq!(double_click_action(zoom), "zoom", "{zoom:?}");
    }
}

/// A `Hive` whose `defaults` is `sh -c`: it checks it is asked for the double-click setting,
/// then runs `script`.
fn reading(script: &str) -> Hive {
    let script = format!(r#"[ "$*" = "read -g AppleActionOnDoubleClick" ] || exit 9; {script}"#);
    sh("exit 0").with_defaults("sh", &["-c", &script, "defaults"])
}

#[test]
fn the_title_bar_command_reads_the_setting_on_each_click() {
    let dir = Temp::new("defaults");
    let setting = dir.0.join("setting");
    let app = mock_builder()
        .manage(reading(&format!("cat '{}'", setting.display())))
        .invoke_handler(tauri::generate_handler![title_bar_action])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let action = || invoke(&webview, "title_bar_action", json!({})).unwrap();
    // Never set: `defaults` fails.
    assert_eq!(action(), json!("zoom"));
    std::fs::write(&setting, "Minimize\n").unwrap();
    assert_eq!(action(), json!("minimize"));
    std::fs::write(&setting, "None\n").unwrap();
    assert_eq!(action(), json!("none"));
    // Whatever a failing `defaults` prints is no setting.
    let failing = reading("echo Minimize; exit 1");
    assert_eq!(failing.title_bar_action(), "zoom");
    // Asked anything else, the stand-in fails.
    assert_eq!(reading("echo Minimize").title_bar_action(), "minimize");
    let asked = sh("exit 0").with_defaults("sh", &["-c", "echo Minimize; [ $# = 0 ]", "x"]);
    assert_eq!(asked.title_bar_action(), "zoom");
    // No `defaults` at all (not macOS).
    let missing = sh("exit 0").with_defaults("/nonexistent/defaults", &[]);
    assert_eq!(missing.title_bar_action(), "zoom");
    // The real one by default, never run here.
    let (program, args) = sh("exit 0").defaults;
    assert_eq!((program, args), ("/usr/bin/defaults".into(), vec![]));
}

#[test]
fn quitting_asks_only_with_a_ui_the_setting_on_and_agents_at_risk() {
    assert_eq!(quit_decision(true, true, 1, 0, None), Quit::Ask);
    assert_eq!(quit_decision(true, true, 3, 0, None), Quit::Ask);
    assert_eq!(quit_decision(true, true, 0, 0, None), Quit::Now);
    assert_eq!(quit_decision(true, false, 2, 0, None), Quit::Now);
    assert_eq!(quit_decision(false, true, 2, 0, None), Quit::Now);
    // Asked again within ASK_AGAIN: it quits (a hung UI never keeps the app); later it asks.
    let ago = |secs| Some(Duration::from_millis(secs));
    assert_eq!(quit_decision(true, true, 1, 0, ago(0)), Quit::Now);
    assert_eq!(quit_decision(true, true, 1, 0, ago(4_999)), Quit::Now);
    assert_eq!(quit_decision(true, true, 1, 0, ago(5_000)), Quit::Ask);
}

#[test]
fn unsaved_edits_make_quitting_ask_whatever_the_setting() {
    // 33.18: the edits are lost by quitting, with or without agents, the setting on or off.
    assert_eq!(quit_decision(true, true, 0, 1, None), Quit::Ask);
    assert_eq!(quit_decision(true, false, 0, 2, None), Quit::Ask);
    assert_eq!(quit_decision(true, false, 1, 1, None), Quit::Ask);
    // No UI to ask, or asked a moment ago: it quits.
    assert_eq!(quit_decision(false, false, 0, 1, None), Quit::Now);
    let ago = |secs| Some(Duration::from_millis(secs));
    assert_eq!(quit_decision(true, false, 0, 1, ago(10)), Quit::Now);
    // The page's count is what the link follows; the app asks while it is not zero.
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let hive = Hive::new("/nonexistent/hive-test".into(), vec![]);
    let (channel, mut rx) = ui();
    hive.link().ui = Some(channel);
    hive.link().confirm_close = Some(false);
    hive.unsaved_edits(2);
    assert!(!hive.should_quit(app.handle()));
    assert_eq!(rx.try_recv().unwrap(), json!({"type": "quit_requested"}));
    hive.link().asked = None;
    hive.unsaved_edits(0);
    assert!(hive.should_quit(app.handle()));
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_remote_s_agents_at_risk_make_quitting_ask_too() {
    // 26.18 (Q2): they would keep running, but the UI asks whether they should.
    let link = Link {
        ui: Some(ui().0),
        ..Link::default()
    };
    assert_eq!(link.quit(Instant::now(), 0), Quit::Now);
    assert_eq!(link.quit(Instant::now(), 2), Quit::Ask);
    // An app linking to hosts, none with an agent at risk: it quits.
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let hive = Hive::new("/nonexistent/hive-test".into(), vec![])
        .with_remote("/nonexistent/ssh".into(), "/nonexistent".into());
    hive.link().ui = Some(ui().0);
    assert!(hive.should_quit(app.handle()));
}

#[test]
fn agents_at_risk_are_the_close_dialogs() {
    use AgentState::*;
    let risky = [
        Working,
        WithSubagents,
        WaitingYou,
        WaitingAnswer,
        WaitingPlan,
        WaitingPermission,
    ];
    for state in risky {
        assert!(at_risk(state), "{state:?}");
    }
    for state in [Ended, Idle, Error] {
        assert!(!at_risk(state), "{state:?}");
    }
}

#[test]
fn the_window_comes_up_when_there_is_one() {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(!bring_up(app.handle()));
    assert!(!reopen(app.handle(), false));
    let _window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    assert!(bring_up(app.handle()));
    // A Dock click brings it back only when no window shows.
    assert!(reopen(app.handle(), false));
    assert!(!reopen(app.handle(), true));
}

#[test]
fn a_wake_reaches_the_app_s_hive_if_any() {
    // No `Hive` yet, or one that links to no host: nothing to wake.
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(!woke(app.handle()));
    let app = mock_builder()
        .manage(hive())
        .build(mock_context(noop_assets()))
        .unwrap();
    assert!(!woke(app.handle()));
    let app = mock_builder()
        .manage(hive().with_remote("/nonexistent/ssh".into(), "/nonexistent".into()))
        .build(mock_context(noop_assets()))
        .unwrap();
    assert!(woke(app.handle()));
}

/// Sends `message` from the service on `channel` and waits for the UI to get it.
async fn relay(
    service: &mut Service,
    rx: &mut mpsc::UnboundedReceiver<Value>,
    channel: u32,
    message: Value,
) {
    let frame = Frame {
        kind: FrameType::Control,
        channel,
        payload: message.to_string().into_bytes().into(),
    };
    service.writer.send(frame).await.unwrap();
    assert_eq!(next(rx).await["type"], message["type"]);
}

#[tokio::test]
async fn quitting_asks_the_ui_while_agents_would_end_with_the_app() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (hive, mut service, mut rx) = welcomed().await;
    let exits = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&exits);
    let hive = hive.with_exit(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let exited = || exits.load(Ordering::SeqCst);
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let app = app.handle();
    let term = Term::new(5, Some(output().0), "/w".into());
    hive.link().terminals.insert(5, term);
    // Each question long after the last (`ASK_AGAIN` is tested on its own).
    let quits = |hive: &Hive| {
        hive.link().asked = None;
        hive.should_quit(app)
    };
    let state = |id: &str, state: &str| json!({"type": "agent_state", "id": id, "state": state});
    let confirm =
        |on: bool| json!({"type": "settings", "settings": {"agents": {"confirm_close": on}}});

    // Nothing at risk: it quits.
    assert!(quits(&hive));
    hive.link().asked = None;
    hive.request_quit(app);
    assert_eq!(exited(), 1);
    relay(&mut service, &mut rx, 5, state("a1", "idle")).await;
    assert!(quits(&hive));

    // A working agent: the UI asks, nothing quits.
    relay(&mut service, &mut rx, 5, state("a1", "working")).await;
    hive.link().asked = None;
    hive.request_quit(app);
    assert_eq!(exited(), 1);
    assert_eq!(next(&mut rx).await, json!({"type": "quit_requested"}));
    assert!(!quits(&hive));
    assert_eq!(next(&mut rx).await, json!({"type": "quit_requested"}));

    // The setting off quits; on again asks.
    relay(&mut service, &mut rx, 0, confirm(false)).await;
    assert!(quits(&hive));
    relay(&mut service, &mut rx, 0, confirm(true)).await;
    assert!(!quits(&hive));
    assert_eq!(next(&mut rx).await["type"], "quit_requested");

    // Its state leaves the risky ones, or it goes.
    relay(&mut service, &mut rx, 5, state("a1", "error")).await;
    assert!(quits(&hive));
    relay(&mut service, &mut rx, 5, state("a1", "waiting_you")).await;
    relay(
        &mut service,
        &mut rx,
        5,
        state("a2", "from a newer service"),
    )
    .await;
    assert!(!quits(&hive));
    assert_eq!(next(&mut rx).await["type"], "quit_requested");
    let removed = json!({"type": "agent_removed", "id": "a1"});
    relay(&mut service, &mut rx, 5, removed).await;
    assert!(quits(&hive));

    // Agents end with the connection.
    relay(&mut service, &mut rx, 5, state("a3", "waiting_permission")).await;
    assert!(!quits(&hive));
    assert_eq!(next(&mut rx).await["type"], "quit_requested");
    drop(service);
    while next(&mut rx).await["type"] != "disconnected" {}
    assert!(quits(&hive));
    hive.link().asked = None;
    hive.request_quit(app);
    assert_eq!(exited(), 2);
}

#[test]
fn without_a_ui_quitting_never_asks() {
    let hive = hive();
    hive.link().at_risk.insert("a1".into());
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(hive.should_quit(app.handle()));
    // Nothing to end the app with: nothing happens.
    hive.request_quit(app.handle());
}

/// A connected `Hive` with an agent at risk, its app, and a UI asked a moment ago (`asked`).
fn asking(
    asked: Option<Duration>,
) -> (
    Hive,
    tauri::App<tauri::test::MockRuntime>,
    mpsc::UnboundedReceiver<Value>,
) {
    let (hive, rx) = hive_with_ui();
    {
        let mut link = hive.link();
        link.at_risk.insert("a1".into());
        link.asked = asked.map(|ago| Instant::now().checked_sub(ago).unwrap());
    }
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    (hive, app, rx)
}

#[test]
fn a_second_quit_soon_after_asking_quits() {
    let (hive, app, mut rx) = asking(None);
    assert!(!hive.should_quit(app.handle()));
    assert_eq!(rx.try_recv().unwrap()["type"], "quit_requested");
    // ⌘Q again with the dialog up (or a hung UI): it quits.
    assert!(hive.should_quit(app.handle()));
    assert!(rx.try_recv().is_err());
    // Long after the last question it asks again.
    let (hive, app, mut rx) = asking(Some(Duration::from_secs(6)));
    assert!(!hive.should_quit(app.handle()));
    assert_eq!(rx.try_recv().unwrap()["type"], "quit_requested");
}

#[test]
fn a_ui_that_cannot_get_the_question_lets_the_app_quit() {
    let (hive, app, _rx) = asking(None);
    hive.link().ui = Some(Channel::new(|_| Err(tauri::Error::FailedToReceiveMessage)));
    assert!(hive.should_quit(app.handle()));
    // The stale UI is forgotten.
    assert!(hive.link().ui.is_none());
    assert!(hive.link().asked.is_none());
}

#[test]
fn the_app_asks_its_hive_and_quits_without_one() {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(should_quit(app.handle()));
    let (hive, _, mut rx) = asking(None);
    let app = mock_builder()
        .manage(hive)
        .build(mock_context(noop_assets()))
        .unwrap();
    assert!(!should_quit(app.handle()));
    assert_eq!(rx.try_recv().unwrap()["type"], "quit_requested");
}

#[test]
fn a_development_build_runs_under_its_own_identifier() {
    assert_eq!(
        instance_identifier(false, "com.lucas.hive"),
        "com.lucas.hive"
    );
    assert_eq!(
        instance_identifier(true, "com.lucas.hive"),
        "com.lucas.hive.dev"
    );
}

#[test]
fn the_window_keeps_its_size_position_maximised_and_full_screen_only() {
    let kept = StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED;
    assert_eq!(WINDOW_STATE.bits(), (kept | StateFlags::FULLSCREEN).bits());
    assert!(!WINDOW_STATE.intersects(StateFlags::VISIBLE | StateFlags::DECORATIONS));
}

#[test]
fn a_second_launch_brings_the_window_up_when_there_is_one() {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(!bring_up(app.handle()), "no window yet");
    tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    // The mock runtime keeps no window state: unminimised, shown and focused cannot be checked.
    assert!(bring_up(app.handle()));
}

/// A folder of its own for `name` under the system's temporary folder, empty. Whatever an
/// earlier process with the same id left there goes first, a file too: a test may turn its
/// folder into one (a cache folder that cannot hold the update), and nextest runs each test in
/// a process of its own, whose ids come round again.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hive-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn only_an_app_bundle_can_ask_the_notification_center() {
    let bundled = [
        "/Applications/Hive.app/Contents/MacOS/hive-app",
        "/x/a b.app/Contents/MacOS/h",
    ];
    for exe in bundled {
        assert!(in_app_bundle(Path::new(exe)), "{exe}");
    }
    let other = [
        "/src/hive/target/debug/hive-app",
        "/Applications/Hive/Contents/MacOS/hive-app",
        "/Applications/Hive.app/Contents/Other/hive-app",
        "/Applications/Hive.app/Other/MacOS/hive-app",
        "Contents/MacOS/hive-app",
        "MacOS/hive-app",
        "hive-app",
        "",
    ];
    for exe in other {
        assert!(!in_app_bundle(Path::new(exe)), "{exe}");
    }
}

#[test]
fn the_notification_permission_goes_to_the_ui() {
    let (channel, mut rx) = ui();
    let hive = hive().with_permission(|| Permission::Denied);
    hive.link().ui = Some(channel);
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![check_notifications])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let checking = invoke(&webview, "check_notifications", json!({}));
    assert_eq!(checking, Ok(Value::Null));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let answer = json!({"type": "notification_permission", "permission": "denied"});
    assert_eq!(runtime.block_on(next(&mut rx)), answer);
    // An app that cannot ask says so.
    let (channel, mut rx) = ui();
    let unknown = self::hive();
    unknown.link().ui = Some(channel);
    unknown.check_notifications();
    let answer = json!({"type": "notification_permission", "permission": "unknown"});
    assert_eq!(runtime.block_on(next(&mut rx)), answer);
    let all = [Permission::Granted, Permission::Denied, Permission::Unknown];
    assert_eq!(all.map(Permission::name), ["granted", "denied", "unknown"]);
}

#[test]
fn the_notification_settings_open_at_their_pane() {
    let (tx, opened) = std::sync::mpsc::channel::<String>();
    let hive = hive().with_url(move |url: &str| {
        tx.send(url.into()).unwrap();
        Ok(())
    });
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![open_notification_settings])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let opening = invoke(&webview, "open_notification_settings", json!({}));
    assert_eq!(opening, Ok(Value::Null));
    let pane = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
    assert_eq!(opened.try_recv().unwrap(), pane);
    let none = self::hive().open_notification_settings();
    assert_eq!(none, Err("this app cannot open URLs".into()));
    let refused = self::hive().with_url(|_: &str| Err("no handler".into()));
    assert_eq!(
        refused.open_notification_settings(),
        Err("no handler".into())
    );
}

#[test]
fn the_terminal_permissions_go_to_the_ui() {
    let (channel, mut rx) = ui();
    let hive = hive().with_terminal_permissions(|| TerminalPermissions {
        screen_recording: Permission::Denied,
        accessibility: Permission::Granted,
    });
    hive.link().ui = Some(channel);
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![check_terminal_permissions])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let checking = invoke(&webview, "check_terminal_permissions", json!({}));
    assert_eq!(checking, Ok(Value::Null));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let answer = json!({
        "type": "terminal_permissions",
        "screen_recording": "denied",
        "accessibility": "granted",
    });
    assert_eq!(runtime.block_on(next(&mut rx)), answer);
    // An app that cannot read them (any other platform) says so, and the UI shows nothing.
    let (channel, mut rx) = ui();
    let unknown = self::hive();
    unknown.link().ui = Some(channel);
    unknown.check_terminal_permissions();
    let answer = json!({
        "type": "terminal_permissions",
        "screen_recording": "unknown",
        "accessibility": "unknown",
    });
    assert_eq!(runtime.block_on(next(&mut rx)), answer);
}

#[test]
fn the_privacy_settings_open_at_their_panes_and_nowhere_else() {
    let (tx, opened) = std::sync::mpsc::channel::<String>();
    let hive = hive().with_url(move |url: &str| {
        tx.send(url.into()).unwrap();
        Ok(())
    });
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![open_privacy_settings])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let open = |pane: &str| invoke(&webview, "open_privacy_settings", json!({ "pane": pane }));
    assert_eq!(open("screen_recording"), Ok(Value::Null));
    assert_eq!(
        opened.try_recv().unwrap(),
        "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    );
    assert_eq!(open("accessibility"), Ok(Value::Null));
    assert_eq!(
        opened.try_recv().unwrap(),
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
    );
    // Anything else never reaches the opener.
    assert_eq!(
        open("https://example.com"),
        Err(json!("no such privacy pane"))
    );
    assert!(opened.try_recv().is_err());
    let none = self::hive().open_privacy_settings("accessibility");
    assert_eq!(none, Err("this app cannot open URLs".into()));
    let refused = self::hive().with_url(|_: &str| Err("no handler".into()));
    assert_eq!(
        refused.open_privacy_settings("screen_recording"),
        Err("no handler".into())
    );
}

#[tokio::test]
async fn the_local_service_has_no_caps_and_its_file_gets_only_the_app_s_url() {
    let (_hive, mut service, mut rx) = welcomed().await;
    // More messages in a second than a remote may send (26.19): all reach the UI.
    let nonsense = Frame {
        kind: FrameType::Control,
        channel: 0,
        payload: br#"{"type":"nonsense"}"#.to_vec().into(),
    };
    for _ in 0..1500 {
        service.writer.send(nonsense.clone()).await.unwrap();
    }
    for _ in 0..1500 {
        assert_eq!(next(&mut rx).await["type"], "nonsense");
    }
    // A `media.url` the service wrote is dropped; the app gives one only with a token.
    let file = br#"{"type":"file","worktree":"/w","path":"a.png","media":{"mime":"image/png","url":"https://evil.example/"}}"#;
    let frame = Frame {
        kind: FrameType::Control,
        channel: 0,
        payload: file.to_vec().into(),
    };
    service.writer.send(frame).await.unwrap();
    let got = next(&mut rx).await;
    assert_eq!(got["media"], json!({"mime": "image/png"}));
}

#[test]
fn a_link_opens_only_as_an_https_url_or_from_markdown() {
    let (tx, opened) = std::sync::mpsc::channel::<String>();
    let hive = hive().with_url(move |url: &str| {
        tx.send(url.into()).unwrap();
        Ok(())
    });
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![open_url])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let open = |url: &str, markdown: bool| {
        invoke(
            &webview,
            "open_url",
            json!({"url": url, "markdown": markdown}),
        )
    };
    assert_eq!(open("https://github.com/o/r", false), Ok(Value::Null));
    assert_eq!(opened.try_recv().unwrap(), "https://github.com/o/r");
    assert_eq!(open("mailto:a@b.dev?body=x", true), Ok(Value::Null));
    assert_eq!(opened.try_recv().unwrap(), "mailto:a@b.dev");
    // Anything else never reaches the opener; a long one is cut in the error.
    let long = format!("javascript:{}", "a".repeat(300));
    let shown: String = long.chars().take(200).collect();
    let refused = json!(format!("Hive opens only https links: {shown}"));
    assert_eq!(open(&long, true), Err(refused));
    assert_eq!(
        open("http://a.dev", false),
        Err(json!("Hive opens only https links: http://a.dev"))
    );
    assert!(opened.try_recv().is_err());
    let none = self::hive().open_url("https://a.dev", false);
    assert_eq!(none, Err("this app cannot open URLs".into()));
}

#[test]
fn the_tone_is_the_web_audio_beep_as_a_wav_file() {
    let wav = tone_wav();
    let word = |at: usize| u32::from_le_bytes(wav[at..at + 4].try_into().unwrap());
    let half = |at: usize| u16::from_le_bytes(wav[at..at + 2].try_into().unwrap());
    let samples = 8820; // 0.2 s at 44.1 kHz
    assert_eq!(wav.len(), 44 + samples * 2);
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(word(4) as usize, wav.len() - 8);
    assert_eq!(&wav[8..16], b"WAVEfmt ");
    assert_eq!((word(16), half(20), half(22)), (16, 1, 1), "PCM, mono");
    assert_eq!((word(24), word(28)), (44_100, 88_200));
    assert_eq!((half(32), half(34)), (2, 16), "16-bit samples");
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(word(40) as usize, samples * 2);
    let sample = |i: usize| i16::from_le_bytes([wav[44 + 2 * i], wav[45 + 2 * i]]);
    let peak =
        |range: std::ops::Range<usize>| range.map(|i| sample(i).unsigned_abs()).max().unwrap();
    // 880 Hz at 0.15 of full scale, fading to 0.001 (Web Audio's exponential ramp).
    assert_eq!(sample(0), 0);
    let start = peak(0..100);
    assert!((4800..=4916).contains(&start), "{start}");
    let middle = peak(4360..4460); // 0.1 s in: about 0.0122
    assert!((380..=410).contains(&middle), "{middle}");
    let end = peak(samples - 100..samples);
    assert!((30..=40).contains(&end), "{end}");
}

#[test]
fn the_tone_is_written_once_and_played_at_the_volume() {
    let dir = scratch("tone").join("cache");
    let (tx, played) = std::sync::mpsc::channel::<(PathBuf, f32)>();
    let hive = hive().with_tone(dir.clone(), move |file: &Path, volume: f32| {
        tx.send((file.to_owned(), volume)).unwrap();
        Ok(())
    });
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![play_tone])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let playing = invoke(&webview, "play_tone", json!({"volume": 50}));
    assert_eq!(playing, Ok(Value::Null));
    let file = dir.join("alert-tone.wav");
    assert_eq!(played.try_recv().unwrap(), (file.clone(), 0.5));
    assert_eq!(std::fs::read(&file).unwrap(), tone_wav());
    assert!(!dir.join("alert-tone.wav.tmp").exists());
    // Written once a run: the next tone plays the same file.
    std::fs::remove_file(&file).unwrap();
    let hive = app.state::<Hive>();
    assert_eq!(hive.play_tone(255), Ok(()));
    assert_eq!(
        played.try_recv().unwrap(),
        (file.clone(), 1.0),
        "at most 100"
    );
    assert!(!file.exists());
    // 0 plays nothing.
    assert_eq!(hive.play_tone(0), Ok(()));
    assert!(played.try_recv().is_err());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_tone_fails_without_a_player_or_a_folder() {
    assert_eq!(hive().play_tone(50), Err("this app plays no tone".into()));
    let root = scratch("tone-fails");
    let file = root.join("file");
    std::fs::write(&file, "").unwrap();
    let blocked = hive().with_tone(file.join("cache"), |_: &Path, _: f32| Ok(()));
    let failed = blocked.play_tone(50).unwrap_err();
    assert!(failed.starts_with("cannot write the tone: "), "{failed}");
    let refused = hive().with_tone(root.clone(), |_: &Path, _: f32| Err("no audio".into()));
    assert_eq!(refused.play_tone(50), Err("no audio".into()));
    let _ = std::fs::remove_dir_all(root);
}

// A shell script stands in for `afplay` (macOS; the Linux CI runs it too).
#[cfg(unix)]
#[test]
fn afplay_gets_the_volume_and_the_file_as_separate_arguments() {
    let root = scratch("afplay");
    let program = root.join("afplay");
    let args = root.join("args");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{0}.tmp'\nmv '{0}.tmp' '{0}'\n",
        args.display()
    );
    crate::program::write_program(&program, script);
    let play = afplay(program.clone());
    let file = root.join("a tone; echo x.wav");
    assert_eq!(play(&file, 0.25), Ok(()));
    let deadline = std::time::Instant::now() + WAIT;
    while !args.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let written = std::fs::read_to_string(&args).unwrap();
    assert_eq!(written, format!("-v\n0.25\n{}\n", file.display()));
    let missing = afplay(root.join("missing"))(&file, 1.0).unwrap_err();
    assert!(missing.starts_with("cannot play the tone: "), "{missing}");
    let _ = std::fs::remove_dir_all(root);
}

// A shell script stands in for macOS's `open` (the Linux CI runs it too): it logs each call's
// arguments, one a line, and exits with the status `exits` gives that call (`-t` or not).
#[cfg(unix)]
#[test]
fn a_file_no_app_opens_opens_in_the_text_editor_or_says_so() {
    let root = scratch("open");
    let calls = root.join("calls");
    let fake = |name: &str, plain: u8, text: u8| {
        let program = root.join(name);
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" '' >> '{}'\n[ \"$1\" = -t ] && exit {text}\nexit {plain}\n",
            calls.display()
        );
        crate::program::write_program(&program, script);
        mac_open(program)
    };
    let file = root.join("a log; echo x.jsonl");
    let path = file.to_str().unwrap();
    let take = || {
        let logged = std::fs::read_to_string(&calls).unwrap_or_default();
        let _ = std::fs::remove_file(&calls);
        logged
    };
    let plain = format!("--\n{path}\n\n");
    let text = format!("-t\n--\n{path}\n\n");

    // A default app: opened once, never retried.
    assert_eq!(fake("opens", 0, 1)(path), Ok(()));
    assert_eq!(take(), plain);
    // No app claims the type: the text editor opens it.
    assert_eq!(fake("text", 1, 0)(path), Ok(()));
    assert_eq!(take(), format!("{plain}{text}"));
    // Neither: the file's name, not `open`'s exit status.
    let none = fake("none", 1, 1)(path);
    assert_eq!(none, Err("No app opens a log; echo x.jsonl".into()));
    assert_eq!(take(), format!("{plain}{text}"));
    // A path with no file name is named whole.
    assert_eq!(fake("root", 1, 1)("/"), Err("No app opens /".into()));
    let _ = take();

    let missing = mac_open(root.join("missing"))(path).unwrap_err();
    assert!(
        missing.starts_with("cannot open a log; echo x.jsonl: "),
        "{missing}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_check_from_the_menu_answers_a_failed_download() {
    let (hive, mut rx) = hive_with_ui();
    let (endpoint, _downloads) = counted_release_server("99.0.0");
    let app = updater_app(&endpoint, hive);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let manual = json!({"manual": true});
    assert_eq!(invoke(&webview, "check_update", manual), Ok(Value::Null));
    // Its signature fails the check: the slot that showed the download empties, and the menu
    // hears why.
    assert_eq!(next(&mut rx).await["type"], "update_downloading");
    assert_eq!(next(&mut rx).await["type"], "update_downloading");
    assert_eq!(next(&mut rx).await, json!({"type": "update_cleared"}));
    let failed = next(&mut rx).await;
    assert_eq!(failed["type"], "update_checked");
    assert!(failed["error"].as_str().is_some_and(|e| !e.is_empty()));
}

#[tokio::test]
async fn a_check_from_the_menu_offers_a_downloaded_update_again() {
    use std::sync::atomic::Ordering;
    use tauri_plugin_updater::UpdaterExt;
    let (hive, mut rx, _installed) = hive_installing(Ok(()));
    let (endpoint, downloads) = counted_release_server("99.0.0");
    let app = updater_app(&endpoint, hive_with_ui().0);
    hive.downloaded(newer_update(&app).await, Ok(b"setup".to_vec()), false)
        .await;
    let ready = json!({"type": "update_ready", "version": "99.0.0"});
    assert_eq!(next(&mut rx).await, ready);
    page_checks(&hive, &app, true).await;
    assert_eq!(next(&mut rx).await, ready);
    assert_eq!(downloads.load(Ordering::SeqCst), 0);
    // The page's check at start shows it again, and finds the same release: it is not
    // fetched again (33.17).
    page_checks(&hive, &app, false).await;
    assert_eq!(next(&mut rx).await, ready);
    assert_eq!(downloads.load(Ordering::SeqCst), 0);
    // The timer's check finds it too, and says nothing: the slot shows it already.
    hive.check_update(app.updater(), false).await;
    assert_eq!(downloads.load(Ordering::SeqCst), 0);
    assert!(rx.try_recv().is_err());
    assert_eq!(hive.install_pending(), Some(Ok(())));
}

#[test]
fn the_menu_bar_has_hives_menus_and_the_native_editing_items() {
    use menu::{Item, Native::*, Role, MENUS};
    let titles: Vec<_> = MENUS.iter().map(|menu| menu.title).collect();
    assert_eq!(titles, ["Hive", "Edit", "View", "Window", "Help"]);
    let roles: Vec<_> = MENUS.iter().map(|menu| menu.role).collect();
    use Role::{Help, Plain, Window};
    assert_eq!(roles, [Plain, Plain, Plain, Window, Help]);
    let natives = |menu: usize| -> Vec<_> {
        let items = MENUS[menu].items.iter();
        items
            .filter_map(|item| match item {
                Item::Native(native) => Some(*native),
                _ => None,
            })
            .collect()
    };
    assert_eq!(natives(0), [About, Services, Hide, HideOthers, ShowAll]);
    // WKWebView's ⌘C/⌘V in text fields, the editor and the terminal need these (17.8).
    assert_eq!(natives(1), [Undo, Redo, Cut, Copy, Paste, SelectAll]);
    assert_eq!(natives(2), [Fullscreen]);
    assert_eq!(natives(3), [Minimize, Zoom]);
    assert_eq!(natives(4), []);
    let own = |menu: usize| -> Vec<_> {
        let items = MENUS[menu].items.iter();
        items
            .filter_map(|item| match item {
                Item::Own { id, text, keys } => Some((*id, *text, *keys)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        own(0),
        [
            ("settings", "Settings…", Some("CmdOrCtrl+,")),
            ("check-updates", "Check for Updates…", None),
            ("uninstall", "Uninstall Hive…", None),
            ("quit", "Quit Hive", Some("CmdOrCtrl+Q")),
        ]
    );
    assert_eq!(own(1), []);
    assert_eq!(
        own(2),
        [
            ("toggle-sidebar", "Toggle Sidebar", None),
            (
                "toggle-panel",
                "Toggle Side Panel View",
                Some("CmdOrCtrl+Shift+B")
            ),
        ]
    );
    assert_eq!(own(3), [("close-tab", "Close Tab", Some("CmdOrCtrl+W"))]);
    assert_eq!(
        own(4),
        [
            ("help", "Hive Help", None),
            ("report-issue", "Report an Issue…", None),
        ]
    );
    // About first, Quit last, in the app's menu.
    assert_eq!(MENUS[0].items.first(), Some(&Item::Native(About)));
    assert!(matches!(
        MENUS[0].items.last(),
        Some(Item::Own { id: "quit", .. })
    ));
}

/// A menu bar that records each call, and fails the call numbered `fail` (from 0).
#[derive(Default)]
struct RecordedMenu {
    calls: Vec<String>,
    fail: Option<usize>,
}

impl RecordedMenu {
    fn call(&mut self, call: impl Into<String>) -> Result<(), String> {
        let call = call.into();
        let failed = self.fail == Some(self.calls.len());
        self.calls.push(call.clone());
        match failed {
            true => Err(format!("refused {call}")),
            false => Ok(()),
        }
    }
}

impl menu::MenuBuilder for RecordedMenu {
    fn item(
        &mut self,
        id: &'static str,
        text: &'static str,
        keys: Option<&'static str>,
    ) -> Result<(), String> {
        self.call(format!("item {id} {text} {}", keys.unwrap_or("-")))
    }
    fn separator(&mut self) -> Result<(), String> {
        self.call("---")
    }
    fn about(&mut self) -> Result<(), String> {
        self.call("about")
    }
    fn services(&mut self) -> Result<(), String> {
        self.call("services")
    }
    fn hide(&mut self) -> Result<(), String> {
        self.call("hide")
    }
    fn hide_others(&mut self) -> Result<(), String> {
        self.call("hide_others")
    }
    fn show_all(&mut self) -> Result<(), String> {
        self.call("show_all")
    }
    fn undo(&mut self) -> Result<(), String> {
        self.call("undo")
    }
    fn redo(&mut self) -> Result<(), String> {
        self.call("redo")
    }
    fn cut(&mut self) -> Result<(), String> {
        self.call("cut")
    }
    fn copy(&mut self) -> Result<(), String> {
        self.call("copy")
    }
    fn paste(&mut self) -> Result<(), String> {
        self.call("paste")
    }
    fn select_all(&mut self) -> Result<(), String> {
        self.call("select_all")
    }
    fn fullscreen(&mut self) -> Result<(), String> {
        self.call("fullscreen")
    }
    fn minimize(&mut self) -> Result<(), String> {
        self.call("minimize")
    }
    fn maximize(&mut self) -> Result<(), String> {
        self.call("maximize")
    }
    fn submenu(&mut self, title: &'static str) -> Result<(), String> {
        self.call(format!("submenu {title}"))
    }
    fn window_menu(&mut self) -> Result<(), String> {
        self.call("window menu")
    }
    fn help_menu(&mut self) -> Result<(), String> {
        self.call("help menu")
    }
    fn append(&mut self) -> Result<(), String> {
        self.call("append")
    }
}

#[test]
fn the_menu_bar_is_built_item_for_item_with_appkits_items_and_roles() {
    let mut bar = RecordedMenu::default();
    assert_eq!(menu::build(&mut bar), Ok(()));
    let want = [
        "about",
        "---",
        "item settings Settings… CmdOrCtrl+,",
        "item check-updates Check for Updates… -",
        "item uninstall Uninstall Hive… -",
        "---",
        "services",
        "---",
        "hide",
        "hide_others",
        "show_all",
        "---",
        "item quit Quit Hive CmdOrCtrl+Q",
        "submenu Hive",
        "append",
        "undo",
        "redo",
        "---",
        "cut",
        "copy",
        "paste",
        "select_all",
        "submenu Edit",
        "append",
        "item toggle-sidebar Toggle Sidebar -",
        "item toggle-panel Toggle Side Panel View CmdOrCtrl+Shift+B",
        "---",
        "fullscreen",
        "submenu View",
        "append",
        "minimize",
        "maximize",
        "---",
        "item close-tab Close Tab CmdOrCtrl+W",
        "submenu Window",
        "window menu",
        "append",
        "item help Hive Help -",
        "item report-issue Report an Issue… -",
        "submenu Help",
        "help menu",
        "append",
    ];
    assert_eq!(bar.calls, want);
}

#[test]
fn each_native_item_is_its_own_appkit_item() {
    use menu::{MenuBuilder, Native::*};
    let natives = [
        (About, "about"),
        (Services, "services"),
        (Hide, "hide"),
        (HideOthers, "hide_others"),
        (ShowAll, "show_all"),
        (Undo, "undo"),
        (Redo, "redo"),
        (Cut, "cut"),
        (Copy, "copy"),
        (Paste, "paste"),
        (SelectAll, "select_all"),
        (Fullscreen, "fullscreen"),
        (Minimize, "minimize"),
        (Zoom, "maximize"),
    ];
    for (native, item) in natives {
        let mut bar = RecordedMenu::default();
        assert_eq!(bar.native(native), Ok(()));
        assert_eq!(bar.calls, [item], "{native:?}");
        // Its failure is the item's.
        let mut bar = RecordedMenu {
            fail: Some(0),
            ..RecordedMenu::default()
        };
        assert_eq!(bar.native(native), Err(format!("refused {item}")));
    }
}

#[test]
fn a_menu_bar_call_that_fails_stops_the_build_there() {
    let calls = {
        let mut bar = RecordedMenu::default();
        menu::build(&mut bar).unwrap();
        bar.calls
    };
    for (at, call) in calls.iter().enumerate() {
        let mut bar = RecordedMenu {
            fail: Some(at),
            ..RecordedMenu::default()
        };
        assert_eq!(menu::build(&mut bar), Err(format!("refused {call}")));
        assert_eq!(bar.calls.len(), at + 1, "{call}: nothing after it");
    }
}

#[test]
fn only_hives_own_menu_items_have_an_action() {
    use menu::{action, Action};
    assert_eq!(action(menu::QUIT), Action::Quit);
    let ui = [
        "settings",
        "check-updates",
        "uninstall",
        "toggle-sidebar",
        "toggle-panel",
        "close-tab",
        "help",
        "report-issue",
    ];
    for id in ui {
        assert_eq!(action(id), Action::Ui(id), "{id}");
    }
    for id in ["", "about", "Settings…", "settings ", "1"] {
        assert_eq!(action(id), Action::None, "{id:?}");
    }
}

#[test]
fn a_menu_click_goes_to_the_ui_and_quit_quits() {
    let (hive, mut rx) = hive_with_ui();
    let (tx, exits) = std::sync::mpsc::channel();
    let hive = hive.with_exit(move || tx.send(()).unwrap());
    let app = mock_builder()
        .manage(hive)
        .build(mock_context(noop_assets()))
        .unwrap();
    menu::on_menu(app.handle(), "settings");
    let item = |item: &str| json!({"type": "menu", "item": item});
    assert_eq!(rx.try_recv(), Ok(item("settings")));
    menu::on_menu(app.handle(), "close-tab");
    assert_eq!(rx.try_recv(), Ok(item("close-tab")));
    // A native item's event: nothing.
    menu::on_menu(app.handle(), "about");
    assert!(rx.try_recv().is_err());
    assert!(exits.try_recv().is_err());
    // Nothing at risk: Quit quits at once (17.7 asks the UI otherwise).
    menu::on_menu(app.handle(), "quit");
    assert_eq!(exits.try_recv(), Ok(()));
    assert!(rx.try_recv().is_err());
    // An app without its `Hive` does nothing.
    let bare = mock_builder().build(mock_context(noop_assets())).unwrap();
    menu::on_menu(bare.handle(), "quit");
    assert!(exits.try_recv().is_err());
}

#[test]
fn files_dropped_on_the_window_go_to_the_ui_as_typed_paths() {
    let (hive, mut rx) = hive_with_ui();
    let app = mock_builder()
        .manage(hive)
        .build(mock_context(noop_assets()))
        .unwrap();
    let paths = ["/Users/me/My Shots/a.png".to_owned(), "/tmp/b".to_owned()];
    assert!(files_dropped(app.handle(), &paths, 120.5, 64.0));
    assert_eq!(
        rx.try_recv(),
        Ok(json!({
            "type": "files_dropped",
            "text": r"/Users/me/My\ Shots/a.png /tmp/b ",
            "x": 120.5,
            "y": 64.0,
        }))
    );
    // Nothing dropped: nothing sent.
    assert!(!files_dropped(app.handle(), &[], 1.0, 1.0));
    assert!(rx.try_recv().is_err());
    // Only paths that may not be typed (a control character, not absolute): nothing sent.
    let hostile = [
        "/tmp/a\x1b[201~\x15touch x\n".to_owned(),
        "a.png".to_owned(),
    ];
    assert!(!files_dropped(app.handle(), &hostile, 1.0, 1.0));
    assert!(rx.try_recv().is_err());
    // No UI to send it to.
    app.state::<Hive>().link().ui = None;
    assert!(!files_dropped(app.handle(), &paths, 1.0, 1.0));
    // An app without its `Hive` sends nothing.
    let bare = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(!files_dropped(bare.handle(), &paths, 1.0, 1.0));
}

/// A clipboard holding `paths` (18.3).
struct Copied(Vec<String>);

impl Clipboard for Copied {
    fn file_paths(&self) -> Vec<String> {
        self.0.clone()
    }
}

#[test]
fn pasting_copied_files_types_their_quoted_paths() {
    let copied = |paths: &[&str]| {
        let paths = paths.iter().map(|path| path.to_string()).collect();
        hive().with_clipboard(Copied(paths))
    };
    let app = mock_builder()
        .manage(copied(&["/Users/me/My Shots/a (1).png", "/tmp/b"]))
        .invoke_handler(tauri::generate_handler![pasted_files])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    assert_eq!(
        invoke(&webview, "pasted_files", json!({})),
        Ok(json!(r"/Users/me/My\ Shots/a\ \(1\).png /tmp/b "))
    );
    // No files (text, an image): nothing, and the UI pastes the text.
    assert_eq!(copied(&[]).pasted_files(), "");
    // A path with a control character is left out: an escape could end a bracketed paste.
    let tricky = copied(&["/tmp/a\x1b[201~b", "/tmp/c\nd", "/tmp/ok", "/tmp/\u{85}"]);
    assert_eq!(tricky.pasted_files(), "/tmp/ok ");
    // An app that cannot read the clipboard (not macOS) pastes no files.
    assert_eq!(hive().pasted_files(), "");
}

/// The service's side of one `read_file` (24.2): answers `range` (size, type, version) or
/// `error`, then the data frame with `bytes`, if any. Returns the request's
/// `(token, path, offset)`.
async fn answer_read(
    service: &mut Service,
    range: Option<(u64, &str, &str)>,
    error: Option<&str>,
    bytes: Option<Vec<u8>>,
) -> (String, String, u64) {
    let (
        0,
        Control::ReadFile {
            id,
            token,
            path,
            offset,
            len,
        },
    ) = service.control().await
    else {
        panic!("expected read_file");
    };
    assert_eq!(len, READ_LIMIT);
    let (size, mime, version) = range.unwrap_or_default();
    let reply = Control::FileRange {
        id,
        size,
        mime: mime.into(),
        version: version.into(),
        error: error.map(Into::into),
    };
    service.send(0, reply).await;
    if let Some(bytes) = bytes {
        service.writer.send(Frame::data(id, bytes)).await.unwrap();
    }
    (token, path, offset)
}

/// `serve_file(path)` while the service does `service`: its status, body and type.
async fn served(
    hive: &Hive,
    path: &str,
    service: impl Future<Output = ()>,
) -> (u16, Vec<u8>, Option<String>) {
    let both = async { tokio::join!(hive.serve_file(path), service).0 };
    let response = tokio::time::timeout(WAIT, both).await.unwrap();
    let mime = response.headers().get("Content-Type");
    let mime = mime.map(|mime| mime.to_str().unwrap().to_owned());
    (response.status().as_u16(), response.body().clone(), mime)
}

#[tokio::test]
async fn a_file_url_s_answer_takes_its_room_once_and_never_more_than_its_reads_bring() {
    let most = (READS + 1) * READ_LIMIT as usize;
    assert_eq!(most, 101 * 1024 * 1024);
    for (size, room) in [(0, 0), (3, 3), (most as u64, most)] {
        assert_eq!(reserved(size), room);
    }
    assert_eq!(reserved(most as u64 + 1), most);
    assert_eq!(reserved(u64::MAX), most);
    // Three reads: the first one's bytes, then room for the whole file at once.
    let (hive, mut service, _rx) = welcomed().await;
    let size = 2 * u64::from(READ_LIMIT) + 5;
    let reads = async {
        let range = Some((size, "application/pdf", "v"));
        for bytes in [READ_LIMIT as usize, READ_LIMIT as usize, 5] {
            answer_read(&mut service, range, None, Some(vec![1; bytes])).await;
        }
    };
    let both = async { tokio::join!(hive.whole_file("/t/a.pdf"), reads).0 };
    let (mime, body) = tokio::time::timeout(WAIT, both).await.unwrap().unwrap();
    assert_eq!(mime, "application/pdf");
    assert_eq!((body.len() as u64, body.capacity() as u64), (size, size));
}

#[tokio::test]
async fn a_file_url_is_read_from_the_service_in_ranges() {
    let (hive, mut service, mut rx) = welcomed().await;
    let first = vec![1; READ_LIMIT as usize];
    let size = READ_LIMIT as u64 + 3;
    let reads = async {
        let range = Some((size, "image/png", "v"));
        let asked = answer_read(&mut service, range, None, Some(first.clone())).await;
        assert_eq!(asked, ("t".into(), "a b.png".into(), 0));
        // The next read starts where the bytes so far end.
        let asked = answer_read(&mut service, range, None, Some(vec![2; 3])).await;
        assert_eq!(asked.2, READ_LIMIT as u64);
    };
    let (status, body, mime) = served(&hive, "/t/a%20b.png", reads).await;
    assert_eq!((status, mime.as_deref()), (200, Some("image/png")));
    assert_eq!(body.len() as u64, size);
    assert_eq!((body[0], &body[READ_LIMIT as usize..]), (1, &[2, 2, 2][..]));

    // A file that fits in one read takes one; an empty one too.
    let one = answer_read(
        &mut service,
        Some((2, "image/gif", "v")),
        None,
        Some(vec![7, 8]),
    );
    let (status, body, _) = served(&hive, "/t/b.gif", async { drop(one.await) }).await;
    assert_eq!((status, body), (200, vec![7, 8]));
    let empty = answer_read(
        &mut service,
        Some((0, "text/plain", "v")),
        None,
        Some(vec![]),
    );
    let (status, body, _) = served(&hive, "/t/e", async { drop(empty.await) }).await;
    assert_eq!((status, body), (200, vec![]));

    // The service's refusal, as is.
    let refused = answer_read(&mut service, None, Some("a.png does not exist"), None);
    let (status, body, mime) = served(&hive, "/t/a.png", async { drop(refused.await) }).await;
    assert_eq!((status, &body[..]), (404, &b"a.png does not exist"[..]));
    assert_eq!(mime.as_deref(), Some("text/plain; charset=utf-8"));

    // A file that changes, or ends early, between two reads fails.
    for (version, bytes) in [("w", vec![2]), ("v", vec![])] {
        let reads = async {
            let range = Some((2, "image/png", "v"));
            answer_read(&mut service, range, None, Some(vec![1])).await;
            let range = Some((2, "image/png", version));
            answer_read(&mut service, range, None, Some(bytes)).await;
        };
        let (status, body, _) = served(&hive, "/t/a.png", reads).await;
        let changed = &b"a.png changed while it was read"[..];
        assert_eq!((status, &body[..]), (404, changed));
    }

    // A size the reads never reach stops after the most a file can take (100 MiB).
    let reads = async {
        let range = Some((u64::MAX, "application/pdf", "v"));
        for _ in 0..=READS {
            answer_read(&mut service, range, None, Some(vec![0])).await;
        }
    };
    let (status, body, _) = served(&hive, "/t/x.pdf", reads).await;
    assert_eq!((status, body.len()), (200, READS + 1));

    // Not a file URL: nothing asked.
    let (status, body, _) = served(&hive, "/t", async {}).await;
    assert_eq!((status, &body[..]), (404, &b"not a file URL"[..]));

    // Answers for no waiting read are dropped, and `file_range` never reaches the UI; a
    // `file`'s media gets its URL.
    service.writer.send(Frame::data(41, vec![1])).await.unwrap();
    let broken = Frame {
        kind: FrameType::Control,
        channel: 0,
        payload: br#"{"type":"file_range","id":41}"#.to_vec().into(),
    };
    service.writer.send(broken).await.unwrap();
    let stray = Control::FileRange {
        id: 41,
        size: 1,
        mime: "image/png".into(),
        version: "v".into(),
        error: None,
    };
    service.send(0, stray).await;
    let file = Control::File {
        worktree: "/r".into(),
        path: "a.png".into(),
        content: None,
        base: None,
        version: None,
        binary: true,
        too_large: false,
        error: None,
        media: Some(hive_protocol::Media {
            mime: "image/png".into(),
            token: "t".into(),
            version: "4-1".into(),
        }),
        external: false,
        base_version: None,
        since_seen: None,
    };
    service.send(0, file).await;
    let shown = next(&mut rx).await;
    assert_eq!(shown["type"], "file");
    let url = scheme::url(cfg!(target_os = "macos"), "t", "a.png", "4-1");
    assert_eq!(shown["media"]["url"], url);

    // Bytes before their `file_range` end that read; the connection ending ends the others.
    let early = async {
        let (0, Control::ReadFile { id, .. }) = service.control().await else {
            panic!("expected read_file");
        };
        service.writer.send(Frame::data(id, vec![1])).await.unwrap();
    };
    let (status, body, _) = served(&hive, "/t/a.png", early).await;
    assert_eq!((status, &body[..]), (404, NOT_CONNECTED.as_bytes()));
    let ended = async {
        assert!(matches!(
            service.control().await,
            (0, Control::ReadFile { .. })
        ));
        drop(service);
    };
    let (status, body, _) = served(&hive, "/t/a.png", ended).await;
    assert_eq!((status, &body[..]), (404, NOT_CONNECTED.as_bytes()));
    assert!(hive.link().reads.is_empty());
}

#[tokio::test]
async fn only_a_few_file_urls_are_read_at_once() {
    // A page's scripts can ask for many large files: past `SERVING`, they wait their turn.
    assert_eq!(SERVING, 4, "five pages below");
    let (hive, mut service, _rx) = welcomed().await;
    let reads = async {
        let mut asked = Vec::new();
        for _ in 0..SERVING {
            let (0, Control::ReadFile { id, .. }) = service.control().await else {
                panic!("expected read_file");
            };
            asked.push(id);
        }
        let more = tokio::time::timeout(Duration::from_millis(200), service.control()).await;
        assert!(more.is_err(), "a read past the limit: {more:?}");
        for id in asked {
            let reply = Control::FileRange {
                id,
                size: 1,
                mime: "text/javascript".into(),
                version: "v".into(),
                error: None,
            };
            service.send(0, reply).await;
            service.writer.send(Frame::data(id, vec![1])).await.unwrap();
        }
        // One answered, the last one is read.
        answer_read(
            &mut service,
            Some((1, "text/javascript", "v")),
            None,
            Some(vec![2]),
        )
        .await;
    };
    let all = async {
        let (a, b, c, d, e, ()) = tokio::join!(
            hive.serve_file("/t/a.js"),
            hive.serve_file("/t/b.js"),
            hive.serve_file("/t/c.js"),
            hive.serve_file("/t/d.js"),
            hive.serve_file("/t/e.js"),
            reads
        );
        [a, b, c, d, e].map(|answer| answer.status().as_u16())
    };
    let statuses = tokio::time::timeout(WAIT, all).await.unwrap();
    assert_eq!(statuses, [200; 5]);
}

#[tokio::test]
async fn past_the_queue_a_file_url_is_busy_and_a_silent_read_gives_up() {
    let (hive, mut service, _rx) = welcomed().await;
    let hive = Arc::new(hive);
    // Every place taken: `SERVING` asked of the service, `QUEUED` waiting.
    let pages: Vec<_> = (0..SERVING + QUEUED)
        .map(|i| {
            let hive = Arc::clone(&hive);
            tokio::spawn(async move { hive.serve_file(&format!("/t/{i}.png")).await })
        })
        .collect();
    for _ in 0..SERVING {
        assert!(matches!(
            service.control().await,
            (0, Control::ReadFile { .. })
        ));
    }
    while hive.waiting.available_permits() > 0 {
        tokio::task::yield_now().await;
    }
    // One more: refused at once, nothing asked.
    let busy = tokio::time::timeout(WAIT, hive.serve_file("/t/more.png")).await;
    let busy = busy.unwrap();
    assert_eq!(busy.status(), 503);
    assert_eq!(busy.body(), b"too many files asked for at once");
    assert!(busy.headers()["Content-Security-Policy"]
        .to_str()
        .unwrap()
        .ends_with("; sandbox"));
    for page in pages {
        page.abort();
    }
    while hive.waiting.available_permits() < SERVING + QUEUED {
        tokio::task::yield_now().await;
    }
    hive.link().reads.clear();

    // A read the service never answers fails after `read_wait`, forgotten, its turn given back.
    let mut hive = Arc::into_inner(hive).unwrap();
    hive.read_wait = Duration::from_millis(50);
    let silent = async { drop(service.control().await) };
    let (status, body, _) = served(&hive, "/t/slow.png", silent).await;
    assert_eq!(
        (status, &body[..]),
        (404, &b"slow.png took too long to read"[..])
    );
    assert!(hive.link().reads.is_empty());
    assert_eq!(hive.serving.available_permits(), SERVING);
}

#[tokio::test]
async fn a_file_url_without_a_service_or_a_hive_fails() {
    let (status, body, _) = served(&hive(), "/t/a.png", async {}).await;
    assert_eq!((status, &body[..]), (404, NOT_CONNECTED.as_bytes()));
    let bare = mock_builder().build(mock_context(noop_assets())).unwrap();
    let response = serve_file(bare.handle().clone(), "/t/a.png".into()).await;
    let answer = (response.status().as_u16(), &response.body()[..]);
    assert_eq!(answer, (404, NOT_CONNECTED.as_bytes()));
    let app = mock_builder()
        .manage(hive())
        .build(mock_context(noop_assets()))
        .unwrap();
    let response = serve_file(app.handle().clone(), "/t".into()).await;
    assert_eq!(&response.body()[..], b"not a file URL");
}

#[test]
fn the_menus_command_items_take_their_keys_from_the_keymap() {
    use hive_protocol::keymap::Keymap;
    use menu::{accelerators, Item, COMMAND_ITEMS, MENUS};
    let keys = |keymap: Value| accelerators(&Keymap(keymap));
    let owned = |list: &[(&'static str, Option<&str>)]| -> Vec<(&'static str, Option<String>)> {
        list.iter()
            .map(|(id, k)| (*id, k.map(str::to_owned)))
            .collect()
    };
    let defaults = [
        ("settings", Some("Super+,")),
        ("toggle-panel", Some("Shift+Super+B")),
        ("close-tab", Some("Super+W")),
    ];
    assert_eq!(keys(json!({})), owned(&defaults));
    // A keymap that is not an object, or an entry of the wrong type: the defaults.
    assert_eq!(keys(Value::Null), owned(&defaults));
    assert_eq!(keys(json!({"settings": 3})), owned(&defaults));
    // The command's first valid chord; none when it has none.
    let changed = json!({"settings": ["Hyper+P", "alt+cmd+,", "Cmd+;"], "close-tab": []});
    assert_eq!(
        keys(changed),
        owned(&[
            ("settings", Some("Alt+Super+,")),
            ("toggle-panel", Some("Shift+Super+B")),
            ("close-tab", None),
        ])
    );
    // A default another command's entry took is the menu's no longer.
    let taken = json!({"palette": "Shift+Cmd+B", "comment": ["F2", "Cmd+W"]});
    assert_eq!(
        keys(taken),
        owned(&[
            ("settings", Some("Super+,")),
            ("toggle-panel", None),
            ("close-tab", None),
        ])
    );
    // Two entries on one chord: the command first in the table runs, as in the UI.
    let shared = json!({"toggle-panel": "Shift+Cmd+B", "palette": "Shift+Cmd+B"});
    assert_eq!(keys(shared)[1], ("toggle-panel", None));
    let shared = json!({"toggle-panel": ["Shift+Cmd+B", "Cmd+J"], "comment": "Shift+Cmd+B"});
    assert_eq!(
        keys(shared)[1],
        ("toggle-panel", Some("Shift+Super+B".to_owned()))
    );
    // The first chord it wins is the one shown.
    let shared = json!({"toggle-panel": ["Shift+Cmd+B", "Cmd+J"], "palette": "Shift+Cmd+B"});
    assert_eq!(
        keys(shared)[1],
        ("toggle-panel", Some("Super+J".to_owned()))
    );
    // An entry whose every chord is bad keeps the default.
    assert_eq!(
        keys(json!({"close-tab": ["Hyper+W"]}))[2],
        ("close-tab", Some("Super+W".to_owned()))
    );
    // A plugin's command (31.2d) comes after Hive's: its entry takes a default, as any entry
    // does, but never a chord a Hive command's own entry holds.
    let plugin = json!({"docker.restart": ["Cmd+,", "Shift+Cmd+B"], "toggle-panel": "Shift+Cmd+B"});
    assert_eq!(
        keys(plugin),
        owned(&[
            ("settings", None),
            ("toggle-panel", Some("Shift+Super+B")),
            ("close-tab", Some("Super+W")),
        ])
    );
    // An id that is no command and not a plugin's (a typo) takes nothing.
    assert_eq!(keys(json!({"palete": "Cmd+,"})), owned(&defaults));
    // Only the entries the keymap reads (the first 128) count.
    let mut many: serde_json::Map<String, Value> = (0..128)
        .map(|n| (format!("a.c{n:03}"), json!("Cmd+J")))
        .collect();
    many.insert("z.late".into(), json!("Cmd+,"));
    // (The keys are read sorted: `z.late` is the 129th.)
    let settings = ("settings", Some("Super+,".to_owned()));
    assert_eq!(keys(Value::Object(many.clone()))[0], settings);
    many.insert("a.b".into(), json!("Cmd+,"));
    assert_eq!(keys(Value::Object(many))[0], ("settings", None));
    // Each one is a Hive item of the menu, whose built-in key is that default.
    for (id, default) in COMMAND_ITEMS {
        let keys = MENUS
            .iter()
            .flat_map(|m| m.items)
            .find_map(|item| match item {
                Item::Own { id: own, keys, .. } if own == id => Some(*keys),
                _ => None,
            });
        let tauri = default
            .replace("Shift+Cmd+", "CmdOrCtrl+Shift+")
            .replace("Cmd+", "CmdOrCtrl+");
        assert_eq!(keys, Some(Some(tauri.as_str())), "{id}");
    }
}

/// A menu that keeps the posted jobs until the test runs them, and can fail either step.
#[derive(Default)]
struct FakeMenuState {
    jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    set: Mutex<Vec<(String, Option<String>)>>,
    fail_post: std::sync::atomic::AtomicBool,
    fail_set: std::sync::atomic::AtomicBool,
}

struct FakeMenu(Arc<FakeMenuState>);

impl menu::MenuKeys for FakeMenu {
    fn post(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), String> {
        if self.0.fail_post.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("no main thread".into());
        }
        self.0.jobs.lock().unwrap().push(job);
        Ok(())
    }

    fn submenus(&self) -> Result<Vec<Box<dyn menu::Submenu>>, String> {
        let menus = [
            &["about"][..],
            &["settings"],
            &["toggle-panel", "close-tab"],
        ];
        let state = &self.0;
        Ok(menus
            .iter()
            .map(|items| Box::new(FakeSubmenu(items, Arc::clone(state))) as _)
            .collect())
    }
}

struct FakeSubmenu(&'static [&'static str], Arc<FakeMenuState>);

impl menu::Submenu for FakeSubmenu {
    fn set(&self, id: &str, keys: Option<&str>) -> Option<Result<(), String>> {
        if !self.0.contains(&id) {
            return None;
        }
        if self.1.fail_set.load(std::sync::atomic::Ordering::SeqCst) {
            return Some(Err("refused".into()));
        }
        let set = (id.to_owned(), keys.map(str::to_owned));
        self.1.set.lock().unwrap().push(set);
        Some(Ok(()))
    }
}

#[tokio::test]
async fn the_local_services_keymap_posts_the_menus_keys_once_and_retries_a_failed_one() {
    let (hive, mut service, mut rx) = welcomed().await;
    let state = Arc::new(FakeMenuState::default());
    let hive = hive.with_menu_keys(FakeMenu(Arc::clone(&state)));
    let settings = |keymap: Value| json!({"type": "settings", "settings": {"keymap": keymap}});
    // The jobs run as the main thread would, later, with the link free.
    let run = |hive: &Hive| -> Vec<(String, Option<String>)> {
        let jobs: Vec<_> = state.jobs.lock().unwrap().drain(..).collect();
        for job in jobs {
            assert!(hive.link.try_lock().is_ok(), "the link is free");
            job();
        }
        state.set.lock().unwrap().drain(..).collect()
    };
    let one = |id: &str, keys: Option<&str>| (id.to_owned(), keys.map(str::to_owned));
    relay(&mut service, &mut rx, 0, settings(json!({}))).await;
    // Only posted: nothing set while the reader held the link.
    assert_eq!(state.set.lock().unwrap().len(), 0);
    assert_eq!(
        run(&hive),
        [
            one("settings", Some("Super+,")),
            one("toggle-panel", Some("Shift+Super+B")),
            one("close-tab", Some("Super+W")),
        ]
    );
    relay(&mut service, &mut rx, 0, settings(json!({}))).await;
    assert_eq!(run(&hive), []);
    // A set that fails is sent again with the next settings, until it holds.
    state
        .fail_set
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let closed = json!({"close-tab": []});
    relay(&mut service, &mut rx, 0, settings(closed.clone())).await;
    assert_eq!(run(&hive), []);
    state
        .fail_set
        .store(false, std::sync::atomic::Ordering::SeqCst);
    relay(&mut service, &mut rx, 0, settings(closed.clone())).await;
    assert_eq!(run(&hive), [one("close-tab", None)]);
    relay(&mut service, &mut rx, 0, settings(closed)).await;
    assert_eq!(run(&hive), []);
    // So with a post that fails.
    state
        .fail_post
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let taken = json!({"palette": "Shift+Cmd+B"});
    relay(&mut service, &mut rx, 0, settings(taken.clone())).await;
    assert_eq!(state.jobs.lock().unwrap().len(), 0);
    state
        .fail_post
        .store(false, std::sync::atomic::Ordering::SeqCst);
    relay(&mut service, &mut rx, 0, settings(taken)).await;
    assert_eq!(
        run(&hive),
        [one("toggle-panel", None), one("close-tab", Some("Super+W"))]
    );
}

#[test]
fn an_item_is_found_in_whichever_submenu_holds_it_and_a_missing_one_said() {
    struct NoMenu;
    impl menu::MenuKeys for NoMenu {
        fn post(&self, _: Box<dyn FnOnce() + Send>) -> Result<(), String> {
            Ok(())
        }
        fn submenus(&self) -> Result<Vec<Box<dyn menu::Submenu>>, String> {
            Err("the app has no menu".into())
        }
    }
    let state = Arc::new(FakeMenuState::default());
    let fake = FakeMenu(Arc::clone(&state));
    assert_eq!(menu::set_key(&fake, "close-tab", Some("Super+W")), Ok(()));
    assert_eq!(menu::set_key(&fake, "settings", None), Ok(()));
    let set = state.set.lock().unwrap().clone();
    assert_eq!(
        set,
        [
            ("close-tab".to_owned(), Some("Super+W".to_owned())),
            ("settings".to_owned(), None)
        ]
    );
    assert_eq!(
        menu::set_key(&fake, "quit", None),
        Err("the menu has no item quit".into())
    );
    assert_eq!(
        menu::set_key(&NoMenu, "settings", None),
        Err("the app has no menu".into())
    );
    assert_eq!(menu::MenuKeys::post(&NoMenu, Box::new(|| {})), Ok(()));
}

#[tokio::test]
async fn a_watched_tab_closed_unwatches_and_never_closes_the_drivers_terminal() {
    let (hive, mut service, _rx) = welcomed().await;
    let watched = hive.watch_terminal(9, "/s".into(), output().0).unwrap();
    let watch = Control::WatchTerminal {
        terminal: 9,
        from: 0,
    };
    assert_eq!(service.control().await, (watched, watch));
    hive.close_terminal(watched).unwrap();
    assert_eq!(service.control().await, (watched, Control::UnwatchTerminal));
    // One of its own still closes.
    hive.close_terminal(7).unwrap();
    assert_eq!(service.control().await, (7, Control::CloseTerminal));
}

#[tokio::test]
async fn the_ui_is_told_of_the_element_picker_and_asks_through_its_command() {
    struct Nothing;
    impl picker::Preview for Nothing {
        fn run(&self, _: picker::World, _: String, done: picker::Reply) {
            done(Err(4));
        }
    }
    let picker = std::sync::Arc::new(picker::Picker::new(picker::Means::Quiet, Nothing));
    assert!(picker.framed("tauri://localhost/", "http://localhost:20001/", None));
    let (channel, mut rx) = ui();
    let hive = sh("exit 3").with_picker(picker);
    hive.connect(channel);
    let told = json!({"type": "element_picker", "ready": true});
    assert_eq!(next(&mut rx).await, told);

    let ask = json!({"port": 20001, "ask": {"kind": "point", "x": 1, "y": 2}, "onAnswer": "__CHANNEL__:7"});
    let app = |hive: Hive| {
        mock_builder()
            .manage(hive)
            .invoke_handler(tauri::generate_handler![pick_element])
            .build(mock_context(noop_assets()))
            .unwrap()
    };
    let pick = |app: &tauri::App<tauri::test::MockRuntime>| {
        let webview = tauri::WebviewWindowBuilder::new(app, "main", Default::default())
            .build()
            .unwrap();
        invoke(&webview, "pick_element", ask.clone())
    };
    let mac = app(hive);
    assert_eq!(pick(&mac), Ok(Value::Null));
    // What the page answered goes to the UI's channel.
    let (answers, mut answered) = ui();
    let point = hive_protocol::element::Ask::Point { x: 1.0, y: 2.0 };
    let asked = loop {
        let told = pick_element(mac.state(), 20001, point, answers.clone());
        assert_eq!(told, Ok(()));
        // Busy: the question before it is still on its way.
        let told = next(&mut answered).await;
        if told != json!({"problem": "busy"}) {
            break told;
        }
    };
    assert_eq!(asked, json!({"problem": "failed"}));
    // Anywhere but on macOS.
    let none = json!("this app cannot point at an element");
    assert_eq!(pick(&app(self::hive())), Err(none));
}

#[test]
fn the_ui_asks_how_long_ago_the_mouse_was_pressed() {
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![since_press])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let told = invoke(&webview, "since_press", json!({})).unwrap();
    if cfg!(target_os = "macos") {
        assert!(told.as_f64().is_some_and(|ago| ago >= 0.0), "{told}");
    } else {
        assert_eq!(told, Value::Null);
    }
}
