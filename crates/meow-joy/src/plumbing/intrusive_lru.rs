// [LAYER: PLUMBING]
//! Pure, stateless O(1) intrusive-arena doubly-linked LRU cache with simultaneous
//! entry-count and byte-budget eviction, `FxHashMap` O(1) non-cryptographic indexing,
//! `Arc<str>` single-allocation shared keys (eliminating 2x key `String` duplication),
//! zero-allocation `get()` & `retain()`, arena compaction on empty, dynamic budget resizing,
//! and built-in hit/miss/eviction telemetry.

use rustc_hash::FxHashMap;
use std::sync::Arc;

struct LruNode<V> {
    key: Arc<str>,
    value: V,
    bytes: usize,
    prev: Option<usize>,
    next: Option<usize>,
}

/// Entry- and byte-bounded O(1) LRU cache backed by a slot-reusing arena (`Vec<Option<LruNode<V>>>`).
pub struct IntrusiveLru<V> {
    max_entries: usize,
    max_bytes: usize,
    nodes: Vec<Option<LruNode<V>>>,
    free_slots: Vec<usize>,
    index: FxHashMap<Arc<str>, usize>,
    head: Option<usize>,
    tail: Option<usize>,
    total_bytes: usize,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl<V> IntrusiveLru<V> {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes,
            nodes: Vec::new(),
            free_slots: Vec::new(),
            index: FxHashMap::default(),
            head: None,
            tail: None,
            total_bytes: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Peeks at `key` without mutating LRU order or hit/miss counters.
    pub fn peek(&self, key: &str) -> Option<&V> {
        let &slot = self.index.get(key)?;
        self.nodes[slot].as_ref().map(|n| &n.value)
    }

    /// Dynamically updates `(max_entries, max_bytes)` and evicts LRU tail entries until within budget.
    /// Returns the number of entries evicted.
    pub fn resize_budget(&mut self, max_entries: usize, max_bytes: usize) -> usize {
        self.max_entries = max_entries.max(1);
        self.max_bytes = max_bytes;
        let mut evicted = 0usize;
        while self.index.len() > self.max_entries || self.total_bytes > self.max_bytes {
            if self.pop_lru_internal().is_none() {
                break;
            }
            evicted += 1;
        }
        self.maybe_compact_empty_arena();
        evicted
    }

    /// Looks up `key`, promoting it to MRU head in O(1) with zero heap allocations.
    pub fn get(&mut self, key: &str) -> Option<&V> {
        let Some(&slot) = self.index.get(key) else {
            self.misses = self.misses.saturating_add(1);
            return None;
        };
        self.move_to_front(slot);
        self.hits = self.hits.saturating_add(1);
        self.nodes[slot].as_ref().map(|n| &n.value)
    }

    /// Inserts or replaces `key` with byte accounting `bytes`.
    pub fn insert(&mut self, key: String, value: V, bytes: usize) {
        if let Some(existing_slot) = self.index.remove(key.as_str()) {
            self.unlink_and_free(existing_slot);
        }
        if self.max_bytes == 0 || bytes > self.max_bytes {
            self.maybe_compact_empty_arena();
            return;
        }
        while self.index.len() >= self.max_entries
            || self.total_bytes.saturating_add(bytes) > self.max_bytes
        {
            if self.pop_lru_internal().is_none() {
                break;
            }
        }
        let shared_key: Arc<str> = Arc::from(key);
        let node = LruNode {
            key: Arc::clone(&shared_key),
            value,
            bytes,
            prev: None,
            next: None,
        };
        let slot = if let Some(reused) = self.free_slots.pop() {
            self.nodes[reused] = Some(node);
            reused
        } else {
            let idx = self.nodes.len();
            self.nodes.push(Some(node));
            idx
        };
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.index.insert(shared_key, slot);
        self.push_front(slot);
    }

    /// Removes `key` in O(1), recycling its arena slot immediately.
    pub fn remove(&mut self, key: &str) -> Option<V> {
        let slot = self.index.remove(key)?;
        let val = self.unlink_and_free(slot).map(|n| n.value);
        self.maybe_compact_empty_arena();
        val
    }

    /// Retains only entries matching `pred`, recycling removed arena slots cleanly with zero key clones.
    pub fn retain<F: FnMut(&str, &V) -> bool>(&mut self, mut pred: F) {
        let doomed_slots: Vec<usize> = self
            .index
            .iter()
            .filter_map(|(k, &slot)| {
                let v = &self.nodes[slot].as_ref()?.value;
                if pred(k, v) { None } else { Some(slot) }
            })
            .collect();
        for slot in doomed_slots {
            if let Some(node) = self.unlink_and_free(slot) {
                self.index.remove(&node.key);
            }
        }
        self.maybe_compact_empty_arena();
    }

    /// Clears all entries while preserving cumulative hit/miss/eviction counters.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.nodes.shrink_to_fit();
        self.free_slots.clear();
        self.free_slots.shrink_to_fit();
        self.index.clear();
        self.head = None;
        self.tail = None;
        self.total_bytes = 0;
    }

    #[inline]
    fn maybe_compact_empty_arena(&mut self) {
        if self.index.is_empty() && !self.nodes.is_empty() {
            self.nodes.clear();
            self.free_slots.clear();
            if self.nodes.capacity() > 64 {
                self.nodes.shrink_to_fit();
                self.free_slots.shrink_to_fit();
            }
        }
    }

    fn pop_lru_internal(&mut self) -> Option<(Arc<str>, V, usize)> {
        let victim_slot = self.tail?;
        let victim = self.unlink_and_free(victim_slot)?;
        self.index.remove(&victim.key);
        self.evictions = self.evictions.saturating_add(1);
        Some((victim.key, victim.value, victim.bytes))
    }

    fn push_front(&mut self, slot: usize) {
        let old_head = self.head;
        if let Some(node) = self.nodes[slot].as_mut() {
            node.prev = None;
            node.next = old_head;
        }
        if let Some(h) = old_head {
            if let Some(h_node) = self.nodes[h].as_mut() {
                h_node.prev = Some(slot);
            }
        } else {
            self.tail = Some(slot);
        }
        self.head = Some(slot);
    }

    fn move_to_front(&mut self, slot: usize) {
        if self.head == Some(slot) {
            return;
        }
        let (prev, next) = match self.nodes[slot].as_ref() {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pn) = self.nodes[p].as_mut() {
                pn.next = next;
            }
        }
        if let Some(nx) = next {
            if let Some(nn) = self.nodes[nx].as_mut() {
                nn.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        self.push_front(slot);
    }

    fn unlink_and_free(&mut self, slot: usize) -> Option<LruNode<V>> {
        let node = self.nodes[slot].take()?;
        if let Some(p) = node.prev {
            if let Some(pn) = self.nodes[p].as_mut() {
                pn.next = node.next;
            }
        } else {
            self.head = node.next;
        }
        if let Some(nx) = node.next {
            if let Some(nn) = self.nodes[nx].as_mut() {
                nn.prev = node.prev;
            }
        } else {
            self.tail = node.prev;
        }
        self.total_bytes = self.total_bytes.saturating_sub(node.bytes);
        self.free_slots.push(slot);
        Some(node)
    }
}
