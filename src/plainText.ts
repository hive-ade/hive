// Text of someone else's (a remote's name, a path) as it may be shown.

/** Characters never shown: control and bidirectional ones, which would let it read as another. */
const UNSHOWN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;

/** `text` without control or bidirectional characters. */
export const plainText = (text: string) => text.replace(UNSHOWN, "");
