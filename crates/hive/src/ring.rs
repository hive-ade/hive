//! A kept terminal's last output (26.15): what a remote service holds of each terminal so an
//! app that reattaches gets what it missed (26.16), however long the program kept writing.

use std::collections::VecDeque;

/// How much of a terminal's output a remote service keeps (26.15, ledger 26.1 (2)).
pub const RING: usize = 1024 * 1024;

/// The last `cap` bytes of a terminal's output, and how many it ever wrote: byte offsets
/// count from the terminal's first byte, so `start()..end()` is what is still held.
pub struct Ring {
    bytes: VecDeque<u8>,
    cap: usize,
    end: u64,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self {
            bytes: VecDeque::new(),
            cap,
            end: 0,
        }
    }

    /// Adds `bytes`, dropping the oldest ones past the capacity.
    pub fn push(&mut self, bytes: &[u8]) {
        self.end += bytes.len() as u64;
        let kept = &bytes[bytes.len().saturating_sub(self.cap)..];
        let over = (self.bytes.len() + kept.len()).saturating_sub(self.cap);
        self.bytes.drain(..over);
        self.bytes.extend(kept);
    }

    /// The offset of the first byte still held.
    pub fn start(&self) -> u64 {
        self.end - self.bytes.len() as u64
    }

    /// The offset after the last byte written: every byte the terminal ever wrote.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// The bytes from offset `from` to the end, when `from` is still held (`start()..=end()`);
    /// `None` otherwise, when the reader missed bytes that are gone.
    pub fn since(&self, from: u64) -> Option<Vec<u8>> {
        self.read(from, usize::MAX)
    }

    /// How many bytes from offset `from` on are held, when `from` is (`start()..=end()`), as
    /// [`Ring::since`] would give them, without copying any.
    pub fn held(&self, from: u64) -> Option<usize> {
        let skip = usize::try_from(from.checked_sub(self.start())?).ok()?;
        (from <= self.end).then(|| self.bytes.len() - skip)
    }

    /// At most `max` bytes from offset `from` on, when `from` is still held, as
    /// [`Ring::since`]: a watcher's share of its window (29.14), never a copy of the whole ring.
    /// Copied from the ring's two halves in bulk (R32.1.8), not byte by byte.
    pub fn read(&self, from: u64, max: usize) -> Option<Vec<u8>> {
        let held = self.held(from)?;
        let skip = self.bytes.len() - held;
        let (front, back) = self.bytes.as_slices();
        // What of each half comes from `skip` on: the front's tail, or only the back's.
        let back_skip = skip.saturating_sub(front.len());
        let front = front.get(skip..).unwrap_or_default();
        let back = back.get(back_skip..).unwrap_or_default();
        let first = max.min(front.len());
        let second = (max - first).min(back.len());
        let mut bytes = Vec::with_capacity(first + second);
        bytes.extend_from_slice(front.get(..first).unwrap_or_default());
        bytes.extend_from_slice(back.get(..second).unwrap_or_default());
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_keeps_the_last_bytes_and_counts_every_one() {
        let mut ring = Ring::new(4);
        assert_eq!((ring.start(), ring.end()), (0, 0));
        assert_eq!(ring.since(0), Some(vec![]));
        ring.push(b"ab");
        ring.push(b"cd");
        assert_eq!((ring.start(), ring.end()), (0, 4));
        assert_eq!(ring.since(0).unwrap(), b"abcd");
        // Past the capacity, the oldest bytes go.
        ring.push(b"ef");
        assert_eq!((ring.start(), ring.end()), (2, 6));
        assert_eq!(ring.since(2).unwrap(), b"cdef");
        assert_eq!(ring.since(5).unwrap(), b"f");
        // At the end: nothing missing.
        assert_eq!(ring.since(6), Some(vec![]));
        // Before the start, or past the end: not held.
        assert_eq!(ring.since(1), None);
        assert_eq!(ring.since(7), None);
        // A write bigger than the ring keeps its own last bytes.
        ring.push(b"ghijklm");
        assert_eq!((ring.start(), ring.end()), (9, 13));
        assert_eq!(ring.since(9).unwrap(), b"jklm");
    }

    #[test]
    fn a_bounded_read_takes_at_most_its_share_of_what_is_held() {
        let mut ring = Ring::new(4);
        ring.push(b"abcdef");
        assert_eq!((ring.start(), ring.end()), (2, 6));
        assert_eq!(ring.read(2, 2).unwrap(), b"cd");
        assert_eq!(ring.read(3, 10).unwrap(), b"def");
        assert_eq!(ring.read(2, 0), Some(vec![]));
        assert_eq!(ring.read(6, 4), Some(vec![]));
        // Before the start, or past the end: not held.
        assert_eq!(ring.read(1, 4), None);
        assert_eq!(ring.read(7, 4), None);
    }

    #[test]
    fn reads_across_the_rings_wrap_copy_both_halves() {
        let mut ring = Ring::new(8);
        ring.push(b"abcdefgh");
        ring.push(b"ijk");
        // The oldest bytes went from the front and the new ones wrapped around: two halves.
        let (front, back) = ring.bytes.as_slices();
        assert!(!front.is_empty() && !back.is_empty(), "{front:?} {back:?}");
        assert_eq!((ring.start(), ring.end()), (3, 11));
        assert_eq!(ring.since(3).unwrap(), b"defghijk");
        // From inside either half, across the wrap or not, and cut at `max` in either half.
        for from in 3..=11 {
            for max in 0..=9 {
                let all = &b"defghijk"[(from - 3) as usize..];
                let want = &all[..max.min(all.len())];
                assert_eq!(ring.read(from, max).unwrap(), want, "from {from} max {max}");
            }
            assert_eq!(ring.held(from), Some(11 - from as usize));
        }
        assert_eq!((ring.held(2), ring.held(12)), (None, None));
    }

    #[test]
    fn the_ring_is_one_mebibyte() {
        assert_eq!(RING, 1_048_576);
    }
}
