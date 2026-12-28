//! Tells whether two tool calls are the same (37.6) without keeping what they are: a hash of the
//! tool and its normalized input, keyed at random for each agent and each run of the service. A
//! short command's plain hash could be guessed, this one says nothing without its [`Key`]; it is
//! never sent, written or printed.

use std::fmt;
use std::hash::{BuildHasher, Hasher, RandomState};

use serde_json::Value;

/// One call's hash; equal only for the same call under the same [`Key`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(u64);

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fingerprint")
    }
}

/// A random hash key, in memory only.
#[derive(Debug, Default)]
pub struct Key(RandomState);

impl Key {
    /// The call of `tool` with `input`. A shell command is its [`command`] alone: its description
    /// and timeout do not make it another one.
    pub fn of(&self, tool: &str, input: Option<&Value>) -> Fingerprint {
        let mut hasher = self.0.build_hasher();
        text(tool, &mut hasher);
        match shell(tool, input) {
            Some(line) => text(&command(line), &mut hasher),
            None => value(input.unwrap_or(&Value::Null), &mut hasher),
        }
        Fingerprint(hasher.finish())
    }
}

/// The command line of a shell tool's call.
pub fn shell<'a>(tool: &str, input: Option<&'a Value>) -> Option<&'a str> {
    let input = input.filter(|_| matches!(tool, "Bash" | "PowerShell"))?;
    input.get("command")?.as_str()
}

/// A command line without what does not change it: the blanks around its words and its empty lines.
fn command(line: &str) -> String {
    let lines = line.lines().map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.join(" ")
    });
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}

/// Each piece with its length, so no two inputs read as the same bytes.
fn text(text: &str, hasher: &mut impl Hasher) {
    hasher.write_usize(text.len());
    hasher.write(text.as_bytes());
}

/// A JSON value, whatever the order of its objects' keys (`serde_json` bounds its depth).
fn value(of: &Value, hasher: &mut impl Hasher) {
    match of {
        Value::Null => hasher.write_u8(0),
        Value::Bool(on) => hasher.write_u8(1 + u8::from(*on)),
        Value::Number(number) => {
            hasher.write_u8(3);
            text(&number.to_string(), hasher);
        }
        Value::String(string) => {
            hasher.write_u8(4);
            text(string, hasher);
        }
        Value::Array(items) => {
            hasher.write_u8(5);
            hasher.write_usize(items.len());
            for item in items {
                value(item, hasher);
            }
        }
        Value::Object(fields) => {
            hasher.write_u8(6);
            hasher.write_usize(fields.len());
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_key(|(name, _)| *name);
            for (name, field) in fields {
                text(name, hasher);
                value(field, hasher);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shell_call_is_its_command_alone() {
        let key = Key::default();
        let bash = |input: Value| key.of("Bash", Some(&input));
        let one = bash(json!({"command": "cargo test", "description": "Run", "timeout": 5}));
        let blanks = json!({"command": "  cargo \t test\n\n", "description": "Again"});
        assert_eq!(one, bash(blanks));
        assert_ne!(one, bash(json!({"command": "cargo tests"})));
        assert_ne!(one, bash(json!({"command": "cargo\ntest"})));
        let same = json!({"command": "cargo test"});
        assert_ne!(one, key.of("PowerShell", Some(&same)));
        // Another tool's `command` is a field like any other.
        let other = json!({"command": "cargo  test"});
        assert_ne!(
            key.of("mcp__x", Some(&same)),
            key.of("mcp__x", Some(&other))
        );
        // Without a command, the whole input.
        assert_ne!(bash(json!({"command": 3})), bash(json!({"command": 4})));
    }

    #[test]
    fn every_kind_of_value_tells_calls_apart() {
        let key = Key::default();
        let values = json!([
            null, false, true, 0, 1, -1, "0", "", "a", [], [[]], [null], ["a", "b"], ["ab"],
            ["b", "a"], {}, {"a": "b"}, {"b": "a"}, {"a": "b", "c": 1}, {"a": {"b": 1}}
        ]);
        let values = values.as_array().unwrap();
        for (i, a) in values.iter().enumerate() {
            for (j, b) in values.iter().enumerate() {
                let same = key.of("Edit", Some(a)) == key.of("Edit", Some(b));
                assert_eq!(same, i == j, "{a} {b}");
            }
        }
        assert_eq!(key.of("Edit", None), key.of("Edit", Some(&Value::Null)));
        assert_ne!(key.of("Edit", None), key.of("Write", None));
    }

    #[test]
    fn each_key_hashes_apart_and_nothing_prints_the_hash() {
        let (a, b) = (Key::default(), Key::default());
        let ls = json!({"command": "ls"});
        assert_ne!(a.of("Bash", Some(&ls)), b.of("Bash", Some(&ls)));
        assert_eq!(format!("{:?}", a.of("Bash", Some(&ls))), "Fingerprint");
        assert_eq!(format!("{a:?}"), "Key(RandomState { .. })");
    }

    /// A small deterministic generator for the property tests (no `proptest` in the workspace).
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            // xorshift64*
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize % n
        }

        fn blanks(&mut self, least: usize) -> String {
            let blanks = [" ", "\t", "  ", "\u{a0}", "\u{2003}"];
            let most = least + self.below(3);
            (0..most)
                .map(|_| blanks[self.below(blanks.len())])
                .collect()
        }
    }

    /// The words of each line of a command, and that command written with any blanks.
    fn commands(rng: &mut Rng) -> (Vec<Vec<&'static str>>, String) {
        let words = ["cargo", "test", "'a", "b'", "é", "&&", "\\", "x=1"];
        let mut lines = Vec::new();
        let mut written = String::new();
        for _ in 0..rng.below(3) {
            let line: Vec<&str> = (0..1 + rng.below(3))
                .map(|_| words[rng.below(words.len())])
                .collect();
            written += &rng.blanks(0);
            for word in &line {
                written += word;
                written += &rng.blanks(1);
            }
            written += ["\n", "\r\n", "\n \t\n\n"][rng.below(3)];
            lines.push(line);
        }
        (lines, written)
    }

    #[test]
    fn any_command_is_its_words_and_lines_whatever_its_blanks() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut last = (Vec::new(), String::new());
        for _ in 0..2000 {
            let (lines, written) = commands(&mut rng);
            let normal = command(&written);
            let plain: Vec<String> = lines.iter().map(|words| words.join(" ")).collect();
            assert_eq!(normal, plain.join("\n"), "{written:?}");
            // Once normal, it stays so.
            assert_eq!(command(&normal), normal);
            // Two commands are the same only when their words and lines are.
            assert_eq!(normal == last.1, lines == last.0, "{written:?}");
            last = (lines, normal);
        }
    }

    /// A value as JSON text, and the same one with its keys in another order.
    fn values(rng: &mut Rng, depth: usize) -> (String, String) {
        let kind = if depth == 0 { 0 } else { rng.below(3) };
        if kind == 0 {
            let leaf = ["null", "true", "7", "\"a b\"", "\"\""][rng.below(5)];
            return (leaf.into(), leaf.into());
        }
        let inside: Vec<(String, String)> =
            (0..rng.below(4)).map(|_| values(rng, depth - 1)).collect();
        let (mut a, mut b): (Vec<String>, Vec<String>) = inside.into_iter().unzip();
        if kind == 1 {
            return (format!("[{}]", a.join(",")), format!("[{}]", b.join(",")));
        }
        for fields in [&mut a, &mut b] {
            for (i, field) in fields.iter_mut().enumerate() {
                *field = format!("\"k{i}\":{field}");
            }
        }
        b.reverse();
        (
            format!("{{{}}}", a.join(",")),
            format!("{{{}}}", b.join(",")),
        )
    }

    #[test]
    fn any_input_is_the_same_whatever_the_order_of_its_keys() {
        let key = Key::default();
        let mut rng = Rng(0xdead_beef_cafe_f00d);
        let mut last = Value::Null;
        for _ in 0..2000 {
            let (a, b) = values(&mut rng, 3);
            let [a, b]: [Value; 2] = [a, b].map(|text| serde_json::from_str(&text).unwrap());
            assert_eq!(key.of("Edit", Some(&a)), key.of("Edit", Some(&b)), "{a}");
            let same = key.of("Edit", Some(&a)) == key.of("Edit", Some(&last));
            assert_eq!(same, a == last, "{a} {last}");
            last = a;
        }
    }
}
