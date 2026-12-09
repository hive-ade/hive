//! Ambiguity a backtracking engine pays for (31.2b): checked on the pattern as written, never on
//! `regex-syntax`'s simplified HIR, which folds `a|a` into `a` and so hides it. Two shapes are
//! refused:
//!
//! - an alternation inside a repetition of more than one whose branches can start with the same
//!   character (`(a|a)+`, `(a|aa)+`, `(?:ab|a)+`): each repetition may take either branch;
//! - two unbounded repetitions one after the other (only parts that can match nothing between
//!   them) whose characters overlap (`a*a*`, `\w+\w+`, `.*.*`): the text can be split between
//!   them in many ways.
//!
//! Neither rule catches every slow pattern (the worker's watchdog is the guarantee); both are
//! about the shapes that make JavaScript's engine polynomial or exponential on a short line.

use regex_syntax::ast::{Ast, RepetitionKind, RepetitionRange};
use regex_syntax::hir::{Class, ClassUnicode, ClassUnicodeRange, Hir, HirKind};

/// What one part of a pattern can match, for the rules.
struct Part {
    /// Whether it can match an empty text.
    empty: bool,
    /// The characters it can start with.
    first: ClassUnicode,
    /// Every character it can match.
    chars: ClassUnicode,
    /// The characters of the unbounded repetitions that can be its first part, and its last.
    lead: ClassUnicode,
    tail: ClassUnicode,
}

impl Part {
    fn of(empty: bool, chars: ClassUnicode) -> Self {
        Self {
            empty,
            first: chars.clone(),
            chars,
            lead: ClassUnicode::empty(),
            tail: ClassUnicode::empty(),
        }
    }
}

/// Why `ast` (of `pattern`) is refused, if it is.
pub fn check(pattern: &str, ast: &Ast) -> Result<(), String> {
    part(pattern, ast, false).map(|_| ())
}

/// Whether `a` and `b` share a character.
fn overlap(a: &ClassUnicode, b: &ClassUnicode) -> bool {
    let mut both = a.clone();
    both.intersect(b);
    !both.ranges().is_empty()
}

/// `a` with `b` added.
fn with(mut a: ClassUnicode, b: &ClassUnicode) -> ClassUnicode {
    a.union(b);
    a
}

/// The characters a single-character part (a literal, `.`, a class) matches.
fn leaf(pattern: &str, ast: &Ast) -> ClassUnicode {
    if let Ast::Literal(literal) = ast {
        return ClassUnicode::new([ClassUnicodeRange::new(literal.c, literal.c)]);
    }
    // A class or `.`: what the translator makes of it (refused classes never get here).
    let hir = regex_syntax::hir::translate::Translator::new().translate(pattern, ast);
    let class = hir.as_ref().ok().and_then(class_of);
    class.unwrap_or_else(ClassUnicode::empty)
}

/// The characters of a translated class, or of a class of one character (a literal); `None`
/// for anything else.
fn class_of(hir: &Hir) -> Option<ClassUnicode> {
    match hir.kind() {
        HirKind::Class(Class::Unicode(class)) => Some(class.clone()),
        HirKind::Literal(literal) => {
            let text = String::from_utf8_lossy(&literal.0);
            Some(ClassUnicode::new(
                text.chars().map(|c| ClassUnicodeRange::new(c, c)),
            ))
        }
        _ => None,
    }
}

/// The least and most times a repetition takes its part (`None`: no most).
fn bounds(kind: &RepetitionKind) -> (u32, Option<u32>) {
    match kind {
        RepetitionKind::ZeroOrOne => (0, Some(1)),
        RepetitionKind::ZeroOrMore => (0, None),
        RepetitionKind::OneOrMore => (1, None),
        RepetitionKind::Range(RepetitionRange::Exactly(n)) => (*n, Some(*n)),
        RepetitionKind::Range(RepetitionRange::AtLeast(n)) => (*n, None),
        RepetitionKind::Range(RepetitionRange::Bounded(m, n)) => (*m, Some(*n)),
    }
}

/// `ast` read, `repeated`: inside a repetition of more than one.
fn part(pattern: &str, ast: &Ast, repeated: bool) -> Result<Part, String> {
    match ast {
        Ast::Empty(_) | Ast::Flags(_) | Ast::Assertion(_) => {
            Ok(Part::of(true, ClassUnicode::empty()))
        }
        Ast::Literal(_)
        | Ast::Dot(_)
        | Ast::ClassUnicode(_)
        | Ast::ClassPerl(_)
        | Ast::ClassBracketed(_) => Ok(Part::of(false, leaf(pattern, ast))),
        Ast::Group(group) => part(pattern, &group.ast, repeated),
        Ast::Repetition(repetition) => {
            let (least, most) = bounds(&repetition.op.kind);
            let many = most.is_none_or(|most| most > 1);
            let inner = part(pattern, &repetition.ast, repeated || many)?;
            let unbounded = most.is_none();
            let own = if unbounded {
                inner.chars.clone()
            } else {
                ClassUnicode::empty()
            };
            Ok(Part {
                empty: least == 0 || inner.empty,
                lead: with(own.clone(), &inner.lead),
                tail: with(own, &inner.tail),
                first: inner.first,
                chars: inner.chars,
            })
        }
        Ast::Alternation(alternation) => {
            let mut all = Part::of(false, ClassUnicode::empty());
            for branch in &alternation.asts {
                let branch = part(pattern, branch, repeated)?;
                if repeated && overlap(&all.first, &branch.first) {
                    return Err("repeats an alternation whose branches can start with the same character, as (a|ab)+ does, which can take very long".to_owned());
                }
                all.empty |= branch.empty;
                all.first = with(all.first, &branch.first);
                all.chars = with(all.chars, &branch.chars);
                all.lead = with(all.lead, &branch.lead);
                all.tail = with(all.tail, &branch.tail);
            }
            Ok(all)
        }
        Ast::Concat(concat) => {
            let mut all = Part::of(true, ClassUnicode::empty());
            // The unbounded repetitions the next part follows directly.
            let mut open = ClassUnicode::empty();
            for item in &concat.asts {
                let item = part(pattern, item, repeated)?;
                if overlap(&open, &item.lead) {
                    return Err("puts repetitions of the same characters one after the other, as a*a* does, which can take very long".to_owned());
                }
                if all.empty {
                    all.first = with(all.first, &item.first);
                    all.lead = with(all.lead, &item.lead);
                }
                open = if item.empty {
                    with(open, &item.tail)
                } else {
                    item.tail.clone()
                };
                all.tail = if item.empty {
                    with(all.tail, &item.tail)
                } else {
                    item.tail
                };
                all.chars = with(all.chars, &item.chars);
                all.empty &= item.empty;
            }
            Ok(all)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_class_or_a_literal_has_characters() {
        assert_eq!(class_of(&Hir::empty()), None);
        let one = class_of(&Hir::literal("é".as_bytes())).unwrap();
        assert_eq!(one.ranges(), [ClassUnicodeRange::new('é', 'é')]);
    }
}
