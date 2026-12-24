//! A placed operation's states, its local charge, its attempts and what a node failure decides.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{IllegalTransitionSnafu, Result};

/// The state of an operation the engine places. Every compare-and-set checks the move against
/// [`OperationState::can_move_to`].
///
/// `ready` is settled for the caller but not terminal: the running sandbox still holds its
/// fairness charge, which only `released` returns. `released`, `cancelled` and `failed` are
/// terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    /// Waiting for an admission grant.
    Queued,
    /// Holding a grant, not yet sent.
    Admitted,
    /// A dispatch task is choosing or calling a node.
    Dispatching,
    /// Wait tickets are out; no offer yet.
    WaitingNode,
    /// A node offered room.
    Offered,
    /// A create is being sent to one node.
    Committing,
    /// A sent create's outcome is unknown.
    Indeterminate,
    /// The sandbox is ready.
    Ready,
    /// The ready sandbox ended; its charge returned to history.
    Released,
    /// The caller let the operation go.
    Cancelled,
    /// The operation failed.
    Failed,
}

impl OperationState {
    /// Every state.
    pub const ALL: [OperationState; 11] = [
        OperationState::Queued,
        OperationState::Admitted,
        OperationState::Dispatching,
        OperationState::WaitingNode,
        OperationState::Offered,
        OperationState::Committing,
        OperationState::Indeterminate,
        OperationState::Ready,
        OperationState::Released,
        OperationState::Cancelled,
        OperationState::Failed,
    ];

    /// The state's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            OperationState::Queued => "queued",
            OperationState::Admitted => "admitted",
            OperationState::Dispatching => "dispatching",
            OperationState::WaitingNode => "waiting_node",
            OperationState::Offered => "offered",
            OperationState::Committing => "committing",
            OperationState::Indeterminate => "indeterminate",
            OperationState::Ready => "ready",
            OperationState::Released => "released",
            OperationState::Cancelled => "cancelled",
            OperationState::Failed => "failed",
        }
    }

    /// Whether no move leaves the state.
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            OperationState::Released | OperationState::Cancelled | OperationState::Failed
        )
    }

    /// Whether the caller has its answer: ready or terminal.
    pub const fn is_settled(self) -> bool {
        matches!(self, OperationState::Ready) || self.is_terminal()
    }

    /// Whether the move from this state to `to` is legal.
    pub const fn can_move_to(self, to: OperationState) -> bool {
        use OperationState as S;
        if self.is_terminal() {
            return false;
        }
        if matches!(to, S::Cancelled | S::Failed) {
            return true;
        }
        matches!(
            (self, to),
            (S::Queued, S::Admitted)
                | (S::Admitted, S::Dispatching | S::Queued)
                | (S::Dispatching, S::WaitingNode | S::Committing | S::Queued)
                | (S::WaitingNode, S::Offered | S::Queued)
                | (S::Offered, S::Committing | S::WaitingNode | S::Queued)
                | (
                    S::Committing,
                    S::Dispatching | S::Indeterminate | S::Ready | S::Queued
                )
                | (S::Indeterminate, S::Committing | S::Ready | S::Queued)
                | (S::Ready, S::Released)
        )
    }

    /// The state after a move to `to`, or the refusal of an illegal move.
    pub fn move_to(self, to: OperationState) -> Result<OperationState> {
        if self.can_move_to(to) {
            Ok(to)
        } else {
            IllegalTransitionSnafu {
                machine: "an operation",
                from: self.as_str(),
                to: to.as_str(),
            }
            .fail()
        }
    }
}

impl fmt::Display for OperationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The phase of a replica's local charge for an operation, kept beside observed usage until a
/// node report shows the create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChargePhase {
    /// A grant was issued.
    Admitted,
    /// A dispatched create has an unknown outcome.
    Indeterminate,
    /// A node accepted the create.
    Creating,
}

/// What happens to a local charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChargeEvent {
    /// A definitive refusal or failure from the node.
    Refused,
    /// The caller cancelled before the create was dispatched.
    CancelledBeforeDispatch,
    /// A dispatched create's outcome is unknown.
    OutcomeUnknown,
    /// The node accepted the create (`creating` or `ready`).
    Accepted,
    /// The node of a create that is unknown or accepted is lost, or left for good: no report of it
    /// will show the create.
    NodeLost,
    /// A node report reached the commit's capacity revision.
    ReportReached,
}

impl ChargePhase {
    /// The text of the phase.
    pub const fn as_str(self) -> &'static str {
        match self {
            ChargePhase::Admitted => "admitted",
            ChargePhase::Indeterminate => "indeterminate",
            ChargePhase::Creating => "creating",
        }
    }

    /// The phase after `event`: `None` when the charge leaves. An event the phase cannot meet is
    /// refused.
    pub fn on(self, event: ChargeEvent) -> Result<Option<ChargePhase>> {
        use ChargeEvent as E;
        use ChargePhase as P;
        match (self, event) {
            (P::Admitted, E::Refused | E::CancelledBeforeDispatch) => Ok(None),
            (P::Admitted, E::OutcomeUnknown) => Ok(Some(P::Indeterminate)),
            (P::Admitted | P::Indeterminate, E::Accepted) => Ok(Some(P::Creating)),
            (P::Indeterminate, E::Refused | E::NodeLost) => Ok(None),
            (P::Indeterminate, E::OutcomeUnknown) => Ok(Some(P::Indeterminate)),
            (P::Creating, E::ReportReached | E::NodeLost) => Ok(None),
            (P::Creating, E::Accepted) => Ok(Some(P::Creating)),
            _ => IllegalTransitionSnafu {
                machine: "a local charge",
                from: self.as_str(),
                to: event_text(event),
            }
            .fail(),
        }
    }
}

const fn event_text(event: ChargeEvent) -> &'static str {
    match event {
        ChargeEvent::Refused => "refused",
        ChargeEvent::CancelledBeforeDispatch => "cancelled before dispatch",
        ChargeEvent::OutcomeUnknown => "outcome unknown",
        ChargeEvent::Accepted => "accepted",
        ChargeEvent::NodeLost => "node lost",
        ChargeEvent::ReportReached => "report reached",
    }
}

/// What an operation knows of one attempt at a node. Knowledge only moves forward: `sent`, then
/// `unknown`, then one of `admitted` and `refused`, which are final.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptKnowledge {
    /// The create was sent.
    Sent,
    /// The create's outcome is unknown.
    Unknown,
    /// The node admitted the create.
    Admitted,
    /// The node refused the create.
    Refused,
}

impl AttemptKnowledge {
    const fn rank(self) -> u8 {
        match self {
            AttemptKnowledge::Sent => 0,
            AttemptKnowledge::Unknown => 1,
            AttemptKnowledge::Admitted | AttemptKnowledge::Refused => 2,
        }
    }

    /// The text of the knowledge.
    pub const fn as_str(self) -> &'static str {
        match self {
            AttemptKnowledge::Sent => "sent",
            AttemptKnowledge::Unknown => "unknown",
            AttemptKnowledge::Admitted => "admitted",
            AttemptKnowledge::Refused => "refused",
        }
    }

    /// Whether the knowledge is final.
    pub const fn is_final(self) -> bool {
        self.rank() == 2
    }

    /// The knowledge after learning `to`: the same knowledge again changes nothing; a move
    /// backwards, or from one final answer to the other, is refused.
    pub fn advance(self, to: AttemptKnowledge) -> Result<AttemptKnowledge> {
        if self == to || to.rank() > self.rank() {
            Ok(to)
        } else {
            IllegalTransitionSnafu {
                machine: "an attempt",
                from: self.as_str(),
                to: to.as_str(),
            }
            .fail()
        }
    }
}

/// The class of a node's failure of a create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureClass {
    /// Refused before admission.
    Refused,
    /// The host failed after admission.
    HostFault,
    /// The guest did not become ready.
    GuestFault,
    /// A request no node runs.
    Invalid,
    /// The node cannot say whether the sandbox exists.
    Ambiguous,
}

/// What an operation does after a node failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RetryDecision {
    /// Queue again, exclude the node, spend no retry.
    Replace,
    /// Try again, spending one retry.
    Retry,
    /// Fail the operation.
    Fail,
}

impl FailureClass {
    /// The decision for this failure with `retries_left` retries and `budget_left_ms` of the
    /// caller's budget.
    pub const fn decide(self, retries_left: u32, budget_left_ms: u64) -> RetryDecision {
        match self {
            FailureClass::Refused => RetryDecision::Replace,
            FailureClass::HostFault if retries_left > 0 && budget_left_ms > 0 => {
                RetryDecision::Retry
            }
            FailureClass::HostFault
            | FailureClass::GuestFault
            | FailureClass::Invalid
            | FailureClass::Ambiguous => RetryDecision::Fail,
        }
    }
}

#[cfg(test)]
#[path = "operation.test.rs"]
mod tests;
