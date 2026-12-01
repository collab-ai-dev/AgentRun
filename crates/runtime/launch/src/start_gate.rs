//! The start's admission gate, step 2 of every start that writes a row: it refuses a cancelled
//! attempt, one past its `not_after`, a cancelled fork child, and an archived restore that a
//! fence or discard refused or whose lease passed. Time is a parameter.

use crate::refusal::{Refusal, RefusalCode};

/// What the gate reads of an archived restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArchivedRestore {
    /// Whether a fence or a discard refused the restore.
    pub fenced_or_discarded: bool,
    /// When the restore's lease passes, in Unix milliseconds.
    pub lease_expires_unix_ms: u64,
}

/// What the gate reads of a start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StartAttempt {
    /// Whether the attempt was cancelled.
    pub cancelled: bool,
    /// The attempt's `not_after`, in Unix milliseconds, where it has one.
    pub not_after_unix_ms: Option<u64>,
    /// Whether the start is a fork child whose fork was cancelled.
    pub fork_child_cancelled: bool,
    /// Where the start restores an archive, what the gate reads of it.
    pub archived_restore: Option<ArchivedRestore>,
}

/// Step 2 of a start: the refusal it meets at `now_unix_ms`, if any.
pub fn check_start(attempt: &StartAttempt, now_unix_ms: u64) -> Result<(), Refusal> {
    if attempt.cancelled {
        return Err(Refusal::new(
            RefusalCode::CreateCancelled,
            "the attempt was cancelled",
        ));
    }
    if let Some(not_after) = attempt.not_after_unix_ms
        && now_unix_ms > not_after
    {
        return Err(Refusal::new(
            RefusalCode::RequestDeadlineExceeded,
            format!(
                "the attempt's not_after passed {} ms ago",
                now_unix_ms - not_after
            ),
        ));
    }
    if attempt.fork_child_cancelled {
        return Err(Refusal::new(
            RefusalCode::CreateCancelled,
            "the fork child was cancelled",
        ));
    }
    if let Some(restore) = attempt.archived_restore {
        if restore.fenced_or_discarded {
            return Err(Refusal::new(
                RefusalCode::StaleGeneration,
                "a fence or a discard refused the archived restore",
            ));
        }
        if now_unix_ms > restore.lease_expires_unix_ms {
            return Err(Refusal::new(
                RefusalCode::RequestDeadlineExceeded,
                "the archived restore's lease passed",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "start_gate.test.rs"]
mod tests;
