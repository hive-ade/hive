use super::*;

fn at(plugin: &str, view: &str, worktree: &str) -> ShownView {
    ShownView {
        plugin: plugin.into(),
        view: view.into(),
        host: None,
        worktree: Some(worktree.into()),
    }
}

/// Every plugin these tests show, as the catalog would have them.
fn all() -> BTreeSet<String> {
    ["docker", "git", "p"].map(str::to_owned).into()
}

fn texts(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn a_place_newly_shown_renders_and_holds_its_plugin() {
    let mut shown: Shown<u32> = Shown::default();
    let list = at("docker", "list", "/a");
    let count = at("docker", "count", "/a");
    let change = shown.show(
        1,
        10,
        vec![list.clone(), count.clone(), list.clone()],
        &all(),
    );
    assert_eq!(
        change,
        Change {
            render: vec![list.clone(), count.clone()],
            hold: texts(&["docker"]),
            release: Vec::new(),
        }
    );
    assert_eq!(shown.showing(&list), [10]);
    // The same again: nothing new; another worktree is a new place (still rendering the
    // first: it renders once that one ends).
    assert_eq!(
        shown.show(1, 10, vec![list.clone(), count.clone()], &all()),
        Change::default()
    );
    let other = at("docker", "list", "/b");
    let change = shown.show(1, 10, vec![other.clone(), count.clone()], &all());
    assert_eq!(change.render, std::slice::from_ref(&other));
    assert!(shown.showing(&list).is_empty());
    // A second app showing the place being rendered: one more after it.
    let change = shown.show(2, 20, vec![other.clone()], &all());
    assert_eq!(change.render, Vec::<ShownView>::new());
    assert_eq!(shown.done(&other, 1), After::Again);
    assert_eq!(shown.done(&other, 1), After::Ends);
    let mut both = shown.showing(&other);
    both.sort_unstable();
    assert_eq!(both, [10, 20]);
    // Gone: what it showed is forgotten; the plugin stays held by the other app, then not.
    assert_eq!(shown.forget(1), Change::default());
    assert_eq!(
        shown.forget(2),
        Change {
            release: texts(&["docker"]),
            ..Change::default()
        }
    );
    assert!(shown.showing(&other).is_empty());
}

#[test]
fn an_app_shows_a_bounded_number_of_places() {
    let mut shown: Shown<u32> = Shown::default();
    let many: Vec<ShownView> = (0..SHOWN_LIMIT + 5)
        .map(|i| at("p", &format!("v{i}"), "/w"))
        .collect();
    let change = shown.show(1, 1, many, &all());
    assert_eq!(change.render.len(), SHOWN_LIMIT);
}

#[test]
fn a_refresh_renders_each_place_of_the_view_once_coalesced() {
    let mut shown: Shown<u32> = Shown::default();
    let a = at("docker", "list", "/a");
    let b = at("docker", "list", "/b");
    let count = at("docker", "count", "/a");
    let other = at("git", "list", "/a");
    shown.show(1, 1, vec![a.clone(), count.clone(), other.clone()], &all());
    shown.show(2, 2, vec![a.clone(), b.clone()], &all());
    // `a` was asked twice (both apps): it renders once more.
    for place in [&a, &a, &b, &count, &other] {
        shown.done(place, 1);
    }
    // Every place of the view, each once.
    assert_eq!(
        shown.refresh("docker", Some("list")),
        [a.clone(), b.clone()]
    );
    // Asked again while those render: none starts, each renders once more after.
    assert_eq!(
        shown.refresh("docker", Some("list")),
        Vec::<ShownView>::new()
    );
    assert_eq!(shown.done(&a, 1), After::Again);
    assert_eq!(shown.done(&a, 1), After::Ends);
    // Every view of a plugin.
    assert_eq!(shown.done(&b, 1), After::Again);
    assert_eq!(shown.done(&b, 1), After::Ends);
    let every = shown.refresh("docker", None);
    assert_eq!(every, [count.clone(), a.clone(), b.clone()]);
    assert_eq!(shown.refresh("none", None), Vec::<ShownView>::new());
    // A render asked again whose place is no longer shown does not run again.
    shown.refresh("docker", Some("count"));
    shown.show(1, 1, vec![other], &all());
    assert_eq!(shown.done(&count, 1), After::Ends);
}

#[test]
fn renders_of_one_view_start_ten_a_second() {
    let mut shown: Shown<u32> = Shown::default();
    let now = Instant::now();
    let a = at("docker", "list", "/a");
    let b = at("docker", "list", "/b");
    let other = at("docker", "count", "/a");
    shown.show(1, 1, vec![a.clone(), b.clone(), other.clone()], &all());
    assert_eq!(shown.start(&a, now), now);
    // The next one, of any place of the view, a tenth of a second later; another view at once.
    let tenth = Duration::from_millis(100);
    assert_eq!(shown.start(&b, now), now + tenth);
    assert_eq!(shown.start(&a, now), now + 2 * tenth);
    assert_eq!(shown.start(&other, now), now);
    // Long after: at once.
    let later = now + Duration::from_secs(5);
    assert_eq!(shown.start(&a, later), later);
    assert_eq!(gap(), tenth);
}

#[test]
fn a_render_asked_again_past_its_passes_runs_anew() {
    let mut shown: Shown<u32> = Shown::default();
    let a = at("docker", "list", "/a");
    shown.show(1, 1, vec![a.clone()], &all());
    // Asked again while rendering, with no pass left: a new run renders it, and the place stays
    // rendering, so an ask meanwhile waits for that run.
    assert_eq!(shown.refresh("docker", None), Vec::<ShownView>::new());
    assert_eq!(shown.done(&a, PASSES), After::Anew);
    assert_eq!(shown.refresh("docker", None), Vec::<ShownView>::new());
    assert_eq!(shown.done(&a, 1), After::Again);
    assert_eq!(shown.done(&a, 2), After::Ends);
    // Ended: the next ask starts a run.
    assert_eq!(shown.refresh("docker", None), std::slice::from_ref(&a));
    // Not asked again, the last pass ends it.
    assert_eq!(shown.done(&a, PASSES), After::Ends);
}

#[test]
fn the_turns_kept_stay_bounded() {
    let mut shown: Shown<u32> = Shown::default();
    let now = Instant::now();
    // Views shown one after the other: only those shown and still waiting keep a turn.
    for i in 0..1000 {
        let place = at("p", &format!("v{i}"), "/w");
        shown.show(1, 1, vec![place.clone()], &all());
        shown.start(&place, now + Duration::from_millis(i));
        assert!(shown.turns() <= 1, "{}", shown.turns());
    }
    let a = at("p", "a", "/w");
    let b = at("p", "b", "/w");
    shown.show(1, 1, vec![a.clone(), b.clone()], &all());
    shown.start(&a, now);
    shown.start(&b, now);
    assert_eq!(shown.turns(), 2);
    // Past their turns: dropped at the next start.
    shown.start(&a, now + Duration::from_secs(5));
    assert_eq!(shown.turns(), 1);
}

#[test]
fn a_render_made_stale_runs_once_more() {
    let mut shown: Shown<u32> = Shown::default();
    let a = at("docker", "list", "/a");
    shown.show(1, 1, vec![a.clone()], &all());
    shown.again(&a);
    assert_eq!(shown.done(&a, 1), After::Again);
    assert_eq!(shown.done(&a, 1), After::Ends);
}

#[test]
fn a_stale_render_on_the_last_pass_still_renders_again() {
    let mut shown: Shown<u32> = Shown::default();
    let a = at("docker", "list", "/a");
    shown.show(1, 1, vec![a.clone()], &all());
    shown.again(&a);
    assert_eq!(shown.done(&a, PASSES - 1), After::Again);
    shown.again(&a);
    assert_eq!(shown.done(&a, PASSES), After::Anew);
    // The new run renders it: nothing else starts meanwhile.
    assert_eq!(shown.refresh("docker", None), Vec::<ShownView>::new());
    // No longer shown: a stale render ends there.
    shown.show(1, 1, Vec::new(), &all());
    shown.again(&a);
    assert_eq!(shown.done(&a, 1), After::Ends);
}

#[test]
fn only_known_plugins_are_held_and_one_known_later_is_held_then() {
    let mut shown: Shown<u32> = Shown::default();
    let docker = at("docker", "list", "/a");
    let git = at("git", "list", "/a");
    let none = BTreeSet::new();
    // Not in the catalog: shown, rendered, never held.
    let change = shown.show(1, 1, vec![docker.clone()], &none);
    assert_eq!(change.render, std::slice::from_ref(&docker));
    assert_eq!((change.hold, change.release), (vec![], vec![]));
    // Installed meanwhile: held at the next change, though shown before.
    let change = shown.show(1, 1, vec![docker.clone(), git.clone()], &all());
    assert_eq!(change.hold, texts(&["docker", "git"]));
    // No longer in the catalog: let go, though still shown.
    let known = BTreeSet::from(["git".to_owned()]);
    let change = shown.show(1, 1, vec![docker.clone(), git], &known);
    assert_eq!((change.hold, change.release), (vec![], texts(&["docker"])));
    // Shown by another app that knows it: held again; that app gone keeps what this one shows.
    assert_eq!(
        shown.show(2, 2, vec![docker], &all()).hold,
        texts(&["docker"])
    );
    assert_eq!(shown.forget(2), Change::default());
    assert_eq!(shown.forget(1).release, texts(&["docker", "git"]));
}

#[test]
fn a_turn_due_now_is_no_turn() {
    let mut shown: Shown<u32> = Shown::default();
    let now = Instant::now();
    let a = at("p", "a", "/w");
    let b = at("p", "b", "/w");
    shown.show(1, 1, vec![a.clone(), b.clone()], &all());
    shown.start(&a, now);
    // `a`'s next turn is due at this start: it is kept no longer.
    shown.start(&b, now + gap());
    assert_eq!(shown.turns(), 1);
}
