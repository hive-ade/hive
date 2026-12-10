//! `hive-plugin` (31.2j, `docs/spike/plugins.md` §8): the crate a Hive plugin's code is written
//! with. A plugin is a WebAssembly component of the `hive:plugin@1.0.0` world
//! (`crates/hive-plugins/wit/plugin.wit`), built for `wasm32-wasip2`; this crate holds that
//! world's bindings (`wit-bindgen`) behind a plain Rust API:
//!
//! - [`Plugin`], the trait a plugin implements: its commands, views, status items, actions and
//!   events. [`export!`] makes a type that implements it the component's exports.
//! - [`view`]: the builders of what a view and a status item show.
//! - [`host`]: what Hive does for a plugin (files, `https`, programs, agents, notifications,
//!   settings, storage, renders), each checked against what the user granted it.
//! - `testing` (on every target but WebAssembly): a fake host, so a plugin's own `cargo test`
//!   runs natively, without Hive.
//!
//! The manifest, every contribution, permission and limit, and a worked example (also
//! `examples/todos.rs`) are in `docs/plugins.md`. Plugins depend on this crate by a Git tag of
//! Hive's repository (Q13), not through crates.io.

pub mod host;
#[cfg(not(target_family = "wasm"))]
pub mod testing;
pub mod view;

pub use __private::bindings::hive::plugin::types::{Agent, Context, Error, Event};
pub use view::{Status, View};

/// A host call's [`Error`] in words, so `?` passes it on as a plugin's own `Err` (which Hive
/// shows the user): "not granted", "not supported here", "timed out", or why it failed.
impl From<Error> for String {
    fn from(error: Error) -> String {
        match error {
            Error::Denied => "not granted".to_owned(),
            Error::Unsupported => "not supported here".to_owned(),
            Error::Timeout => "timed out".to_owned(),
            Error::Failed(why) => why,
        }
    }
}

/// A plugin's code: what Hive calls when the user runs one of its commands, shows one of its
/// views or status items, clicks one of its buttons, or when an event it subscribed to happens.
/// Each answers `Err` with why it could not, on one line, which Hive shows the user ("<plugin>:
/// <why>"). Hive calls one at a time; a render or an event has 2 s, a command or an action 30 s.
///
/// What a plugin does not contribute it need not write: each method's default says there is no
/// such command, view, status item, action or event handler.
pub trait Plugin {
    /// The user ran the command `id` of the manifest's `commands` (one without `view`).
    fn run_command(&mut self, id: &str, context: &Context) -> Result<(), String> {
        let _ = context;
        Err(format!("no command {id}"))
    }

    /// What the view `id` of the manifest's `views` shows now.
    fn render_view(&mut self, id: &str, context: &Context) -> Result<View, String> {
        let _ = context;
        Err(format!("no view {id}"))
    }

    /// What the status item `id` of the manifest's `status` shows now.
    fn render_status(&mut self, id: &str, context: &Context) -> Result<Status, String> {
        let _ = context;
        Err(format!("no status item {id}"))
    }

    /// The user clicked a button of the view `view`: a [`view::Button`]'s `action`, or a
    /// [`view::Row`] action's `id`. Hive renders the view again after it.
    fn on_action(&mut self, view: &str, action: &str, context: &Context) -> Result<(), String> {
        let _ = context;
        Err(format!("no action {action} in the view {view}"))
    }

    /// Something the manifest's `events` subscribed to happened.
    fn on_event(&mut self, event: &Event, context: &Context) -> Result<(), String> {
        let _ = (event, context);
        Err("no events handled".to_owned())
    }
}

/// Makes `$plugin`, a type that implements [`Plugin`] and [`Default`], the exports of the
/// component this crate is built into: one value of it, made at the first call, answers every
/// call (so it may keep what it learnt between calls). Write it once, in the plugin's `lib.rs`.
/// On any target but WebAssembly it exports nothing, so the plugin's tests build natively; it
/// still uses the type as the exports would, so a native build finds none of it unused.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        #[cfg(not(target_family = "wasm"))]
        const _: () = {
            let _ = <$plugin as ::core::default::Default>::default;
            let _ = $crate::__private::render_view::<$plugin>;
        };

        #[cfg(target_family = "wasm")]
        const _: () = {
            ::std::thread_local! {
                static PLUGIN: ::core::cell::RefCell<$plugin> =
                    ::core::cell::RefCell::new(<$plugin as ::core::default::Default>::default());
            }

            struct HivePluginExports;

            impl $crate::__private::Guest for HivePluginExports {
                fn run_command(
                    id: ::std::string::String,
                    context: $crate::Context,
                ) -> ::core::result::Result<(), ::std::string::String> {
                    PLUGIN.with_borrow_mut(|plugin| {
                        $crate::__private::run_command(plugin, id, context)
                    })
                }

                fn render_view(
                    id: ::std::string::String,
                    context: $crate::Context,
                ) -> ::core::result::Result<
                    ::std::vec::Vec<$crate::view::ViewItem>,
                    ::std::string::String,
                > {
                    PLUGIN.with_borrow_mut(|plugin| {
                        $crate::__private::render_view(plugin, id, context)
                    })
                }

                fn render_status(
                    id: ::std::string::String,
                    context: $crate::Context,
                ) -> ::core::result::Result<$crate::Status, ::std::string::String> {
                    PLUGIN.with_borrow_mut(|plugin| {
                        $crate::__private::render_status(plugin, id, context)
                    })
                }

                fn on_action(
                    view: ::std::string::String,
                    action: ::std::string::String,
                    context: $crate::Context,
                ) -> ::core::result::Result<(), ::std::string::String> {
                    PLUGIN.with_borrow_mut(|plugin| {
                        $crate::__private::on_action(plugin, view, action, context)
                    })
                }

                fn on_event(
                    event: $crate::Event,
                    context: $crate::Context,
                ) -> ::core::result::Result<(), ::std::string::String> {
                    PLUGIN.with_borrow_mut(|plugin| {
                        $crate::__private::on_event(plugin, event, context)
                    })
                }
            }

            $crate::__private::bindings::export_bindings!(
                HivePluginExports with_types_in $crate::__private::bindings
            );
        };
    };
}

/// What [`export!`] expands to uses: not part of the API.
#[doc(hidden)]
pub mod __private {
    use crate::view::ViewItem;
    use crate::{Context, Event, Plugin, Status};

    /// The bindings of the `hive:plugin` world. Natively, of its types and imports only: nothing
    /// native calls the exports' glue, whose functions of many arguments only a component has.
    /// On one line: coverage counts each generated function's lines, and none runs them all.
    pub mod bindings {
        #[cfg(target_family = "wasm")]
        wit_bindgen::generate!({ path: "../hive-plugins/wit", world: "plugin", pub_export_macro: true, export_macro_name: "export_bindings", default_bindings_module: "hive_plugin::__private::bindings", additional_derives: [PartialEq] });
        #[cfg(not(target_family = "wasm"))]
        wit_bindgen::generate!({ path: "../hive-plugins/wit", inline: "package hive:native; world native { import hive:plugin/host@1.0.0; }", world: "hive:native/native", generate_all, additional_derives: [PartialEq] });
    }

    #[cfg(target_family = "wasm")]
    pub use bindings::Guest;

    pub fn run_command<P: Plugin>(
        plugin: &mut P,
        id: String,
        context: Context,
    ) -> Result<(), String> {
        plugin.run_command(&id, &context)
    }

    /// The view's nodes as the world returns them: a flat list, each after its parent.
    pub fn render_view<P: Plugin>(
        plugin: &mut P,
        id: String,
        context: Context,
    ) -> Result<Vec<ViewItem>, String> {
        plugin
            .render_view(&id, &context)
            .map(crate::View::into_items)
    }

    pub fn render_status<P: Plugin>(
        plugin: &mut P,
        id: String,
        context: Context,
    ) -> Result<Status, String> {
        plugin.render_status(&id, &context)
    }

    pub fn on_action<P: Plugin>(
        plugin: &mut P,
        view: String,
        action: String,
        context: Context,
    ) -> Result<(), String> {
        plugin.on_action(&view, &action, &context)
    }

    pub fn on_event<P: Plugin>(
        plugin: &mut P,
        event: Event,
        context: Context,
    ) -> Result<(), String> {
        plugin.on_event(&event, &context)
    }
}

#[cfg(test)]
mod tests;
