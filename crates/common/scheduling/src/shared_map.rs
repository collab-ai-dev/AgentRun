//! A sorted map in small chunks shared by pointer. A copy costs one pointer, a change copies the
//! one chunk it touches, and [`SharedMap::changes`] walks two maps past every chunk they share:
//! what a node publishes at each create, and what a reader compares, costs what moved and not
//! what is held.
//!
//! Sharing is lost by building a map again: change the map there is.

use std::sync::Arc;

/// The most entries of one chunk.
const CHUNK_MOST: usize = 32;

/// How full a map built in bulk fills its chunks, so that the next inserts split none.
const CHUNK_BUILT: usize = 24;

/// A chunk left with this many entries or fewer joins a neighbour with room for it.
const CHUNK_JOINS: usize = 8;

type Chunk<K, V> = Arc<Vec<(K, V)>>;

/// The map.
#[derive(Clone)]
pub struct SharedMap<K, V> {
    /// None is empty; the keys rise through them.
    chunks: Arc<Vec<Chunk<K, V>>>,
    len: usize,
}

impl<K, V> Default for SharedMap<K, V> {
    fn default() -> Self {
        SharedMap {
            chunks: Arc::new(Vec::new()),
            len: 0,
        }
    }
}

impl<K: std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for SharedMap<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K: PartialEq, V: PartialEq> PartialEq for SharedMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.is(other) || (self.len == other.len && self.iter().eq(other.iter()))
    }
}

impl<K: Eq, V: Eq> Eq for SharedMap<K, V> {}

impl<K, V> SharedMap<K, V> {
    /// An empty map.
    pub fn new() -> Self {
        SharedMap::default()
    }

    /// Whether both are one map that neither has changed since: told by one pointer.
    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.chunks, &other.chunks)
    }

    /// How many entries it holds.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Its entries in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.chunks
            .iter()
            .flat_map(|chunk| chunk.iter())
            .map(|(key, value)| (key, value))
    }

    /// Its keys in order.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|(key, _)| key)
    }

    /// Its values in key order.
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|(_, value)| value)
    }
}

impl<K: Ord + Clone, V: Clone> SharedMap<K, V> {
    /// The chunk `key` is or would be in, and its place there; none in an empty map.
    fn find<Q: Ord + ?Sized>(&self, key: &Q) -> Option<(usize, Result<usize, usize>)>
    where
        K: std::borrow::Borrow<Q>,
    {
        let after = self.chunks.partition_point(|chunk| {
            chunk
                .first()
                .is_some_and(|(first, _)| first.borrow() <= key)
        });
        let at = after.saturating_sub(1);
        let chunk = self.chunks.get(at)?;
        Some((
            at,
            chunk.binary_search_by(|(held, _)| held.borrow().cmp(key)),
        ))
    }

    /// The value of `key`.
    pub fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
    {
        let (chunk, place) = self.find(key)?;
        self.chunks[chunk].get(place.ok()?).map(|(_, value)| value)
    }

    /// Whether it holds `key`.
    pub fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        K: std::borrow::Borrow<Q>,
    {
        self.get(key).is_some()
    }

    /// Sets the value of `key`; answers the one before.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let Some((at, place)) = self.find(&key) else {
            Arc::make_mut(&mut self.chunks).push(Arc::new(vec![(key, value)]));
            self.len = 1;
            return None;
        };
        let chunks = Arc::make_mut(&mut self.chunks);
        let chunk = Arc::make_mut(&mut chunks[at]);
        match place {
            Ok(place) => Some(std::mem::replace(&mut chunk[place].1, value)),
            Err(place) => {
                chunk.insert(place, (key, value));
                if chunk.len() > CHUNK_MOST {
                    let upper = chunk.split_off(chunk.len() / 2);
                    chunks.insert(at + 1, Arc::new(upper));
                }
                self.len += 1;
                None
            }
        }
    }

    /// Removes `key`; answers its value. One that is not there copies nothing.
    pub fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: std::borrow::Borrow<Q>,
    {
        let (at, place) = self.find(key)?;
        let place = place.ok()?;
        let chunks = Arc::make_mut(&mut self.chunks);
        let chunk = Arc::make_mut(&mut chunks[at]);
        let (_, value) = chunk.remove(place);
        self.len -= 1;
        let left = chunk.len();
        if left == 0 {
            chunks.remove(at);
        } else if left <= CHUNK_JOINS {
            join(chunks, at);
        }
        Some(value)
    }

    /// Every key whose value differs between `before` and `after`, in key order, with its value
    /// in each. A chunk both maps share is not looked into.
    pub fn changes<'a>(before: &'a Self, after: &'a Self) -> Vec<Change<'a, K, V>>
    where
        V: PartialEq,
    {
        let mut changes = Vec::new();
        if before.is(after) {
            return changes;
        }
        let (mut old, mut new) = (Cursor::new(&before.chunks), Cursor::new(&after.chunks));
        loop {
            while old.skips_with(&mut new) {}
            let order = match (old.entry(), new.entry()) {
                (None, None) => return changes,
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some((left, _)), Some((right, _))) => left.cmp(right),
            };
            let was = order.is_le().then(|| old.take()).flatten();
            let is = order.is_ge().then(|| new.take()).flatten();
            let (value_before, value_after) =
                (was.map(|(_, value)| value), is.map(|(_, value)| value));
            if value_before != value_after
                && let Some((key, _)) = was.or(is)
            {
                changes.push(Change {
                    key,
                    before: value_before,
                    after: value_after,
                });
            }
        }
    }
}

/// Appends the chunk at `at` to the smaller neighbour that has room for it.
fn join<K: Clone, V: Clone>(chunks: &mut Vec<Chunk<K, V>>, at: usize) {
    let moving = chunks[at].len();
    let neighbours = [at.checked_sub(1), Some(at + 1)];
    let Some(into) = neighbours
        .into_iter()
        .flatten()
        .filter(|near| {
            chunks
                .get(*near)
                .is_some_and(|chunk| chunk.len() + moving <= CHUNK_MOST)
        })
        .min_by_key(|near| chunks[*near].len())
    else {
        return;
    };
    let (left, right) = (at.min(into), at.max(into));
    let upper = chunks.remove(right);
    Arc::make_mut(&mut chunks[left]).extend(upper.iter().cloned());
}

/// A key whose value differs between two maps.
#[derive(Debug, PartialEq, Eq)]
pub struct Change<'a, K, V> {
    /// The key.
    pub key: &'a K,
    /// Its value before; none where it is new.
    pub before: Option<&'a V>,
    /// Its value after; none where it is gone.
    pub after: Option<&'a V>,
}

struct Cursor<'a, K, V> {
    chunks: &'a [Chunk<K, V>],
    place: usize,
}

impl<'a, K, V> Cursor<'a, K, V> {
    fn new(chunks: &'a [Chunk<K, V>]) -> Self {
        Cursor { chunks, place: 0 }
    }

    fn entry(&self) -> Option<&'a (K, V)> {
        self.chunks.first().and_then(|chunk| chunk.get(self.place))
    }

    fn take(&mut self) -> Option<&'a (K, V)> {
        let entry = self.entry()?;
        self.place += 1;
        if self
            .chunks
            .first()
            .is_some_and(|chunk| self.place >= chunk.len())
        {
            self.chunks = &self.chunks[1..];
            self.place = 0;
        }
        Some(entry)
    }

    /// Passes one chunk in both where both stand at its start.
    fn skips_with(&mut self, other: &mut Self) -> bool {
        let shared = self.place == 0
            && other.place == 0
            && matches!(
                (self.chunks.first(), other.chunks.first()),
                (Some(left), Some(right)) if Arc::ptr_eq(left, right)
            );
        if shared {
            self.chunks = &self.chunks[1..];
            other.chunks = &other.chunks[1..];
        }
        shared
    }
}

impl<K: Ord, V> FromIterator<(K, V)> for SharedMap<K, V> {
    /// Builds the map in bulk; of equal keys the last stands.
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let mut sorted: Vec<(K, V)> = entries.into_iter().collect();
        sorted.sort_by(|left, right| left.0.cmp(&right.0));
        let mut kept: Vec<(K, V)> = Vec::with_capacity(sorted.len());
        for entry in sorted {
            match kept.last_mut() {
                Some(last) if last.0 == entry.0 => *last = entry,
                _ => kept.push(entry),
            }
        }
        let len = kept.len();
        let mut chunks = Vec::with_capacity(len.div_ceil(CHUNK_BUILT));
        let mut entries = kept.into_iter().peekable();
        while entries.peek().is_some() {
            chunks.push(Arc::new(entries.by_ref().take(CHUNK_BUILT).collect()));
        }
        SharedMap {
            chunks: Arc::new(chunks),
            len,
        }
    }
}

#[cfg(test)]
#[path = "shared_map.test.rs"]
mod tests;
