//! Tiny LRU cache for derived query results (agenthub-style small bounded
//! cache). Keys are exact byte strings — a hit must match every input that can
//! change the result, so no hash collisions are possible.

pub(super) struct LruCache<V> {
    entries: Vec<(Vec<u8>, V)>,
}

const CAPACITY: usize = 8;

impl<V: Clone> LruCache<V> {
    pub(super) fn new() -> Self {
        Self { entries: Vec::new() }
    }

    /// Returns the cached value and bumps it to most-recently-used.
    pub(super) fn get(&mut self, key: &[u8]) -> Option<V> {
        let index = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(index);
        self.entries.push(entry);
        self.entries.last().and_then(|(_, v)| Some(v.clone()))
    }

    /// Inserts (or replaces) a value, evicting the least-recently-used entry.
    pub(super) fn put(&mut self, key: Vec<u8>, value: V) {
        if let Some(index) = self.entries.iter().position(|(k, _)| *k == key) {
            self.entries.remove(index);
        }
        self.entries.push((key, value));
        while self.entries.len() > CAPACITY {
            self.entries.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_least_recently_used() {
        let mut cache = LruCache::new();
        for i in 0..8u32 {
            cache.put(i.to_le_bytes().to_vec(), i * 10);
        }
        // Touch entry 0 so entry 1 becomes the LRU.
        assert_eq!(cache.get(&0u32.to_le_bytes()), Some(0));
        cache.put(8u32.to_le_bytes().to_vec(), 80);
        assert_eq!(cache.get(&1u32.to_le_bytes()), None);
        assert_eq!(cache.get(&0u32.to_le_bytes()), Some(0));
        assert_eq!(cache.get(&8u32.to_le_bytes()), Some(80));
    }

    #[test]
    fn lru_replaces_existing_key() {
        let mut cache = LruCache::new();
        cache.put(b"k".to_vec(), 1);
        cache.put(b"k".to_vec(), 2);
        assert_eq!(cache.get(b"k"), Some(2));
        assert_eq!(cache.entries.len(), 1);
    }
}
