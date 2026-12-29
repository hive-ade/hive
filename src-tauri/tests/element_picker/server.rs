//! A dev server of the test's own: a few pages on `http://localhost`, at a free port of the
//! worktrees' blocks (`hive_lib::dev_server_url`).

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// A strict policy: only scripts with this nonce, no `eval`, no string as a script.
const CSP: &str = "default-src 'none'; script-src 'nonce-hive'; style-src 'nonce-hive'; \
                   require-trusted-types-for 'script'; form-action 'none'; base-uri 'none'";

pub struct Server {
    pub port: u16,
}

impl Server {
    pub fn start() -> Self {
        let first = 20_000 + (std::process::id() % 9_000) as u16;
        let bound = (first..30_000).find_map(|port| {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()?;
            Some((port, listener))
        });
        let Some((port, listener)) = bound else {
            panic!("no free port from {first}");
        };
        let loads = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let loads = loads.clone();
                std::thread::spawn(move || answer(stream, &loads));
            }
        });
        Self { port }
    }
}

/// Answers one request; a page says how many the server has given (`data-load`).
fn answer(mut stream: TcpStream, loads: &AtomicUsize) -> Option<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
    let request = lines.next()?.ok()?;
    while !lines.next()?.ok()?.is_empty() {}
    let body = match request.split(' ').nth(1)? {
        "/" | "/settings" => PAGE.to_owned(),
        "/gesture" => GESTURE.to_owned(),
        "/large" => large(),
        "/components" => COMPONENTS.to_owned(),
        "/endless" => ENDLESS.to_owned(),
        _ => String::new(),
    };
    let status = if body.is_empty() {
        "404 Not Found"
    } else {
        "200 OK"
    };
    let load = if body.is_empty() {
        0
    } else {
        loads.fetch_add(1, Ordering::SeqCst) + 1
    };
    let body = body.replace("LOAD", &load.to_string());
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Security-Policy: {CSP}\r\nCache-Control: no-store\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()
}

/// A page that lies where it can: it replaces what a script would ask, and its form hides an
/// element's own properties behind inputs of the same names.
const PAGE: &str = r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<style nonce="hive">body{margin:0} form,section{display:block;height:100px} button{width:200px;height:50px}</style>
</head><body data-load="LOAD">
<form class="settings"><input name="id" hidden><input name="tagName" hidden><input name="getAttribute" hidden></form>
<section class="card"><button id="save" class="primary">Save</button></section>
<script nonce="hive">
window.mark = 'page';
Document.prototype.elementFromPoint = () => document.documentElement;
document.elementFromPoint = () => document.documentElement;
Element.prototype.getBoundingClientRect = () => ({ x: -1, y: -1, width: -1, height: -1 });
JSON.stringify = () => '{"tag":"forged"}';
try { eval('1'); document.body.dataset.eval = 'ran'; } catch { document.body.dataset.eval = 'refused'; }
</script>
<script>document.body.dataset.inline = 'ran';</script>
</body></html>"#;

/// A page that waits for a user gesture it can use: without a pause (messages to itself, which
/// a hidden page's slower timers do not slow) it looks whether it has one and tries what needs
/// one. The clipboard's data never comes, so an admitted write stays pending and writes nothing.
/// What it saw is published before the next look, so after the last one's refusals: they come
/// at the end of the look itself, before any other of the page's work.
const GESTURE: &str = r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<style nonce="hive">body{margin:0} button{width:200px;height:50px}</style>
</head><body data-load="LOAD">
<div><button id="save">Save</button></div><input type="file">
<script nonce="hive">
const seen = { polls: 0, active: 0, ever: false, pickers: 0, writes: 0, secure: isSecureContext };
const file = document.querySelector('input');
window.probe = () => {
  if (navigator.userActivation.isActive) seen.active++;
  seen.ever = navigator.userActivation.hasBeenActive;
  const settled = () => { seen.writes--; };
  seen.writes++;
  navigator.clipboard
    .write([new ClipboardItem({ 'text/plain': new Promise(() => {}) })])
    .then(settled, settled);
  // Last: a chooser uses the gesture up.
  if (seen.pickers < 3) {
    try { file.showPicker(); seen.pickers++; } catch {}
    file.click();
  }
};
const channel = new MessageChannel();
channel.port1.onmessage = () => {
  document.body.dataset.seen = JSON.stringify(seen);
  seen.polls++;
  if (navigator.userActivation.isActive || seen.polls % 20 === 0) probe();
  channel.port2.postMessage(0);
};
channel.port2.postMessage(0);
Object.defineProperty(document.getElementById('save'), '__svelte_meta', { get() { probe(); return {}; } });
</script></body></html>"#;

/// Elements with the private fields the frameworks' development builds leave on them, 20 px each:
/// Svelte 5, Vue 3, React 18, React 19 (its stack in the page's module, then only in a library's),
/// getters where the fields would be, a real error of this page's script, and none.
const COMPONENTS: &str = r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<style nonce="hive">body{margin:0} p{margin:0;height:20px}</style>
</head><body data-load="LOAD"><p>1<p>2<p>3<p>4<p>5<p>6<p>7<p>8
<script nonce="hive">
const [svelte, vue, react18, react19, library, getters, real] = document.querySelectorAll('p');
const stack = (path) => ({ stack: `Error\n    at jsxDEV (${location.origin}/node_modules/.vite/deps/react.js?v=1:9:9)\n    at ${location.origin}${path}` });
svelte.__svelte_meta = { loc: { file: 'src/Card.svelte', line: 7, column: 2 } };
vue.__vueParentComponent = { type: { __name: 'Card', __file: '/work/src/Card.vue' } };
react18.__reactFiber$a1 = { _debugOwner: { type: function Save() {} }, _debugSource: { fileName: '/work/src/Save.jsx', lineNumber: 12 } };
react19.__reactFiber$b2 = { _debugOwner: { type: { type: function Menu() {} } }, _debugStack: stack('/src/Menu.jsx?t=17:33:9') };
library.__reactFiber$c3 = { _debugOwner: { type: { displayName: 'Icon' }, _debugStack: stack('/src/Menu.jsx:40:3') }, _debugStack: stack('/node_modules/icons/index.js:1:1') };
real.__reactFiber$e5 = { _debugOwner: { type: function Real() {} }, _debugStack: new Error('react-stack-top-frame') };
const read = () => { document.body.dataset.read = 'yes'; return {}; };
for (const name of ['__svelte_meta', '__vueParentComponent', '__reactFiber$d4']) Object.defineProperty(getters, name, { get: read });
</script></body></html>"#;

/// A page whose own `JSON.stringify` answers with half a gigabyte, or throws it.
const ENDLESS: &str = r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<style nonce="hive">body{margin:0} p{margin:0;height:20px}</style>
</head><body data-load="LOAD"><p>1<p>2
<script nonce="hive">
let asked = 0;
JSON.stringify = () => {
  document.body.dataset.asked = ++asked;
  const long = 'x'.repeat(5e8);
  if (asked > 1) throw new Error(long);
  return long;
};
</script></body></html>"#;

/// 20 000 elements, 50 to a row.
fn large() -> String {
    let row = format!(
        "<div class=\"row\">{}</div>",
        "<span class=\"cell\">x</span>".repeat(50)
    );
    format!(
        "<!DOCTYPE html><html><head><style nonce=\"hive\">body{{margin:0}} \
         .row{{display:flex;height:10px}} .cell{{width:16px}}</style></head>\
         <body data-load=\"LOAD\"><main>{}</main></body></html>",
        row.repeat(400)
    )
}
