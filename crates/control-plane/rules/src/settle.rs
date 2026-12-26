//! How a pending restore ends. An anchor whose restore is pending names one target, one tenancy
//! and one attempt. Whoever finds it asks the same question: did that restore happen, can it
//! still, or is the target lost? The answer moves the anchor in one of two ways, and each write
//! compares the exact assignment, so that two who settle at once cannot both have their way.

use agentrun_internal_api::models::{NodeRestoreFenceOutcome, NodeRestoreState};

/// What is known of a pending restore's target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// The registry withdrew its incarnation: its machines are gone, whatever it said last.
    Withdrawn,
    /// Its roster shows the run past its start, at exactly the pending owner and tenancy.
    Shown,
    /// It is silent: its contact is stale, or it let a whole call deadline pass.
    Silent,
    /// It answered what it knows of the attempt.
    Status(NodeRestoreState),
    /// It answered a fence: what it says of the attempt from now on is final.
    Fenced(NodeRestoreFenceOutcome),
    /// One call failed at once, which proves nothing: its process may be starting again.
    Unclear,
}

/// What a settler's stream of facts shows of a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    /// It speaks: its last frame is within its silent beats.
    Live,
    /// Its stream is open, and its last frame is older than that.
    Stale,
    /// There is no stream: it never had one here, or it ended. That is no evidence.
    Unseen,
}

/// The questions that a target left unanswered in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unanswered {
    pub count: u32,
    /// Since the first of them was asked.
    pub for_ms: i64,
}

/// How many questions in a row a target leaves unanswered before its silence counts.
const SILENT_AFTER_CALLS: u32 = 3;

/// Whether a target counts as [`Evidence::Silent`]: its stream went stale and one question confirms
/// it, or it has no stream and left every question of `silent_after_ms` unanswered. One that still
/// speaks on its stream is not silent, whatever becomes of the calls to it: they say something of
/// the way to it, or of a credential.
pub fn is_silent(contact: Contact, unanswered: Unanswered, silent_after_ms: i64) -> bool {
    match contact {
        Contact::Live => false,
        Contact::Stale => unanswered.count > 0,
        Contact::Unseen => {
            unanswered.count >= SILENT_AFTER_CALLS && unanswered.for_ms >= silent_after_ms
        }
    }
}

/// The pending restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// Its age by the store's clock.
    pub age_ms: i64,
    /// Whether its lease has passed.
    pub lease_over: bool,
    /// Whether it belongs to a migration, whose own driver settles it.
    pub of_migration: bool,
    /// Whether a caller was told that the sandbox runs there: its state since is somebody's.
    pub answered: bool,
}

/// What a settler does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettleAction {
    /// The run exists: the anchor drops its pending restore, and the archive goes.
    Confirm,
    /// Nothing runs and nothing can start: the anchor goes back to the archive.
    Revert,
    /// The target is lost: the anchor goes back to the archive, and the run that the target may
    /// still hold is obsolete.
    PassOver,
    /// The target must refuse the attempt first; then its answer decides.
    Fence,
    /// Ask again later.
    Wait,
}

/// What is done with a pending restore of which there is this `evidence`. An attempt that its target
/// does not know is fenced once it is `fence_after_ms` old: whoever wrote the anchor sends the
/// restore within milliseconds, and a target that works on one says so.
pub fn settle(evidence: Evidence, attempt: Attempt, fence_after_ms: i64) -> SettleAction {
    if attempt.of_migration {
        return SettleAction::Wait;
    }
    match evidence {
        Evidence::Withdrawn => SettleAction::PassOver,
        Evidence::Shown => SettleAction::Confirm,
        // The sandbox has been handed out, and what it did since is only there.
        Evidence::Silent if attempt.answered => SettleAction::Wait,
        Evidence::Silent => SettleAction::PassOver,
        Evidence::Unclear => SettleAction::Wait,
        Evidence::Status(NodeRestoreState::Running)
        | Evidence::Fenced(NodeRestoreFenceOutcome::Running) => SettleAction::Confirm,
        Evidence::Status(NodeRestoreState::Restoring)
        | Evidence::Fenced(NodeRestoreFenceOutcome::Restoring) => SettleAction::Wait,
        Evidence::Status(NodeRestoreState::Failed)
        | Evidence::Fenced(NodeRestoreFenceOutcome::Failed | NodeRestoreFenceOutcome::Fenced) => {
            SettleAction::Revert
        }
        Evidence::Status(NodeRestoreState::Unknown)
            if attempt.lease_over || attempt.age_ms >= fence_after_ms =>
        {
            SettleAction::Fence
        }
        Evidence::Status(NodeRestoreState::Unknown) => SettleAction::Wait,
    }
}

#[cfg(test)]
#[path = "settle.test.rs"]
mod tests;
