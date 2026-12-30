//! The directory markers that the store is owed.
//!
//! A directory that got a new name before this server read its marker has what the marker says of
//! it only in the store, under the old key. The marker of the new name says so (`from`). The old
//! key keeps its object until that was read: it is not deleted, and no other directory that took
//! the name in the meantime stores its own marker over it.

use std::collections::{BTreeMap, BTreeSet};

use super::state::Retry;

/// A directory's marker to store.
#[derive(Clone, Debug, Default)]
pub(super) struct Marker {
    from: Option<String>,
    /// Grows with each change: a marker that changed while it was stored is stored again.
    pub(super) turn: u64,
    pub(super) retry: Retry,
}

impl Marker {
    /// The marker that says of the directory what this server did not read yet.
    pub(super) fn from(&self) -> Option<&str> {
        self.from.as_deref()
    }
}

/// The markers to store, by their keys.
#[derive(Debug, Default)]
pub(super) struct Markers {
    all: BTreeMap<String, Marker>,
    /// Each key that a marker is still to be read from, with the key of that marker.
    readers: BTreeSet<(String, String)>,
}

impl Markers {
    pub(super) fn len(&self) -> usize {
        self.all.len()
    }

    pub(super) fn get(&self, key: &str) -> Option<&Marker> {
        self.all.get(key)
    }

    pub(super) fn contains_key(&self, key: &str) -> bool {
        self.all.contains_key(key)
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &String> {
        self.all.keys()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (&String, &Marker)> {
        self.all.iter()
    }

    pub(super) fn retries_mut(&mut self) -> impl Iterator<Item = &mut Retry> {
        self.all.values_mut().map(|marker| &mut marker.retry)
    }

    pub(super) fn retry_mut(&mut self, key: &str) -> Option<&mut Retry> {
        self.all.get_mut(key).map(|marker| &mut marker.retry)
    }

    /// Has the store owed the marker `key`, as change `turn` has it. Without a `from` it keeps the
    /// one that it had.
    pub(super) fn owe(&mut self, key: &str, turn: u64, from: Option<String>) {
        let had = self.remove(key).and_then(|marker| marker.from);
        let from = from.or(had);
        if let Some(from) = &from {
            self.readers.insert((from.clone(), key.to_owned()));
        }
        let marker = Marker {
            from,
            turn,
            retry: Retry::default(),
        };
        self.all.insert(key.to_owned(), marker);
    }

    pub(super) fn remove(&mut self, key: &str) -> Option<Marker> {
        let marker = self.all.remove(key)?;
        if let Some(from) = &marker.from {
            self.readers.remove(&(from.clone(), key.to_owned()));
        }
        Some(marker)
    }

    /// This server knows what the marker `key` was to be read for.
    pub(super) fn was_read(&mut self, key: &str) {
        if let Some(from) = self.all.get_mut(key).and_then(|marker| marker.from.take()) {
            self.readers.remove(&(from, key.to_owned()));
        }
    }

    /// The markers that are still to be read from the object under `key`.
    pub(super) fn readers_of(&self, key: &str) -> impl Iterator<Item = &str> {
        let first = (key.to_owned(), String::new());
        let readers = self.readers.range(first..);
        let readers = readers.map(|(from, reader)| (from.as_str(), reader.as_str()));
        readers
            .take_while(move |(from, _)| *from == key)
            .map(|(_, reader)| reader)
    }

    /// Whether a marker is still to be read from the object under `key`.
    pub(super) fn is_read_from(&self, key: &str) -> bool {
        self.readers_of(key).next().is_some()
    }
}

#[cfg(test)]
#[path = "markers.test.rs"]
mod tests;
