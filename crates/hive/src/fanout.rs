//! A shared terminal's output to its watchers (29.14, `docs/spike/multiplayer.md` §5.3): every
//! terminal of a shared service keeps a [`Ring`], and each app watching it without driving reads
//! that ring from its own offset, with its own window.
//!
//! - **Only the driver paces the PTY** (9.19's window, [`crate::terminal::Output`]). Nothing here
//!   waits: a watcher whose window is full is skipped by [`Fanout::pump`] until it acknowledges,
//!   so a slow watcher never slows the agent.
//! - **A watcher left behind** (its offset no longer in the ring, the program wrote more than the
//!   ring holds while its window was full) gets a reset: the ring's start, then the ring from
//!   there, as 26.16's reattach sends `terminal_reset`, and its xterm redraws.
//!
//! Pure: the daemon calls [`Fanout::pump`] after each PTY read and each watcher's `ack`, and puts
//! what it returns on each watcher's channel, cut into frames.

use crate::ring::Ring;

/// The output a watcher may have unacknowledged (9.19's [`crate::terminal::HIGH_WATER`]): what a
/// watcher's queue holds at most.
pub const WINDOW: usize = crate::terminal::HIGH_WATER;

/// What one watcher is sent by a [`Fanout::pump`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// The output after what it was sent before.
    Bytes(Vec<u8>),
    /// It was left behind: `terminal_reset {offset}` (the ring's start), then `bytes`, the ring
    /// from there on.
    Reset { offset: u64, bytes: Vec<u8> },
}

impl Out {
    /// The terminal output it carries.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Bytes(bytes) | Self::Reset { bytes, .. } => bytes,
        }
    }
}

/// Where one watcher is: the offset of the next byte it is sent, and how much it was sent that
/// it has not acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reader {
    offset: u64,
    unacked: usize,
}

/// The watchers of one terminal, each keyed by its session (`K`), in the order they started.
pub struct Fanout<K> {
    window: usize,
    readers: Vec<(K, Reader)>,
}

impl<K: Copy + Eq> Fanout<K> {
    /// No watchers yet; each gets `window` bytes unacknowledged at most ([`WINDOW`]).
    pub fn new(window: usize) -> Self {
        Self {
            window,
            readers: Vec::new(),
        }
    }

    /// `key` watches from offset `from` on (the ring's end for an app that starts now, or the
    /// offset its app last wrote for one that comes back), with a fresh window: a watcher that
    /// was already there starts over, as a reattach does (26.16).
    pub fn watch(&mut self, key: K, from: u64) {
        let reader = Reader {
            offset: from,
            unacked: 0,
        };
        match self.readers.iter_mut().find(|(k, _)| *k == key) {
            Some((_, r)) => *r = reader,
            None => self.readers.push((key, reader)),
        }
    }

    /// `key` stops watching; false when it was not.
    pub fn unwatch(&mut self, key: K) -> bool {
        let before = self.readers.len();
        self.readers.retain(|(k, _)| *k != key);
        self.readers.len() < before
    }

    /// `key`'s app wrote `bytes` of this terminal's output to its screen. More than it was sent
    /// counts as all of it; a key that is not watching is ignored.
    pub fn ack(&mut self, key: K, bytes: u32) {
        if let Some((_, r)) = self.readers.iter_mut().find(|(k, _)| *k == key) {
            r.unacked = r.unacked.saturating_sub(bytes as usize);
        }
    }

    /// The offset of the next byte `key` is sent, while it watches.
    pub fn offset(&self, key: K) -> Option<u64> {
        let (_, r) = self.readers.iter().find(|(k, _)| *k == key)?;
        Some(r.offset)
    }

    /// What each watcher is sent now from `ring`: what it has not been sent, as much as its
    /// window has room for; a reset for one whose offset the ring no longer holds. A watcher
    /// with a full window, or with nothing new, is skipped (no entry).
    pub fn pump(&mut self, ring: &Ring) -> Vec<(K, Out)> {
        let window = self.window;
        let mut sent = Vec::new();
        for (key, r) in &mut self.readers {
            let room = window.saturating_sub(r.unacked);
            if room == 0 {
                continue;
            }
            let out = match ring.read(r.offset, room) {
                Some(bytes) if bytes.is_empty() => continue,
                Some(bytes) => Out::Bytes(bytes),
                None => {
                    r.offset = ring.start();
                    let bytes = ring.read(r.offset, room).unwrap_or_default();
                    Out::Reset {
                        offset: r.offset,
                        bytes,
                    }
                }
            };
            let len = out.bytes().len();
            r.offset += len as u64;
            r.unacked += len;
            sent.push((*key, out));
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(cap: usize, bytes: &[u8]) -> Ring {
        let mut ring = Ring::new(cap);
        ring.push(bytes);
        ring
    }

    fn bytes(text: &[u8]) -> Out {
        Out::Bytes(text.to_vec())
    }

    #[test]
    fn the_window_is_the_drivers() {
        assert_eq!(WINDOW, 512 * 1024);
    }

    #[test]
    fn each_watcher_reads_from_its_own_offset_as_much_as_its_window_holds() {
        let mut ring = ring(16, b"abcdef");
        let mut fanout = Fanout::new(4);
        assert_eq!(fanout.pump(&ring), vec![]);
        fanout.watch(1, 0);
        fanout.watch(2, 4);
        assert_eq!(
            fanout.pump(&ring),
            vec![(1, bytes(b"abcd")), (2, bytes(b"ef"))]
        );
        assert_eq!((fanout.offset(1), fanout.offset(2)), (Some(4), Some(6)));
        // 1's window is full and 2 has nothing new: neither is sent anything.
        assert_eq!(fanout.pump(&ring), vec![]);
        ring.push(b"gh");
        // 2 has room for 2 more.
        assert_eq!(fanout.pump(&ring), vec![(2, bytes(b"gh"))]);
        // An acknowledgement makes room for that much.
        fanout.ack(1, 3);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"efg"))]);
        fanout.ack(1, 1);
        fanout.ack(2, 4);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"h"))]);
        assert_eq!((fanout.offset(1), fanout.offset(2)), (Some(8), Some(8)));
    }

    #[test]
    fn a_watcher_that_acknowledges_more_than_it_was_sent_gets_one_window_only() {
        let ring = ring(16, b"abcdefgh");
        let mut fanout = Fanout::new(2);
        fanout.watch(1, 0);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"ab"))]);
        fanout.ack(1, u32::MAX);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"cd"))]);
        // A key that is not watching: nothing changes.
        fanout.ack(7, 2);
        assert_eq!(fanout.pump(&ring), vec![]);
        assert_eq!(fanout.offset(7), None);
    }

    #[test]
    fn a_watcher_left_behind_the_rings_start_is_reset_to_it() {
        let mut ring = ring(4, b"ab");
        let mut fanout = Fanout::new(2);
        fanout.watch(1, 0);
        fanout.watch(2, 0);
        assert_eq!(
            fanout.pump(&ring),
            vec![(1, bytes(b"ab")), (2, bytes(b"ab"))]
        );
        // The program writes on while both windows are full: nothing is sent, nothing waits.
        ring.push(b"cdefgh");
        assert_eq!((ring.start(), ring.end()), (4, 8));
        assert_eq!(fanout.pump(&ring), vec![]);
        // 1 acknowledges: its offset 2 is gone, so it starts again at the ring's start.
        fanout.ack(1, 2);
        let reset = Out::Reset {
            offset: 4,
            bytes: b"ef".to_vec(),
        };
        assert_eq!(fanout.pump(&ring), vec![(1, reset)]);
        assert_eq!(fanout.offset(1), Some(6));
        // Then on from there, never reset again while it keeps up.
        fanout.ack(1, 2);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"gh"))]);
        // 2 is still full and still behind.
        assert_eq!(fanout.offset(2), Some(2));
    }

    #[test]
    fn a_watcher_past_the_end_is_reset_to_the_whole_ring() {
        let ring = ring(8, b"abc");
        let mut fanout = Fanout::new(8);
        fanout.watch(1, 9);
        let reset = Out::Reset {
            offset: 0,
            bytes: b"abc".to_vec(),
        };
        assert_eq!(fanout.pump(&ring), vec![(1, reset)]);
        // An empty ring resets too, with no bytes.
        let mut fanout = Fanout::new(8);
        fanout.watch(1, 1);
        let reset = Out::Reset {
            offset: 0,
            bytes: vec![],
        };
        assert_eq!(fanout.pump(&Ring::new(8)), vec![(1, reset)]);
    }

    #[test]
    fn watching_again_starts_over_and_unwatching_stops() {
        let ring = ring(16, b"abcdef");
        let mut fanout = Fanout::new(4);
        fanout.watch(1, 0);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"abcd"))]);
        // Again, from another offset, with a fresh window (its full one forgotten).
        fanout.watch(1, 1);
        assert_eq!(fanout.pump(&ring), vec![(1, bytes(b"bcde"))]);
        fanout.watch(2, 5);
        assert!(fanout.unwatch(1));
        assert!(!fanout.unwatch(1));
        assert_eq!(fanout.offset(1), None);
        assert_eq!(fanout.pump(&ring), vec![(2, bytes(b"f"))]);
    }

    /// The window of the random runs: small, so it fills often.
    const TEST_WINDOW: usize = 8;

    /// A small xorshift: the same sequence on every run, so a failure replays.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    /// What one watcher's app has on its screen: from `start` on, reset by `Out::Reset`.
    #[derive(Default)]
    struct Screen {
        start: u64,
        bytes: Vec<u8>,
        unacked: usize,
    }

    /// Over many random runs of writes, acknowledgements, watches and pumps, for three watchers:
    /// no watcher ever has more than its window unacknowledged, each screen is exactly the
    /// terminal's output from where it last started, and a watcher that acknowledges everything
    /// catches up with the ring's end.
    #[test]
    fn every_watcher_sees_the_output_in_order_within_its_window() {
        const CAP: usize = 24;
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..300 {
            let mut ring = Ring::new(CAP);
            let mut log: Vec<u8> = Vec::new();
            let mut fanout = Fanout::new(TEST_WINDOW);
            let mut screens: [Option<Screen>; 3] = Default::default();
            for _ in 0..60 {
                let key = rng.below(3) as usize;
                match rng.below(6) {
                    0 | 1 => {
                        let n = rng.below(CAP as u64 + 6) as usize;
                        let chunk: Vec<u8> = (0..n).map(|_| rng.below(256) as u8).collect();
                        ring.push(&chunk);
                        log.extend(&chunk);
                    }
                    2 => {
                        if let Some(screen) = &mut screens[key] {
                            let n = rng.below(screen.unacked as u64 + 1) as usize;
                            screen.unacked -= n;
                            fanout.ack(key, n as u32);
                        }
                    }
                    3 => {
                        let from = ring.start() + rng.below(ring.end() - ring.start() + 1);
                        fanout.watch(key, from);
                        screens[key] = Some(Screen {
                            start: from,
                            ..Screen::default()
                        });
                    }
                    4 => {
                        assert_eq!(fanout.unwatch(key), screens[key].take().is_some());
                    }
                    _ => {}
                }
                deliver(&mut fanout, &ring, &mut screens, &log);
            }
            // Everyone acknowledges everything, as often as it takes: each catches up.
            for _ in 0..(log.len() / TEST_WINDOW + 2) {
                for (key, screen) in screens.iter_mut().enumerate() {
                    if let Some(screen) = screen {
                        fanout.ack(key, screen.unacked as u32);
                        screen.unacked = 0;
                    }
                }
                deliver(&mut fanout, &ring, &mut screens, &log);
            }
            for (key, screen) in screens.iter().enumerate() {
                if let Some(screen) = screen {
                    assert_eq!(fanout.offset(key), Some(ring.end()));
                    assert_eq!(screen.start + screen.bytes.len() as u64, ring.end());
                }
            }
        }
    }

    /// Pumps once and checks every watcher's screen against the terminal's whole output `log`.
    fn deliver(
        fanout: &mut Fanout<usize>,
        ring: &Ring,
        screens: &mut [Option<Screen>; 3],
        log: &[u8],
    ) {
        for (key, out) in fanout.pump(ring) {
            let screen = screens[key]
                .as_mut()
                .expect("a pump sends to watchers only");
            assert!(!out.bytes().is_empty() || matches!(out, Out::Reset { .. }));
            if let Out::Reset { offset, .. } = out {
                assert_eq!(offset, ring.start());
                screen.start = offset;
                screen.bytes.clear();
            }
            screen.bytes.extend(out.bytes());
            screen.unacked += out.bytes().len();
            assert!(screen.unacked <= TEST_WINDOW, "{key} over its window");
        }
        for (key, screen) in screens.iter().enumerate() {
            if let Some(screen) = screen {
                let start = screen.start as usize;
                assert_eq!(screen.bytes, log[start..start + screen.bytes.len()]);
                let next = screen.start + screen.bytes.len() as u64;
                assert_eq!(fanout.offset(key), Some(next));
            }
        }
    }
}
