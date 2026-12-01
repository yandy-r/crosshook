//! Subscriptions keyed by a stable id, gpui's counterpart of iced's
//! `Subscription::run_with(id, ..)`.
//!
//! A view keeps one [`Keyed`] per kind of stream (jobs, launch sessions) and
//! calls [`Keyed::sync`] with the ids it wants live, as often as it likes
//! (every update or render). An id already present keeps its running task, so
//! re-syncing never starts a duplicate stream; an id no longer wanted drops its
//! task, which cancels it (dropping a gpui `Task` cancels the future).

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::hash::Hash;

/// Live tasks keyed by a stable id. `T` is a gpui `Task<()>` in the app; any
/// value works, which keeps this registry testable without gpui.
#[derive(Debug)]
pub struct Keyed<K, T> {
    live: HashMap<K, T>,
}

impl<K, T> Default for Keyed<K, T> {
    fn default() -> Self {
        Self {
            live: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone, T> Keyed<K, T> {
    /// Starts `key` unless it is already live. Returns whether it started.
    /// `start` runs only when it does, so a caller holding a pre-subscribed
    /// handle loses nothing when the id is live: the handle is dropped unused.
    pub fn ensure(&mut self, key: K, start: impl FnOnce() -> T) -> bool {
        match self.live.entry(key) {
            Entry::Occupied(_) => false,
            Entry::Vacant(slot) => {
                slot.insert(start());
                true
            }
        }
    }

    /// Makes exactly `keys` live: starts the missing ones with `start` (which
    /// may decline with `None`), keeps the present ones, and drops the rest.
    pub fn sync(
        &mut self,
        keys: impl IntoIterator<Item = K>,
        mut start: impl FnMut(&K) -> Option<T>,
    ) {
        let wanted: Vec<K> = keys.into_iter().collect();
        self.live.retain(|key, _| wanted.contains(key));
        for key in wanted {
            if let Entry::Vacant(slot) = self.live.entry(key) {
                if let Some(task) = start(slot.key()) {
                    slot.insert(task);
                }
            }
        }
    }

    /// Stops `key`'s task, e.g. once its stream finished. Returns whether it
    /// was live.
    pub fn remove(&mut self, key: &K) -> bool {
        self.live.remove(key).is_some()
    }

    /// Whether `key` has a task.
    pub fn contains(&self, key: &K) -> bool {
        self.live.contains_key(key)
    }

    /// Number of live tasks.
    pub fn len(&self) -> usize {
        self.live.len()
    }

    /// Whether no task is live.
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::Keyed;

    /// Counts live instances, standing in for a running stream.
    struct Stream(Rc<Cell<usize>>);

    impl Stream {
        fn start(live: &Rc<Cell<usize>>, started: &Cell<usize>) -> Self {
            live.set(live.get() + 1);
            started.set(started.get() + 1);
            Self(live.clone())
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    #[test]
    fn identity_is_stable_across_resyncs() {
        let live = Rc::new(Cell::new(0));
        let started = Cell::new(0);
        let mut keyed = Keyed::default();
        for _ in 0..5 {
            keyed.sync(["job-a", "job-b"], |_| Some(Stream::start(&live, &started)));
        }
        assert_eq!(started.get(), 2, "re-syncing never restarts a live id");
        assert_eq!(live.get(), 2, "no duplicate streams");

        keyed.sync(["job-b", "job-c"], |_| Some(Stream::start(&live, &started)));
        assert_eq!(started.get(), 3, "only the new id starts");
        assert_eq!(live.get(), 2, "the dropped id's stream stopped");
        assert!(!keyed.contains(&"job-a"));
    }

    #[test]
    fn ensure_keeps_the_first_stream() {
        let live = Rc::new(Cell::new(0));
        let started = Cell::new(0);
        let mut keyed = Keyed::default();
        assert!(keyed.ensure("s1", || Stream::start(&live, &started)));
        assert!(!keyed.ensure("s1", || Stream::start(&live, &started)));
        assert_eq!((started.get(), live.get(), keyed.len()), (1, 1, 1));
        assert!(keyed.remove(&"s1"));
        assert_eq!(live.get(), 0);
        assert!(keyed.is_empty());
    }

    #[test]
    fn a_declined_start_stays_absent() {
        let mut keyed: Keyed<&str, ()> = Keyed::default();
        keyed.sync(["gone"], |_| None);
        assert!(keyed.is_empty());
    }
}
