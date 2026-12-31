use super::*;

/// The body the fixtures sign. Test keys made for this test: the keys that sign the list are
/// [`KEYS`] alone.
const BODY: &[u8] = br#"{"schema":1}"#;
const TEST: &str = "U0zrXucm/mcm4qOj2piwFIMbahMoJnjeiFPT+drOq1t9LMbTmlkRZRqm";
/// Another test key of the same kind, and an Ed25519 one.
const OTHER: &str = "U0zwvrmZfaw1sEgRZN+QdgK72Utd08XpLBudxKz7I+pp93Ku8fLTCdeX";
const ED25519: &str = "RWSNRb29QRhkd7YoGgnSLdRW6cZ+6BRm6Yk2WFiB4+q1MZ8dK1UGl95O";

/// `BODY` signed by [`TEST`] as the list is; the same with another trusted comment; by
/// [`ED25519`]; and by it in minisign's first ("legacy") way.
const SIGNED: &str = include_str!("fixtures/signed.txt");
const COMMENTED: &str = include_str!("fixtures/comment.txt");
const BY_ED25519: &str = include_str!("fixtures/ed25519.txt");
const LEGACY: &str = include_str!("fixtures/legacy.txt");

/// The bytes of `text`, in base64 without a last `=`.
fn bytes(text: &str) -> Vec<u8> {
    let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let six = |c| letters.find(c).unwrap() as u32;
    let four = |part: &[u8]| part.iter().fold(0, |all, c| all << 6 | six(*c as char));
    let parts = text.as_bytes().chunks(4);
    parts
        .flat_map(|part| four(part).to_be_bytes()[1..].to_vec())
        .collect()
}

/// A key's id, as minisign writes it.
fn id(key: &str) -> String {
    let bytes = bytes(key);
    assert_eq!(&bytes[..2], b"SL", "not an SLH-DSA key");
    let id: Vec<String> = bytes[2..10]
        .iter()
        .rev()
        .map(|b| format!("{b:02X}"))
        .collect();
    id.concat()
}

#[test]
fn the_keys_are_the_two_the_human_gave_and_never_a_test_one() {
    // Whole: an id is only what a key says of itself.
    let given = [
        "U0xkS5Tg4ARzZ5YfveXtHW+BBV0Ecr/FX6grzj3r0HQYCrzxToLlqAlZ",
        "U0xEsGFjKlaNgMxgi15zIGqozPsK97pikgZ3reQ8UXvLc3fK9/p84KB9",
    ];
    assert_eq!(KEYS, given);
    let ids: Vec<_> = KEYS.iter().map(|key| id(key)).collect();
    assert_eq!(ids, ["677304E0E0944B64", "808D562A6361B044"]);
    for key in KEYS {
        assert!(PublicKey::from_base64(key).is_ok());
        assert!(![TEST, OTHER, ED25519].contains(&key));
    }
    // Nothing a test key signed is a list to Hive.
    for signature in [SIGNED, COMMENTED, BY_ED25519, LEGACY] {
        assert_eq!(signed(signature, BODY), Err(Refused::Unsigned));
    }
}

#[test]
fn a_real_signature_by_one_of_the_keys_is_right_for_its_body_alone() {
    assert_eq!(SIGNED.len(), SIGNATURE);
    assert_eq!(verify(&[TEST], SIGNED, BODY), Ok(()));
    assert_eq!(verify(&[OTHER, TEST], SIGNED, BODY), Ok(()));
    // By another key, of another body, or for another use.
    let refused = Err(Refused::Unsigned);
    assert_eq!(verify(&[OTHER], SIGNED, BODY), refused);
    assert_eq!(verify(&[TEST], SIGNED, &BODY[1..]), refused);
    assert_eq!(verify(&[TEST], SIGNED, b""), refused);
    assert_eq!(verify(&[TEST], COMMENTED, BODY), refused);
    // Changed anywhere: its kind, its key's id, its own bytes.
    for at in [0, 5, 20, SIGNATURE / 2, SIGNATURE - 5] {
        let mut changed = SIGNED.as_bytes().to_vec();
        changed[at] = if changed[at] == b'A' { b'B' } else { b'A' };
        let changed = String::from_utf8(changed).unwrap();
        assert_eq!(verify(&[TEST], &changed, BODY), refused, "at {at}");
    }
    // Not base64 at all, or with a line of its own inside.
    assert_eq!(verify(&[TEST], &"!".repeat(SIGNATURE), BODY), refused);
    let lines = format!("{}\n{}", &SIGNED[..9], &SIGNED[10..]);
    assert_eq!(verify(&[TEST], &lines, BODY), refused);
}

#[test]
fn an_ed25519_signature_is_refused_by_any_key() {
    for signature in [BY_ED25519, LEGACY] {
        // Right for minisign: it is Hive that takes none.
        for keys in [&[ED25519][..], &[TEST], &[ED25519, TEST], &KEYS] {
            assert_eq!(verify(keys, signature, BODY), Err(Refused::Unsigned));
        }
        // Nor as long as the right kind.
        let long = format!("{signature}{}", "A".repeat(SIGNATURE - signature.len()));
        assert_eq!(verify(&[ED25519], &long, BODY), Err(Refused::Unsigned));
    }
}

#[test]
fn with_no_key_nothing_is_right() {
    for signature in [SIGNED, BY_ED25519, ""] {
        assert_eq!(verify(&[], signature, BODY), Err(Refused::NoKey));
    }
    // One that is no key is none that signs.
    for key in ["", "REPLACE_ME"] {
        assert_eq!(verify(&[key], SIGNED, BODY), Err(Refused::Unsigned));
    }
}
