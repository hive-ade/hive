// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use hive_lib::{commands, tray};
use tauri::image::Image;
#[cfg(target_os = "macos")]
use tauri::menu::{AboutMetadata, IsMenuItem, PredefinedMenuItem as P, Submenu};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::path::BaseDirectory;
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::Manager;

// Wiring only (excluded from coverage, see COVERAGE_EXCLUSIONS.md): builder, plugins, state and
// command registration. Commands and any logic live in lib.rs, which is tested.
fn main() {
    // Opened from a Hive terminal (37.7), what it runs is no process of that terminal's. Here,
    // before any thread.
    std::env::remove_var(hive_protocol::TERMINAL_KEY);
    // A panic goes to stderr, which `setup` sends to the app's log (D18.6).
    #[cfg(target_os = "macos")]
    std::panic::set_hook(hive_lib::log::hook(|text| eprint!("{text}")));
    // A GUI app starts with 256 descriptors on macOS (17.6).
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    hive_lib::fds::raise_at_start(&hive_lib::fds::Process, &mut std::io::stderr());
    let mut context = tauri::generate_context!();
    let identifier = hive_lib::instance_identifier(tauri::is_dev(), &context.config().identifier);
    context.config_mut().identifier = identifier;
    // The single instance first, so a second launch exits before anything else starts (17.18):
    // on macOS Hive's own, a private socket in the user's temporary folder (R32.5.6).
    #[cfg(target_os = "macos")]
    let single_instance = hive_lib::single_instance::init(
        hive_lib::macos::user_temp_dir(),
        hive_lib::macos::Ids,
        || std::process::exit(0),
        |app, _, _| {
            hive_lib::bring_up(app);
        },
    );
    #[cfg(not(target_os = "macos"))]
    let single_instance = tauri_plugin_single_instance::init(|app, _, _| {
        hive_lib::bring_up(app);
    });
    let builder = tauri::Builder::default()
        .plugin(single_instance)
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(hive_lib::WINDOW_STATE)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    // A WebContent crash reloads the page and keeps the terminals (18.21).
    #[cfg(target_os = "macos")]
    let builder = builder.on_web_content_process_terminate(hive_lib::web_content_terminated);
    // Relaunched by an update while another app was in front (33.17): it does not take the
    // focus.
    #[cfg(target_os = "macos")]
    let builder = builder
        .activate_ignoring_other_apps(!hive_lib::update::background_launch(std::env::args_os()));
    // A worktree's image or PDF in the viewer (24.2, 24.3), its bytes from the service.
    let builder = builder.register_asynchronous_uri_scheme_protocol(
        hive_lib::scheme::SCHEME,
        |ctx, request, responder| {
            let (app, path) = (ctx.app_handle().clone(), request.uri().path().to_owned());
            tauri::async_runtime::spawn(async move {
                responder.respond(hive_lib::serve_file(app, path).await);
            });
        },
    );
    let result = builder
        .on_menu_event(|app, event| hive_lib::menu::on_menu(app, event.id().as_ref()))
        .setup(|app| {
            // Here, past the single-instance check: a second launch never rotates the log.
            #[cfg(target_os = "macos")]
            if let Err(error) = hive_lib::log::start(std::env::var_os("HOME"), tauri::is_dev(), 2) {
                eprintln!("hive-app: no app log: {error}");
            }
            #[cfg(target_os = "macos")]
            app.set_menu(app_menu(app.handle())?)?;
            let resource = |name: &str| app.path().resolve(name, BaseDirectory::Resource).ok();
            let var = |key: &str| std::env::var_os(key);
            let macos = cfg!(target_os = "macos");
            let (program, args, bundled) = hive_lib::bridge_command(macos, &var, resource("hive"));
            // Restarting runs the exit events, so the connection ends first (`on_run_event`).
            let handle = app.handle().clone();
            let exit = app.handle().clone();
            let front = app.handle().clone();
            let translocated = hive_lib::translocated(macos, std::env::current_exe().ok());
            let exe = std::env::current_exe().ok();
            let app_bundle = hive_lib::app_bundle(macos, exe.as_deref());
            let hive = hive_lib::Hive::new(program, args)
                .with_bundled(bundled)
                .with_translocated(translocated)
                .with_app_bundle(app_bundle)
                .with_restart(move || handle.request_restart())
                .with_front(move || {
                    let windows = front.webview_windows();
                    windows.values().any(|w| w.is_focused().unwrap_or(false))
                })
                .with_exit(move || exit.exit(0))
                .with_install(|update, bytes| update.install(bytes).map_err(|e| e.to_string()))
                .with_update_dir(app.path().app_cache_dir()?)
                .with_open(open_file(), |path: &str| {
                    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
                })
                .with_notify(notifier(app))
                .with_url(|url: &str| {
                    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
                })
                .with_tray({
                    let host = AppTray(app.handle().clone());
                    move |wanted| tray::apply(&host, wanted)
                });
            // Links to the remote hosts over ssh, which get the app's Linux builds (26.17).
            #[cfg(target_os = "macos")]
            let hive = hive.with_remote(hive_lib::remote::SSH.into(), app.path().resource_dir()?);
            // The menu's items that are commands follow the keymap (28.7).
            #[cfg(target_os = "macos")]
            let hive = hive.with_menu_keys(AppMenu(app.handle().clone()));
            // Asks for notification permission at launch; the tone plays from the app (17.19).
            #[cfg(target_os = "macos")]
            let hive = hive
                .with_permission(hive_lib::macos::permissions(
                    std::env::current_exe().ok().as_deref(),
                    hive_lib::macos::CENTER,
                ))
                // Read for the Settings, which show what programs in the terminals get (25.5).
                .with_terminal_permissions(hive_lib::macos::terminal_permissions)
                .with_tone(
                    app.path().app_cache_dir()?,
                    hive_lib::afplay("/usr/bin/afplay".into()),
                )
                // ⌘V pastes the paths of the files copied in Finder (18.3).
                .with_clipboard(hive_lib::macos::Pasteboard::general());
            // Pointing at an element of the previewed page (38.14).
            #[cfg(target_os = "macos")]
            let picker = std::sync::Arc::new({
                let means = hive_lib::macos::preview_means();
                hive_lib::picker::Picker::new(means, Preview(app.handle().clone(), means))
            });
            #[cfg(target_os = "macos")]
            let hive = hive.with_picker(picker.clone());
            // WSL or Windows (12.5.4), only on Windows.
            #[cfg(windows)]
            let hive = hive.with_modes(hive_lib::Modes::new(
                app.path().app_config_dir()?.join("mode"),
                hive_lib::list_wsl,
                hive_lib::native_bridge(&var, resource("hive.exe")),
            ));
            app.manage(hive);
            // Looks for updates every 30 minutes while it runs (33.17); the page looks at start.
            hive_lib::update::check_regularly(app.handle().clone());
            // Waking from sleep reconnects the remote links at once (Q7) and looks for an update
            // if 30 minutes passed (33.17).
            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                if !hive_lib::macos::observe_wake(move || {
                    hive_lib::woke(&handle);
                }) {
                    eprintln!("hive-app: waking from sleep cannot reconnect the remote hosts nor look for updates");
                }
            }
            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                let class = c"TaoAppDelegateParent";
                let ask = move || hive_lib::should_quit(&handle);
                if !hive_lib::macos::ask_before_terminating(class, ask) {
                    eprintln!("hive-app: ⌘Q cannot ask before quitting: no app delegate to extend");
                }
            }
            // The window (`"create": false` in the config) with its guards (open point #15): the
            // webview never leaves the app and never opens another window.
            let window = app.config().app.windows.first().cloned();
            let window = window.ok_or("hive-app: no window in tauri.conf.json")?;
            // The traffic lights centred in the title bar as this macOS lays them out (18.4);
            // tao and wry keep them there (each redraw, leaving full screen).
            #[cfg(target_os = "macos")]
            let window = tauri::utils::config::WindowConfig {
                traffic_light_position: hive_lib::macos::traffic_lights(c"NSWindow")
                    .or(window.traffic_light_position),
                ..window
            };
            let dev = tauri::is_dev()
                .then(|| app.config().build.dev_url.clone())
                .flatten();
            #[cfg(target_os = "macos")]
            let ipc_dev = dev.clone();
            #[cfg(target_os = "macos")]
            let frame_dev = dev.clone();
            #[cfg(target_os = "macos")]
            let preview_dev = dev.clone();
            let _window = tauri::WebviewWindowBuilder::from_config(app.handle(), &window)?
                // A frame may also load the files' scheme (a PDF, 24.3) and a worktree's dev
                // server (24.4).
                .on_navigation(move |url| {
                    hive_lib::app_url(url, macos, dev.as_ref())
                        || hive_lib::scheme::file_url(url, macos)
                        || hive_lib::dev_server_url(url)
                })
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;
            // Files dropped from Finder type their paths into the terminal under them (18.1).
            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                let drop = move |paths: Vec<String>, x, y| {
                    hive_lib::files_dropped(&handle, &paths, x, y);
                };
                // Only the app's top document reaches Tauri's IPC (24.14).
                let from_app =
                    move |text: &str| hive_lib::ipc_from_app(text, true, ipc_dev.as_ref());
                _window.with_webview(move |webview| {
                    // SAFETY: the window's WKWebView, on the main thread (`with_webview`).
                    let taken = unsafe { hive_lib::macos::take_file_drops(webview.inner(), drop) };
                    if !taken {
                        eprintln!("hive-app: files dropped from Finder cannot reach a terminal");
                    }
                    let delegate = "WryWebViewDelegate";
                    // SAFETY: as above.
                    let guarded =
                        unsafe { hive_lib::macos::guard_ipc(webview.inner(), delegate, from_app) };
                    if !guarded {
                        eprintln!("hive-app: Tauri's IPC is not guarded from framed pages");
                    }
                    // A previewed page stays in its scheme, and has no WebRTC (24.4).
                    // SAFETY: as above.
                    let check = move |main: bool, current: &str, source: &str, to: &str| {
                        hive_lib::frame_navigation(main, current, source, to, frame_dev.as_ref())
                    };
                    let preview = move |source: &str, to: &str| {
                        picker.framed(source, to, preview_dev.as_ref())
                    };
                    let frames =
                        unsafe { hive_lib::macos::guard_frames(webview.inner(), check, preview) };
                    if !frames {
                        eprintln!("hive-app: frames' navigations are not guarded");
                    }
                    // SAFETY: as above.
                    if !unsafe { hive_lib::macos::disable_peer_connections(webview.inner()) } {
                        eprintln!("hive-app: WebRTC could not be turned off");
                    }
                })?;
            }
            #[cfg(windows)]
            disable_browser_keys(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::connect,
            commands::set_mode,
            commands::check_update,
            commands::install_update,
            commands::cancel_update,
            commands::unsaved_edits,
            commands::reconnect_host,
            commands::restart_remote,
            commands::bye_hosts,
            commands::open_terminal,
            commands::resume_session,
            commands::attach_terminal,
            commands::write_terminal,
            commands::resize_terminal,
            commands::close_terminal,
            commands::hold_terminal,
            commands::undo_close,
            commands::watch_terminal,
            commands::unwatch_terminal,
            commands::hand_over,
            commands::take_back,
            commands::ask_to_drive,
            commands::find_paths,
            commands::ack_terminal,
            commands::list_projects,
            commands::add_project,
            commands::list_branches,
            commands::validate_worktree_name,
            commands::create_worktree,
            commands::create_issue_worktree,
            commands::remove_worktree,
            commands::rename_worktree,
            commands::create_review,
            commands::plan_bring_back,
            commands::bring_back,
            commands::discard_review,
            commands::watch_worktree,
            commands::unwatch_worktree,
            commands::expand_ignored,
            commands::set_view,
            commands::list_changes,
            commands::list_commits,
            commands::list_turns,
            commands::plan_restore,
            commands::restore,
            commands::undo_restore,
            commands::plan_archive,
            commands::archive_worktree,
            commands::list_archives,
            commands::plan_archive_restore,
            commands::restore_archive,
            commands::delete_archive,
            commands::measure_worktrees,
            commands::stop_measuring,
            commands::mark_seen,
            commands::list_comments,
            commands::add_comment,
            commands::resolve_comment,
            commands::delete_comment,
            commands::edit_comment,
            commands::read_mention,
            commands::alert_for,
            commands::mark_agent,
            commands::list_scripts,
            commands::open_file,
            commands::open_table,
            commands::edit_table,
            commands::search_files,
            commands::code_open,
            commands::code_edit,
            commands::code_close,
            commands::restart_code_server,
            commands::show_code_errors,
            commands::trust_project,
            commands::get_code_log,
            commands::list_code_servers,
            commands::dismiss_code_offer,
            commands::list_code_languages,
            commands::find_occurrences,
            commands::cancel_query,
            commands::hover,
            commands::complete,
            commands::resolve_completion,
            commands::find_references,
            commands::find_definition,
            commands::outline,
            commands::list_dirs,
            commands::list_sessions,
            commands::locate_session,
            commands::delete_session,
            commands::who_wrote,
            commands::get_moved,
            commands::list_session_files,
            commands::get_resume_card,
            commands::get_usage_history,
            commands::watch_timeline,
            commands::unwatch_timeline,
            commands::watch_resources,
            commands::unwatch_resources,
            commands::end_process,
            commands::set_note,
            commands::set_prompt,
            commands::close_prompt,
            commands::move_session,
            commands::save_file,
            commands::create_file,
            commands::rename_file,
            commands::move_file,
            commands::delete_file,
            commands::create_folder,
            commands::open_in_editor,
            commands::open_path,
            commands::open_url,
            commands::get_settings,
            commands::set_settings,
            commands::create_account,
            commands::list_uninstall,
            commands::uninstall,
            commands::remove_account,
            commands::create_space,
            commands::update_space,
            commands::delete_space,
            commands::remove_project,
            commands::init_git,
            commands::create_project,
            commands::create_dir,
            commands::select_space,
            commands::silence_space,
            commands::list_claude_logins,
            commands::get_sharing,
            commands::set_sharing,
            commands::list_gh_accounts,
            commands::switch_gh_account,
            commands::get_gh_identity,
            commands::list_pulls,
            commands::open_pull,
            commands::quote_for_agent,
            commands::show_quote,
            commands::act_on_pull,
            commands::create_pull,
            commands::list_runs,
            commands::open_run,
            commands::open_job_log,
            commands::act_on_run,
            commands::list_workflows,
            commands::run_workflow,
            commands::stage_files,
            commands::list_hunks,
            commands::apply_hunk,
            commands::commit,
            commands::get_push_target,
            commands::push,
            commands::open_settings_file,
            commands::get_diagnostics,
            commands::get_shared,
            commands::import_instructions,
            commands::open_shared,
            commands::list_themes,
            commands::create_theme,
            commands::open_theme,
            commands::open_themes_folder,
            commands::plugin_install,
            commands::plugin_confirm,
            commands::plugin_cancel,
            commands::plugin_remove,
            commands::plugin_enable,
            commands::plugin_grant,
            commands::plugin_check_updates,
            commands::get_plugin_log,
            commands::read_plugin_list,
            commands::install_listed,
            commands::cancel_listed,
            commands::list_stored_servers,
            commands::install_server,
            commands::cancel_server,
            commands::remove_server,
            commands::run_plugin_command,
            commands::show_plugin_views,
            commands::plugin_action,
            commands::title_bar_action,
            commands::show_notification,
            commands::check_notifications,
            commands::open_notification_settings,
            commands::check_terminal_permissions,
            commands::open_privacy_settings,
            commands::play_tone,
            commands::set_tray,
            commands::pasted_files,
            commands::pick_element,
            commands::since_press,
        ])
        .build(context);
    match result {
        Ok(app) => app.run(|app, event| {
            // Tauri's `RunEvent::Reopen` cannot be built outside it, so a test could not send it
            // to `on_run_event`: unpacked here, decided in the tested `reopen`.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = event
            {
                hive_lib::reopen(app, has_visible_windows);
            }
            hive_lib::on_run_event(app, event)
        }),
        Err(error) => {
            eprintln!("hive-app: {error}");
            std::process::exit(1);
        }
    }
}

/// Turns off WebView2's browser keys (Ctrl+P print, F5/Ctrl+R reload, Ctrl+F find, F12, Alt+←/→…).
/// Tauri does not expose wry's `with_browser_accelerator_keys`, so this sets it on the WebView2
/// settings directly. Editing keys and the page's own key handlers keep working.
#[cfg(windows)]
fn disable_browser_keys(app: &tauri::App) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
    use windows_core::Interface;

    let Some(window) = app.get_webview_window("main") else {
        eprintln!("hive-app: no main window to turn browser keys off");
        return;
    };
    let result = window.with_webview(|webview| {
        // SAFETY: COM calls on the live controller, on the webview's own thread.
        let result = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.Settings())
                .and_then(|settings| settings.cast::<ICoreWebView2Settings3>())
                .and_then(|settings| settings.SetAreBrowserAcceleratorKeysEnabled(false))
        };
        if let Err(error) = result {
            eprintln!("hive-app: could not turn browser keys off: {error}");
        }
    });
    if let Err(error) = result {
        eprintln!("hive-app: could not turn browser keys off: {error}");
    }
}

/// Windows toasts as the installed app (13.5); a click runs `click` on the toast's thread. Silent:
/// Hive plays its own tone.
#[cfg(windows)]
fn notifier(
    app: &tauri::App,
) -> impl Fn(&str, &str, hive_lib::Click) -> Result<(), String> + Send + Sync + 'static {
    use tauri_winrt_notification::Toast;
    let identifier = &app.config().identifier;
    let id = hive_lib::notifier(tauri::is_dev(), identifier, Toast::POWERSHELL_APP_ID).to_owned();
    move |title: &str, body: &str, click: hive_lib::Click| {
        Toast::new(&id)
            .title(title)
            .text1(body)
            .sound(None)
            .on_activated(move |_| {
                click();
                Ok(())
            })
            .show()
            .map_err(|error| error.to_string())
    }
}

/// macOS notifications (13.5, 19.10): the notification center's, or the plugin's in a
/// development build (`hive_lib::bundle_notifier` chooses).
#[cfg(target_os = "macos")]
fn notifier(app: &tauri::App) -> Box<hive_lib::Notifier> {
    let center = hive_lib::macos::CENTER;
    let class = hive_lib::macos::DELEGATE_CLASS;
    hive_lib::bundle_notifier(
        std::env::current_exe().ok().as_deref(),
        || Box::new(plugin_notifier(app)),
        move |id, title, body| hive_lib::macos::post(center, id, title, body),
        |clicked| hive_lib::macos::receive_clicks(center, class, clicked),
        &mut std::io::stderr(),
    )
}

/// Linux (development only): the notification plugin's, which reports no click.
#[cfg(not(any(windows, target_os = "macos")))]
fn notifier(
    app: &tauri::App,
) -> impl Fn(&str, &str, hive_lib::Click) -> Result<(), String> + Send + Sync + 'static {
    plugin_notifier(app)
}

/// The notification plugin's notifications, which report no click.
#[cfg(not(windows))]
fn plugin_notifier(
    app: &tauri::App,
) -> impl Fn(&str, &str, hive_lib::Click) -> Result<(), String> + Send + Sync + 'static {
    use tauri_plugin_notification::NotificationExt;
    let app = app.handle().clone();
    move |title: &str, body: &str, _: hive_lib::Click| {
        let builder = app.notification().builder().title(title).body(body);
        builder.show().map_err(|error| error.to_string())
    }
}

/// The previewed page's side of pointing at an element (38.14): the window's webview, asked on
/// the main thread.
#[cfg(target_os = "macos")]
struct Preview(tauri::AppHandle, hive_lib::picker::Means);

#[cfg(target_os = "macos")]
impl hive_lib::picker::Preview for Preview {
    fn run(&self, world: hive_lib::picker::World, script: String, done: hive_lib::picker::Reply) {
        let means = self.1;
        let Some(window) = self.0.webview_windows().into_values().next() else {
            return;
        };
        // Not asked: `done` is dropped, and with it the question.
        let _ = window.with_webview(move |webview| {
            // SAFETY: the window's WKWebView, on the main thread (`with_webview`).
            unsafe { hive_lib::macos::ask_preview(webview.inner(), means, world, &script, done) }
        });
    }
}

/// Opens a file with its default app; on macOS, with the text editor when no app claims its type
/// (D21.1).
#[cfg(target_os = "macos")]
fn open_file() -> impl Fn(&str) -> Result<(), String> + Send + Sync + 'static {
    hive_lib::mac_open("/usr/bin/open".into())
}

/// Opens a file with its default app (the opener plugin).
#[cfg(not(target_os = "macos"))]
fn open_file() -> impl Fn(&str) -> Result<(), String> + Send + Sync + 'static {
    |path: &str| tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
}

fn text(error: tauri::Error) -> String {
    error.to_string()
}

/// `hive_lib::menu::MENUS` as Tauri's menu (17.13), as `hive_lib::menu::build` lays it out.
#[cfg(target_os = "macos")]
fn app_menu(app: &tauri::AppHandle) -> Result<Menu<tauri::Wry>, String> {
    let menu = Menu::new(app).map_err(text)?;
    let (items, submenu) = (Vec::new(), None);
    let mut bar = MenuBar {
        app,
        menu,
        items,
        submenu,
    };
    hive_lib::menu::build(&mut bar)?;
    Ok(bar.menu)
}

/// Tauri's side of `hive_lib::menu::MenuBuilder`: the menu bar, the items of the menu being
/// made, and the menu just made.
#[cfg(target_os = "macos")]
struct MenuBar<'a> {
    app: &'a tauri::AppHandle,
    menu: Menu<tauri::Wry>,
    items: Vec<Box<dyn IsMenuItem<tauri::Wry>>>,
    submenu: Option<Submenu<tauri::Wry>>,
}

#[cfg(target_os = "macos")]
impl MenuBar<'_> {
    fn push(
        &mut self,
        item: tauri::Result<impl IsMenuItem<tauri::Wry> + 'static>,
    ) -> Result<(), String> {
        self.items.push(Box::new(item.map_err(text)?));
        Ok(())
    }

    fn made(&self) -> Result<&Submenu<tauri::Wry>, String> {
        self.submenu
            .as_ref()
            .ok_or_else(|| "no menu made yet".into())
    }
}

/// `MenuBuilder`'s method for each of AppKit's items named as Tauri names it: it adds
/// `PredefinedMenuItem::<name>`.
#[cfg(target_os = "macos")]
macro_rules! predefined {
    ($($name:ident),*) => {$(
        fn $name(&mut self) -> Result<(), String> {
            self.push(P::$name(self.app, None))
        }
    )*};
}

#[cfg(target_os = "macos")]
impl hive_lib::menu::MenuBuilder for MenuBar<'_> {
    fn item(
        &mut self,
        id: &'static str,
        text: &'static str,
        keys: Option<&'static str>,
    ) -> Result<(), String> {
        self.push(MenuItem::with_id(self.app, id, text, true, keys))
    }

    fn separator(&mut self) -> Result<(), String> {
        self.push(P::separator(self.app))
    }

    fn about(&mut self) -> Result<(), String> {
        self.push(P::about(self.app, None, Some(AboutMetadata::default())))
    }

    predefined!(
        services,
        hide,
        hide_others,
        show_all,
        undo,
        redo,
        cut,
        copy,
        paste,
        select_all,
        fullscreen,
        minimize,
        maximize
    );

    fn submenu(&mut self, title: &'static str) -> Result<(), String> {
        let items = std::mem::take(&mut self.items);
        let refs: Vec<&dyn IsMenuItem<tauri::Wry>> = items.iter().map(|item| &**item).collect();
        let submenu = Submenu::with_items(self.app, title, true, &refs).map_err(text)?;
        self.submenu = Some(submenu);
        Ok(())
    }

    fn window_menu(&mut self) -> Result<(), String> {
        self.made()?.set_as_windows_menu_for_nsapp().map_err(text)
    }

    fn help_menu(&mut self) -> Result<(), String> {
        self.made()?.set_as_help_menu_for_nsapp().map_err(text)
    }

    fn append(&mut self) -> Result<(), String> {
        self.menu.append(self.made()?).map_err(text)
    }
}

/// The app menu's accelerators (28.7): Tauri's side of `hive_lib::menu::MenuKeys`.
#[cfg(target_os = "macos")]
struct AppMenu(tauri::AppHandle);

#[cfg(target_os = "macos")]
impl hive_lib::menu::MenuKeys for AppMenu {
    fn post(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), String> {
        self.0.run_on_main_thread(job).map_err(|e| e.to_string())
    }

    fn submenus(&self) -> Result<Vec<Box<dyn hive_lib::menu::Submenu>>, String> {
        let menu = self.0.menu().ok_or("the app has no menu")?;
        let items = menu.items().map_err(|e| e.to_string())?;
        let submenus = items
            .into_iter()
            .filter_map(|item| item.as_submenu().cloned());
        Ok(submenus.map(|s| Box::new(AppSubmenu(s)) as _).collect())
    }
}

#[cfg(target_os = "macos")]
struct AppSubmenu(tauri::menu::Submenu<tauri::Wry>);

#[cfg(target_os = "macos")]
impl hive_lib::menu::Submenu for AppSubmenu {
    fn set(&self, id: &str, keys: Option<&str>) -> Option<Result<(), String>> {
        let item = self.0.get(id)?.as_menuitem().cloned()?;
        Some(item.set_accelerator(keys).map_err(|e| e.to_string()))
    }
}

/// The menu bar icon (17.22): Tauri's side of `hive_lib::tray::Host`, which `hive_lib::tray`
/// drives.
struct AppTray(tauri::AppHandle);

impl tray::Host for AppTray {
    type Shown = TrayIcon;
    type Menu = Menu<tauri::Wry>;

    fn find(&self) -> Option<TrayIcon> {
        self.0.tray_by_id(tray::TRAY)
    }

    fn remove(&self) {
        self.0.remove_tray_by_id(tray::TRAY);
    }

    fn menu(&self) -> Result<Menu<tauri::Wry>, String> {
        Menu::new(&self.0).map_err(text)
    }

    fn item(&self, menu: &Self::Menu, id: &str, label: &str, enabled: bool) -> Result<(), String> {
        let item = MenuItem::with_id(&self.0, id, label, enabled, None::<&str>).map_err(text)?;
        menu.append(&item).map_err(text)
    }

    fn separator(&self, menu: &Self::Menu) -> Result<(), String> {
        let item = PredefinedMenuItem::separator(&self.0).map_err(text)?;
        menu.append(&item).map_err(text)
    }

    fn set_icon(&self, shown: &TrayIcon, icon: tray::Icon) -> Result<(), String> {
        let image = Image::new_owned(icon.rgba, tray::SIZE, tray::SIZE);
        match icon.template {
            true => shown.set_icon_templated(Some(image)),
            false => shown.set_icon(Some(image)),
        }
        .map_err(text)
    }

    fn set_tooltip(&self, shown: &TrayIcon, tooltip: String) -> Result<(), String> {
        shown.set_tooltip(Some(tooltip)).map_err(text)
    }

    fn set_menu(&self, shown: &TrayIcon, menu: Self::Menu) -> Result<(), String> {
        shown.set_menu(Some(menu)).map_err(text)
    }

    fn create(&self, icon: tray::Icon, tooltip: String, menu: Self::Menu) -> Result<(), String> {
        let image = Image::new_owned(icon.rgba, tray::SIZE, tray::SIZE);
        let builder = TrayIconBuilder::with_id(tray::TRAY);
        let builder = match icon.template {
            true => builder.icon_templated(image),
            false => builder.icon(image),
        };
        builder
            .tooltip(tooltip)
            .menu(&menu)
            .show_menu_on_left_click(true)
            .on_menu_event(|app, event| {
                let _ = tray::chosen(app, &app.state::<hive_lib::Hive>(), event.id().as_ref());
            })
            .build(&self.0)
            .map(drop)
            .map_err(text)
    }
}
