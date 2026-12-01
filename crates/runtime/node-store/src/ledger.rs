//! The ledger beside the writers.
//!
//! Under a lock of its own, taken after a writer and never across a statement, the store keeps
//! what admission decides on: the capacity summary, live placement offers, the room of
//! admissions in flight and the charge of VMMs that are still exiting. The arithmetic belongs to
//! the engine's [`LedgerBook`]; the store rebuilds the book from the rows at open and hands it
//! every committed change of a row right after the commit, under the writer that wrote it.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_identity::TenantId;
use parking_lot::Mutex;

use crate::record::{NodeState, SandboxEntry};
use crate::roster::RowChange;

/// What admission decides on. The engine implements it over its capacity arithmetic.
pub trait LedgerBook: Send + 'static {
    /// Rebuilds the summary from every live row, at open.
    fn rebuild(&mut self, rows: &[Arc<SandboxEntry>]);

    /// A committed change of one row, right after its commit.
    fn committed(&mut self, change: &RowChange);

    /// The book, for a caller that knows its type.
    fn as_any(&self) -> &dyn Any;

    /// The book, for a caller that knows its type.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// The ledger: one book behind one lock.
pub struct Ledger {
    book: Mutex<Box<dyn LedgerBook>>,
}

impl std::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ledger").finish_non_exhaustive()
    }
}

impl Ledger {
    pub(crate) fn new(book: Box<dyn LedgerBook>) -> Self {
        Ledger {
            book: Mutex::new(book),
        }
    }

    /// Runs `f` on the book under the ledger's lock. `f` runs no statement: the lock is taken
    /// after a writer and never across a statement.
    pub fn with<R>(&self, f: impl FnOnce(&mut dyn LedgerBook) -> R) -> R {
        let mut book = self.book.lock();
        f(book.as_mut())
    }

    /// Runs `f` on the book as `B`; `None` when the book is of another type.
    pub fn with_book<B: LedgerBook, R>(&self, f: impl FnOnce(&mut B) -> R) -> Option<R> {
        let mut book = self.book.lock();
        book.as_any_mut().downcast_mut::<B>().map(f)
    }

    pub(crate) fn rebuild(&self, rows: &[Arc<SandboxEntry>]) {
        self.book.lock().rebuild(rows);
    }

    pub(crate) fn committed(&self, changes: &[RowChange]) {
        if changes.is_empty() {
            return;
        }
        let mut book = self.book.lock();
        for change in changes {
            book.committed(change);
        }
    }
}

/// A book that counts live rows by state and by tenant: what the store keeps when the engine
/// gives it no book of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowCountBook {
    /// Live rows by state.
    pub by_state: BTreeMap<NodeState, usize>,
    /// Live rows by tenant.
    pub by_tenant: BTreeMap<TenantId, usize>,
}

impl RowCountBook {
    fn add(&mut self, entry: &SandboxEntry) {
        if entry.state.is_ended() {
            return;
        }
        *self.by_state.entry(entry.state).or_default() += 1;
        *self.by_tenant.entry(entry.record.tenant_id).or_default() += 1;
    }

    fn remove(&mut self, entry: &SandboxEntry) {
        if entry.state.is_ended() {
            return;
        }
        decrement(&mut self.by_state, entry.state);
        decrement(&mut self.by_tenant, entry.record.tenant_id);
    }

    /// The live rows counted.
    pub fn live(&self) -> usize {
        self.by_state.values().sum()
    }
}

fn decrement<K: Ord>(map: &mut BTreeMap<K, usize>, key: K) {
    if let Some(count) = map.get_mut(&key) {
        *count -= 1;
        if *count == 0 {
            map.remove(&key);
        }
    }
}

impl LedgerBook for RowCountBook {
    fn rebuild(&mut self, rows: &[Arc<SandboxEntry>]) {
        *self = RowCountBook::default();
        for row in rows {
            self.add(row);
        }
    }

    fn committed(&mut self, change: &RowChange) {
        if let Some(before) = &change.before {
            self.remove(before);
        }
        if let Some(after) = &change.after {
            self.add(after);
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
