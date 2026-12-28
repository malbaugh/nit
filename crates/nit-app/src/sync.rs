//! Locks, as nit takes them, and what is kept behind one.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The lock, even after a panic while it was held: what nit keeps behind one (maps, counters,
/// the last thing seen) is still sound, and one failed request must not fail every later one.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Work done one at a time for each key: whoever asks for a key's turn while another holds it
/// waits for it. Only a turn that is held or waited for is kept.
pub struct Turns<K> {
    held: Mutex<HashMap<K, Arc<tokio::sync::Mutex<()>>>>,
}

impl<K> Default for Turns<K> {
    fn default() -> Self {
        Self {
            held: Mutex::new(HashMap::new()),
        }
    }
}

impl<K: Eq + Hash> Turns<K> {
    /// `key`'s turn, once whoever had it is done.
    pub async fn take(&self, key: K) -> tokio::sync::OwnedMutexGuard<()> {
        let turn = {
            let mut held = lock(&self.held);
            held.retain(|_, t| Arc::strong_count(t) > 1);
            Arc::clone(held.entry(key).or_default())
        };
        turn.lock_owned().await
    }
}

/// The values of the keys used last: at most `most` of them, and at most `budget` in all by
/// their weight. The one used longest ago goes first; the one just put in always stays.
pub struct Recent<K, V> {
    most: usize,
    budget: usize,
    weigh: fn(&V) -> usize,
    clock: u64,
    weight: usize,
    kept: HashMap<K, (u64, V)>,
}

impl<K: Eq + Hash + Clone, V> Recent<K, V> {
    /// At most `most` values, whatever they weigh.
    #[must_use]
    pub fn new(most: usize) -> Self {
        Self::weighed(most, usize::MAX, |_| 0)
    }

    /// At most `most` values, and at most `budget` by `weigh`.
    #[must_use]
    pub fn weighed(most: usize, budget: usize, weigh: fn(&V) -> usize) -> Self {
        Self {
            most: most.max(1),
            budget,
            weigh,
            clock: 0,
            weight: 0,
            kept: HashMap::new(),
        }
    }

    /// `key`'s value, now the one used last.
    pub fn get<Q>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.clock += 1;
        let (used, value) = self.kept.get_mut(key)?;
        *used = self.clock;
        Some(value)
    }

    /// `key`'s value to change, now the one used last. Its weight is taken as it was put in.
    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.clock += 1;
        let (used, value) = self.kept.get_mut(key)?;
        *used = self.clock;
        Some(value)
    }

    /// Lets go of every value kept.
    pub fn clear(&mut self) {
        self.kept.clear();
        self.weight = 0;
    }

    /// Keeps `value` for `key`, letting go of the least recently used past the bounds.
    pub fn insert(&mut self, key: K, value: V) {
        self.clock += 1;
        self.weight += (self.weigh)(&value);
        if let Some((_, old)) = self.kept.insert(key, (self.clock, value)) {
            self.weight -= (self.weigh)(&old);
        }
        // The clock only goes up, so the value just put in is the only one used at this tick.
        while self.kept.len() > self.most || (self.weight > self.budget && self.kept.len() > 1) {
            let oldest = self
                .kept
                .iter()
                .filter(|(_, (used, _))| *used != self.clock)
                .min_by_key(|(_, (used, _))| *used)
                .map(|(k, _)| k.clone());
            let Some(oldest) = oldest else { break };
            self.remove(&oldest);
        }
    }

    /// Changes `key`'s value, or a new one, in place: now the one used last.
    pub fn update(&mut self, key: K, change: impl FnOnce(&mut V))
    where
        V: Default,
    {
        let mut value = self.remove(&key).unwrap_or_default();
        change(&mut value);
        self.insert(key, value);
    }

    /// Takes `key`'s value out.
    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let (_, value) = self.kept.remove(key)?;
        self.weight -= (self.weigh)(&value);
        Some(value)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_thousand_files_asked_for_keep_the_last_five_hundred_not_none() {
        let mut kept: Recent<u32, u32> = Recent::new(500);
        for i in 0..10_000 {
            kept.insert(i, i);
            // The one read often stays however many come after it.
            kept.get(&0);
        }
        assert_eq!(kept.len(), 500);
        assert!(kept.get(&0).is_some());
        assert!(kept.get(&9_999).is_some());
        assert!(kept.get(&9_000).is_none());
    }

    #[test]
    fn the_least_recently_used_goes_first_past_the_count_and_the_weight() {
        let mut kept: Recent<u32, Vec<u8>> = Recent::weighed(3, 10, Vec::len);
        kept.insert(1, vec![0; 4]);
        kept.insert(2, vec![0; 4]);
        assert!(kept.get(&1).is_some());
        kept.insert(3, vec![0; 4]);
        assert!(
            kept.get(&2).is_none(),
            "over the weight: 2 was used longest ago"
        );
        kept.insert(4, vec![0; 1]);
        kept.insert(5, vec![0; 1]);
        assert_eq!(kept.len(), 3);
        kept.insert(6, vec![0; 50]);
        assert_eq!(kept.len(), 1, "the newest stays, however heavy");
        assert!(kept.get(&6).is_some());
    }

    #[test]
    fn a_thousand_repositories_keep_only_the_last_few() {
        let mut kept: Recent<u32, String> = Recent::new(8);
        for n in 0..1000 {
            kept.insert(n, n.to_string());
        }
        assert_eq!(kept.len(), 8);
        assert!(kept.get(&999).is_some() && kept.get(&991).is_none());
    }

    #[tokio::test]
    async fn a_second_turn_waits_for_the_first() {
        let turns: Turns<u8> = Turns::default();
        let first = turns.take(1).await;
        let other = turns.take(2).await;
        let waiting = tokio::time::timeout(std::time::Duration::from_millis(50), turns.take(1));
        assert!(waiting.await.is_err());
        drop((first, other));
        let _again = turns.take(1).await;
        assert_eq!(lock(&turns.held).len(), 1, "turns nobody holds are let go");
    }

    #[tokio::test]
    async fn the_turns_of_a_thousand_folders_are_not_kept() {
        let turns: Turns<std::path::PathBuf> = Turns::default();
        for i in 0..1_000 {
            drop(
                turns
                    .take(std::path::PathBuf::from(format!("/copies/{i}")))
                    .await,
            );
        }
        assert_eq!(
            lock(&turns.held).len(),
            1,
            "only the last, until another is asked for"
        );
    }
}
