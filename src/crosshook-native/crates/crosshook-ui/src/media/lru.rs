//! A least-recently-used map bounded by the summed weight of its values
//! (decoded bytes for textures), not by how many it holds.
//!
//! Hand-rolled instead of the `lru` crate: that crate is not in the
//! dependency graph and bounds by count, and a byte bound needs the same
//! bookkeeping on top of it anyway.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

struct Slot<V> {
    value: V,
    weight: usize,
    tick: u64,
}

/// An LRU whose capacity is a total weight.
pub struct WeightedLru<K, V> {
    capacity: usize,
    weight: usize,
    next_tick: u64,
    slots: HashMap<K, Slot<V>>,
    /// Recency order: the smallest tick is the least recently used.
    order: BTreeMap<u64, K>,
}

impl<K: Eq + Hash + Clone, V> WeightedLru<K, V> {
    /// An empty map that holds at most `capacity` total weight.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            weight: 0,
            next_tick: 0,
            slots: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    /// The value under `key`, marked most recently used.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let tick = self.bump();
        let slot = self.slots.get_mut(key)?;
        self.order.remove(&slot.tick);
        slot.tick = tick;
        self.order.insert(tick, key.clone());
        Some(&slot.value)
    }

    /// The value under `key`, mutably, without changing its recency.
    pub fn peek_mut(&mut self, key: &K) -> Option<&mut V> {
        self.slots.get_mut(key).map(|slot| &mut slot.value)
    }

    /// Whether `key` is present, without changing its recency.
    pub fn contains(&self, key: &K) -> bool {
        self.slots.contains_key(key)
    }

    /// Inserts `value` with `weight`, replacing any value under `key`, and
    /// evicts least recently used entries until the total fits. Returns every
    /// value that left the map: the replaced one, the evicted ones, and
    /// `value` itself when it alone is heavier than the capacity (it is then
    /// not stored).
    pub fn insert(&mut self, key: K, value: V, weight: usize) -> Vec<V> {
        self.insert_keeping(key, value, weight, |_| false)
    }

    /// [`Self::insert`], but entries whose key `keep` accepts are never
    /// evicted: the map then stays over its capacity until [`Self::trim`]
    /// finds them released. The inserted entry is kept too.
    pub fn insert_keeping(
        &mut self,
        key: K,
        value: V,
        weight: usize,
        keep: impl Fn(&K) -> bool,
    ) -> Vec<V> {
        let mut gone: Vec<V> = self.remove(&key).into_iter().collect();
        if weight > self.capacity {
            gone.push(value);
            return gone;
        }
        let tick = self.bump();
        self.order.insert(tick, key.clone());
        self.slots.insert(
            key.clone(),
            Slot {
                value,
                weight,
                tick,
            },
        );
        self.weight += weight;
        gone.extend(self.trim(|candidate| *candidate == key || keep(candidate)));
        gone
    }

    /// Evicts least recently used entries that `keep` does not accept until
    /// the total fits the capacity, or only kept entries are left. Returns
    /// the evicted values.
    pub fn trim(&mut self, keep: impl Fn(&K) -> bool) -> Vec<V> {
        let mut excess = self.weight.saturating_sub(self.capacity);
        let mut victims = Vec::new();
        for key in self.order.values() {
            if excess == 0 {
                break;
            }
            if keep(key) {
                continue;
            }
            excess = excess.saturating_sub(self.slots[key].weight);
            victims.push(key.clone());
        }
        victims
            .iter()
            .filter_map(|key| self.remove(key))
            .collect()
    }

    /// Removes and returns the value under `key`.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let slot = self.slots.remove(key)?;
        self.order.remove(&slot.tick);
        self.weight -= slot.weight;
        Some(slot.value)
    }

    /// Removes every entry and returns the values.
    pub fn drain(&mut self) -> Vec<V> {
        self.order.clear();
        self.weight = 0;
        self.slots.drain().map(|(_, slot)| slot.value).collect()
    }

    /// Summed weight of the stored values.
    pub fn weight(&self) -> usize {
        self.weight
    }

    /// Number of stored values.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether nothing is stored.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    fn bump(&mut self) -> u64 {
        self.next_tick += 1;
        self.next_tick
    }
}

#[cfg(test)]
mod tests {
    use super::WeightedLru;

    #[test]
    fn evicts_least_recently_used_by_weight() {
        let mut lru = WeightedLru::new(100);
        assert!(lru.insert("a", 'a', 40).is_empty());
        assert!(lru.insert("b", 'b', 40).is_empty());
        // Touch "a" so "b" is now the oldest.
        assert_eq!(lru.get(&"a"), Some(&'a'));
        assert_eq!(lru.insert("c", 'c', 30), vec!['b']);
        assert_eq!(lru.weight(), 70);
        assert!(lru.contains(&"a") && lru.contains(&"c") && !lru.contains(&"b"));
    }

    #[test]
    fn evicts_as_many_as_it_takes() {
        let mut lru = WeightedLru::new(100);
        for (key, value) in [(1, 'x'), (2, 'y'), (3, 'z')] {
            lru.insert(key, value, 30);
        }
        assert_eq!(lru.insert(4, 'w', 95), vec!['x', 'y', 'z']);
        assert_eq!((lru.len(), lru.weight()), (1, 95));
    }

    #[test]
    fn a_value_heavier_than_the_capacity_is_not_stored() {
        let mut lru = WeightedLru::new(10);
        lru.insert("small", 1, 5);
        assert_eq!(lru.insert("huge", 2, 11), vec![2]);
        assert_eq!(
            (lru.len(), lru.weight()),
            (1, 5),
            "nothing else was evicted"
        );
    }

    #[test]
    fn replacing_a_key_returns_the_old_value_and_reweighs() {
        let mut lru = WeightedLru::new(100);
        lru.insert("a", 1, 60);
        assert_eq!(lru.insert("a", 2, 20), vec![1]);
        assert_eq!(lru.weight(), 20);
        assert_eq!(lru.get(&"a"), Some(&2));
        assert_eq!(lru.remove(&"a"), Some(2));
        assert!(lru.is_empty() && lru.weight() == 0);
    }

    #[test]
    fn kept_entries_are_never_evicted() {
        let mut lru = WeightedLru::new(100);
        lru.insert("a", 'a', 40);
        lru.insert("b", 'b', 40);
        // "a" is the oldest but kept: "b" goes instead.
        assert_eq!(lru.insert_keeping("c", 'c', 40, |key| *key == "a"), vec!['b']);
        // Everything else kept: the map goes over its capacity.
        assert!(lru
            .insert_keeping("d", 'd', 40, |key| ["a", "c"].contains(key))
            .is_empty());
        assert_eq!(lru.weight(), 120);
        // Released again: the oldest unkept entries go first.
        assert_eq!(lru.trim(|key| *key == "d"), vec!['a']);
        assert_eq!(lru.weight(), 80);
        assert!(lru.trim(|_| false).is_empty(), "within capacity");
    }

    #[test]
    fn drain_empties_the_map() {
        let mut lru = WeightedLru::new(100);
        lru.insert(1, 'a', 10);
        lru.insert(2, 'b', 10);
        let mut drained = lru.drain();
        drained.sort_unstable();
        assert_eq!(drained, vec!['a', 'b']);
        assert_eq!((lru.len(), lru.weight()), (0, 0));
    }
}
