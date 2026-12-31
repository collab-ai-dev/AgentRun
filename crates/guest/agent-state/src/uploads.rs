//! Uploads belong to the sandbox under the key of the open that started them: an open with the
//! key of an upload that has not ended takes it over, and one with the key of an upload that
//! ended answers its result, for the last keys the ledger remembers.

use std::collections::VecDeque;

use ahash::AHashMap;

/// What the ledger holds under a key.
#[derive(Debug, PartialEq, Eq)]
pub enum UploadLookup<'a, U, R> {
    /// An upload that has not ended.
    Open(&'a U),
    /// The result of one that ended.
    Completed(&'a R),
    /// Nothing.
    Absent,
}

struct OpenUpload<U> {
    upload: U,
    /// When the upload lost its connection, by the ledger's own count; `None` while attached.
    detached: Option<u64>,
}

/// Open uploads by key, and the results of the last uploads that ended. `U` is the caller's
/// upload, `R` a result.
pub struct UploadLedger<U, R> {
    open: AHashMap<String, OpenUpload<U>>,
    completed: AHashMap<String, R>,
    completed_order: VecDeque<String>,
    completed_kept: usize,
    clock: u64,
}

impl<U, R> std::fmt::Debug for UploadLedger<U, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadLedger")
            .field("open", &self.open.len())
            .field("completed", &self.completed.len())
            .finish()
    }
}

impl<U, R> UploadLedger<U, R> {
    /// An empty ledger that remembers the results of the last `completed_kept` uploads.
    pub fn new(completed_kept: usize) -> UploadLedger<U, R> {
        UploadLedger {
            open: AHashMap::new(),
            completed: AHashMap::new(),
            completed_order: VecDeque::new(),
            completed_kept,
            clock: 0,
        }
    }

    /// Forgets every upload, those that ended among them; answers the open ones, for the caller
    /// to end.
    pub fn clear(&mut self) -> Vec<U> {
        self.completed.clear();
        self.completed_order.clear();
        self.open.drain().map(|(_, open)| open.upload).collect()
    }

    /// Uploads open.
    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    /// What the ledger holds under `key`.
    pub fn lookup(&self, key: &str) -> UploadLookup<'_, U, R> {
        if let Some(open) = self.open.get(key) {
            UploadLookup::Open(&open.upload)
        } else if let Some(result) = self.completed.get(key) {
            UploadLookup::Completed(result)
        } else {
            UploadLookup::Absent
        }
    }

    /// Opens an upload under `key`, attached to a connection.
    pub fn insert(&mut self, key: &str, upload: U) {
        self.open.insert(
            key.to_string(),
            OpenUpload {
                upload,
                detached: None,
            },
        );
    }

    /// The upload under `key` took a connection again.
    pub fn attached(&mut self, key: &str) {
        if let Some(open) = self.open.get_mut(key) {
            open.detached = None;
        }
    }

    /// The upload under `key` lost its connection.
    pub fn detached(&mut self, key: &str) {
        self.clock += 1;
        let clock = self.clock;
        if let Some(open) = self.open.get_mut(key) {
            open.detached = Some(clock);
        }
    }

    /// The key of the upload without a connection longest: the one an open at the cap reclaims.
    pub fn longest_detached(&self) -> Option<&str> {
        self.open
            .iter()
            .filter_map(|(key, open)| open.detached.map(|at| (at, key)))
            .min_by_key(|(at, _)| *at)
            .map(|(_, key)| key.as_str())
    }

    /// Takes an open upload away, ended with no result to remember (it failed, or was
    /// reclaimed).
    pub fn remove(&mut self, key: &str) -> Option<U> {
        self.open.remove(key).map(|open| open.upload)
    }

    /// The upload under `key` ended with `result`, which the ledger remembers among the last.
    pub fn complete(&mut self, key: &str, result: R) -> Option<U> {
        let upload = self.open.remove(key).map(|open| open.upload);
        if self.completed_kept == 0 {
            return upload;
        }
        if self.completed.insert(key.to_string(), result).is_none() {
            self.completed_order.push_back(key.to_string());
        }
        while self.completed_order.len() > self.completed_kept {
            if let Some(old) = self.completed_order.pop_front() {
                self.completed.remove(&old);
            }
        }
        upload
    }
}

#[cfg(test)]
#[path = "uploads.test.rs"]
mod tests;
