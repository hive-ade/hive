// Text of someone else's (a remote's name, a path) as it may be shown.

/** Characters never shown: control and bidirectional ones, which would let it read as another. */
const UNSHOWN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;

/** `text` without control or bidirectional characters. */
export const plainText = (text: string) => text.replace(UNSHOWN, "");

/**
 * Control characters, and the ones that show nothing or reorder what is shown (zero-width, bidi,
 * fillers, variation selectors, tags): the service's set (`invisible`, `crates/hive/src/adapter.rs`),
 * out of what is taken from a terminal (38.12).
 */
const INVISIBLE =
  /\u061c|\u034f|\u115f|\u1160|\u17b4|\u17b5|[\u180b-\u180f]|[\ufe00-\ufe0f]|[\u{1d173}-\u{1d17a}]|[\p{Cc}\u00ad\u200b-\u200f\u2028-\u202e\u2060-\u206f\u2800\u3164\ufeff\uffa0\ufff0-\ufffb\u{1bca0}-\u{1bca3}\u{e0000}-\u{e0fff}]/gu;

/** `text` without a character nobody sees. */
export const visibleText = (text: string) => text.replace(INVISIBLE, "");
