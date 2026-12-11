//! Plugin components for the tests, written in WAT (the component text format, turned into a
//! binary by the `wat` crate), so no WebAssembly toolchain is needed: each export runs the same
//! body of core instructions, which leaves the address of its `result` in memory (or a body of
//! its own, [`with`]).
//!
//! Memory: 0–95 zeros (`ok`: nothing, an empty view, an empty status), [`ERR`] at 96
//! `err("boom")`, 128 the text `hello`, 200 a host call's answer, 300 a view of one text node
//! that [`READ`] fills (its result at 400), 512–603 what `$verdict` answers, 1024 up a
//! [`Data`]; the allocator hands out from 32768 up.
//!
//! Every host call of the world but `list-agents` and `get-setting` is imported; `$verdict` turns a host call's result into the export's `err` of its outcome
//! (`ok`, `denied`, `unsupported`, `timeout`, or a failure's own text), so a test reads exactly
//! how a host call went from what the plugin answered.

use hive_protocol::plugin::view::{ButtonStyle, StatusItem, ViewItem, ViewNode};

/// `ok`: nothing, an empty view, or an empty status.
pub const OK: &str = "i32.const 0";
/// `err("boom")`.
pub const ERR: &str = "i32.const 96";
/// Never returns.
pub const HANG: &str = "(loop $l (br $l)) unreachable";
/// Traps.
pub const TRAP: &str = "unreachable";
/// Grows its memory 1 MiB at a time until refused, then answers `ok` if it was refused at
/// 128 MiB (2,048 pages), else traps.
pub const GROW: &str = "(drop (memory.grow (i32.const 15))) (block $full (loop $l (br_if $full (i32.eq (memory.grow (i32.const 16)) (i32.const -1))) (br $l))) (if (i32.eq (memory.size) (i32.const 2048)) (then (return (i32.const 0)))) unreachable";
/// Logs `hello` without end.
pub const FLOOD: &str =
    "(loop $l (call $log (i32.const 1) (i32.const 128) (i32.const 5)) (br $l)) unreachable";
/// Reads the monotonic clock and the environment (WASI), then answers `ok` if the environment
/// is empty, else `err("boom")`.
pub const WASI: &str = "(drop (call $now)) (call $env (i32.const 200)) (if (i32.load (i32.const 204)) (then (return (i32.const 96)))) i32.const 0";
/// Grows its memory to 100 MiB, then its second memory by 100 MiB more: answers `ok` when that
/// is refused (the instance's memories count together), else `err("boom")`.
pub const TWO_MEMORIES: &str = "(drop (memory.grow (i32.const 1599))) (if (i32.eq (call $grow2 (i32.const 1600)) (i32.const -1)) (then (return (i32.const 0)))) i32.const 96";
/// Logs `hello` (level info), then answers `ok`.
pub const LOG: &str = "(call $log (i32.const 1) (i32.const 128) (i32.const 5)) i32.const 0";
/// Sleeps 10 s in WASI (a clock's pollable, blocked on), then answers `ok`.
pub const SLEEP: &str = "(call $sleep (i64.const 10000000000)) i32.const 0";
/// Sleeps 10 s in WASI, again and again.
pub const SLEEPS: &str = "(loop $l (call $sleep (i64.const 10000000000)) (br $l)) unreachable";
/// Sleeps until 10 s from now in WASI, then answers `ok`.
pub const SLEEP_UNTIL: &str =
    "(call $sleep_until (i64.add (call $now) (i64.const 10000000000))) i32.const 0";
/// Sleeps 10 ms in WASI, then answers `ok`.
pub const NAP: &str = "(call $sleep (i64.const 10000000)) i32.const 0";
/// Reads the file `hello` of the call's worktree (`read-file`) and answers a render of one text
/// node, its text, or `err("boom")` when the host refused.
pub const READ: &str = "(call $read (local.get 6) (local.get 7) (i32.const 128) (i32.const 5) (i32.const 200)) (if (i32.load8_u (i32.const 200)) (then (return (i32.const 96)))) (i32.store (i32.const 312) (i32.load (i32.const 204))) (i32.store (i32.const 316) (i32.load (i32.const 208))) i32.const 400";
/// Asks Hive to render its view `hello` again (`refresh-view`), then answers `ok`, or
/// `err("boom")` when the host refused.
pub const REFRESH: &str = "(call $refresh (i32.const 128) (i32.const 5) (i32.const 200)) (if (i32.load8_u (i32.const 200)) (then (return (i32.const 96)))) i32.const 0";

/// The exports of the world, with their core parameters (every one an `i32`).
pub const EXPORTS: [(&str, usize); 5] = [
    ("run-command", 8),
    ("render-view", 8),
    ("render-status", 8),
    ("on-action", 10),
    ("on-event", 15),
];

/// Where a [`Data`] starts in memory.
const DATA: u32 = 1024;

/// Memory a component starts with, from 1024 up: renders and status items laid out as the
/// canonical ABI reads them, each answered from the address [`Data::items`] or
/// [`Data::status`] gives.
#[derive(Default)]
pub struct Data {
    bytes: Vec<u8>,
}

impl Data {
    /// `size` bytes aligned to `align`, zeroed: their address.
    fn alloc(&mut self, size: usize, align: usize) -> u32 {
        while !self.bytes.len().is_multiple_of(align) {
            self.bytes.push(0);
        }
        let at = DATA + self.bytes.len() as u32;
        self.bytes.resize(self.bytes.len() + size, 0);
        at
    }

    fn u8(&mut self, at: u32, value: u8) {
        self.bytes[(at - DATA) as usize] = value;
    }

    fn u32(&mut self, at: u32, value: u32) {
        let at = (at - DATA) as usize;
        self.bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// A string's address and length at `at`, its bytes placed.
    fn string(&mut self, at: u32, text: &str) {
        let ptr = self.alloc(text.len(), 1);
        let start = (ptr - DATA) as usize;
        self.bytes[start..start + text.len()].copy_from_slice(text.as_bytes());
        self.u32(at, ptr);
        self.u32(at + 4, text.len() as u32);
    }

    fn option(&mut self, at: u32, text: &Option<String>) {
        if let Some(text) = text {
            self.u8(at, 1);
            self.string(at + 4, text);
        }
    }

    fn strings(&mut self, at: u32, texts: &[String]) {
        let ptr = self.alloc(8 * texts.len(), 4);
        for (i, text) in texts.iter().enumerate() {
            self.string(ptr + 8 * i as u32, text);
        }
        self.u32(at, ptr);
        self.u32(at + 4, texts.len() as u32);
    }

    /// A node at `at`: its case, then its payload 4 bytes on (68 bytes in all).
    fn node(&mut self, at: u32, node: &ViewNode) {
        let p = at + 4;
        let case = match node {
            ViewNode::Section { title } => {
                self.string(p, title);
                0
            }
            ViewNode::List => 1,
            ViewNode::Row(row) => {
                self.string(p, &row.label);
                self.option(p + 8, &row.detail);
                self.option(p + 20, &row.icon);
                self.option(p + 32, &row.badge);
                self.option(p + 44, &row.state);
                let ptr = self.alloc(16 * row.actions.len(), 4);
                for (i, action) in row.actions.iter().enumerate() {
                    let at = ptr + 16 * i as u32;
                    self.string(at, &action.id);
                    self.string(at + 8, &action.label);
                }
                self.u32(p + 56, ptr);
                self.u32(p + 60, row.actions.len() as u32);
                2
            }
            ViewNode::Table { columns, rows } => {
                self.strings(p, columns);
                let ptr = self.alloc(8 * rows.len(), 4);
                for (i, row) in rows.iter().enumerate() {
                    self.strings(ptr + 8 * i as u32, row);
                }
                self.u32(p + 8, ptr);
                self.u32(p + 12, rows.len() as u32);
                3
            }
            ViewNode::Text { text } => {
                self.string(p, text);
                4
            }
            ViewNode::Markdown { text } => {
                self.string(p, text);
                5
            }
            ViewNode::Button {
                label,
                action,
                style,
            } => {
                self.string(p, label);
                self.string(p + 8, action);
                let style = match style {
                    ButtonStyle::Normal => 0,
                    ButtonStyle::Primary => 1,
                    ButtonStyle::Danger => 2,
                };
                self.u8(p + 16, style);
                6
            }
            ViewNode::Empty { message } => {
                self.string(p, message);
                7
            }
            ViewNode::Progress { label, value } => {
                self.string(p, label);
                if let Some(value) = value {
                    self.u8(p + 8, 1);
                    self.u8(p + 9, *value);
                }
                8
            }
        };
        self.u8(at, case);
    }

    /// `ok(items)` of a render: the address of its result.
    pub fn items(&mut self, items: &[ViewItem]) -> u32 {
        let list = self.alloc(76 * items.len(), 4);
        for (i, item) in items.iter().enumerate() {
            let at = list + 76 * i as u32;
            if let Some(parent) = item.parent {
                self.u8(at, 1);
                self.u32(at + 4, parent);
            }
            self.node(at + 8, &item.node);
        }
        let result = self.alloc(12, 4);
        self.u32(result + 4, list);
        self.u32(result + 8, items.len() as u32);
        result
    }

    /// `ok(status)` of a status item: the address of its result.
    pub fn status(&mut self, status: &StatusItem) -> u32 {
        let result = self.alloc(60, 4);
        self.string(result + 4, &status.text);
        self.option(result + 12, &status.icon);
        self.option(result + 24, &status.tooltip);
        self.option(result + 36, &status.state);
        self.option(result + 48, &status.command);
        result
    }

    /// `text` placed: its address and length.
    pub fn text(&mut self, text: &str) -> (u32, u32) {
        let ptr = self.alloc(text.len(), 1);
        let start = (ptr - DATA) as usize;
        self.bytes[start..start + text.len()].copy_from_slice(text.as_bytes());
        (ptr, text.len() as u32)
    }

    /// `ok` of a render of one table whose columns are the `columns` pointer pairs at
    /// `columns.0` and whose rows the `rows` pairs at `rows.0`, each a row's cells: none of it
    /// written here, so a body can make every one point at the same text.
    pub fn raw_table(&mut self, columns: (u32, u32), rows: (u32, u32)) -> u32 {
        let item = self.alloc(76, 4);
        self.u8(item + 8, 3);
        self.u32(item + 12, columns.0);
        self.u32(item + 16, columns.1);
        self.u32(item + 20, rows.0);
        self.u32(item + 24, rows.1);
        let result = self.alloc(12, 4);
        self.u32(result + 4, item);
        self.u32(result + 8, 1);
        result
    }

    /// `ok` of a render of one node of the text-like `case` (`0` a section, `4` a text, `5`
    /// Markdown, `7` an empty view) whose text is not written: the render's address, and where
    /// a body writes its text's address and length.
    pub fn raw_text(&mut self, case: u8) -> (u32, u32) {
        let item = self.alloc(76, 4);
        self.u8(item + 8, case);
        let result = self.alloc(12, 4);
        self.u32(result + 4, item);
        self.u32(result + 8, 1);
        (result, item + 12)
    }

    /// As a data segment of the component's memory.
    fn segment(&self) -> String {
        let escaped: String = self.bytes.iter().map(|b| format!("\\{b:02x}")).collect();
        format!("(data (i32.const {DATA}) \"{escaped}\")")
    }
}

/// A component whose every export runs `body`.
pub fn plugin(body: &str) -> Vec<u8> {
    build(body, &EXPORTS.map(|(name, _)| name), None, "")
}

/// A component with only the exports `exports`, each running `body`; `start` (a body of no
/// result) runs when it is instantiated; `import` is more of the component's imports.
pub fn build(body: &str, exports: &[&str], start: Option<&str>, import: &str) -> Vec<u8> {
    let body = |_: &str| body.to_owned();
    parse(&text(&body, exports, start, (import, ""), ""))
}

/// A component whose exports named in `bodies` run their own body, and every other `ok`, its
/// memory starting with `data`.
pub fn with(bodies: &[(&str, String)], data: &Data) -> Vec<u8> {
    let body = |name: &str| {
        let own = bodies.iter().find(|(export, _)| *export == name);
        own.map_or_else(|| OK.to_owned(), |(_, body)| body.clone())
    };
    let exports = EXPORTS.map(|(name, _)| name);
    parse(&text(&body, &exports, None, ("", ""), &data.segment()))
}

/// A component whose exports named in `bodies` run their own body, and every other `ok`; `funcs`
/// are more core functions its bodies may call, its memory starting with `data`.
pub fn hostile(bodies: &[(&str, String)], funcs: &str, data: &Data) -> Vec<u8> {
    let body = |name: &str| {
        let own = bodies.iter().find(|(export, _)| *export == name);
        own.map_or_else(|| OK.to_owned(), |(_, body)| body.clone())
    };
    let exports = EXPORTS.map(|(name, _)| name);
    parse(&text(&body, &exports, None, ("", funcs), &data.segment()))
}

fn parse(wat: &str) -> Vec<u8> {
    match wat::parse_str(wat) {
        Ok(bytes) => bytes,
        Err(e) => panic!("{e}\n{wat}"),
    }
}

fn text(
    body: &dyn Fn(&str) -> String,
    exports: &[&str],
    start: Option<&str>,
    (import, funcs): (&str, &str),
    data: &str,
) -> String {
    let mut core = String::new();
    let mut lifted = String::new();
    for (name, params) in EXPORTS.iter().filter(|(name, _)| exports.contains(name)) {
        let params = " i32".repeat(*params);
        let body = body(name);
        core.push_str(&format!(
            "(func (export \"{name}\") (param{params}) (result i32) {body})\n"
        ));
        let ty = match *name {
            "run-command" => "(param \"id\" string) (param \"context\" $context) (result $done)",
            "render-view" => "(param \"id\" string) (param \"context\" $context) (result $items)",
            "render-status" => "(param \"id\" string) (param \"context\" $context) (result $shown)",
            "on-action" => {
                "(param \"view\" string) (param \"action\" string) (param \"context\" $context) (result $done)"
            }
            _ => "(param \"event\" $event) (param \"context\" $context) (result $done)",
        };
        lifted.push_str(&format!(
            "(func (export \"{name}\") {ty} (canon lift (core func $main \"{name}\") (memory (core memory $libc \"memory\")) (realloc (core func $libc \"realloc\"))))\n"
        ));
    }
    let start = start
        .map(|body| format!("(func $start {body}) (start $start)"))
        .unwrap_or_default();
    format!(
        r#"(component $plugin
  (import "hive:plugin/types@1.0.0" (instance $types
    (type $c (record (field "host" (option string)) (field "worktree" (option string))))
    (export "context" (type (eq $c)))
    (type $a (record (field "id" string) (field "state" string) (field "title" string) (field "activity" string)))
    (export "agent" (type $agent (eq $a)))
    (type $e (variant (case "worktree-shown") (case "file-saved" string) (case "agent-state" $agent) (case "timer")))
    (export "event" (type (eq $e)))
    (type $ra (record (field "id" string) (field "label" string)))
    (export "row-action" (type $row-action (eq $ra)))
    (type $rw (record (field "label" string) (field "detail" (option string)) (field "icon" (option string)) (field "badge" (option string)) (field "state" (option string)) (field "actions" (list $row-action))))
    (export "row" (type $row (eq $rw)))
    (type $tb (record (field "columns" (list string)) (field "rows" (list (list string)))))
    (export "table" (type $table (eq $tb)))
    (type $bs (enum "normal" "primary" "danger"))
    (export "button-style" (type $button-style (eq $bs)))
    (type $bt (record (field "label" string) (field "action" string) (field "style" $button-style)))
    (export "button" (type $button (eq $bt)))
    (type $pg (record (field "label" string) (field "value" (option u8))))
    (export "progress" (type $progress (eq $pg)))
    (type $nd (variant (case "section" string) (case "list") (case "row" $row) (case "table" $table) (case "text" string) (case "markdown" string) (case "button" $button) (case "empty" string) (case "progress" $progress)))
    (export "node" (type $node (eq $nd)))
    (type $vi (record (field "parent" (option u32)) (field "node" $node)))
    (export "view-item" (type (eq $vi)))
    (type $st (record (field "text" string) (field "icon" (option string)) (field "tooltip" (option string)) (field "state" (option string)) (field "command" (option string))))
    (export "status" (type (eq $st)))
  ))
  (alias export $types "context" (type $context))
  (alias export $types "event" (type $event))
  (alias export $types "view-item" (type $view-item))
  (alias export $types "status" (type $status))
  (import "hive:plugin/host@1.0.0" (instance $host
    (type $level (enum "debug" "info" "warn" "error"))
    (export "level" (type $l (eq $level)))
    (export "log" (func (param "level" $l) (param "message" string)))
    (type $e (variant (case "denied") (case "unsupported") (case "timeout") (case "failed" string)))
    (export "error" (type $err (eq $e)))
    (export "read-file" (func (param "worktree" string) (param "path" string) (result (result string (error $err)))))
    (export "refresh-view" (func (param "id" string) (result (result (error $err)))))
    (type $de (record (field "name" string) (field "folder" bool)))
    (export "dir-entry" (type $dir-entry (eq $de)))
    (export "list-dir" (func (param "worktree" string) (param "path" string) (result (result (list $dir-entry) (error $err)))))
    (type $rq (record (field "method" string) (field "url" string) (field "headers" (list (tuple string string))) (field "body" (list u8))))
    (export "request" (type $request (eq $rq)))
    (type $rs (record (field "status" u16) (field "headers" (list (tuple string string))) (field "body" (list u8))))
    (export "response" (type $response (eq $rs)))
    (export "https-request" (func (param "request" $request) (result (result $response (error $err)))))
    (type $ot (record (field "status" (option s32)) (field "stdout" string) (field "stderr" string)))
    (export "output" (type $output (eq $ot)))
    (export "run" (func (param "program" string) (param "args" (list string)) (param "cwd" string) (result (result $output (error $err)))))
    (export "notify" (func (param "title" string) (param "body" string) (result (result (error $err)))))
    (export "storage-get" (func (param "key" string) (result (result (option string) (error $err)))))
    (export "storage-set" (func (param "key" string) (param "value" (option string)) (result (result (error $err)))))
  ))
  (import "wasi:io/poll@0.2.0" (instance $poll
    (export "pollable" (type $p (sub resource)))
    (export "[method]pollable.block" (func (param "self" (borrow $p))))))
  (alias export $poll "pollable" (type $pollable))
  (import "wasi:clocks/monotonic-clock@0.2.0" (instance $clock
    (alias outer $plugin $pollable (type $p))
    (export "now" (func (result u64)))
    (export "subscribe-duration" (func (param "when" u64) (result (own $p))))
    (export "subscribe-instant" (func (param "when" u64) (result (own $p))))))
  (import "wasi:io/error@0.2.0" (instance $io-error
    (export "error" (type (sub resource)))))
  (alias export $io-error "error" (type $error))
  (import "wasi:io/streams@0.2.0" (instance $streams
    (alias outer $plugin $error (type $e))
    (export "output-stream" (type $os (sub resource)))
    (type $se (variant (case "last-operation-failed" (own $e)) (case "closed")))
    (export "stream-error" (type $stream-error (eq $se)))
    (export "[method]output-stream.blocking-write-and-flush" (func (param "self" (borrow $os)) (param "contents" (list u8)) (result (result (error $stream-error)))))))
  (alias export $streams "output-stream" (type $output-stream))
  (import "wasi:cli/stderr@0.2.0" (instance $stderr
    (alias outer $plugin $output-stream (type $os))
    (export "get-stderr" (func (result (own $os))))))
  (import "wasi:cli/environment@0.2.0" (instance $environment
    (export "get-environment" (func (result (list (tuple string string)))))))
  {import}
  (core module $libc
    (memory (export "memory") 1)
    (memory $second 0)
    ;; Grows the second memory by its argument's pages: the old size, or -1 when refused.
    (func (export "grow2") (param i32) (result i32)
      (memory.grow $second (local.get 0)))
    (global $bump (mut i32) (i32.const 32768))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $at i32)
      ;; The next address aligned to its third argument, then as many bytes as the fourth.
      global.get $bump
      local.get 2
      i32.add
      i32.const 1
      i32.sub
      i32.const 0
      local.get 2
      i32.sub
      i32.and
      local.tee $at
      local.get 3
      i32.add
      global.set $bump
      local.get $at)
    (data (i32.const 96) "\01\00\00\00\70\00\00\00\04\00\00\00")
    (data (i32.const 112) "boom")
    (data (i32.const 128) "hello")
    (data (i32.const 308) "\04")
    (data (i32.const 404) "\2c\01\00\00\01\00\00\00")
    ;; What `$verdict` answers: `err` of each refusal's name, and one of a failure's text.
    (data (i32.const 512) "okdeniedunsupportedtimeout")
    (data (i32.const 544) "\01\00\00\00\00\02\00\00\02\00\00\00")
    (data (i32.const 556) "\01\00\00\00\02\02\00\00\06\00\00\00")
    (data (i32.const 568) "\01\00\00\00\08\02\00\00\0b\00\00\00")
    (data (i32.const 580) "\01\00\00\00\13\02\00\00\07\00\00\00")
    (data (i32.const 592) "\01")
    {data})
  (core instance $libc (instantiate $libc))
  (alias export $host "log" (func $log))
  (core func $log (canon lower (func $log) (memory (core memory $libc "memory"))))
  (alias export $host "read-file" (func $read-file))
  (core func $read (canon lower (func $read-file) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "refresh-view" (func $refresh-view))
  (core func $refresh (canon lower (func $refresh-view) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "list-dir" (func $list-dir))
  (core func $list (canon lower (func $list-dir) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "https-request" (func $https-request))
  (core func $https (canon lower (func $https-request) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "run" (func $run-program))
  (core func $run (canon lower (func $run-program) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "notify" (func $notify-user))
  (core func $notify (canon lower (func $notify-user) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "storage-get" (func $storage-get))
  (core func $get (canon lower (func $storage-get) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $host "storage-set" (func $storage-set))
  (core func $set (canon lower (func $storage-set) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (alias export $clock "now" (func $now))
  (core func $now (canon lower (func $now)))
  (alias export $clock "subscribe-duration" (func $subscribe-duration))
  (core func $after (canon lower (func $subscribe-duration)))
  (alias export $clock "subscribe-instant" (func $subscribe-instant))
  (core func $at (canon lower (func $subscribe-instant)))
  (alias export $poll "[method]pollable.block" (func $block))
  (core func $block (canon lower (func $block)))
  (core func $drop (canon resource.drop $pollable))
  (alias export $stderr "get-stderr" (func $get-stderr))
  (core func $stderr (canon lower (func $get-stderr)))
  (alias export $streams "[method]output-stream.blocking-write-and-flush" (func $write-and-flush))
  (core func $write (canon lower (func $write-and-flush) (memory (core memory $libc "memory"))))
  (alias export $environment "get-environment" (func $get-environment))
  (core func $env (canon lower (func $get-environment) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core module $main
    (import "libc" "memory" (memory 1))
    (import "libc" "grow2" (func $grow2 (param i32) (result i32)))
    (import "host" "log" (func $log (param i32 i32 i32)))
    (import "host" "read" (func $read (param i32 i32 i32 i32 i32)))
    (import "host" "refresh" (func $refresh (param i32 i32 i32)))
    (import "host" "list" (func $list (param i32 i32 i32 i32 i32)))
    (import "host" "https" (func $https (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
    (import "host" "run" (func $run (param i32 i32 i32 i32 i32 i32 i32)))
    (import "host" "notify" (func $notify (param i32 i32 i32 i32 i32)))
    (import "host" "get" (func $get (param i32 i32 i32)))
    (import "host" "set" (func $set (param i32 i32 i32 i32 i32 i32)))
    (import "wasi" "now" (func $now (result i64)))
    (import "wasi" "env" (func $env (param i32)))
    (import "wasi" "after" (func $after (param i64) (result i32)))
    (import "wasi" "at" (func $at (param i64) (result i32)))
    (import "wasi" "block" (func $block (param i32)))
    (import "wasi" "drop" (func $drop (param i32)))
    (import "wasi" "stderr" (func $stderr (result i32)))
    (import "wasi" "write" (func $write (param i32 i32 i32 i32)))
    ;; Set by an action of [`with`]'s components, read by their renders.
    (global $acted (mut i32) (i32.const 0))
    ;; Waits on a pollable, then drops it.
    (func $wait (param i32) (call $block (local.get 0)) (call $drop (local.get 0)))
    (func $sleep (param i64) (call $wait (call $after (local.get 0))))
    (func $sleep_until (param i64) (call $wait (call $at (local.get 0))))
    ;; The host call's result at the first argument as an `err` of its outcome's name: `ok`,
    ;; `denied`, `unsupported`, `timeout`, or the text of a failure.
    (func $verdict (param $at i32) (result i32)
      (if (i32.eqz (i32.load8_u (local.get $at))) (then (return (i32.const 544))))
      (block $failed (block $timeout (block $unsupported (block $denied
        (br_table $denied $unsupported $timeout $failed (i32.load8_u offset=4 (local.get $at))))
        (return (i32.const 556)))
        (return (i32.const 568)))
        (return (i32.const 580)))
      (i32.store (i32.const 596) (i32.load offset=8 (local.get $at)))
      (i32.store (i32.const 600) (i32.load offset=12 (local.get $at)))
      i32.const 592)
    ;; `count` pointer pairs from `at` on, each `ptr` and `len`.
    (func $repeat (param $at i32) (param $count i32) (param $ptr i32) (param $len i32)
      (block $done (loop $l
        (br_if $done (i32.eqz (local.get $count)))
        (i32.store (local.get $at) (local.get $ptr))
        (i32.store offset=4 (local.get $at) (local.get $len))
        (local.set $at (i32.add (local.get $at) (i32.const 8)))
        (local.set $count (i32.sub (local.get $count) (i32.const 1)))
        (br $l))))
    ;; Writes 4 KiB from `at` on to WASI's error output, `count` times.
    (func $shout (param $at i32) (param $count i32) (local $out i32)
      (local.set $out (call $stderr))
      (block $done (loop $l
        (br_if $done (i32.eqz (local.get $count)))
        (call $write (local.get $out) (local.get $at) (i32.const 4096) (i32.const 200))
        (local.set $count (i32.sub (local.get $count) (i32.const 1)))
        (br $l))))
    ;; Memory grown to `pages` 64 KiB pages, then `len` bytes of `a` from `at` on.
    (func $fill (param $pages i32) (param $at i32) (param $len i32)
      (drop (memory.grow (i32.sub (local.get $pages) (memory.size))))
      (memory.fill (local.get $at) (i32.const 97) (local.get $len)))
    {funcs}
    {start}
    {core})
  (core instance $main (instantiate $main
    (with "libc" (instance $libc))
    (with "host" (instance (export "log" (func $log)) (export "read" (func $read)) (export "refresh" (func $refresh))
      (export "list" (func $list)) (export "https" (func $https)) (export "run" (func $run))
      (export "notify" (func $notify)) (export "get" (func $get)) (export "set" (func $set))))
    (with "wasi" (instance (export "now" (func $now)) (export "env" (func $env))
      (export "after" (func $after)) (export "at" (func $at)) (export "block" (func $block))
      (export "drop" (func $drop)) (export "stderr" (func $stderr)) (export "write" (func $write))))))
  (type $done (result (error string)))
  (type $items (result (list $view-item) (error string)))
  (type $shown (result $status (error string)))
  {lifted})"#
    )
}
