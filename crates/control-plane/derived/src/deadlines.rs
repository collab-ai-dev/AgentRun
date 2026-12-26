//! The deadline mirror: one hash per node incarnation, each field a sandbox's tenancy, execution,
//! state and bucketed expiry, and a fence. Every write is a single-key compare-and-set on the
//! fence, so an old reap owner waking from a pause cannot lower a deadline. A sync writes only the
//! difference between the current view and what it wrote before; a roster reset replaces the whole
//! hash. The difference states how many rows it was made against, and a hash that holds other rows
//! (the store lost it, or a write whose answer was lost) is replaced whole. A hash that cannot be
//! read, or reads empty, means: do not reap.

use std::sync::Arc;

use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;

use crate::backend::{DeadlineAnswer, DeadlineWrite, DerivedBackend, FENCE_FIELD};
use crate::config::DerivedConfig;
use crate::error::{CorruptSnafu, InvalidSnafu, Result};
use crate::metrics::{DERIVED_METRICS, ReplaceLabel};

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

/// The hashes one round trip asks for their rows.
const CHECK_BATCH: usize = 256;

/// What the mirror knows of one hash.
#[derive(Debug)]
enum Known {
    /// It holds these rows.
    Rows(AHashMap<String, String>),
    /// It is written whole at the next sync, for this reason.
    Replace(ReplaceLabel),
}

/// The reap owner's mirror of every node incarnation's deadlines.
#[derive(Debug)]
pub struct DeadlineMirror<B: DerivedBackend> {
    backend: Arc<B>,
    config: DerivedConfig,
    known: Mutex<AHashMap<String, Known>>,
}

impl<B: DerivedBackend> DeadlineMirror<B> {
    /// A mirror over a backend.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Self {
        DeadlineMirror {
            backend,
            config,
            known: Mutex::new(AHashMap::new()),
        }
    }

    fn encode_all(entries: &AHashMap<String, DeadlineEntry>) -> Result<AHashMap<String, String>> {
        entries
            .iter()
            .map(|(k, v)| Ok((k.clone(), v.encode()?)))
            .collect()
    }

    fn knows(&self, key: &str, known: Known) {
        self.known.lock().insert(key.to_owned(), known);
    }

    /// Writes the difference between `current` and what this mirror wrote before; the whole hash
    /// where it wrote nothing, does not know what became of its last write, or finds that the
    /// store lost it.
    pub async fn sync(
        &self,
        node_id: &str,
        instance: &str,
        fence: u64,
        current: &AHashMap<String, DeadlineEntry>,
    ) -> Result<Synced> {
        let key = self.config.deadline_key(node_id, instance);
        let wanted = Self::encode_all(current)?;
        let mut write = DeadlineWrite {
            fence,
            ..DeadlineWrite::default()
        };
        let replace = match self.known.lock().get(&key) {
            None => Some(ReplaceLabel::First),
            Some(Known::Replace(why)) => Some(*why),
            Some(Known::Rows(before)) => {
                write.over = Some(before.len() as u64);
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
                None
            }
        };
        if let Some(why) = replace {
            return self.replace(&key, fence, wanted, why).await;
        }
        let (set, removed) = (write.set.len(), write.remove.len());
        let done = |applied| Synced {
            applied,
            set,
            removed,
        };
        if write.set.is_empty() && write.remove.is_empty() {
            return Ok(done(true));
        }
        write.set.sort();
        write.remove.sort();
        // Until the answer is here nobody knows what the hash holds: the write may arrive and its
        // answer not, or the caller goes away before it.
        self.knows(&key, Known::Replace(ReplaceLabel::Unconfirmed));
        match self.backend.write_deadlines(&key, &write).await? {
            DeadlineAnswer::Written => {
                self.knows(&key, Known::Rows(wanted));
                Ok(done(true))
            }
            DeadlineAnswer::Fenced => Ok(done(false)),
            DeadlineAnswer::NotAsKnown => {
                self.replace(&key, fence, wanted, ReplaceLabel::Missing)
                    .await
            }
        }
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
        self.replace(&key, fence, wanted, ReplaceLabel::First).await
    }

    async fn replace(
        &self,
        key: &str,
        fence: u64,
        wanted: AHashMap<String, String>,
        why: ReplaceLabel,
    ) -> Result<Synced> {
        let mut set: Vec<(String, String)> =
            wanted.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        set.sort();
        let write = DeadlineWrite {
            fence,
            over: None,
            set,
            remove: Vec::new(),
        };
        // Until the answer is here nobody knows what the hash holds.
        self.knows(key, Known::Replace(why));
        let answer = self.backend.write_deadlines(key, &write).await?;
        let applied = answer == DeadlineAnswer::Written;
        if applied {
            DERIVED_METRICS.deadline_replaces_total.with(why).inc();
            self.knows(key, Known::Rows(wanted));
        }
        Ok(Synced {
            applied,
            set: write.set.len(),
            removed: 0,
        })
    }

    /// Takes the rows of `ended` out of one incarnation's hash, which was read with `rows` rows,
    /// and answers whether they are out. Nothing changes where the hash holds other rows by now.
    pub async fn remove(
        &self,
        node_id: &str,
        instance: &str,
        fence: u64,
        rows: usize,
        ended: Vec<String>,
    ) -> Result<bool> {
        if ended.is_empty() {
            return Ok(true);
        }
        let key = self.config.deadline_key(node_id, instance);
        let mut write = DeadlineWrite {
            fence,
            over: Some(rows as u64),
            remove: ended,
            ..DeadlineWrite::default()
        };
        write.remove.sort();
        let answer = self.backend.write_deadlines(&key, &write).await;
        let mut known = self.known.lock();
        if let Some(before) = known.get_mut(&key) {
            match (&answer, before) {
                (Ok(DeadlineAnswer::Written), Known::Rows(rows)) => {
                    for ended in &write.remove {
                        rows.remove(ended);
                    }
                }
                // It may have arrived.
                (Err(_), before) => *before = Known::Replace(ReplaceLabel::Unconfirmed),
                _ => {}
            }
        }
        Ok(answer? == DeadlineAnswer::Written)
    }

    /// Asks the store how many rows each hash holds, and renews its life. One that does not hold
    /// what this mirror wrote is written whole at its next sync; answers how many those are.
    pub async fn check(&self) -> Result<usize> {
        let written: Vec<(String, u64)> = self
            .known
            .lock()
            .iter()
            .filter_map(|(key, known)| match known {
                Known::Rows(rows) => Some((key.clone(), rows.len() as u64)),
                Known::Replace(_) => None,
            })
            .collect();
        let mut lost = 0;
        for batch in written.chunks(CHECK_BATCH) {
            let keys: Vec<String> = batch.iter().map(|(key, _)| key.clone()).collect();
            let held = self.backend.deadline_rows(&keys).await?;
            for ((key, rows), held) in batch.iter().zip(held) {
                if held != *rows {
                    self.knows(key, Known::Replace(ReplaceLabel::Missing));
                    lost += 1;
                }
            }
        }
        Ok(lost)
    }

    /// Deletes the hashes this mirror wrote of incarnations that `keep` no longer names, under
    /// `fence`. One that the store does not answer for is tried again at the next call.
    pub async fn retire(
        &self,
        fence: u64,
        keep: impl IntoIterator<Item = (&str, String)>,
    ) -> Result<usize> {
        let keep: AHashSet<String> = keep
            .into_iter()
            .map(|(node_id, instance)| self.config.deadline_key(node_id, &instance))
            .collect();
        let gone: Vec<String> = self
            .known
            .lock()
            .keys()
            .filter(|key| !keep.contains(*key))
            .cloned()
            .collect();
        for key in &gone {
            self.backend.drop_deadlines(key, fence).await?;
            self.known.lock().remove(key);
        }
        Ok(gone.len())
    }

    /// Forgets what this mirror wrote, so the next sync replaces each hash whole (a new tenure).
    pub fn forget(&self) {
        self.known.lock().clear();
    }

    /// Reads one incarnation's deadlines from the primary. Fails closed: an error, a timeout, an
    /// empty hash or an entry that does not decode is no authority to reap.
    pub async fn read(&self, node_id: &str, instance: &str) -> DeadlineView {
        let key = self.config.deadline_key(node_id, instance);
        let fields = match self.backend.read_deadlines(&key).await {
            Ok(fields) => fields,
            Err(error) => {
                tracing::debug!(error = ?error, key, "a deadline hash cannot be read: no reap");
                return DeadlineView::Unknown;
            }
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
