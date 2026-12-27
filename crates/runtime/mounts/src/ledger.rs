//! The mount ledger port: the mount plane writes its sessions and attachments only through it,
//! and the node store's backend implements it over `mount_sessions` and `mount_attachments`.
//!
//! A holder count is a count of attachment rows, never a stored number. Every phase change is a
//! compare-and-set against the stored phase: a `false` answer is a lost race, which the plane
//! answers as a conflict. A failure of the port is an unreadable or unwritable ledger.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::{MountSessionId, SandboxId};
use parking_lot::Mutex;
use snafu::{Location, Snafu};

use crate::attachment::{AttachmentPhase, AttachmentRecord};
use crate::declaration::MountName;
use crate::session::{SessionPhase, SessionRecord};

/// The result of a ledger call.
pub type LedgerResult<T> = std::result::Result<T, BoxError>;

/// The mount ledger.
pub trait MountLedger: Send + Sync + fmt::Debug {
    /// Every session, in ID order.
    fn sessions(&self) -> LedgerResult<Vec<SessionRecord>>;

    /// One session.
    fn session(&self, id: &MountSessionId) -> LedgerResult<Option<SessionRecord>>;

    /// Writes a session that does not exist; `false` where a row of its ID does.
    fn insert_session(&self, record: &SessionRecord) -> LedgerResult<bool>;

    /// Replaces the session of `record.id` where its stored phase is `expected`; `false` where
    /// no row is stored or another phase is.
    fn swap_session(&self, expected: SessionPhase, record: &SessionRecord) -> LedgerResult<bool>;

    /// Removes a session whose stored phase is `expected`; `false` otherwise, and where the
    /// mount of a VM stands on it.
    fn delete_session(&self, id: &MountSessionId, expected: SessionPhase) -> LedgerResult<bool>;

    /// Every attachment, by sandbox and mount.
    fn attachments(&self) -> LedgerResult<Vec<AttachmentRecord>>;

    /// One attachment.
    fn attachment(
        &self,
        sandbox: &SandboxId,
        mount: &MountName,
    ) -> LedgerResult<Option<AttachmentRecord>>;

    /// A sandbox's attachments, in mount order.
    fn attachments_of(&self, sandbox: &SandboxId) -> LedgerResult<Vec<AttachmentRecord>>;

    /// The attachments that hold a session.
    fn attachments_of_session(
        &self,
        session: &MountSessionId,
    ) -> LedgerResult<Vec<AttachmentRecord>>;

    /// How many attachments hold a session: `COUNT(*)` over the index on the session.
    fn holders(&self, session: &MountSessionId) -> LedgerResult<u64>;

    /// Writes an attachment that does not exist; `false` where a row of its key does.
    fn insert_attachment(&self, record: &AttachmentRecord) -> LedgerResult<bool>;

    /// Replaces the attachment of `record`'s key where its stored phase is `expected`.
    fn swap_attachment(
        &self,
        expected: AttachmentPhase,
        record: &AttachmentRecord,
    ) -> LedgerResult<bool>;

    /// Removes an attachment whose stored phase is `expected`.
    fn delete_attachment(
        &self,
        sandbox: &SandboxId,
        mount: &MountName,
        expected: AttachmentPhase,
    ) -> LedgerResult<bool>;
}

/// A failure of the in-memory ledger, made on demand.
#[stack_trace_debug]
#[derive(Snafu)]
pub enum MemoryLedgerError {
    #[snafu(display("the in-memory mount ledger refuses to {verb}"))]
    Unavailable {
        verb: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for MemoryLedgerError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::StoreFailed)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, Default)]
struct Tables {
    sessions: BTreeMap<MountSessionId, SessionRecord>,
    attachments: BTreeMap<(SandboxId, MountName), AttachmentRecord>,
}

/// The mount ledger of a node with no store, held in memory: tests, drills and the simulated
/// node. Reads and writes can be made to fail, as an unreadable store does.
#[derive(Debug, Default)]
pub struct MemoryLedger {
    tables: Mutex<Tables>,
    fail_reads: AtomicBool,
    fail_writes: AtomicBool,
}

impl MemoryLedger {
    /// An empty ledger.
    pub fn new() -> Self {
        MemoryLedger::default()
    }

    /// Makes every read fail (`true`) or succeed again.
    pub fn fail_reads(&self, fail: bool) {
        self.fail_reads.store(fail, Ordering::SeqCst);
    }

    /// Makes every write fail (`true`) or succeed again.
    pub fn fail_writes(&self, fail: bool) {
        self.fail_writes.store(fail, Ordering::SeqCst);
    }

    fn read(&self, verb: &'static str) -> LedgerResult<parking_lot::MutexGuard<'_, Tables>> {
        if self.fail_reads.load(Ordering::SeqCst) {
            return Err(BoxError::new(UnavailableSnafu { verb }.build()));
        }
        Ok(self.tables.lock())
    }

    fn write(&self, verb: &'static str) -> LedgerResult<parking_lot::MutexGuard<'_, Tables>> {
        if self.fail_writes.load(Ordering::SeqCst) {
            return Err(BoxError::new(UnavailableSnafu { verb }.build()));
        }
        Ok(self.tables.lock())
    }
}

impl MountLedger for MemoryLedger {
    fn sessions(&self) -> LedgerResult<Vec<SessionRecord>> {
        Ok(self
            .read("list sessions")?
            .sessions
            .values()
            .cloned()
            .collect())
    }

    fn session(&self, id: &MountSessionId) -> LedgerResult<Option<SessionRecord>> {
        Ok(self.read("read a session")?.sessions.get(id).cloned())
    }

    fn insert_session(&self, record: &SessionRecord) -> LedgerResult<bool> {
        let mut tables = self.write("insert a session")?;
        if tables.sessions.contains_key(&record.id) {
            return Ok(false);
        }
        tables.sessions.insert(record.id.clone(), record.clone());
        Ok(true)
    }

    fn swap_session(&self, expected: SessionPhase, record: &SessionRecord) -> LedgerResult<bool> {
        let mut tables = self.write("swap a session")?;
        match tables.sessions.get_mut(&record.id) {
            Some(stored) if stored.phase == expected => {
                *stored = record.clone();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn delete_session(&self, id: &MountSessionId, expected: SessionPhase) -> LedgerResult<bool> {
        let mut tables = self.write("delete a session")?;
        let stands = |row: &AttachmentRecord| row.stands_on(id, expected);
        if tables.sessions.get(id).is_some_and(|s| s.phase == expected)
            && !tables.attachments.values().any(stands)
        {
            tables.sessions.remove(id);
            return Ok(true);
        }
        Ok(false)
    }

    fn attachments(&self) -> LedgerResult<Vec<AttachmentRecord>> {
        Ok(self
            .read("list attachments")?
            .attachments
            .values()
            .cloned()
            .collect())
    }

    fn attachment(
        &self,
        sandbox: &SandboxId,
        mount: &MountName,
    ) -> LedgerResult<Option<AttachmentRecord>> {
        Ok(self
            .read("read an attachment")?
            .attachments
            .get(&(*sandbox, mount.clone()))
            .cloned())
    }

    fn attachments_of(&self, sandbox: &SandboxId) -> LedgerResult<Vec<AttachmentRecord>> {
        Ok(self
            .read("list a sandbox's attachments")?
            .attachments
            .values()
            .filter(|a| a.sandbox == *sandbox)
            .cloned()
            .collect())
    }

    fn attachments_of_session(
        &self,
        session: &MountSessionId,
    ) -> LedgerResult<Vec<AttachmentRecord>> {
        Ok(self
            .read("list a session's attachments")?
            .attachments
            .values()
            .filter(|a| a.session == *session)
            .cloned()
            .collect())
    }

    fn holders(&self, session: &MountSessionId) -> LedgerResult<u64> {
        let tables = self.read("count a session's holders")?;
        Ok(tables
            .attachments
            .values()
            .filter(|a| a.session == *session)
            .count() as u64)
    }

    fn insert_attachment(&self, record: &AttachmentRecord) -> LedgerResult<bool> {
        let mut tables = self.write("insert an attachment")?;
        let key = (record.sandbox, record.name().clone());
        if tables.attachments.contains_key(&key) {
            return Ok(false);
        }
        tables.attachments.insert(key, record.clone());
        Ok(true)
    }

    fn swap_attachment(
        &self,
        expected: AttachmentPhase,
        record: &AttachmentRecord,
    ) -> LedgerResult<bool> {
        let mut tables = self.write("swap an attachment")?;
        match tables
            .attachments
            .get_mut(&(record.sandbox, record.name().clone()))
        {
            Some(stored) if stored.phase == expected => {
                *stored = record.clone();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn delete_attachment(
        &self,
        sandbox: &SandboxId,
        mount: &MountName,
        expected: AttachmentPhase,
    ) -> LedgerResult<bool> {
        let mut tables = self.write("delete an attachment")?;
        let key = (*sandbox, mount.clone());
        if tables
            .attachments
            .get(&key)
            .is_some_and(|a| a.phase == expected)
        {
            tables.attachments.remove(&key);
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
#[path = "ledger.test.rs"]
mod tests;
