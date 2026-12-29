use super::*;
use hive_protocol::element::{Hint, Step};

/// A question the page was asked: the world, the script's arguments, and its answer to give.
type Asked = (World, String, Reply);

/// A page asked, whose test answers.
struct Page(tokio::sync::mpsc::UnboundedSender<Asked>);

impl Preview for Page {
    fn run(&self, world: World, script: String, done: Reply) {
        let known = match world {
            World::Hive => ELEMENT,
            World::Page => HINT,
        };
        // The constant, called with the arguments.
        let arguments = script.strip_prefix(&format!("(\n{known})(")).unwrap();
        let arguments = arguments.strip_suffix(')').unwrap().to_owned();
        self.0.send((world, arguments, done)).unwrap();
    }
}

const PORT: u16 = 20001;
const APP: &str = "tauri://localhost/index.html";
const DEV: &str = "http://localhost:20001/";

fn picker(means: Means) -> (Arc<Picker>, tokio::sync::mpsc::UnboundedReceiver<Asked>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    (Arc::new(Picker::new(means, Page(tx))), rx)
}

/// One whose preview is open.
fn open(means: Means) -> (Arc<Picker>, tokio::sync::mpsc::UnboundedReceiver<Asked>) {
    let (picker, asked) = picker(means);
    assert!(picker.framed(APP, DEV, None));
    (picker, asked)
}

fn button(path: &[u32]) -> Value {
    json!({"origin": "http://localhost:20001", "page": "/settings", "element": {
        "path": path, "tag": "button", "selector": "button#save", "matches": 1,
        "text": "Save", "box": [1.5, 2.0, 30.0, 4.0],
    }})
}

/// What is kept of [`button`]'s answer.
fn kept(path: &[u32]) -> Current {
    Current {
        page: "/settings".into(),
        path: path.to_vec(),
        tag: "button".into(),
        selector: "button#save".into(),
    }
}

fn shown(hint: Value) -> Value {
    json!({"element": {"tag": "button", "box": [1.5, 2.0, 30.0, 4.0], "picked": {
        "page": "http://localhost:20001/settings", "selector": "button#save", "matches": 1,
        "text": "Save", "hint": hint,
    }}})
}

const POINT: Ask = Ask::Point { x: 10.0, y: 20.5 };

/// The answer to `ask` when the page gives `answers`, and what it was asked.
async fn given(
    picker: &Arc<Picker>,
    asked: &mut tokio::sync::mpsc::UnboundedReceiver<Asked>,
    ask: Ask,
    answers: Vec<Result<String, isize>>,
) -> (Value, Vec<(World, Value)>) {
    let page = async {
        let mut questions = Vec::new();
        for answer in answers {
            let (world, arguments, done) = asked.recv().await.unwrap();
            questions.push((world, serde_json::from_str(&arguments).unwrap()));
            done(answer);
        }
        questions
    };
    tokio::join!(Arc::clone(picker).answer(PORT, ask), page)
}

fn problem(name: &str) -> Value {
    json!({ "problem": name })
}

#[test]
fn the_ui_asks_with_numbers_and_names_only() {
    let ask = |json: Value| serde_json::from_value::<Ask>(json).ok();
    assert_eq!(
        ask(json!({"kind": "point", "x": 10, "y": 20.5})),
        Some(POINT)
    );
    for (name, to) in [
        ("parent", Step::Parent),
        ("child", Step::Child),
        ("next", Step::Next),
        ("previous", Step::Previous),
    ] {
        assert_eq!(
            ask(json!({"kind": "step", "to": name})),
            Some(Ask::Step { to })
        );
        // The script knows it by the same name.
        assert_eq!(json!(to), name);
        assert!(ELEMENT.contains(&format!("{name}: ")));
    }
    assert_eq!(ask(json!({"kind": "again"})), Some(Ask::Again));
    assert_eq!(ask(json!({"kind": "choose"})), Some(Ask::Choose));
    assert_eq!(
        ask(json!({"kind": "point", "x": "1);alert(", "y": 0})),
        None
    );
    assert_eq!(ask(json!({"kind": "step", "to": "alert"})), None);
    assert_eq!(ask(json!({"kind": "script", "text": "alert()"})), None);
}

#[test]
fn only_the_frame_the_app_opens_at_a_dev_server_is_the_previews() {
    let (picker, _) = picker(Means::Quiet);
    for (source, to) in [
        // The page's own navigations and a frame inside it: the frame kept goes on answering.
        (DEV, DEV),
        ("", DEV),
        ("about:blank", DEV),
        (APP, "hive-file://localhost/t/a.html"),
        (APP, "http://localhost:80/"),
        (APP, "not a url"),
    ] {
        assert!(!picker.framed(source, to, None), "{source} → {to}");
    }
    assert_eq!(picker.turn().frame, 0);
    assert!(picker.framed(APP, DEV, None));
    assert_eq!(picker.turn().frame, 1);
    let vite = tauri::Url::parse("http://localhost:1420").unwrap();
    assert!(picker.framed("http://localhost:1420/", DEV, Some(&vite)));
    assert_eq!(picker.turn().frame, 2);
}

#[tokio::test]
async fn an_element_is_answered_at_a_point_then_beside_it_then_with_its_component() {
    let (picker, mut asked) = open(Means::Quiet);
    // Nothing answered yet to step from or choose.
    for ask in [Ask::Choose, Ask::Again] {
        assert_eq!(
            picker.clone().answer(PORT, ask).await,
            json!({"element": null})
        );
    }
    // The keyboard alone starts at the page's root.
    let step = Ask::Step { to: Step::Child };
    let answer = vec![Ok(button(&[1]).to_string())];
    let (first, questions) = given(&picker, &mut asked, step, answer).await;
    assert_eq!(first, shown(Value::Null));
    assert_eq!(
        questions,
        [(World::Hive, json!({"path": [], "step": "child"}))]
    );
    assert_eq!(picker.turn().current, Some(kept(&[1])));
    let answer = vec![Ok(button(&[1, 0]).to_string())];
    let (at, questions) = given(&picker, &mut asked, POINT, answer).await;
    assert_eq!(at, shown(Value::Null));
    assert_eq!(questions, [(World::Hive, json!({"x": 10.0, "y": 20.5}))]);

    let step = Ask::Step { to: Step::Parent };
    // From the element it was, looked at first.
    let here = Ok(button(&[1, 0]).to_string());
    let answer = vec![here.clone(), Ok(button(&[1]).to_string())];
    let (_, questions) = given(&picker, &mut asked, step, answer).await;
    assert_eq!(
        questions,
        [
            (World::Hive, json!({"path": [1, 0]})),
            (World::Hive, json!({"path": [1, 0], "step": "parent"}))
        ]
    );
    let answer = vec![Ok(button(&[1]).to_string())];
    let (again, questions) = given(&picker, &mut asked, Ask::Again, answer).await;
    assert_eq!(again, shown(Value::Null));
    assert_eq!(questions, [(World::Hive, json!({"path": [1]}))]);

    let hint = json!({"component": "Button", "file": "/src/Card.jsx", "line": null, "used": true});
    let answers = vec![Ok(button(&[1]).to_string()), Ok(hint.to_string())];
    let (chosen, questions) = given(&picker, &mut asked, Ask::Choose, answers).await;
    assert_eq!(chosen, shown(hint));
    let path = json!({"path": [1]});
    assert_eq!(
        questions,
        [(World::Hive, path.clone()), (World::Page, path)]
    );

    // Nothing at the point: the last element stays the current one.
    let nothing = json!({"origin": "http://localhost:20001", "page": "/", "element": null});
    let (none, _) = given(&picker, &mut asked, POINT, vec![Ok(nothing.to_string())]).await;
    assert_eq!(none, json!({"element": null}));
    assert_eq!(picker.turn().current, Some(kept(&[1])));
}

/// The page was loaded again or changed in place: what is at the end of the old way is not what
/// the user saw, so it is neither stepped from nor picked.
#[tokio::test]
async fn another_element_in_the_place_of_the_last_one_is_not_taken_for_it() {
    let other = |name: &str, value: Value| {
        let mut answer = button(&[0]);
        if name == "page" {
            answer["page"] = value;
        } else {
            answer["element"][name] = value;
        }
        answer
    };
    let mut nothing = button(&[0]);
    nothing["element"] = Value::Null;
    let (picker, mut asked) = open(Means::Quiet);
    for now in [
        other("page", "/other".into()),
        other("tag", "a".into()),
        other("selector", "button#delete".into()),
        nothing,
    ] {
        for ask in [Ask::Choose, Ask::Again, Ask::Step { to: Step::Next }] {
            picker.turn().current = Some(kept(&[0]));
            let answers = vec![Ok(now.to_string())];
            let (told, questions) = given(&picker, &mut asked, ask, answers).await;
            assert_eq!(told, problem("changed"), "{ask:?} {now}");
            assert_eq!(questions.len(), 1);
            assert_eq!(picker.turn().current, None, "pointed at anew");
        }
    }
    // Its text and place may change: it is the same one.
    picker.turn().current = Some(kept(&[0]));
    let mut edited = other("text", "Saved".into());
    edited["element"]["box"][0] = 9.0.into();
    let answers = vec![Ok(edited.to_string())];
    let (told, _) = given(&picker, &mut asked, Ask::Again, answers).await;
    assert_eq!(told["element"]["picked"]["text"], "Saved");
    assert_eq!(told["element"]["box"][0], 9.0);

    // A new frame's own element is not the old one's to forget.
    let meanwhile = async {
        let (_, _, done) = asked.recv().await.unwrap();
        picker.turn().current = Some(kept(&[4]));
        done(Ok(other("tag", "a".into()).to_string()));
    };
    let (told, ()) = tokio::join!(picker.clone().answer(PORT, Ask::Again), meanwhile);
    assert_eq!(told, problem("changed"));
    assert_eq!(picker.turn().current, Some(kept(&[4])));
}

#[tokio::test]
async fn a_hint_that_says_nothing_or_breaks_its_shape_is_no_hint() {
    let (picker, mut asked) = open(Means::Quiet);
    picker.turn().current = Some(kept(&[0]));
    let only = |component: Value, file: Value| {
        json!({"component": component, "file": file, "line": 3, "used": false}).to_string()
    };
    for (hint, kept) in [
        (Ok(only(Value::Null, Value::Null)), false),
        (Ok(only(json!("A"), Value::Null)), true),
        (Ok(only(Value::Null, json!("a.vue"))), true),
        (Ok("{}".to_owned()), false),
        (
            Ok(json!({"component": 1, "file": null, "line": null, "used": false}).to_string()),
            false,
        ),
        (Err(4), false),
    ] {
        let answers = vec![Ok(button(&[0]).to_string()), hint.clone()];
        let (chosen, _) = given(&picker, &mut asked, Ask::Choose, answers).await;
        let told = &chosen["element"]["picked"]["hint"];
        assert_eq!(!told.is_null(), kept, "{hint:?}");
        if let (true, Ok(hint)) = (kept, hint) {
            let hint: Hint = serde_json::from_str(&hint).unwrap();
            assert_eq!(*told, json!(hint));
        }
    }
}

#[tokio::test]
async fn the_pages_own_world_is_asked_only_without_a_gesture() {
    let (picker, mut asked) = open(Means::Forced);
    assert_eq!(
        picker.told(),
        json!({"type": "element_picker", "ready": true})
    );
    picker.turn().current = Some(kept(&[0]));
    let answers = vec![Ok(button(&[0]).to_string())];
    let (chosen, questions) = given(&picker, &mut asked, Ask::Choose, answers).await;
    assert_eq!(chosen, shown(Value::Null));
    assert_eq!(questions.len(), 1);

    // A WebKit that would leave the gesture there is asked nothing.
    let (old, mut asked) = open(Means::None);
    assert_eq!(
        old.told(),
        json!({"type": "element_picker", "ready": false})
    );
    assert_eq!(old.answer(PORT, POINT).await, problem("failed"));
    assert!(asked.try_recv().is_err());
}

#[tokio::test]
async fn an_answer_counts_only_from_the_shown_address_and_in_its_shape() {
    let (picker, mut asked) = open(Means::Quiet);
    let from = |origin: &str| {
        let mut answer = button(&[0]);
        answer["origin"] = origin.into();
        Ok(answer.to_string())
    };
    let mut more = button(&[0]);
    more["element"]["more"] = 1.into();
    let long = |bytes: usize| {
        let mut answer = button(&[0]);
        let room = bytes - answer.to_string().len();
        answer["element"]["text"] = format!("Save{}", "x".repeat(room)).into();
        assert_eq!(answer.to_string().len(), bytes);
        Ok(answer.to_string())
    };
    for (answer, said) in [
        (from("http://localhost:20002"), "moved"),
        (from("tauri://localhost"), "moved"),
        (from("null"), "gone"),
        (Ok(String::new()), "failed"),
        (Ok(more.to_string()), "failed"),
        (long(16_385), "failed"),
        (Err(12), "gone"),
        (Err(4), "failed"),
    ] {
        let (told, _) = given(&picker, &mut asked, POINT, vec![answer]).await;
        assert_eq!(told, problem(said));
        assert_eq!(picker.turn().current, None);
    }
    let (told, _) = given(&picker, &mut asked, POINT, vec![long(16_384)]).await;
    assert_eq!(told["element"]["tag"], "button");
}

#[tokio::test]
async fn a_page_that_does_not_answer_is_asked_nothing_more_until_a_new_frame() {
    assert_eq!(LIMIT, Duration::from_secs(1));
    assert_eq!(picker(Means::Quiet).0.limit, LIMIT);
    // No preview was opened yet.
    let (none, _) = picker(Means::Quiet);
    assert_eq!(none.answer(PORT, POINT).await, problem("gone"));

    let (tx, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let soon = Duration::from_millis(50);
    let picker = Picker {
        limit: soon,
        ..Picker::new(Means::Quiet, Page(tx))
    };
    assert!(picker.framed(APP, DEV, None));
    let picker = Arc::new(picker);
    let start = std::time::Instant::now();
    assert_eq!(picker.clone().answer(PORT, POINT).await, problem("slow"));
    assert!(start.elapsed() >= soon);
    assert_eq!(picker.clone().answer(PORT, POINT).await, problem("busy"));
    // Its late answer is nobody's, and the page can be asked again.
    let (_, _, late) = asked.recv().await.unwrap();
    late(Ok(button(&[7]).to_string()));
    assert_eq!(picker.turn().current, None);
    let answer = vec![Ok(button(&[0]).to_string())];
    let (told, _) = given(&picker, &mut asked, POINT, answer).await;
    assert_eq!(told, shown(Value::Null));

    // A question that could not be asked is over too.
    let dropped = async { drop(asked.recv().await) };
    let (told, ()) = tokio::join!(picker.clone().answer(PORT, POINT), dropped);
    assert_eq!(told, problem("gone"));
    assert!(!picker.turn().asking);

    // A hung page's frame replaced: the new one is asked at once, from the start, and the old
    // question's end is not the new one's.
    assert_eq!(picker.clone().answer(PORT, POINT).await, problem("slow"));
    let (_, _, hung) = asked.recv().await.unwrap();
    assert!(picker.framed(APP, DEV, None));
    assert_eq!(picker.turn().current, None);
    let next = async {
        let (_, _, done) = asked.recv().await.unwrap();
        hung(Err(12));
        assert!(picker.turn().asking);
        done(Ok(button(&[3]).to_string()));
    };
    let (told, ()) = tokio::join!(picker.clone().answer(PORT, POINT), next);
    assert_eq!(told, shown(Value::Null));
    assert_eq!(picker.turn().current, Some(kept(&[3])));
}

#[tokio::test]
async fn an_answer_of_a_frame_replaced_meanwhile_is_no_answer() {
    let (picker, mut asked) = open(Means::Quiet);
    let replaced = async {
        let (_, _, done) = asked.recv().await.unwrap();
        assert!(picker.framed(APP, DEV, None));
        done(Ok(button(&[0]).to_string()));
    };
    let (told, ()) = tokio::join!(picker.clone().answer(PORT, POINT), replaced);
    assert_eq!(told, problem("gone"));
    assert_eq!(picker.turn().current, None);
}
