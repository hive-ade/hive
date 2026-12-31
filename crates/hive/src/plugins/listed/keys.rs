//! Who may sign Hive's list of plugins (39.12f, `docs/spike/plugins-languages.md` §5): the two
//! public keys below, and nothing else. **This is the one place they are written.** A test's keys
//! live under its own tests, and a test here holds these two to the ids the human gave, so no
//! build can ship with another.
//!
//! They are minisign 2's own kind, SLH-DSA-SHA2-128s: a signature of it is always
//! [`SIGNATURE`] characters, so the shorter Ed25519 ones, the "legacy" ones among them, are refused
//! by their length before anything else is looked at, and `minisign-verify` refuses them again.

use minisign_verify::{PublicKey, Signature};

use super::Refused;

/// The keys: the first signs in the CI of `hive-ade/plugins` (its id is `677304E0E0944B64`), the
/// second (`808D562A6361B044`) never touches GitHub: the human keeps it offline, for the day the
/// first is stolen. That day Hive is released without the first.
pub const KEYS: [&str; 2] = [
    "U0xkS5Tg4ARzZ5YfveXtHW+BBV0Ecr/FX6grzj3r0HQYCrzxToLlqAlZ",
    "U0xEsGFjKlaNgMxgi15zIGqozPsK97pikgZ3reQ8UXvLc3fK9/p84KB9",
];

/// What the signature says it is of (minisign's trusted comment, signed with the list): a file
/// signed by the same key for another use is no list.
pub const COMMENT: &str = "hive plugin list";

/// The characters of a signature, in base64: two for its kind, eight for its key's id and
/// 7,856 bytes of SLH-DSA-SHA2-128s.
pub const SIGNATURE: usize = 10_488;

/// Checks that `signature` (the list's first line) is one of `body` by one of `keys`. With no key
/// nothing is ever right.
pub fn verify(keys: &[&str], signature: &str, body: &[u8]) -> Result<(), Refused> {
    if keys.is_empty() {
        return Err(Refused::NoKey);
    }
    if signature.len() != SIGNATURE {
        return Err(Refused::Unsigned);
    }
    let file = format!("untrusted comment:\n{signature}\ntrusted comment: {COMMENT}\n");
    let signature = Signature::decode(&file).map_err(|_| Refused::Unsigned)?;
    let right = keys.iter().any(|key| {
        let key = PublicKey::from_base64(key);
        // Never the legacy kind, whatever the key.
        key.is_ok_and(|key| key.verify(body, &signature, false).is_ok())
    });
    right.then_some(()).ok_or(Refused::Unsigned)
}

/// Checks `signature` against Hive's own [`KEYS`].
pub fn signed(signature: &str, body: &[u8]) -> Result<(), Refused> {
    verify(&KEYS, signature, body)
}

#[cfg(test)]
mod tests;
