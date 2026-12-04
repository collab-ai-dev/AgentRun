//! The deadline mirror: one hash per node incarnation, each field a sandbox's tenancy, execution,
//! state and bucketed expiry, and a fence. Every write is a single-key compare-and-set on the
//! fence, so an old reap owner waking from a pause cannot lower a deadline. A sync writes only the
//! difference between the current view and what it wrote before; a roster reset replaces the whole
//! hash. A hash that cannot be read, or reads empty, means: do not reap.

use std::sync::Arc;
use std::time::Duration;

use ahash::AHashMap;
use parking_lot::Mutex;

use crate::backend::{DeadlineWrite, DerivedBackend, FENCE_FIELD};
use crate::config::DerivedConfig;
use crate::error::{CorruptSnafu, InvalidSnafu, Result, TimedOutSnafu};

/// One sandbox's deadline as the reap owner mirrors it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadlineEntry {
    pub tenancy: u64,
    pub execution: String,
    pub state: String,
    /// The expiry, rounded up to its bucket.
    pub expiry_bucket_ms: i64,
}

impl DeadlineEntry {
    fn encode(&self) -> Result<String> {
        if self.execution.contains('|') || self.state.contains('|') {
            return InvalidSnafu {
                what: "deadline entry",
                detail: "a field holds the separator".to_owned(),
            }
            .fail();
        }
        Ok(format!(
            "{}|{}|{}|{}",
            self.tenancy, self.execution, self.state, self.expiry_bucket_ms
        ))
    }

    fn decode(text: &str) -> Result<Self> {
        let parts: Vec<&str> = text.split('|').collect();
        let bad = || {
            CorruptSnafu {
                what: "deadline entry",
                detail: text.to_owned(),
            }
            .build()
        };
        let [tenancy, execution, state, expiry] = parts.as_slice() else {
            return Err(bad());
        };
        Ok(DeadlineEntry {
            tenancy: tenancy.parse().map_err(|_| bad())?,
            execution: (*execution).to_owned(),
            state: (*state).to_owned(),
            expiry_bucket_ms: expiry.parse().map_err(|_| bad())?,
        })
    }
}

/// Rounds an expiry up to its bucket, so a mirrored deadline is never earlier than the real one.
pub fn bucket(expires_at_ms: i64, bucket_ms: i64) -> i64 {
    if bucket_ms <= 0 {
        return expires_at_ms;
    }
    let rem = expires_at_ms.rem_euclid(bucket_ms);
    if rem == 0 {
        expires_at_ms
    } else {
        expires_at_ms.saturating_add(bucket_ms - rem)
    }
}

/// What a read of one incarnation's deadlines found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeadlineView {
    /// No read, or an empty hash: no authority to reap.
    Unknown,
    /// The mirrored deadlines and the fence that last wrote them.
    Known {
        fence: u64,
        entries: AHashMap<String, DeadlineEntry>,
    },
}

/// What a sync did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    /// The write applied: no newer fence holds the hash.
    pub applied: bool,
    pub set: usize,
    pub removed: usize,
}

/// The reap owner's mirror of every node incarnation's deadlines.
#[derive(Debug)]
pub struct DeadlineMirror<B: DerivedBackend> {
    backend: Arc<B>,
    config: DerivedConfig,
    written: Mutex<AHashMap<String, AHashMap<String, String>>>,
}

impl<B: DerivedBackend> DeadlineMirror<B> {
    /// A mirror over a backend.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Self {
        DeadlineMirror {
            backend,
            config,
            written: Mutex::new(AHashMap::new()),
        }
    }

    async fn write(&self, key: &str, write: &DeadlineWrite) -> Result<bool> {
        let deadline = Duration::from_millis(self.config.deadline_ms);
        match tokio::time::timeout(deadline, self.backend.write_deadlines(key, write)).await {
            Ok(result) => result,
            Err(_) => TimedOutSnafu {
                deadline_ms: self.config.deadline_ms,
            }
            .fail(),
        }
    }

    fn encode_all(entries: &AHashMap<String, DeadlineEntry>) -> Result<AHashMap<String, String>> {
        entries
            .iter()
            .map(|(k, v)| Ok((k.clone(), v.encode()?)))
            .collect()
    }

    /// Writes the difference between `current` and what this mirror wrote before.
    pub async fn sync(
        &self,
        node_id: &str,
        instance: &str,
        fence: u64,
        current: &AHashMap<String, DeadlineEntry>,
    ) -> Result<Synced> {
        let key = self.config.deadline_key(node_id, instance);
        let wanted = Self::encode_all(current)?;
        let before = self.written.lock().get(&key).cloned();
        let Some(before) = before else {
            return self.replace(&key, fence, wanted).await;
        };
        let mut write = DeadlineWrite {
            fence,
            ..DeadlineWrite::default()
        };
        for (k, v) in &wanted {
            if before.get(k) != Some(v) {
                write.set.push((k.clone(), v.clone()));
            }
        }
        for k in before.keys() {
            if !wanted.contains_key(k) {
                write.remove.push(k.clone());
            }
        }
        write.set.sort();
        write.remove.sort();
        if write.set.is_empty() && write.remove.is_empty() {
            return Ok(Synced {
                applied: true,
                set: 0,
                removed: 0,
            });
        }
        let applied = self.write(&key, &write).await?;
        if applied {
            self.written.lock().insert(key, wanted);
        }
        Ok(Synced {
            applied,
            set: write.set.len(),
            removed: write.remove.len(),
        })
    }

    /// Replaces one incarnation's whole hash, as after a roster reset.
    pub async fn reset(
        &self,
        node_id: &str,
        instance: &str,
        fence: u64,
        entries: &AHashMap<String, DeadlineEntry>,
    ) -> Result<Synced> {
        let key = self.config.deadline_key(node_id, instance);
        let wanted = Self::encode_all(entries)?;
        self.replace(&key, fence, wanted).await
    }

    async fn replace(
        &self,
        key: &str,
        fence: u64,
        wanted: AHashMap<String, String>,
    ) -> Result<Synced> {
        let mut set: Vec<(String, String)> =
            wanted.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        set.sort();
        let write = DeadlineWrite {
            fence,
            replace: true,
            set,
            remove: Vec::new(),
        };
        let applied = self.write(key, &write).await?;
        let count = write.set.len();
        if applied {
            self.written.lock().insert(key.to_owned(), wanted);
        } else {
            self.written.lock().remove(key);
        }
        Ok(Synced {
            applied,
            set: count,
            removed: 0,
        })
    }

    /// Forgets what this mirror wrote, so the next sync replaces each hash whole (a new tenure).
    pub fn forget(&self) {
        self.written.lock().clear();
    }

    /// Reads one incarnation's deadlines from the primary. Fails closed: an error, a timeout, an
    /// empty hash or an entry that does not decode is no authority to reap.
    pub async fn read(&self, node_id: &str, instance: &str) -> DeadlineView {
        let key = self.config.deadline_key(node_id, instance);
        let deadline = Duration::from_millis(self.config.deadline_ms);
        let fields = match tokio::time::timeout(deadline, self.backend.read_deadlines(&key)).await {
            Ok(Ok(fields)) => fields,
            Ok(Err(error)) => {
                tracing::debug!(error = ?error, key, "a deadline hash cannot be read: no reap");
                return DeadlineView::Unknown;
            }
            Err(_) => return DeadlineView::Unknown,
        };
        let mut fence = None;
        let mut entries = AHashMap::new();
        for (k, v) in fields {
            if k == FENCE_FIELD {
                fence = v.parse::<u64>().ok();
                continue;
            }
            match DeadlineEntry::decode(&v) {
                Ok(entry) => {
                    entries.insert(k, entry);
                }
                Err(_) => return DeadlineView::Unknown,
            }
        }
        match fence {
            Some(fence) if !entries.is_empty() => DeadlineView::Known { fence, entries },
            _ => DeadlineView::Unknown,
        }
    }
}

#[cfg(test)]
#[path = "deadlines.test.rs"]
mod tests;
