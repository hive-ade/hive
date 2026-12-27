use super::*;
use std::collections::HashSet;

/// A block as `<path>:<first line> > <path>:<first line> x<lines>`, `~` when changed, 1-based.
fn shown(files: &[Texts<'_>], block: &Block) -> String {
    let at = |place: Place| format!("{}:{}", files[place.file].path, place.line + 1);
    let changed = if block.changed { "~" } else { "" };
    format!(
        "{} > {} x{}{changed}",
        at(block.from),
        at(block.to),
        block.lines
    )
}

/// The blocks found between files given as path, old text and new text.
fn moved(files: &[(&str, &str, &str)]) -> Vec<String> {
    let files = texts(files);
    let blocks = find(&files).unwrap();
    check(&files, &blocks);
    blocks.iter().map(|b| shown(&files, b)).collect()
}

fn texts<'a>(files: &[(&'a str, &'a str, &'a str)]) -> Vec<Texts<'a>> {
    let text = |&(path, old, new): &(&'a str, &'a str, &'a str)| Texts {
        path,
        old: old.as_bytes(),
        new: new.as_bytes(),
    };
    files.iter().map(text).collect()
}

/// The lines of a text as the rule reads them.
fn lines(text: &[u8]) -> Vec<&str> {
    std::str::from_utf8(text).unwrap().lines().collect()
}

/// The rule, line by line, by hand: what every answer must hold.
fn check(files: &[Texts<'_>], blocks: &[Block]) {
    let (mut left, mut arrived) = (HashSet::new(), HashSet::new());
    for block in blocks {
        let what = shown(files, block);
        let ends = [
            &lines(files[block.from.file].old)[block.from.line..][..block.lines],
            &lines(files[block.to.file].new)[block.to.line..][..block.lines],
        ];
        for (a, b) in ends[0].iter().zip(ends[1]) {
            assert_eq!(a.trim(), b.trim(), "{what}");
        }
        assert_eq!(block.changed, ends[0] != ends[1], "{what}");
        let solid: Vec<&&str> = ends[0].iter().filter(|l| !l.trim().is_empty()).collect();
        assert!(solid.len() >= 3, "{what}");
        let letters = solid.iter().flat_map(|l| l.chars());
        let letters = letters.filter(|c| c.is_ascii_alphanumeric()).count();
        assert!(letters >= 20, "{what}");
        for edge in [ends[0][0], ends[0][block.lines - 1]] {
            assert!(!edge.trim().is_empty(), "{what}");
        }
        for i in 0..block.lines {
            assert!(
                left.insert((block.from.file, block.from.line + i)),
                "{what}"
            );
            assert!(arrived.insert((block.to.file, block.to.line + i)), "{what}");
        }
    }
}

const TOTAL: &str =
    "fn total(items: &[Item]) -> u32 {\n    items.iter().map(Item::price).sum()\n}\n";
const MAIN: &str = "fn main() {\n    println!(\"{}\", total(&load()));\n}\n";

#[test]
fn a_block_moved_to_another_file_is_found_at_both_ends() {
    let old = format!("{MAIN}\n{TOTAL}");
    let new = format!("mod load;\n\n{TOTAL}");
    let files = [("src/main.rs", &*old, MAIN), ("src/price.rs", "", &new)];
    assert_eq!(moved(&files), ["src/main.rs:5 > src/price.rs:3 x3"]);
}

#[test]
fn a_block_moved_in_its_file_is_the_one_that_left() {
    let big = "struct Item {\n    name: String,\n    price: u32,\n    weight: u32,\n}\n";
    let old = format!("{TOTAL}\n{big}\n{MAIN}");
    let new = format!("{big}\n{MAIN}\n{TOTAL}");
    assert_eq!(moved(&[("a.rs", &old, &new)]), ["a.rs:1 > a.rs:11 x3"]);
}

#[test]
fn a_block_indented_anew_on_the_way_is_changed() {
    let inside: String = TOTAL.lines().map(|l| format!("    {l}\n")).collect();
    let new = format!("impl Cart {{\n{inside}}}\n");
    let files = [("a.rs", TOTAL, ""), ("b.rs", "", &*new)];
    assert_eq!(moved(&files), ["a.rs:1 > b.rs:2 x3~"]);
    // A line's end is no change: CRLF there, LF here.
    let crlf = TOTAL.replace('\n', "\r\n");
    let files = [("a.rs", &*crlf, ""), ("b.rs", "", TOTAL)];
    assert_eq!(moved(&files), ["a.rs:1 > b.rs:1 x3"]);
}

#[test]
fn what_stayed_or_only_changed_in_place_did_not_move() {
    let twice = format!("{TOTAL}\n{TOTAL}");
    let inside: String = TOTAL.lines().map(|l| format!("  {l}\n")).collect();
    let block = format!("mod a {{\n{inside}}}\n");
    for files in [
        // A copy: its original is still there.
        vec![("a.rs", TOTAL, TOTAL), ("b.rs", "", TOTAL)],
        vec![("a.rs", TOTAL, &*twice)],
        // Indented where it was.
        vec![("a.rs", TOTAL, &*block)],
        // Another text, and none.
        vec![("a.rs", TOTAL, MAIN)],
        vec![("a.rs", "", ""), ("b.rs", "", "")],
        vec![],
    ] {
        assert_eq!(moved(&files), Vec::<String>::new(), "{files:?}");
    }
}

#[test]
fn a_block_says_enough_to_be_told_from_any_other() {
    let at_least = |text: &str| moved(&[("a", text, ""), ("b", "", text)]).len();
    // Three lines and twenty letters or digits, and no less.
    assert_eq!(at_least("abcdefgh1\nabcdefgh2\nab\n"), 1);
    assert_eq!(at_least("abcdefgh1\nabcdefgh2\na);\n"), 0);
    assert_eq!(at_least("abcdefgh1\nabcdefgh2 abcdefghij\n"), 0);
    // A blank line is none of them; a letter past ASCII is one.
    assert_eq!(at_least("abcdefgh1\n\nabcdefgh2 abcdefghij\n"), 0);
    assert_eq!(at_least("日本語日本語\n(\n)\n"), 0);
    let kana = "日本語日本語日\n(\n)\n";
    assert_eq!(
        find(&texts(&[("a", kana, ""), ("b", "", kana)]))
            .unwrap()
            .len(),
        1
    );
    // Nor do its ends hold one.
    let spaced = format!("\n\n{TOTAL}\n");
    let files = [("a", &*spaced, "x\n"), ("b", "y\n", &*spaced)];
    assert_eq!(moved(&files), ["a:3 > b:3 x3"]);
}

#[test]
fn one_source_goes_to_one_target_the_nearest_first() {
    // Removed once, added in three places: the same file, then the same folder, then elsewhere.
    let here = format!("{MAIN}\n{TOTAL}");
    let there = format!("{TOTAL}\n{MAIN}");
    let all = [
        ("lib/z.rs", "", TOTAL),
        ("src/a.rs", "", TOTAL),
        ("src/m.rs", &*there, &*here),
    ];
    assert_eq!(moved(&all), ["src/m.rs:1 > src/m.rs:5 x3"]);
    let gone = ("src/m.rs", TOTAL, "");
    assert_eq!(
        moved(&[all[0], all[1], gone]),
        ["src/m.rs:1 > src/a.rs:1 x3"]
    );
    assert_eq!(moved(&[all[0], gone]), ["src/m.rs:1 > lib/z.rs:1 x3"]);
    // As far, the line nearest to it; then by path.
    let low = format!("{}{TOTAL}", "\n".repeat(9));
    let files = [("src/a.rs", "", &*low), ("src/b.rs", "", TOTAL), gone];
    assert_eq!(moved(&files), ["src/m.rs:1 > src/b.rs:1 x3"]);
    let files = [("src/b.rs", "", TOTAL), ("src/a.rs", "", TOTAL), gone];
    assert_eq!(moved(&files), ["src/m.rs:1 > src/a.rs:1 x3"]);
    // Removed twice and added twice: each has its own.
    let files = [
        ("one/a", TOTAL, ""),
        ("one/b", "", TOTAL),
        ("two/a", TOTAL, ""),
        ("two/b", "", TOTAL),
    ];
    assert_eq!(
        moved(&files),
        ["one/a:1 > one/b:1 x3", "two/a:1 > two/b:1 x3"]
    );
}

#[test]
fn the_longest_block_goes_first_and_leaves_the_rest_to_others() {
    let long = format!("{TOTAL}{MAIN}");
    // Its first half is also nearer by, alone.
    let files = [
        ("a/from", &*long, ""),
        ("a/half", "", TOTAL),
        ("b/whole", "", &*long),
    ];
    assert_eq!(moved(&files), ["a/from:1 > b/whole:1 x6"]);
    // What the longest took is cut from the next, whose rest is still a block.
    let tail = format!("{MAIN}{}", MAIN.replace("load", "save"));
    let files = [
        ("a", &*long, ""),
        ("b", "", &*long),
        ("c", &*tail, ""),
        ("d", "", &*format!("{MAIN}zzz\n{tail}")),
    ];
    assert_eq!(moved(&files), ["a:1 > b:1 x6", "c:1 > d:5 x6"]);
}

#[test]
fn a_run_cut_by_a_longer_one_keeps_its_pieces() {
    let line = |n: usize| format!("line number {n} of the text\n");
    let text = |range: Range<usize>| range.map(line).collect::<String>();
    // 4..14 goes to `b` whole; `c` has 0..8 of it: only 0..4 is left.
    let files = [
        ("a", &*text(0..14), ""),
        ("b", "", &*text(4..14)),
        ("c", "", &*text(0..8)),
    ];
    assert_eq!(moved(&files), ["a:1 > c:1 x4", "a:5 > b:1 x10"]);
}

#[test]
fn blocks_end_to_end_in_the_lists_are_two() {
    // The removed lines of `a` then `b`, the added ones of `c` then `d`: as far apart.
    let files = [
        ("a", TOTAL, ""),
        ("b", MAIN, ""),
        ("c", "", TOTAL),
        ("d", "", MAIN),
    ];
    assert_eq!(moved(&files), ["a:1 > c:1 x3", "b:1 > d:1 x3"]);
    // One place there, two here: cut where a line stayed between them.
    let kept = "a line that stayed\n";
    let files = [
        ("a", &*format!("{TOTAL}{kept}{MAIN}"), kept),
        ("b", "", &*format!("{TOTAL}{MAIN}")),
    ];
    assert_eq!(moved(&files), ["a:1 > b:1 x3", "a:5 > b:4 x3"]);
    let files = [
        ("a", &*format!("{TOTAL}{MAIN}"), ""),
        ("b", kept, &*format!("{TOTAL}{kept}{MAIN}")),
    ];
    assert_eq!(moved(&files), ["a:1 > b:1 x3", "a:4 > b:5 x3"]);
}

#[test]
fn what_stands_everywhere_starts_no_block_but_may_be_in_one() {
    let copies = |n: usize, mark: &str| -> String {
        (0..n).map(|i| format!("{TOTAL}{mark}{i}\n")).collect()
    };
    let blocks = |from: usize, to: usize| {
        let (old, new) = (copies(from, "-"), copies(to, "+"));
        moved(&[("a", &old, ""), ("b", "", &new)]).len()
    };
    assert_eq!(blocks(COPIES, COPIES), COPIES);
    // On either side alone too.
    assert_eq!(blocks(COPIES + 1, 1), 0);
    assert_eq!(blocks(1, COPIES + 1), 0);
    assert_eq!(blocks(1, COPIES), 1);
    // Something beside it says which it is, on either of its sides.
    let (here, there) = (copies(COPIES + 1, "-"), copies(COPIES + 1, "+"));
    for sure in [
        format!("one two three\nfour five\nsix\n{TOTAL}"),
        format!("{TOTAL}one two three\nfour five\nsix\n"),
    ] {
        let files = [
            ("a", &*sure, ""),
            ("b", &*here, ""),
            ("c", "", &*sure),
            ("d", "", &*there),
        ];
        assert_eq!(moved(&files), ["a:1 > c:1 x6"]);
    }
}

#[test]
fn a_file_mostly_rewritten_does_not_take_its_own_lines_for_moved() {
    // Past what the line diff looks for: each kept block stays where it was, though the lines
    // around every one of them are others.
    let kept = |i: usize| format!("fn kept_{i}() {{\n    let value_kept = {i};\n}}\n");
    let old: String = (0..400)
        .map(|i| format!("old {i}\nold b {i}\n{}", kept(i)))
        .collect();
    let new: String = (0..400)
        .map(|i| format!("new {i}\nnew b {i}\n{}", kept(i)))
        .collect();
    let was: Vec<Id> = Known::new()
        .lines(old.as_bytes())
        .iter()
        .map(|l| l.0)
        .collect();
    assert!(matched(&was, &was[1..]).len() + 1 == was.len());
    assert_eq!(moved(&[("a.rs", &old, &new)]), Vec::<String>::new());
    // One that did move is told from them.
    let moved_out = new.replace(&kept(7), "") + &kept(7);
    let found = moved(&[("a.rs", &old, &moved_out)]);
    assert_eq!(found, ["a.rs:38 > a.rs:1998 x3"]);
}

#[test]
fn the_lines_once_on_each_side_that_keep_their_order_are_the_most() {
    assert_eq!(
        once(&[1, 2, 3, 4, 5], &[4, 5, 1, 2, 3]),
        [(0, 2), (1, 3), (2, 4)]
    );
    // Twice on a side is no anchor.
    assert_eq!(once(&[1, 1, 2, 3], &[1, 2, 3, 3]), [(2, 1)]);
    assert_eq!(once(&[1, 2, 3, 4], &[4, 3, 2, 1]).len(), 1);
    assert_eq!(once(&[1, 2, 3, 4, 5, 6], &[3, 1, 4, 2, 6, 5]).len(), 3);
    assert_eq!(once(&[], &[1]), []);
}

#[test]
fn what_is_between_two_lists_pairs_is_where_both_have_lines() {
    assert_eq!(gaps(&[(1, 1), (2, 3)], 4, 5), [(0..1, 0..1), (3..4, 4..5)]);
    assert_eq!(gaps(&[], 2, 3), [(0..2, 0..3)]);
    assert_eq!(gaps(&[(0, 0)], 1, 3), []);
    assert_eq!(gaps(&[(0, 0)], 3, 1), []);
}

#[test]
fn past_the_line_diffs_bound_the_lines_once_on_each_side_part_it_again() {
    // Two lines at the start, then more edits than the line diff looks for: `7` and `8` are once
    // on each side, and between them `5` twice, which only a second diff tells.
    let others = |from: Id, n: usize| (0..n as Id).map(move |i| from + i);
    let old: Vec<Id> = ([1, 2].into_iter())
        .chain(others(1000, 700))
        .chain([7, 5, 100, 5, 8])
        .collect();
    let new: Vec<Id> = ([1, 2].into_iter())
        .chain(others(9000, 600))
        .chain([7, 5, 5, 101, 8, 102])
        .collect();
    let kept = [
        (0, 0),
        (1, 1),
        (702, 602),
        (703, 603),
        (705, 604),
        (706, 606),
    ];
    assert_eq!(matched(&old, &new), kept[..2]);
    assert_eq!(unchanged(&old, &new), kept);
    // Within the bound, the line diff's word is all.
    let (old, new) = (&old[690..], &new[590..]);
    let kept = kept.map(|(a, b)| (a.wrapping_sub(690), b.wrapping_sub(590)));
    assert_eq!(unchanged(old, new), kept[2..]);
}

#[test]
fn what_a_coarse_line_diff_leaves_on_both_sides_of_a_hunk_did_not_move() {
    // Two stretches past the line diff's bound, a kept line between them, each with its own copy
    // of one block still in it: nothing is once on each side, so the diff has them as changed.
    let others =
        |mark: &str| -> String { (0..600).map(|i| format!("{mark} {}\n", i % 300)).collect() };
    let text = |mark: &str| {
        let part = |n: usize| format!("{}{TOTAL}{}", others(&format!("{mark}{n}")), "z\nz\n");
        format!("{}the kept line\n{}", part(1), part(2))
    };
    let (old, new) = (text("old"), text("new"));
    let ids = |text: &str, known: &mut Known<'static>| -> Vec<Id> {
        let text: &'static str = text.to_owned().leak();
        known.lines(text.as_bytes()).iter().map(|l| l.0).collect()
    };
    let mut known = Known::new();
    let (was, now) = (ids(&old, &mut known), ids(&new, &mut known));
    let (a, b) = (changed_ids(&was, &now), TOTAL.lines().count());
    assert!(a > 2 * b, "{a}");
    assert_eq!(moved(&[("a.rs", &old, &new)]), Vec::<String>::new());
    // One that came from another file has its place told all the same.
    let gone = ("b.rs", MAIN, "");
    let with = format!("{new}{MAIN}");
    let found = moved(&[("a.rs", &old, &with), gone]);
    assert_eq!(
        found,
        [format!("b.rs:1 > a.rs:{} x3", new.lines().count() + 1)]
    );
}

/// How many lines of `old` are not among those that did not change.
fn changed_ids(old: &[Id], new: &[Id]) -> usize {
    old.len() - unchanged(old, new).len()
}

#[test]
fn the_steps_counted_are_the_windows_the_pairs_and_the_runs() {
    // Two copies removed and three added, three lines each: 5 windows, 6 pairs looked at and 6
    // kept, 6 runs of 3 lines.
    let copies = |n: usize, mark: &str| -> String {
        (0..n).map(|i| format!("{TOTAL}{mark}{i}\n")).collect()
    };
    let (old, new) = (copies(2, "-"), copies(3, "+"));
    let files = [("a", &*old, ""), ("b", "", &*new)];
    let (blocks, steps) = counted(&texts(&files)).unwrap();
    // The windows over a mark too: 2 × 4 - 2 and 3 × 4 - 2 in all.
    assert_eq!((blocks.len(), steps), (2, 6 + 10 + 6 + 6 + 6 * 3));
}

#[test]
fn a_hunk_is_the_whole_block_wherever_the_line_diff_cut_it() {
    let slid = |text: &str, marks: &str| {
        let lines: Vec<Id> = text.bytes().map(|b| Id::from(b - b'0')).collect();
        let mut changed: Vec<bool> = marks.bytes().map(|b| b == b'x').collect();
        whole(&lines, &mut changed);
        let mark = |&on: &bool| if on { 'x' } else { '.' };
        changed.iter().map(mark).collect::<String>()
    };
    // `0` is a blank line, `9` a brace: up or down to the ends of the text or a blank line.
    assert_eq!(slid("129034", "...xxx"), "...xxx");
    assert_eq!(slid("129034929", "..xxxx..."), "...xxxx..");
    assert_eq!(slid("1290349", "..xxxx."), "...xxxx");
    assert_eq!(slid("3490129", ".xxxx.."), ".xxxx..");
    assert_eq!(slid("9340129", "xxxx..."), "xxxx...");
    assert_eq!(slid("3490349", "...xxxx"), "...xxxx");
    // By one blank line alone, when no place has two.
    assert_eq!(slid("50123126", "....xxx."), "..xxx...");
    assert_eq!(slid("50123126", "..xxx..."), "..xxx...");
    assert_eq!(slid("0349034960", "...xxxx..."), ".xxxx.....");
    assert_eq!(slid("5349034960", "...xxxx..."), "....xxxx..");
    // As good in two places: the last; and never over another hunk, nor past the ends.
    assert_eq!(slid("1111", "x..."), "...x");
    assert_eq!(slid("5111116", "..x.x.."), "...x.x.");
    assert_eq!(slid("", ""), "");
}

#[test]
fn past_a_bound_nothing_is_computed_and_it_says_which() {
    let names: Vec<String> = (0..=FILES).map(|i| format!("{i:03}")).collect();
    let many: Vec<_> = names.iter().map(|name| (&**name, "a\n", "b\n")).collect();
    assert_eq!(find(&texts(&many)), Err(TOO_MANY_FILES));
    assert_eq!(find(&texts(&many[1..])), Ok(Vec::new()));
    // A line per file and side is counted for its end: `LINES` in all.
    let blank = "\n".repeat(LINES - 2);
    assert_eq!(find(&texts(&[("a", &blank, "")])), Err(TOO_MANY_CHANGED));
    let blank = "\n".repeat(LINES - 1);
    assert_eq!(find(&texts(&[("a", &blank, "")])), Err(TOO_MANY_LINES));
    assert_eq!(find(&texts(&[("a", "", &blank)])), Err(TOO_MANY_LINES));
    let lines = "x\n".repeat(CHANGED);
    assert_eq!(find(&texts(&[("a", &lines, "")])), Ok(Vec::new()));
    let files = [("a", &*lines, ""), ("b", "", "x")];
    assert_eq!(find(&texts(&files)), Err(TOO_MANY_CHANGED));
}

/// Most steps taken for `n` changed lines, whatever they hold: their windows, [`COPIES`] pairs
/// for each, the runs those hold and what a run goes through beside its own pairs.
const STEPS: usize = 4 * COPIES + 1;

#[test]
fn hostile_texts_stay_within_the_bound_on_steps() {
    let half = CHANGED / 2;
    let equal = "}\n".repeat(half);
    let words = |n: usize, period: usize| -> String {
        (0..n)
            .map(|i| format!("the same words {}\n", i % period))
            .collect()
    };
    // A unique line before each long stretch of equal ones.
    let islands: String = (0..half)
        .map(|i| {
            if i % 100 < 3 {
                format!("island {i}\n")
            } else {
                "sea of water\n".into()
            }
        })
        .collect();
    let mut most = 0;
    for text in [
        equal,
        words(half, 1),
        words(half, 2),
        words(half, 7),
        words(half, half / COPIES),
        words(half, half),
        islands,
    ] {
        let files = [("a", &*text, ""), ("b", "", &*text)];
        let files = texts(&files);
        let (blocks, steps) = counted(&files).unwrap();
        check(&files, &blocks);
        assert!(steps <= STEPS * CHANGED, "{steps}");
        most = most.max(steps);
    }
    // The bound is looked for where it is: the pairs are counted.
    assert!(most > COPIES * half, "{most}");
}

/// A small deterministic generator (no `proptest` in the workspace), as `class`'.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n as u64) as usize
    }

    /// Lines of code, some of them everywhere, some seldom twice.
    fn text(&mut self, most: usize) -> Vec<String> {
        let n = self.below(most);
        let line = |rng: &mut Self| match rng.below(6) {
            0 => String::new(),
            1 => "}".to_owned(),
            2 => format!("    return value_{};", rng.below(3)),
            3 => format!("\tif flag_{} {{", rng.below(20)),
            _ => format!("let name_{} = make();", rng.below(400)),
        };
        (0..n).map(|_| line(self)).collect()
    }
}

/// Changed files: texts cut, put elsewhere (some indented anew), written over and copied.
fn change(rng: &mut Rng) -> Vec<(String, String, String)> {
    let n = 1 + rng.below(5);
    let old: Vec<Vec<String>> = (0..n).map(|_| rng.text(40)).collect();
    let mut new = old.clone();
    for _ in 0..rng.below(6) {
        let (from, to) = (rng.below(n), rng.below(n));
        let start = rng.below(new[from].len() + 1);
        let end = start + rng.below(new[from].len() - start + 1);
        let mut block: Vec<String> = match rng.below(4) {
            0 => new[from][start..end].to_vec(),
            _ => new[from].drain(start..end).collect(),
        };
        if rng.below(3) == 0 {
            block.iter_mut().for_each(|line| line.insert(0, ' '));
        }
        let at = rng.below(new[to].len() + 1);
        new[to].splice(at..at, block);
        let extra = rng.text(4);
        new[from].extend(extra);
    }
    let file = |(i, (old, new)): (usize, (Vec<String>, Vec<String>))| {
        let folder = if i % 2 == 0 { "src" } else { "lib" };
        (format!("{folder}/{i}.rs"), old.join("\n"), new.join("\n"))
    };
    old.into_iter().zip(new).enumerate().map(file).collect()
}

#[test]
fn every_block_found_in_any_change_follows_the_rule_in_any_order_of_the_files() {
    let mut rng = Rng(0x3716);
    let mut found = 0;
    for _ in 0..2000 {
        let made = change(&mut rng);
        let mut files: Vec<_> = made.iter().map(|(p, o, n)| (&**p, &**o, &**n)).collect();
        // `moved` checks the rule itself.
        let blocks = moved(&files);
        for _ in 0..3 {
            let (a, b) = (rng.below(files.len()), rng.below(files.len()));
            files.swap(a, b);
            assert_eq!(moved(&files), blocks, "{files:?}");
        }
        found += blocks.len();
    }
    assert!(found > 1000, "{found}");
}

#[test]
fn a_text_of_its_own_put_anywhere_is_found_whole() {
    let mut rng = Rng(0x1637);
    for _ in 0..500 {
        let mut made = change(&mut rng);
        let n = 3 + rng.below(9);
        let block: Vec<String> = (0..n).map(|i| format!("only here, line {i};")).collect();
        let text = block.join("\n");
        let mut put = |text: &str, all: &mut String| {
            let mut lines: Vec<&str> = all.lines().collect();
            lines.insert(rng.below(lines.len() + 1), text);
            *all = lines.join("\n");
        };
        // Out of one file and into another, new ones when the change has no other.
        made.push(("z/from.rs".into(), String::new(), String::new()));
        made.push(("z/to.rs".into(), String::new(), String::new()));
        let last = made.len() - 1;
        put(&text, &mut made[last - 1].1);
        put(&text, &mut made[0].2);
        let files: Vec<_> = made.iter().map(|(p, o, n)| (&**p, &**o, &**n)).collect();
        let whole = "z/from.rs:1 > src/0.rs:";
        let blocks = moved(&files);
        let hit = blocks.iter().find(|b| b.starts_with(whole));
        assert!(
            hit.is_some_and(|b| b.ends_with(&format!(" x{n}"))),
            "{blocks:?}"
        );
    }
}
