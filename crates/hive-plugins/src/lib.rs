//! `hive-plugins` (31.2f, `docs/spike/plugins.md` §4): the process that runs one plugin's code,
//! a WebAssembly component of the `hive:plugin@1.0.0` world (`wit/plugin.wit`). The service
//! starts one per plugin in use (`hive::plugins::host`), so whatever the plugin, or `wasmtime`
//! itself, does ends at worst this process, never a terminal.
//!
//! Inside, one `wasmtime` engine with epoch interruption ([`runtime`]): each call has its
//! deadline, the instance's memory its cap, and the component's WASI imports an empty context
//! (no folders, sockets, environment or arguments). Every effect is a host call ([`calls`]): to
//! the service over the frames of [`serve`], which checks it against what the user granted, or
//! an `https` request made here ([`net`]) within the `network` the service granted the call.
//!
//! `hive-plugins host <id> <plugin.wasm>` serves the plugin on stdin and stdout;
//! `hive-plugins check <plugin.wasm>` says whether a component fits the world, running nothing
//! of it (spike §7.1).
//!
//! `hive-plugins fetch <folder> <download…>` (38.21a) runs no plugin: it downloads one language
//! server, checks it and unpacks it ([`fetch`]), so the service itself does no network.

pub mod calls;
pub mod cli;
pub mod fetch;
pub mod net;
pub mod runtime;
pub mod serve;

#[cfg(test)]
#[path = "../tests/support/components.rs"]
mod components;

#[cfg(test)]
#[path = "../tests/support/https.rs"]
mod https;

/// `f` on a thread of its own, failing the test past 20 s: a deadline that never comes (or a
/// loop a change makes endless) fails it instead of hanging it.
#[cfg(test)]
fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(std::time::Duration::from_secs(20))
        .expect("not done within 20 s")
}

/// The bindings of `wit/plugin.wit`, the API every plugin is built against (spike §8).
mod bindings {
    // On one line: coverage counts each generated function's lines, and none runs them all.
    wasmtime::component::bindgen!({ path: "wit", world: "plugin", imports: { default: trappable }, additional_derives: [PartialEq] });
}
