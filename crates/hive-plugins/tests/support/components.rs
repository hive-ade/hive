//! Plugin components for the tests, written in WAT (the component text format, turned into a
//! binary by the `wat` crate), so no WebAssembly toolchain is needed: each export runs the same
//! body of core instructions, which leaves the address of its `result` in memory.
//!
//! Memory: 0 holds `ok` (and an empty string for a render), [`ERR`] `err("boom")`, [`VIEW`]
//! `ok("{\"x\":1}")`, 80 the text `hello`; the allocator hands out from 4096 up.

/// `ok`: nothing, or an empty view.
pub const OK: &str = "i32.const 0";
/// `err("boom")`.
pub const ERR: &str = "i32.const 16";
/// `ok("{\"x\":1}")` (a render's view).
pub const VIEW: &str = "i32.const 32";
/// Never returns.
pub const HANG: &str = "(loop $l (br $l)) unreachable";
/// Traps.
pub const TRAP: &str = "unreachable";
/// Grows its memory 1 MiB at a time until refused, then answers `ok` if it was refused at
/// 128 MiB (2,048 pages), else traps.
pub const GROW: &str = "(drop (memory.grow (i32.const 15))) (block $full (loop $l (br_if $full (i32.eq (memory.grow (i32.const 16)) (i32.const -1))) (br $l))) (if (i32.eq (memory.size) (i32.const 2048)) (then (return (i32.const 0)))) unreachable";
/// Logs `hello` without end.
pub const FLOOD: &str =
    "(loop $l (call $log (i32.const 1) (i32.const 80) (i32.const 5)) (br $l)) unreachable";
/// Reads the monotonic clock and the environment (WASI), then answers `ok` if the environment
/// is empty, else `err("boom")`.
pub const WASI: &str = "(drop (call $now)) (call $env (i32.const 200)) (if (i32.load (i32.const 204)) (then (return (i32.const 16)))) i32.const 0";
/// Grows its memory to 100 MiB, then its second memory by 100 MiB more: answers `ok` when that
/// is refused (the instance's memories count together), else `err("boom")`.
pub const TWO_MEMORIES: &str = "(drop (memory.grow (i32.const 1599))) (if (i32.eq (call $grow2 (i32.const 1600)) (i32.const -1)) (then (return (i32.const 0)))) i32.const 16";
/// Logs `hello` (level info), then answers `ok`.
pub const LOG: &str = "(call $log (i32.const 1) (i32.const 80) (i32.const 5)) i32.const 0";

/// The exports of the world, with their core parameters (every one an `i32`).
pub const EXPORTS: [(&str, usize); 4] = [
    ("run-command", 8),
    ("render-view", 8),
    ("on-action", 10),
    ("on-event", 15),
];

/// A component whose every export runs `body`.
pub fn plugin(body: &str) -> Vec<u8> {
    build(body, &EXPORTS.map(|(name, _)| name), None, "")
}

/// A component with only the exports `exports`, each running `body`; `start` (a body of no
/// result) runs when it is instantiated; `import` is more of the component's imports.
pub fn build(body: &str, exports: &[&str], start: Option<&str>, import: &str) -> Vec<u8> {
    let wat = text(body, exports, start, import);
    match wat::parse_str(&wat) {
        Ok(bytes) => bytes,
        Err(e) => panic!("{e}\n{wat}"),
    }
}

fn text(body: &str, exports: &[&str], start: Option<&str>, import: &str) -> String {
    let mut core = String::new();
    let mut lifted = String::new();
    for (name, params) in EXPORTS.iter().filter(|(name, _)| exports.contains(name)) {
        let params = " i32".repeat(*params);
        core.push_str(&format!(
            "(func (export \"{name}\") (param{params}) (result i32) {body})\n"
        ));
        let ty = match *name {
            "run-command" => "(param \"id\" string) (param \"context\" $context) (result $done)",
            "render-view" => "(param \"id\" string) (param \"context\" $context) (result $text)",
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
        r#"(component
  (import "hive:plugin/types@1.0.0" (instance $types
    (type $c (record (field "host" (option string)) (field "worktree" (option string))))
    (export "context" (type (eq $c)))
    (type $a (record (field "id" string) (field "state" string) (field "title" string) (field "activity" string)))
    (export "agent" (type $agent (eq $a)))
    (type $e (variant (case "worktree-shown") (case "file-saved" string) (case "agent-state" $agent) (case "timer")))
    (export "event" (type (eq $e)))
  ))
  (alias export $types "context" (type $context))
  (alias export $types "event" (type $event))
  (import "hive:plugin/host@1.0.0" (instance $host
    (type $level (enum "debug" "info" "warn" "error"))
    (export "level" (type $l (eq $level)))
    (export "log" (func (param "level" $l) (param "message" string)))
  ))
  (import "wasi:clocks/monotonic-clock@0.2.0" (instance $clock
    (export "now" (func (result u64)))))
  (import "wasi:cli/environment@0.2.0" (instance $environment
    (export "get-environment" (func (result (list (tuple string string)))))))
  {import}
  (core module $libc
    (memory (export "memory") 1)
    (memory $second 0)
    ;; Grows the second memory by its argument's pages: the old size, or -1 when refused.
    (func (export "grow2") (param i32) (result i32)
      (memory.grow $second (local.get 0)))
    (global $bump (mut i32) (i32.const 4096))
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
    (data (i32.const 16) "\01\00\00\00\30\00\00\00\04\00\00\00")
    (data (i32.const 32) "\00\00\00\00\40\00\00\00\07\00\00\00")
    (data (i32.const 48) "boom")
    (data (i32.const 64) "{{\"x\":1}}")
    (data (i32.const 80) "hello"))
  (core instance $libc (instantiate $libc))
  (alias export $host "log" (func $log))
  (core func $log (canon lower (func $log) (memory (core memory $libc "memory"))))
  (alias export $clock "now" (func $now))
  (core func $now (canon lower (func $now)))
  (alias export $environment "get-environment" (func $get-environment))
  (core func $env (canon lower (func $get-environment) (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core module $main
    (import "libc" "memory" (memory 1))
    (import "libc" "grow2" (func $grow2 (param i32) (result i32)))
    (import "host" "log" (func $log (param i32 i32 i32)))
    (import "wasi" "now" (func $now (result i64)))
    (import "wasi" "env" (func $env (param i32)))
    {start}
    {core})
  (core instance $main (instantiate $main
    (with "libc" (instance $libc))
    (with "host" (instance (export "log" (func $log))))
    (with "wasi" (instance (export "now" (func $now)) (export "env" (func $env))))))
  (type $done (result (error string)))
  (type $text (result string (error string)))
  {lifted})"#
    )
}
