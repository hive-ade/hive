//! A shared terminal's output to its watchers (29.14, `docs/spike/multiplayer.md` §5.3): every
//! terminal of a shared service keeps a [`Ring`], and each app watching it without driving reads
//! that ring from its own offset, with its own window.
//!
//! - **Only the driver paces the PTY** (9.19's window, [`crate::terminal::Output`]). Nothing here
//!   waits: a watcher whose window is full is skipped by [`Fanout::pump`] until it acknowledges,
//!   so a slow watcher never slows the agent.
//! - **Its acknowledgements are not trusted** for the service's memory: a watcher's app is a
//!   teammate's (spike §8). [`Fanout::pump`] is told what each watcher's queue still holds,
//!   unwritten, and that counts against the window whatever the watcher acknowledged, so an app
//!   that acknowledges everything and reads nothing never gets more than a window queued.
//! - **A watcher left behind** (its offset no longer in the ring, the program wrote more than the
//!   ring holds while its window was full) gets a reset: `terminal_reset` at the last window of
//!   output the ring holds (`max(start, end - window)`, so it sees what is recent), then the ring
//!   from there, as 26.16's reattach does, and its xterm redraws.
//! - **No low-water mark**: a full watcher is sent again as soon as it acknowledges. The app
//!   acknowledges in 64 KiB batches (9.19's `ACK_BYTES`), so its frames are that large, not one
//!   per small acknowledgement.
//!
//! Pure: the daemon calls [`Fanout::pump`] after each PTY read and each watcher's `ack`, and puts
//! what it returns on each watcher's channel, cut into frames.

use crate::ring::Ring;

/// A watcher's window (9.19's [`crate::terminal::HIGH_WATER`]): it is sent nothing more while
/// what it was sent and has not acknowledged, or what its queue still holds unwritten, reaches
/// this. A pump sends at most the room left, so neither ever exceeds it.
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
    /// No watcher reads before this offset (29.14a): what was written before the terminal was
    /// shared.
    floor: u64,
    /// The least a watcher whose queue still holds some of its output is sent at once (a 32nd
    /// of its window): a slow one is sent a few large frames, never so many small ones that its
    /// queue's frame cap drops it. Once its queue is written it is sent the rest, however
    /// little.
    least: usize,
}

impl<K: Copy + Eq> Fanout<K> {
    /// No watchers yet; each gets `window` bytes unacknowledged at most ([`WINDOW`]).
    pub fn new(window: usize) -> Self {
        Self {
            window,
            readers: Vec::new(),
            floor: 0,
            least: window / 32,
        }
    }

    /// No watcher reads before `offset` from now on: one watching from earlier, or reset, starts
    /// there.
    pub fn floor(&mut self, offset: u64) {
        self.floor = self.floor.max(offset);
        let floor = self.floor;
        for (_, r) in &mut self.readers {
            r.offset = r.offset.max(floor);
        }
    }

    /// `key` watches from offset `from` on (the ring's end for an app that starts now, or the
    /// offset its app last wrote for one that comes back). A watcher already there only moves to
    /// `from`: its window stays as full as it was, so watching again and again never sends more
    /// than one window that was not acknowledged.
    pub fn watch(&mut self, key: K, from: u64) {
        let from = from.max(self.floor);
        match self.readers.iter_mut().find(|(k, _)| *k == key) {
            Some((_, r)) => r.offset = from,
            None => {
                let reader = Reader {
                    offset: from,
                    unacked: 0,
                };
                self.readers.push((key, reader));
            }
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
    /// window has room for; a reset to the last window the ring holds for one whose offset it no
    /// longer holds. `queued`
    /// names the bytes each watcher's queue still holds, not yet written to its connection: they
    /// count as unacknowledged, whatever it acknowledged. A watcher with a full window, or with
    /// nothing new, is skipped (no entry).
    pub fn pump(&mut self, ring: &Ring, queued: impl Fn(K) -> usize) -> Vec<(K, Out)> {
        let window = self.window;
        let mut sent = Vec::new();
        for (key, r) in &mut self.readers {
            let unwritten = queued(*key);
            r.unacked = r.unacked.max(unwritten);
            let room = window.saturating_sub(r.unacked);
            if room == 0 {
                continue;
            }
            // How much it would be sent, worked out before any of it is copied.
            let out = match ring.held(r.offset).map(|held| held.min(room)) {
                Some(0) => continue,
                // Its queue still holds some: it waits for more, so its frames stay large
                // (pumped again once its queue is written, so the tail always goes out).
                Some(len) if len < self.least && unwritten > 0 => continue,
                Some(_) => Out::Bytes(ring.read(r.offset, room).unwrap_or_default()),
                None => {
                    // The last window it can be sent: the most recent output, as much as the
                    // ring still holds.
                    // Never below the floor: a reader is at it or past it, and behind the ring's
                    // start only when the floor is too.
                    r.offset = ring.start().max(ring.end().saturating_sub(window as u64));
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

    /// Every watcher's queue written out: only its acknowledgements count.
    fn none<K>(_: K) -> usize {
        0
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
        assert_eq!(fanout.pump(&ring, none), vec![]);
        fanout.watch(1, 0);
        fanout.watch(2, 4);
        assert_eq!(
            fanout.pump(&ring, none),
            vec![(1, bytes(b"abcd")), (2, bytes(b"ef"))]
        );
        assert_eq!((fanout.offset(1), fanout.offset(2)), (Some(4), Some(6)));
        // 1's window is full and 2 has nothing new: neither is sent anything.
        assert_eq!(fanout.pump(&ring, none), vec![]);
        ring.push(b"gh");
        // 2 has room for 2 more.
        assert_eq!(fanout.pump(&ring, none), vec![(2, bytes(b"gh"))]);
        // An acknowledgement makes room for that much.
        fanout.ack(1, 3);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"efg"))]);
        fanout.ack(1, 1);
        fanout.ack(2, 4);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"h"))]);
        assert_eq!((fanout.offset(1), fanout.offset(2)), (Some(8), Some(8)));
    }

    #[test]
    fn a_watcher_that_acknowledges_more_than_it_was_sent_gets_one_window_only() {
        let ring = ring(16, b"abcdefgh");
        let mut fanout = Fanout::new(2);
        fanout.watch(1, 0);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"ab"))]);
        fanout.ack(1, u32::MAX);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"cd"))]);
        // A key that is not watching: nothing changes.
        fanout.ack(7, 2);
        assert_eq!(fanout.pump(&ring, none), vec![]);
        assert_eq!(fanout.offset(7), None);
    }

    #[test]
    fn a_watcher_left_behind_is_reset_to_the_last_window_the_ring_holds() {
        let mut ring = ring(6, b"ab");
        let mut fanout = Fanout::new(2);
        fanout.watch(1, 0);
        fanout.watch(2, 0);
        assert_eq!(
            fanout.pump(&ring, none),
            vec![(1, bytes(b"ab")), (2, bytes(b"ab"))]
        );
        // The program writes on while both windows are full: nothing is sent, nothing waits.
        ring.push(b"cdefghij");
        assert_eq!((ring.start(), ring.end()), (4, 10));
        assert_eq!(fanout.pump(&ring, none), vec![]);
        // 1 acknowledges: its offset 2 is gone, so it starts again one window before the end
        // (the most recent output), not at the ring's start.
        fanout.ack(1, 2);
        let reset = Out::Reset {
            offset: 8,
            bytes: b"ij".to_vec(),
        };
        assert_eq!(fanout.pump(&ring, none), vec![(1, reset)]);
        assert_eq!(fanout.offset(1), Some(10));
        // Then on from there, never reset again while it keeps up.
        ring.push(b"kl");
        fanout.ack(1, 2);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"kl"))]);
        // 2 is still full and still behind.
        assert_eq!(fanout.offset(2), Some(2));
        // A window larger than what the ring still holds: the ring's start.
        let mut ring = Ring::new(4);
        ring.push(b"ab");
        let mut fanout = Fanout::new(8);
        fanout.watch(1, 0);
        assert_eq!(fanout.pump(&ring, |_| 8), vec![]);
        ring.push(b"cdefgh");
        fanout.ack(1, u32::MAX);
        let reset = Out::Reset {
            offset: 4,
            bytes: b"efgh".to_vec(),
        };
        assert_eq!(fanout.pump(&ring, none), vec![(1, reset)]);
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
        assert_eq!(fanout.pump(&ring, none), vec![(1, reset)]);
        // An empty ring resets too, with no bytes.
        let mut fanout = Fanout::new(8);
        fanout.watch(1, 1);
        let reset = Out::Reset {
            offset: 0,
            bytes: vec![],
        };
        assert_eq!(fanout.pump(&Ring::new(8), none), vec![(1, reset)]);
    }

    #[test]
    fn watching_again_moves_the_offset_never_the_window_and_unwatching_stops() {
        let ring = ring(16, b"abcdef");
        let mut fanout = Fanout::new(4);
        fanout.watch(1, 0);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"abcd"))]);
        // Watching again, as often as it likes, moves it but leaves its window full: nothing
        // more is sent until it acknowledges.
        for _ in 0..100 {
            fanout.watch(1, 1);
            assert_eq!(fanout.pump(&ring, none), vec![]);
        }
        assert_eq!(fanout.offset(1), Some(1));
        fanout.ack(1, 4);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"bcde"))]);
        fanout.watch(2, 5);
        assert!(fanout.unwatch(1));
        assert!(!fanout.unwatch(1));
        assert_eq!(fanout.offset(1), None);
        assert_eq!(fanout.pump(&ring, none), vec![(2, bytes(b"f"))]);
    }

    #[test]
    fn a_watcher_that_acknowledges_without_reading_never_gets_more_than_its_queue_can_hold() {
        let mut ring = ring(64, b"");
        let mut fanout = Fanout::new(4);
        fanout.watch(1, 0);
        fanout.watch(2, 0);
        // 1's connection reads nothing: its queue keeps what it was sent. 2's reads everything.
        let mut queue = 0;
        for _ in 0..10 {
            ring.push(b"abcdefgh");
            fanout.ack(1, u32::MAX);
            fanout.ack(2, u32::MAX);
            for (key, out) in fanout.pump(&ring, |key| if key == 1 { queue } else { 0 }) {
                if key == 1 {
                    queue += out.bytes().len();
                }
            }
            assert!(queue <= 4, "queued {queue}");
        }
        assert_eq!((queue, fanout.offset(1)), (4, Some(4)));
        // 2 kept up, a window per pump.
        assert_eq!(fanout.offset(2), Some(40));
        // Its queue written but for 3 bytes: 1 byte of room, whatever it acknowledged (and it is
        // behind the ring's start by now).
        fanout.ack(1, u32::MAX);
        fanout.ack(2, u32::MAX);
        let sent = fanout.pump(&ring, |key| if key == 1 { 3 } else { 0 });
        let reset = Out::Reset {
            offset: 76,
            bytes: b"e".to_vec(),
        };
        assert_eq!(sent, vec![(1, reset), (2, bytes(b"abcd"))]);
        // Acknowledging does not lower the window below what is still queued.
        fanout.ack(1, u32::MAX);
        assert_eq!(
            fanout.pump(&ring, |key| if key == 1 { 4 } else { 0 }),
            vec![]
        );
        // 2's own count stands too: it has not acknowledged its last window.
        assert_eq!(fanout.offset(2), Some(44));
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
                        // Watching again keeps what it has not acknowledged; its screen is
                        // the output from there on.
                        let unacked = screens[key].as_ref().map_or(0, |s| s.unacked);
                        screens[key] = Some(Screen {
                            start: from,
                            bytes: Vec::new(),
                            unacked,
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
        for (key, out) in fanout.pump(ring, none) {
            let screen = screens[key]
                .as_mut()
                .expect("a pump sends to watchers only");
            assert!(!out.bytes().is_empty() || matches!(out, Out::Reset { .. }));
            if let Out::Reset { offset, .. } = out {
                let last = ring.end().saturating_sub(TEST_WINDOW as u64);
                assert_eq!(offset, ring.start().max(last));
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

    #[test]
    fn no_watcher_reads_below_the_floor_nor_is_reset_below_it() {
        let mut ring = ring(16, b"abcdef");
        let mut fanout = Fanout::new(4);
        fanout.watch(1, 0);
        // The floor moves a watcher already there, and any that starts.
        fanout.floor(4);
        fanout.floor(2);
        fanout.watch(2, 1);
        assert_eq!((fanout.offset(1), fanout.offset(2)), (Some(4), Some(4)));
        assert_eq!(
            fanout.pump(&ring, none),
            vec![(1, bytes(b"ef")), (2, bytes(b"ef"))]
        );
        // A floor past the ring's start: one behind is reset at or past it.
        ring.push(&[b'x'; 20]);
        let mut behind = Fanout::new(4);
        behind.watch(1, 0);
        behind.floor(12);
        assert_eq!(behind.offset(1), Some(12));
        assert_eq!(behind.pump(&ring, none), vec![(1, bytes(b"xxxx"))]);
    }

    #[test]
    fn a_watcher_whose_queue_holds_some_is_sent_large_frames_and_the_tail_once_written() {
        let mut ring = ring(256, b"a");
        let mut fanout = Fanout::new(64);
        fanout.watch(1, 0);
        // Its queue written: what there is, however little, unacknowledged or not.
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"a"))]);
        ring.push(b"b");
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"b"))]);
        // Its queue holding some: nothing under a 32nd of its window (2 bytes), then all of it.
        ring.push(b"c");
        assert_eq!(fanout.pump(&ring, |_| 1), vec![]);
        ring.push(b"d");
        assert_eq!(fanout.pump(&ring, |_| 1), vec![(1, bytes(b"cd"))]);
        // The tail goes out once its queue is written, with nothing more acknowledged.
        ring.push(b"e");
        assert_eq!(fanout.pump(&ring, |_| 1), vec![]);
        assert_eq!(fanout.pump(&ring, none), vec![(1, bytes(b"e"))]);
        assert_eq!(Fanout::<u8>::new(WINDOW).least, 16 * 1024);
    }
}
