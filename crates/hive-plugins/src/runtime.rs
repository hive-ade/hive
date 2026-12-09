//! A plugin's component in `wasmtime` (spike §4.2, §4.6): compiled once ([`Runtime`]), then
//! instantiated in a store of its own ([`Instance`]) as often as a trap leaves the last one
//! unusable. The engine ticks its epoch every [`TICK`] on a thread of its own, and at each tick
//! the guest looks at the clock: a call past its deadline traps wherever the guest loops (by the
//! clock, so a thread that sleeps late never stretches it); the store's [`Budget`] caps all the
//! instance's memories together at [`MEMORY_LIMIT`]. WASI is linked with an empty context: no folders, sockets, name lookups,
//! environment, arguments or input; the guest's output goes to the process's error output, which
//! the service keeps as the plugin's log.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hive_protocol::plugin::host::{Answer, PluginCall, PluginContext, PluginEvent};
use serde_json::Value as Json;
use wasmtime::component::{Component, HasData, HasSelf, Linker, Resource, ResourceTable};
use wasmtime::{Config, Engine, ResourceLimiter, Store, Trap, UpdateDeadline};
use wasmtime_wasi::clocks::{WasiClocksCtxView, WasiClocksView};
use wasmtime_wasi::p2::DynPollable;
use wasmtime_wasi::p2::bindings::clocks::monotonic_clock;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::bindings::hive::plugin::types::{Agent, Context, Event};
use crate::bindings::{Plugin, PluginPre};
use crate::net::Net;

/// The most linear memory an instance may have, all its memories together (128 MiB): past it
/// `memory.grow` fails.
pub const MEMORY_LIMIT: usize = 128 << 20;
/// The most table elements, all its tables together.
pub const TABLE_LIMIT: usize = 100_000;
/// The most core instances, memories and tables of an instance: a Rust component has a few
/// of each.
pub const INSTANCES: usize = 16;
pub const MEMORIES: usize = 4;
pub const TABLES: usize = 8;

/// What an instance's memories and tables take, all together, within [`MEMORY_LIMIT`] and
/// [`TABLE_LIMIT`] (`wasmtime`'s own limits count each memory on its own). A growth it approved
/// that then fails (past the memory's own maximum, or the system's) is given back, so a guest
/// cannot inflate its count by failing growths.
#[derive(Debug, Default)]
pub struct Budget {
    memory: usize,
    elements: usize,
    /// What the last approved growth of a memory, and of a table, added.
    memory_added: usize,
    elements_added: usize,
}

/// `used` with one of its parts grown from `current` to `desired`, if that stays within `limit`
/// and the part's own `maximum`.
fn grown(
    used: usize,
    (current, desired): (usize, usize),
    maximum: Option<usize>,
    limit: usize,
) -> Option<usize> {
    let after = used.saturating_sub(current).saturating_add(desired);
    (after <= limit && maximum.is_none_or(|most| desired <= most)).then_some(after)
}

impl ResourceLimiter for Budget {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let after = grown(self.memory, (current, desired), maximum, MEMORY_LIMIT);
        self.memory_added = after.map_or(0, |after| after.saturating_sub(self.memory));
        self.memory = after.unwrap_or(self.memory);
        Ok(after.is_some())
    }

    fn memory_grow_failed(&mut self, _: wasmtime::Error) -> wasmtime::Result<()> {
        self.memory = self
            .memory
            .saturating_sub(std::mem::take(&mut self.memory_added));
        Ok(())
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let after = grown(self.elements, (current, desired), maximum, TABLE_LIMIT);
        self.elements_added = after.map_or(0, |after| after.saturating_sub(self.elements));
        self.elements = after.unwrap_or(self.elements);
        Ok(after.is_some())
    }

    fn table_grow_failed(&mut self, _: wasmtime::Error) -> wasmtime::Result<()> {
        self.elements = self
            .elements
            .saturating_sub(std::mem::take(&mut self.elements_added));
        Ok(())
    }

    fn instances(&self) -> usize {
        INSTANCES
    }

    fn tables(&self) -> usize {
        TABLES
    }

    fn memories(&self) -> usize {
        MEMORIES
    }
}
/// How often the engine's epoch moves on, and a running guest looks at its deadline.
pub const TICK: Duration = Duration::from_millis(10);
/// The most characters of a trap's message passed on.
pub const ERROR_CHARS: usize = 300;

/// What a plugin's host calls go to: the service, over the frames ([`crate::serve::Link`]).
pub trait Host: Send {
    /// The host call `call` with `args`, as the service answered it; `Err` when the service
    /// could not be asked (the frames broke), which traps the guest.
    fn call(&mut self, call: &str, args: Json) -> Result<Answer, String>;
}

/// The host of every instance of a process: one at a time calls it.
pub type Shared = Arc<Mutex<dyn Host>>;

/// What a store holds: the empty WASI context, the limits, the host, the requests, what the
/// running call was granted of `network`, and when it (or the start) must end.
pub struct Guest {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: Budget,
    pub(crate) host: Shared,
    pub(crate) net: Arc<Mutex<Net>>,
    pub(crate) network: Vec<String>,
    pub(crate) deadline: Instant,
}

impl Guest {
    /// A store's data: the empty WASI context, host calls to `host`, requests made with `net`;
    /// its start has a render's deadline (it may loop too).
    pub(crate) fn new(host: Shared, net: Arc<Mutex<Net>>) -> Self {
        let mut wasi = WasiCtx::builder();
        // Its output is the plugin's log, never the frames on stdout.
        wasi.stdout(std::io::stderr())
            .stderr(std::io::stderr())
            .allow_tcp(false)
            .allow_udp(false)
            .allow_ip_name_lookup(false);
        Guest {
            wasi: wasi.build(),
            table: ResourceTable::new(),
            limits: Budget::default(),
            host,
            net,
            network: Vec::new(),
            deadline: Instant::now() + hive_protocol::plugin::host::RENDER_DEADLINE,
        }
    }
}

impl WasiView for Guest {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// WASI's monotonic clock, whose waits never outlast the running call (31.2g): a guest asleep
/// in a WASI call runs no code to see its deadline, so a sleep or a poll on the clock is cut at
/// what is left of the call, and the guest is stopped as soon as it runs again.
struct Clamped<'a> {
    clocks: WasiClocksCtxView<'a>,
    left: Duration,
}

impl monotonic_clock::Host for Clamped<'_> {
    fn now(&mut self) -> wasmtime::Result<u64> {
        self.clocks.now()
    }

    fn resolution(&mut self) -> wasmtime::Result<u64> {
        self.clocks.resolution()
    }

    fn subscribe_instant(&mut self, when: u64) -> wasmtime::Result<Resource<DynPollable>> {
        let now = self.clocks.now()?;
        self.subscribe_duration(when.saturating_sub(now))
    }

    fn subscribe_duration(&mut self, nanos: u64) -> wasmtime::Result<Resource<DynPollable>> {
        let left = u64::try_from(self.left.as_nanos()).unwrap_or(u64::MAX);
        self.clocks.subscribe_duration(nanos.min(left))
    }
}

/// [`Clamped`] as the linker's data.
struct ClampedClock;

impl HasData for ClampedClock {
    type Data<'a> = Clamped<'a>;
}

/// A guest's monotonic clock, its waits cut at its deadline.
fn clamped(guest: &mut Guest) -> Clamped<'_> {
    let left = guest.deadline.saturating_duration_since(Instant::now());
    Clamped {
        clocks: guest.clocks(),
        left,
    }
}

/// The shared types: nothing to call.
impl crate::bindings::hive::plugin::types::Host for Guest {}

/// `text` on one line, cut at [`ERROR_CHARS`] characters.
pub fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(ERROR_CHARS) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// `error` with its causes, on one line.
fn said(error: &wasmtime::Error) -> String {
    one_line(&format!("{error:#}"))
}

/// [`said`] of an error given away (for `map_err`).
fn text(error: wasmtime::Error) -> String {
    said(&error)
}

/// The address space a linear memory keeps for growing in place (16 MiB): past it, it moves.
const GROWTH: u64 = 16_777_216;

/// The engine every plugin runs in: epoch interruption, and linear memories that reserve little
/// more address space than they use (the process's own limit counts address space on Linux):
/// no guard pages (bounds are checked in the code instead) and [`GROWTH`] to grow into.
fn engine() -> wasmtime::Result<Engine> {
    let mut config = Config::new();
    config
        .epoch_interruption(true)
        .memory_reservation(0)
        .memory_guard_size(0)
        .memory_reservation_for_growth(GROWTH)
        .guard_before_linear_memory(false);
    Engine::new(&config)
}

/// Moves `engine`'s epoch on every [`TICK`] until the engine is dropped.
fn tick(engine: &Engine) {
    let weak = engine.weak();
    std::thread::spawn(move || {
        while let Some(engine) = weak.upgrade() {
            engine.increment_epoch();
            drop(engine);
            std::thread::sleep(TICK);
        }
    });
}

/// A plugin's component, compiled and checked against the world.
pub struct Runtime {
    engine: Engine,
    pre: PluginPre<Guest>,
    /// The requests of every instance, held to one rate.
    net: Arc<Mutex<Net>>,
}

impl Runtime {
    /// The component `wasm`, compiled (nothing of it runs) and checked: every import one Hive
    /// gives (the `hive:plugin` world's, or WASI's), every export of the world there, each of
    /// its type. `Err` says why not, on one line.
    pub fn new(wasm: &[u8]) -> Result<Runtime, String> {
        let engine = engine().map_err(text)?;
        let component = Component::new(&engine, wasm)
            .map_err(|e| format!("it is not a WebAssembly component: {}", said(&e)))?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(text)?;
        // Its clock instead of WASI's own: waits cut at the call's deadline.
        linker.allow_shadowing(true);
        monotonic_clock::add_to_linker::<Guest, ClampedClock>(&mut linker, clamped)
            .map_err(text)?;
        linker.allow_shadowing(false);
        Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |guest| guest).map_err(text)?;
        let pre = linker
            .instantiate_pre(&component)
            .map_err(|e| format!("an import Hive does not give: {}", said(&e)))?;
        let pre = PluginPre::new(pre)
            .map_err(|e| format!("an export of the plugin world is missing: {}", said(&e)))?;
        tick(&engine);
        let net = Arc::new(Mutex::new(Net::default()));
        Ok(Runtime { engine, pre, net })
    }

    /// Its requests made with `net` instead of the system's resolver.
    pub fn with_net(mut self, net: Net) -> Self {
        self.net = Arc::new(Mutex::new(net));
        self
    }

    /// A new instance whose host calls go to `host`; `Err` when it could not start (its start
    /// trapped, or it needs more memory than [`MEMORY_LIMIT`]).
    pub fn instance(&self, host: Shared) -> Result<Instance, String> {
        let guest = Guest::new(host, self.net.clone());
        let mut store = Store::new(&self.engine, guest);
        store.limiter(|guest| &mut guest.limits);
        // Nothing left of the deadline: stopped; else looked at again at the next tick.
        store.epoch_deadline_callback(|state| {
            let left = state
                .data()
                .deadline
                .saturating_duration_since(Instant::now());
            match left.is_zero() {
                true => Ok(UpdateDeadline::Interrupt),
                false => Ok(UpdateDeadline::Continue(1)),
            }
        });
        store.set_epoch_deadline(1);
        let plugin = self
            .pre
            .instantiate(&mut store)
            .map_err(|e| format!("it did not start: {}", said(&e)))?;
        Ok(Instance { store, plugin })
    }
}

/// A running instance of the plugin.
pub struct Instance {
    store: Store<Guest>,
    plugin: Plugin,
}

impl Instance {
    /// The hosts its calls from now on may reach (`network`, 31.2g).
    pub fn grant(&mut self, network: Vec<String>) {
        self.store.data_mut().network = network;
    }

    /// Runs `call` within its deadline. A [`Answer::Trap`] or [`Answer::Timeout`] leaves the
    /// instance unusable: the next call needs a new one.
    pub fn call(&mut self, call: &PluginCall) -> Answer {
        let deadline = call.deadline();
        self.store.data_mut().deadline = Instant::now() + deadline;
        self.store.set_epoch_deadline(1);
        let (plugin, store) = (&self.plugin, &mut self.store);
        let done = match call {
            PluginCall::RunCommand { command, context } => plugin
                .call_run_command(store, command, &wit_context(context))
                .map(|done| done.map(|()| Json::Null)),
            PluginCall::RenderView { view, context } => plugin
                .call_render_view(store, view, &wit_context(context))
                .map(|done| done.map(Json::String)),
            PluginCall::OnAction {
                view,
                action,
                context,
            } => plugin
                .call_on_action(store, view, action, &wit_context(context))
                .map(|done| done.map(|()| Json::Null)),
            PluginCall::OnEvent { event, context } => plugin
                .call_on_event(store, &wit_event(event), &wit_context(context))
                .map(|done| done.map(|()| Json::Null)),
        };
        match done {
            Ok(Ok(value)) => Answer::Value(value),
            Ok(Err(why)) => Answer::Error(one_line(&why)),
            Err(error) if error.downcast_ref::<Trap>() == Some(&Trap::Interrupt) => {
                Answer::Timeout(format!("{deadline:?}"))
            }
            Err(error) => Answer::Trap(text(error)),
        }
    }
}

fn wit_context(context: &PluginContext) -> Context {
    Context {
        host: context.host.clone(),
        worktree: context.worktree.clone(),
    }
}

fn wit_event(event: &PluginEvent) -> Event {
    match event {
        PluginEvent::WorktreeShown => Event::WorktreeShown,
        PluginEvent::FileSaved { path } => Event::FileSaved(path.clone()),
        PluginEvent::AgentState { agent } => Event::AgentState(Agent {
            id: agent.id.clone(),
            state: agent.state.clone(),
            title: agent.title.clone(),
            activity: agent.activity.clone(),
        }),
        PluginEvent::Timer => Event::Timer,
    }
}

#[cfg(test)]
mod tests;
