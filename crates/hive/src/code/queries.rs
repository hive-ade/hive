//! The app's code queries waiting for their answers (30.2b–30.4c), by session and id: one id
//! space for every kind, and one way to end any of them (`cancel_query`), whatever its work is
//! (a server's request, or a text search). A cancel may come before its query is registered
//! (the query starts off the frame loop, the cancel on it): it is kept, the last
//! [`EARLY`] of them, so that query ends as soon as it would start.

use std::collections::{HashMap, VecDeque};

use tokio::sync::oneshot;

use super::QueryId;

/// The most cancels kept for queries not registered yet.
pub const EARLY: usize = 64;

/// The queries waiting, each with what tells it it was cancelled.
#[derive(Default)]
pub struct Queries {
    waiting: HashMap<QueryId, oneshot::Sender<()>>,
    /// Cancels of queries not registered (yet), oldest first.
    early: VecDeque<QueryId>,
}

impl Queries {
    /// Registers the query `id`: what says it was cancelled (it resolves `Ok` then), or `None`
    /// when its cancel came first.
    pub fn start(&mut self, id: QueryId) -> Option<oneshot::Receiver<()>> {
        if let Some(at) = self.early.iter().position(|&early| early == id) {
            self.early.remove(at);
            return None;
        }
        let (tx, rx) = oneshot::channel();
        self.waiting.insert(id, tx);
        Some(rx)
    }

    /// The query `id` is done: a later cancel of it changes nothing.
    pub fn end(&mut self, id: QueryId) {
        self.waiting.remove(&id);
    }

    /// `cancel_query`: the query `id` is told, or, not registered, kept for when it is.
    pub fn cancel(&mut self, id: QueryId) {
        if let Some(waiting) = self.waiting.remove(&id) {
            let _ = waiting.send(());
            return;
        }
        if self.early.len() == EARLY {
            self.early.pop_front();
        }
        self.early.push_back(id);
    }

    /// The session ended: its queries are cancelled and its early cancels forgotten.
    pub fn forget(&mut self, session: u64) {
        let gone: Vec<QueryId> = (self.waiting.keys())
            .filter(|(s, _)| *s == session)
            .copied()
            .collect();
        for id in gone {
            self.cancel(id);
        }
        self.early.retain(|(s, _)| *s != session);
    }

    /// Whether no query waits.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_tells_its_query_once_and_one_before_it_ends_it_at_its_start() {
        let mut queries = Queries::default();
        let mut first = queries.start((1, 1)).unwrap();
        let mut second = queries.start((1, 2)).unwrap();
        queries.cancel((1, 1));
        assert_eq!(first.try_recv(), Ok(()));
        assert!(second.try_recv().is_err());
        // Ended: a cancel then is one before a start, of an id never used again.
        queries.end((1, 2));
        assert!(second.try_recv().is_err());
        assert!(queries.waiting.is_empty());
        // Cancelled before it started: it never starts, and the cancel is used up.
        queries.cancel((2, 7));
        assert!(queries.start((2, 7)).is_none());
        assert!(queries.start((2, 7)).is_some());
        queries.end((2, 7));
        // Another session's id is another query.
        queries.cancel((3, 7));
        assert!(queries.start((4, 7)).is_some());
    }

    #[test]
    fn early_cancels_are_kept_up_to_their_most() {
        let mut queries = Queries::default();
        for id in 0..=EARLY as u64 {
            queries.cancel((1, id));
        }
        assert_eq!(queries.early.len(), EARLY);
        // The oldest went.
        assert!(queries.start((1, 0)).is_some());
        assert!(queries.start((1, EARLY as u64)).is_none());
        assert!(queries.start((1, 1)).is_none());
    }

    #[test]
    fn a_sessions_end_cancels_its_queries_and_forgets_its_early_cancels() {
        let mut queries = Queries::default();
        let mut mine = queries.start((1, 1)).unwrap();
        let mut theirs = queries.start((2, 1)).unwrap();
        queries.cancel((1, 9));
        queries.cancel((2, 9));
        queries.forget(1);
        assert_eq!(mine.try_recv(), Ok(()));
        assert!(theirs.try_recv().is_err());
        assert!(queries.start((1, 9)).is_some());
        assert!(queries.start((2, 9)).is_none());
        queries.end((1, 9));
        queries.end((2, 1));
        assert!(queries.idle() && queries.early.is_empty());
    }
}
