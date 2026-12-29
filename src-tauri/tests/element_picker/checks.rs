//! The four things step 0 asks, and the feature's own code, each in a web view of its own.

use std::time::{Duration, Instant};

use hive_lib::picker::Means;
use hive_protocol::element::{Ask, Step};
use serde_json::{json, Value};

use crate::server::Server;
use crate::webkit::{recent, until, Desk, Frame, Gesture, View, World, MAIN};

/// A test and its name.
type Test = (&'static str, fn());

pub const TESTS: &[Test] = &[
    (
        "the_app_answers_what_is_under_the_pointer",
        the_app_answers_what_is_under_the_pointer,
    ),
    (
        "the_app_answers_as_fast_as_the_pointer_moves",
        the_app_answers_as_fast_as_the_pointer_moves,
    ),
    (
        "a_page_loaded_again_is_pointed_at_anew",
        a_page_loaded_again_is_pointed_at_anew,
    ),
    ("an_endless_hint_is_no_hint", an_endless_hint_is_no_hint),
    (
        "the_app_answers_which_component_wrote_an_element",
        the_app_answers_which_component_wrote_an_element,
    ),
    (
        "a_kept_frame_answers_until_it_is_removed",
        a_kept_frame_answers_until_it_is_removed,
    ),
    (
        "hives_world_runs_under_a_strict_csp",
        hives_world_runs_under_a_strict_csp,
    ),
    (
        "no_user_gesture_is_left_for_the_page",
        no_user_gesture_is_left_for_the_page,
    ),
    (
        "the_pages_own_world_runs_the_pages_code",
        the_pages_own_world_runs_the_pages_code,
    ),
    (
        "a_question_answers_as_fast_as_the_mouse_moves",
        a_question_answers_as_fast_as_the_mouse_moves,
    ),
];

/// What the feature would ask about the element at a point: through the prototypes' own
/// getters, which a page's elements cannot hide in Hive's world.
fn question(x: usize, y: usize) -> String {
    const SCRIPT: &str = r#"(() => {
  const own = (type, name) => Object.getOwnPropertyDescriptor(type.prototype, name).get;
  const answer = {
    origin: location.origin, path: location.pathname,
    load: Number(document.body?.dataset.load), mark: typeof window.mark,
    visible: document.visibilityState,
    gesture: navigator.userActivation?.isActive, ever: navigator.userActivation?.hasBeenActive,
  };
  const found = Document.prototype.elementFromPoint.call(document, X, Y);
  if (!found) return JSON.stringify(answer);
  const tag = (at) => own(Element, 'tagName').call(at).toLowerCase();
  const steps = [];
  for (let at = found; at; at = own(Node, 'parentElement').call(at)) {
    const id = Element.prototype.getAttribute.call(at, 'id');
    if (id) { steps.unshift(`${tag(at)}#${CSS.escape(id)}`); break; }
    const classes = [...own(Element, 'classList').call(at)].slice(0, 3);
    steps.unshift(tag(at) + classes.map((name) => `.${CSS.escape(name)}`).join(''));
  }
  const box = Element.prototype.getBoundingClientRect.call(found);
  const selector = steps.join(' > ');
  return JSON.stringify({
    ...answer, tag: tag(found), selector,
    matches: Document.prototype.querySelectorAll.call(document, selector).length,
    text: own(Node, 'textContent').call(found).slice(0, 200),
    box: [box.x, box.y, box.width, box.height],
  });
})()"#;
    SCRIPT.replace("X, Y", &format!("{x}, {y}"))
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text:?}"))
}

/// Asks `frame` in Hive's world about the button of the test's pages.
fn ask(view: &View, frame: Frame, gesture: Gesture) -> Result<Value, isize> {
    let answer = view
        .evaluate(frame, World::Hive, gesture, &question(10, 110))
        .0;
    answer.map(|text| parsed(&text))
}

/// The first frame kept, once its page answers.
fn first_frame(view: &View) -> Frame {
    let frame = until("the preview's first navigation", || {
        view.frames().first().copied()
    });
    until("the preview's page", || {
        let answer = ask(view, frame, Gesture::Forced).ok()?;
        (answer["load"].as_u64()? > 0).then_some(())
    });
    frame
}

/// Runs `script` in `frame` as the page's own code; it must not fail.
fn run(view: &View, frame: Frame, script: &str) -> String {
    let answer = view.evaluate(frame, World::Page, Gesture::Forced, script).0;
    answer.unwrap_or_else(|code| panic!("WKError {code}: {script}"))
}

/// Asks `frame` until `done` admits its answer. Every answer before that must be the
/// preview's too, never the app's page.
fn asked_until(view: &View, frame: Frame, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    until(what, || {
        let answer = ask(view, frame, Gesture::Forced).ok()?;
        assert_ne!(answer["origin"], "tauri://localhost", "{what}");
        done(&answer).then_some(answer)
    })
}

fn a_kept_frame_answers_until_it_is_removed() {
    let (server, other) = (Server::start(), Server::start());
    let origin = format!("http://localhost:{}", server.port);
    let view = View::open(&format!("{origin}/"));
    // The very first `WKFrameInfo` of the frame, and no other, from here on.
    let kept = first_frame(&view);
    let button = |answer: &Value| answer["selector"] == "button#save";
    let first = asked_until(&view, kept, "the first page", button);
    assert_eq!(
        (&first["origin"], &first["path"]),
        (&origin.as_str().into(), &"/".into())
    );
    println!("first: {first}");

    run(&view, kept, "setTimeout(() => location.reload(), 0); ''");
    let reloaded = asked_until(&view, kept, "the page reloaded itself", |answer| {
        button(answer) && answer["load"] == 2
    });
    assert_eq!(reloaded["path"], "/");

    run(
        &view,
        kept,
        "setTimeout(() => { location.href = '/settings'; }, 0); ''",
    );
    asked_until(&view, kept, "another page of the server", |answer| {
        button(answer) && answer["path"] == "/settings" && answer["load"] == 3
    });

    let elsewhere = format!("http://localhost:{}", other.port);
    run(
        &view,
        kept,
        &format!("setTimeout(() => {{ location.href = '{elsewhere}/'; }}, 0); ''"),
    );
    asked_until(&view, kept, "another server", |answer| {
        button(answer) && answer["origin"] == elsewhere.as_str()
    });

    // The app's own page is refused to the preview (R32.5.19): it stays where it was.
    let app = "setTimeout(() => { location.href = 'tauri://localhost/index.html'; }, 0); ''";
    run(&view, kept, app);
    let refused = Instant::now();
    while refused.elapsed() < Duration::from_millis(500) {
        asked_until(&view, kept, "after the app's address", |answer| {
            button(answer) && answer["origin"] == elsewhere.as_str()
        });
    }

    // As hot replacement does it: new elements in the same document, a new address by script.
    run(
        &view,
        kept,
        "{ const hot = document.createElement('a'); hot.id = 'hot'; hot.textContent = 'New'; \
         hot.style.cssText = 'display:block;height:300px'; document.body.replaceChildren(hot); \
         history.pushState(null, '', '/routed'); } ''",
    );
    let hot = asked_until(&view, kept, "elements replaced in place", |answer| {
        answer["selector"] == "a#hot"
    });
    assert_eq!(
        (&hot["path"], &hot["text"]),
        (&"/routed".into(), &"New".into())
    );
    let navigations = view.frames().len();
    println!("one frame info answered through {navigations} navigations");
    assert_eq!(navigations, 4, "the first load, the reload and two pages");

    // The preview's own Reload button makes a new frame (`ScriptsView.tsx`, `key`): the old one
    // is an error, never an answer from the app's page, and the new one was kept meanwhile.
    run(
        &view,
        MAIN,
        "{ const old = document.querySelector('iframe'); old.replaceWith(old.cloneNode()); } ''",
    );
    let newest = until("the new frame", || view.frames().get(navigations).copied());
    asked_until(&view, newest, "the new frame's page", button);
    let gone = ask(&view, kept, Gesture::Forced);
    // `WKErrorJavaScriptInvalidFrameTarget`.
    assert_eq!(gone.err(), Some(12), "a removed frame");
    view.close();
}

fn hives_world_runs_under_a_strict_csp() {
    let server = Server::start();
    let view = View::open(&format!("http://localhost:{}/", server.port));
    let frame = first_frame(&view);
    // The policy is in force for the page: no script without the nonce, no `eval`.
    let (eval, inline) = (
        "document.body.dataset.eval",
        "typeof document.body.dataset.inline",
    );
    assert_eq!(run(&view, frame, eval), "refused");
    assert_eq!(run(&view, frame, inline), "undefined");
    // Asked in the page's world, the page lies.
    assert_eq!(
        parsed(&run(&view, frame, &question(10, 110)))["tag"],
        "forged"
    );
    // Hive's world runs, sees the element that is there and none of the page's objects.
    let answer = asked_until(&view, frame, "Hive's world", |_| true);
    println!("under the policy: {answer}");
    assert_eq!(answer["mark"], "undefined");
    assert_eq!(
        (&answer["tag"], &answer["text"]),
        (&"button".into(), &"Save".into())
    );
    assert_eq!(
        (&answer["selector"], &answer["matches"]),
        (&"button#save".into(), &1.into())
    );
    assert_eq!(answer["box"], serde_json::json!([0, 100, 200, 50]));
    // An element that hides its own properties (inputs named `id`, `tagName`, `getAttribute`).
    let script = question(10, 10);
    let form = view
        .evaluate(frame, World::Hive, Gesture::Forced, &script)
        .0;
    let form = form.map(|text| parsed(&text)["selector"].clone());
    assert_eq!(form, Ok("html > body > form.settings".into()));
    // And the page sees nothing of Hive's world.
    let set = view
        .evaluate(frame, World::Hive, Gesture::Forced, "window.hive = 1; ''")
        .0;
    assert_eq!(set, Ok(String::new()));
    assert_eq!(run(&view, frame, "typeof window.hive"), "undefined");
    view.close();
}

/// What the gesture page saw (`server::GESTURE`), read as text the page left in its document,
/// once it has looked 100 times more.
fn seen(view: &View, frame: Frame, gesture: Gesture) -> Value {
    let read = || {
        let script = "document.body?.dataset.seen ?? '{\"polls\":0}'";
        let text = view.evaluate(frame, World::Hive, gesture, script).0;
        let seen = parsed(&text.unwrap_or_else(|code| panic!("WKError {code}")));
        (seen["polls"].as_u64().unwrap_or(0), seen)
    };
    let before = read().0;
    until("the page's next looks", || {
        let (polls, seen) = read();
        (polls > before + 100).then_some(seen)
    })
}

/// Asks for as long as a hover, without a pause; how many questions.
fn hover(view: &View, frame: Frame, gesture: Gesture) -> usize {
    let start = Instant::now();
    let mut asked = 0;
    while start.elapsed() < Duration::from_secs(2) {
        assert!(ask(view, frame, gesture).is_ok());
        asked += 1;
    }
    asked
}

/// Nothing the page tried was admitted, though it kept trying.
fn assert_no_gesture(view: &View, seen: &Value, what: &str) {
    println!("{what}: {seen}, choosers {}", view.choosers());
    assert_eq!(
        seen["secure"], true,
        "{what}: the clipboard needs a secure page"
    );
    assert!(
        seen["polls"].as_u64() > Some(100),
        "{what}: the page hardly looked"
    );
    assert_eq!(seen["active"], 0, "{what}: a gesture was seen");
    assert_eq!(seen["pickers"], 0, "{what}: a file chooser was admitted");
    assert_eq!(seen["writes"], 0, "{what}: a clipboard write was admitted");
    assert_eq!(view.choosers(), 0, "{what}: a file chooser was asked for");
}

fn no_user_gesture_is_left_for_the_page() {
    let server = Server::start();
    let view = View::open(&format!("http://localhost:{}/gesture", server.port));
    let frame = until("the preview's first navigation", || {
        view.frames().first().copied()
    });
    // Without a gesture, first: nothing before it has given the page one.
    let quiet = view.asks_without_gesture();
    println!("this WebKit can ask without a gesture: {quiet}");
    assert!(quiet || !recent(), "the checks below would be skipped");
    if quiet {
        seen(&view, frame, Gesture::None);
        let asked = hover(&view, frame, Gesture::None);
        let seen = seen(&view, frame, Gesture::None);
        assert_no_gesture(
            &view,
            &seen,
            &format!("{asked} questions without a gesture"),
        );
        assert_eq!(seen["ever"], false, "not even that there was one");
    }
    first_frame(&view);
    // The public message: the script itself runs with a gesture, and takes it back.
    let answer = ask(&view, frame, Gesture::Forced);
    assert_eq!(
        answer.map(|answer| answer["gesture"].clone()),
        Ok(true.into())
    );
    let asked = hover(&view, frame, Gesture::Forced);
    let after = seen(&view, frame, Gesture::Forced);
    assert_no_gesture(
        &view,
        &after,
        &format!("{asked} questions with a forced gesture"),
    );

    // The control: a WebKit that leaves the gesture behind, and the same page finds and uses it.
    let controlled = view.leave_the_gesture();
    assert!(controlled || !recent(), "nothing shows that the page looks");
    if controlled {
        assert!(ask(&view, frame, Gesture::Forced).is_ok());
        let used = until("the page using the gesture left behind", || {
            let seen = seen(&view, frame, Gesture::Forced);
            (seen["pickers"].as_u64() > Some(0) && view.choosers() > 0).then_some(seen)
        });
        println!(
            "control, the gesture left behind: {used}, choosers {}",
            view.choosers()
        );
        assert!(used["active"].as_u64() > Some(0));
        assert!(
            used["writes"].as_u64() > Some(0),
            "a clipboard write is admitted"
        );
    }
    view.close();
}

/// The hint's script (§5) runs in the page's world, where reading a property may run the page's
/// code, during the script and so with its gesture.
fn the_pages_own_world_runs_the_pages_code() {
    let server = Server::start();
    let view = View::open(&format!("http://localhost:{}/gesture", server.port));
    let frame = first_frame(&view);
    let hint = "typeof document.getElementById('save').__svelte_meta";
    if view.asks_without_gesture() {
        let read = view.evaluate(frame, World::Page, Gesture::None, hint).0;
        assert_eq!(read, Ok("object".to_owned()));
        let seen = seen(&view, frame, Gesture::Forced);
        assert_no_gesture(&view, &seen, "a getter read without a gesture");
    }
    // Asked for its descriptor, the property is not read.
    let careful = "typeof Object.getOwnPropertyDescriptor(document.getElementById('save'), '__svelte_meta').value";
    assert_eq!(run(&view, frame, careful), "undefined");
    assert_eq!(view.choosers(), 0);
    assert_eq!(run(&view, frame, hint), "object");
    until("the chooser the getter opened", || {
        (view.choosers() > 0).then_some(())
    });
    let used = seen(&view, frame, Gesture::Forced);
    println!(
        "a getter read with the forced gesture: {used}, choosers {}",
        view.choosers()
    );
    assert!(used["active"].as_u64() > Some(0));
    view.close();
}

fn a_question_answers_as_fast_as_the_mouse_moves() {
    let server = Server::start();
    // A page of 20 000 elements, and one that never stops working.
    for path in ["/", "/large", "/gesture"] {
        let view = View::open(&format!("http://localhost:{}{path}", server.port));
        let frame = first_frame(&view);
        let mut trips = Vec::new();
        for step in 0..300 {
            let script = question(3 + step * 2, 5 + step);
            let (answer, trip) = view.evaluate(frame, World::Hive, Gesture::Forced, &script);
            let answer = answer.map(|text| parsed(&text)["tag"].is_string());
            assert_eq!(answer, Ok(true), "{path}");
            trips.push(trip);
        }
        trips.sort();
        let (median, late, worst) = (trips[150], trips[285], trips[299]);
        println!("{path}: median {median:?}, p95 {late:?}, worst {worst:?}");
        // Ten answers a second still follow a mouse; the numbers printed are what to read.
        assert!(late < Duration::from_millis(100), "{path}: p95 {late:?}");
        view.close();
    }
}

const fn point(x: f64, y: f64) -> Ask {
    Ask::Point { x, y }
}

/// The app's own code end to end: its picker, its two scripts, the frame it keeps itself, and
/// the message this macOS has; against the page that lies.
fn the_app_answers_what_is_under_the_pointer() {
    let means = hive_lib::macos::preview_means();
    println!("this WebKit is asked: {means:?}");
    assert!(means == Means::Quiet || !recent(), "{means:?}");
    let ways = if means == Means::Quiet {
        vec![Means::Quiet, Means::Forced]
    } else {
        vec![means]
    };
    for means in ways {
        let server = Server::start();
        let desk = Desk::new(means);
        let view = View::open(&format!("http://localhost:{}/", server.port));
        first_frame(&view);
        let port = server.port;
        // The arrows alone, from the page's root.
        let start = |to| {
            let shown = view.pick(&desk, port, Ask::Step { to });
            shown["element"]["picked"]["selector"].clone()
        };
        assert_eq!(start(Step::Previous), "html");
        assert_eq!(start(Step::Child), "html > body");
        assert_eq!(start(Step::Child), "html > body > form.settings");
        let page = format!("http://localhost:{port}/");
        let button = json!({"element": {"tag": "button", "box": [0.0, 100.0, 200.0, 50.0], "picked": {
            "page": page, "selector": "button#save", "matches": 1, "text": "Save", "hint": null,
        }}});
        assert_eq!(view.pick(&desk, port, point(10.0, 110.0)), button);
        // As the UI has it while the user points: the page takes no focus, and still answers.
        let inert = "document.querySelector('iframe').inert = true; ''";
        run(&view, MAIN, inert);
        let set = "String(document.querySelector('iframe:not([inert])') === null)";
        assert_eq!(run(&view, MAIN, set), "true");
        assert_eq!(view.pick(&desk, port, point(10.0, 110.0)), button);
        let selector = |answer: Value| answer["element"]["picked"]["selector"].clone();
        let step = |to| selector(view.pick(&desk, port, Ask::Step { to }));
        let card = "html > body > section.card";
        assert_eq!(step(Step::Parent), card);
        assert_eq!(step(Step::Previous), "html > body > form.settings");
        // The form hides its own properties; there is nothing before it, so it stays.
        assert_eq!(step(Step::Previous), "html > body > form.settings");
        assert_eq!(step(Step::Next), card);
        assert_eq!(step(Step::Child), "button#save");
        assert_eq!(view.pick(&desk, port, Ask::Choose), button);
        // Outside the page, and at another address than the shown one.
        let nothing = json!({"element": null});
        assert_eq!(view.pick(&desk, port, point(-5.0, 10.0)), nothing);
        let moved = view.pick(&desk, port + 1, point(10.0, 110.0));
        assert_eq!(moved, json!({"problem": "moved"}));
        view.close();
    }
    // No server answers: no page to ask.
    let desk = Desk::new(hive_lib::macos::preview_means());
    let view = View::open("http://localhost:29999/");
    until("the frame without a server", || {
        view.frames().first().copied()
    });
    let none = until("the blank page's answer", || {
        let answer = view.pick(&desk, 29_999, point(10.0, 10.0));
        println!("no server: {answer}");
        (answer == json!({"problem": "gone"})).then_some(answer)
    });
    assert_eq!(none, json!({"problem": "gone"}));
    view.close();
}

/// The app's own code on 20 000 elements, each found by a selector of its own.
fn the_app_answers_as_fast_as_the_pointer_moves() {
    let server = Server::start();
    let desk = Desk::new(hive_lib::macos::preview_means());
    let view = View::open(&format!("http://localhost:{}/large", server.port));
    first_frame(&view);
    let mut trips = Vec::new();
    for at in 0..100 {
        let start = Instant::now();
        let answer = view.pick(&desk, server.port, point(3.0 + f64::from(at), 105.0));
        trips.push(start.elapsed());
        assert_eq!(answer["element"]["tag"], "span", "{answer}");
        assert_eq!(answer["element"]["picked"]["matches"], 1);
    }
    trips.sort();
    println!(
        "/large, the app's own: median {:?}, p95 {:?}",
        trips[50], trips[95]
    );
    assert!(
        trips[95] < Duration::from_millis(250),
        "p95 {:?}",
        trips[95]
    );
    view.close();
}

/// What was pointed at before a reload is not picked after it, unless it is there again.
fn a_page_loaded_again_is_pointed_at_anew() {
    let server = Server::start();
    let desk = Desk::new(hive_lib::macos::preview_means());
    let view = View::open(&format!("http://localhost:{}/", server.port));
    let frame = first_frame(&view);
    let selector = |answer: Value| answer["element"]["picked"]["selector"].clone();
    let save = view.pick(&desk, server.port, point(10.0, 110.0));
    assert_eq!(selector(save), "button#save");
    run(
        &view,
        frame,
        "document.body.dataset.old = 1; setTimeout(() => location.reload(), 0); ''",
    );
    asked_until(&view, frame, "the page again", |answer| answer["load"] == 2);
    let again = view.pick(&desk, server.port, Ask::Again);
    assert_eq!(selector(again), "button#save", "the same one is there");
    // Another in its place, as hot replacement may leave it.
    let replaced = "document.getElementById('save').id = 'delete'; ''";
    run(&view, frame, replaced);
    let changed = json!({"problem": "changed"});
    assert_eq!(view.pick(&desk, server.port, Ask::Choose), changed);
    let nothing = json!({"element": null});
    assert_eq!(view.pick(&desk, server.port, Ask::Choose), nothing);
    // The arrows go on, from the page's root.
    let body = view.pick(&desk, server.port, Ask::Step { to: Step::Child });
    assert_eq!(selector(body), "html > body");
    view.close();
}

/// The page's own `JSON.stringify` runs for a hint: its answer is measured in the page.
fn an_endless_hint_is_no_hint() {
    let means = hive_lib::macos::preview_means();
    let server = Server::start();
    let desk = Desk::new(means);
    let view = View::open(&format!("http://localhost:{}/endless", server.port));
    let frame = first_frame(&view);
    // The second time it throws.
    for time in ["1", "2"] {
        let at = view.pick(&desk, server.port, point(5.0, 5.0));
        assert_eq!(at["element"]["tag"], "p", "{at}");
        let chosen = view.pick(&desk, server.port, Ask::Choose);
        assert_eq!(chosen["element"]["tag"], "p", "{chosen}");
        assert_eq!(chosen["element"]["picked"]["hint"], Value::Null);
        if means == Means::Quiet {
            assert_eq!(run(&view, frame, "document.body.dataset.asked"), time);
        }
    }
    view.close();
}

/// The hint's script, in the page's own world, on elements marked as each framework's
/// development build marks them; not one getter of the page's runs.
fn the_app_answers_which_component_wrote_an_element() {
    let means = hive_lib::macos::preview_means();
    let server = Server::start();
    let desk = Desk::new(means);
    let view = View::open(&format!("http://localhost:{}/components", server.port));
    let frame = first_frame(&view);
    let hint = |y: f64| {
        let shown = view.pick(&desk, server.port, point(5.0, y));
        assert_eq!(shown["element"]["tag"], "p", "{shown}");
        let chosen = view.pick(&desk, server.port, Ask::Choose);
        chosen["element"]["picked"]["hint"].clone()
    };
    let hints: Vec<Value> = (0..8)
        .map(|row| hint(f64::from(row) * 20.0 + 5.0))
        .collect();
    let said = |component: Value, file: &str, line: Value, used: bool| json!({"component": component, "file": file, "line": line, "used": used});
    let expected = [
        said(Value::Null, "src/Card.svelte", 7.into(), false),
        said("Card".into(), "/work/src/Card.vue", Value::Null, false),
        said("Save".into(), "/work/src/Save.jsx", 12.into(), false),
        said("Menu".into(), "/src/Menu.jsx", Value::Null, false),
        said("Icon".into(), "/src/Menu.jsx", Value::Null, true),
        // Getters are not read.
        Value::Null,
        said("Real".into(), "/components", Value::Null, false),
        // Nothing is known of a plain element.
        Value::Null,
    ];
    if means == Means::Quiet {
        assert_eq!(hints, expected);
    } else {
        assert!(hints.iter().all(Value::is_null), "{hints:?}");
    }
    assert_eq!(
        run(&view, frame, "document.body.dataset.read ?? 'no'"),
        "no"
    );
    view.close();
}
