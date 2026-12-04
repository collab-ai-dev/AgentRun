//! Each replica's local view of the directory: a tree two levels deep of 256-pointer tables, each
//! node behind a reference count. A publish of the view copies the top table; a change copies the
//! one table and the one leaf on its path the first time each changes after a publish. Readers take
//! a snapshot without a lock.

use std::sync::Arc;

use arc_swap::ArcSwap;
use parking_lot::Mutex;

use crate::directory::{Answer, Change, Entry, decide_publish, decide_remove};

const FANOUT: usize = 256;

type Leaf = Vec<Entry>;

#[derive(Clone, Debug)]
struct Table {
    leaves: Vec<Option<Arc<Leaf>>>,
}

impl Table {
    fn empty() -> Self {
        Table {
            leaves: vec![None; FANOUT],
        }
    }
}

/// One published state of the view.
#[derive(Clone, Debug)]
pub struct Snapshot {
    tables: Vec<Option<Arc<Table>>>,
    len: usize,
}

/// The two indexes of a sandbox ID's path.
fn path(sandbox_id: &str) -> (usize, usize) {
    // FNV-1a: the path spreads IDs that share their tenant and their tag.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in sandbox_id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let bytes = hash.to_be_bytes();
    (usize::from(bytes[0]), usize::from(bytes[1]))
}

impl Snapshot {
    fn empty() -> Self {
        Snapshot {
            tables: vec![None; FANOUT],
            len: 0,
        }
    }

    /// The entry of a sandbox.
    pub fn get(&self, sandbox_id: &str) -> Option<&Entry> {
        let (a, b) = path(sandbox_id);
        self.tables[a].as_ref()?.leaves[b]
            .as_ref()?
            .iter()
            .find(|e| e.sandbox_id == sandbox_id)
    }

    /// The entries the view holds.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the view holds no entry.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Every entry, in no order.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.tables
            .iter()
            .flatten()
            .flat_map(|t| t.leaves.iter().flatten())
            .flat_map(|l| l.iter())
    }

    /// Whether this snapshot and `other` share the table of `sandbox_id`'s path.
    pub fn shares_table_with(&self, other: &Snapshot, sandbox_id: &str) -> bool {
        let (a, _) = path(sandbox_id);
        match (&self.tables[a], &other.tables[a]) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            _ => false,
        }
    }

    /// Applies one change by the directory's ordering rule.
    fn apply(&mut self, change: &Change) -> Answer {
        let (a, b) = path(change.sandbox_id());
        let current = self.get(change.sandbox_id()).map(|e| e.version.clone());
        let answer = match change {
            Change::Publish(entry) => {
                let decision = decide_publish(&entry.version, current.as_ref());
                if decision.answer != Answer::Written {
                    return decision.answer;
                }
                decision.answer
            }
            Change::Remove { version, .. } => {
                let answer = decide_remove(version, current.as_ref());
                if answer != Answer::Written {
                    return answer;
                }
                answer
            }
        };
        let table = Arc::make_mut(self.tables[a].get_or_insert_with(|| Arc::new(Table::empty())));
        let leaf = Arc::make_mut(table.leaves[b].get_or_insert_with(|| Arc::new(Vec::new())));
        let existing = leaf
            .iter()
            .position(|e| e.sandbox_id == change.sandbox_id());
        match (change, existing) {
            (Change::Publish(entry), Some(i)) => leaf[i] = entry.clone(),
            (Change::Publish(entry), None) => {
                leaf.push(entry.clone());
                self.len += 1;
            }
            (Change::Remove { .. }, Some(i)) => {
                leaf.swap_remove(i);
                self.len -= 1;
            }
            (Change::Remove { .. }, None) => {}
        }
        answer
    }
}

/// A replica's local view.
#[derive(Debug)]
pub struct LocalView {
    published: ArcSwap<Snapshot>,
    writer: Mutex<()>,
}

impl Default for LocalView {
    fn default() -> Self {
        LocalView::new()
    }
}

impl LocalView {
    /// An empty view.
    pub fn new() -> Self {
        LocalView {
            published: ArcSwap::from_pointee(Snapshot::empty()),
            writer: Mutex::new(()),
        }
    }

    /// The current snapshot, taken without a lock.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.published.load_full()
    }

    /// The entry of a sandbox in the current snapshot.
    pub fn get(&self, sandbox_id: &str) -> Option<Entry> {
        self.published.load().get(sandbox_id).cloned()
    }

    /// Applies a batch of changes and publishes the result: one copy of the top table, and one
    /// copy of each table and leaf the batch changes.
    pub fn apply(&self, changes: &[Change]) -> Vec<Answer> {
        let _writer = self.writer.lock();
        let mut draft = Snapshot::clone(&self.published.load());
        let answers = changes.iter().map(|c| draft.apply(c)).collect();
        self.published.store(Arc::new(draft));
        answers
    }
}

#[cfg(test)]
#[path = "local_view.test.rs"]
mod tests;
