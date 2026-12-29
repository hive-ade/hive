//! Step 0 of `docs/spike/element-picker.md` (38.14): what a real `WKWebView` answers when Hive
//! asks the preview's frame about an element, checked with the calls the feature would make.
//!
//! **It shows nothing.** The program starts itself again in a sandbox without the window server
//! and stops, before any web view, if it still finds a screen; AppKit is told to make no window
//! (the *prohibited* activation policy) and the web views are in none. It keeps nothing either: a
//! non-persistent data store, a temporary home, and a clipboard write whose data never comes.
//!
//! What a web view in no window cannot tell is how it is while drawn on the screen (its page is
//! `hidden`, so nothing is composited). The human runs the same tests in a visible window:
//! `env HIVE_ELEMENT_PICKER_WINDOW=1 cargo test -p hive-app --test element_picker` (without a
//! click in it, which would be a real gesture).
//!
//! WebKit takes a script's forced gesture back only from an app linked with the macOS 14 SDK or
//! later, on a WebKit that knows how; `no_user_gesture_is_left_for_the_page` fails otherwise.
//!
//! AppKit and WebKit want the process's main thread, which `cargo test` keeps for itself: hence
//! `harness = false` and the small runner below, which speaks what `cargo test` and nextest ask.

#[cfg(target_os = "macos")]
mod checks;
#[cfg(target_os = "macos")]
mod server;
#[cfg(target_os = "macos")]
mod webkit;

/// Nothing to list or run: the preview's picker is macOS only (D35.1).
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut list, mut ignored, mut wanted) = (false, false, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list" => list = true,
            "--ignored" => ignored = true,
            // Options with a value, which is no test's name.
            "--color" | "--format" | "--logfile" | "--skip" | "--test-threads" => {
                let _ = args.next();
            }
            option if option.starts_with('-') => {}
            name => wanted.push(name.to_owned()),
        }
    }
    // None is ignored.
    let tests = checks::TESTS.iter().filter(|(name, _)| {
        !ignored && (wanted.is_empty() || wanted.iter().any(|w| name.contains(w)))
    });
    if list {
        tests.for_each(|(name, _)| println!("{name}: test"));
        return std::process::ExitCode::SUCCESS;
    }
    webkit::deny_the_window_server();
    webkit::watch_the_clock();
    let home = webkit::start();
    let mut failed = 0;
    for (name, test) in tests {
        let passed = std::panic::catch_unwind(test).is_ok();
        println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
        failed += u8::from(!passed);
    }
    let _ = std::fs::remove_dir_all(home);
    std::process::ExitCode::from(failed)
}
