//! The engine's turn and its admission round.
//!
//! The engine runs one turn at a time, a plain function that waits for nothing: it applies
//! answers and dispatch results (bounded), handles commands (bounded), then, where a tick or an
//! arrival woke it, runs one admission round. Answers come first, so a replica learns what its
//! own earlier work did before it admits.

use crate::resource::ResourceVector;
use crate::value::UnixMs;

/// The most answers and dispatch results one turn applies.
pub const MAX_ANSWERS_PER_TURN: usize = 8_192;

/// The most commands one turn handles.
pub const MAX_COMMANDS_PER_TURN: usize = 1_024;

/// The most results that may wait for the engine; past it a round waits.
pub const MAX_WAITING_RESULTS: usize = 8_192;

/// The most newly queued operations the fairness pass examines in one round.
pub const QUEUE_LOAD_LIMIT: usize = 4_096;

/// The most messages a node's connection mailbox holds.
pub const NODE_MAILBOX_CAPACITY: usize = 1_024;

/// The most committing operations one round reconciles.
pub const RECONCILE_PER_ROUND: usize = 64;

/// How long a terminal operation that holds no charge is kept.
pub const FORGET_TERMINAL_AFTER_MS: u64 = 600_000;

/// The round interval of a deployment that sets none.
pub const DEFAULT_ROUND_INTERVAL_MS: u64 = 100;

/// How many round intervals without a turn close the engine's readiness.
pub const READINESS_ROUND_INTERVALS: u64 = 50;

/// What woke the engine for a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Wake {
    /// The round interval elapsed.
    pub tick: bool,
    /// A create arrived.
    pub arrival: bool,
}

/// One turn's plan: how much it applies and handles, and whether it runs a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Turn {
    /// Answers and dispatch results applied, at most [`MAX_ANSWERS_PER_TURN`].
    pub answers: usize,
    /// Commands handled, at most [`MAX_COMMANDS_PER_TURN`].
    pub commands: usize,
    /// Whether the turn ends with an admission round.
    pub round: bool,
}

impl Turn {
    /// Plans a turn from what waits for the engine and what woke it. A round runs where a tick
    /// or an arrival woke the engine, unless more than [`MAX_WAITING_RESULTS`] results still wait
    /// after this turn's share is applied: only the engine drains them, so no node can hold the
    /// gate closed.
    pub fn plan(pending_answers: usize, pending_commands: usize, wake: Wake) -> Self {
        let answers = pending_answers.min(MAX_ANSWERS_PER_TURN);
        let still_waiting = pending_answers - answers;
        Turn {
            answers,
            commands: pending_commands.min(MAX_COMMANDS_PER_TURN),
            round: (wake.tick || wake.arrival) && still_waiting <= MAX_WAITING_RESULTS,
        }
    }
}

/// Whether the engine is ready at `now`: it turned within the last
/// [`READINESS_ROUND_INTERVALS`] round intervals and its fact applier runs.
pub fn engine_ready(
    last_turn: UnixMs,
    now: UnixMs,
    round_interval_ms: u64,
    applier_running: bool,
) -> bool {
    applier_running
        && now.since(last_turn) < round_interval_ms.saturating_mul(READINESS_ROUND_INTERVALS)
}

/// The steps of a round, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RoundStep {
    /// Settle local charges whose node report reached the commit's capacity revision.
    SettleCharges,
    /// Forget terminal operations older than 10 minutes that hold no charge.
    ForgetTerminal,
    /// Apply pending node answers.
    ApplyAnswers,
    /// Reconcile at most 64 committing operations.
    Reconcile,
    /// Send due cancels of attempts the operation let go.
    SendCancels,
    /// Take the node list from the view; with no live admitted node, settle cancellations and
    /// stop.
    TakeNodes,
    /// Read headroom and domain usage from live, non-stale reports.
    ReadHeadroom,
    /// Ask the fairness for admission grants.
    Grant,
    /// End each operation larger than every node as unsupported.
    EndOversized,
    /// Observe pressure for each grant's shape and start one dispatch task per grant.
    Dispatch,
}

impl RoundStep {
    /// Every step, in order.
    pub const ALL: [RoundStep; 10] = [
        RoundStep::SettleCharges,
        RoundStep::ForgetTerminal,
        RoundStep::ApplyAnswers,
        RoundStep::Reconcile,
        RoundStep::SendCancels,
        RoundStep::TakeNodes,
        RoundStep::ReadHeadroom,
        RoundStep::Grant,
        RoundStep::EndOversized,
        RoundStep::Dispatch,
    ];

    /// The step after this one; `None` after the last.
    pub fn next(self) -> Option<RoundStep> {
        let index = RoundStep::ALL.iter().position(|step| *step == self)?;
        RoundStep::ALL.get(index + 1).copied()
    }
}

/// One admission round. It admits until its room is spent: the live headroom less this
/// replica's admitted and creating charges no report shows yet, less each admission of the
/// round. No count caps a round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Round {
    sequence: u64,
    started_at: UnixMs,
    room: ResourceVector,
    admitted: usize,
}

impl Round {
    /// Round `sequence`, started at `started_at`, over `headroom` less `unreported_charges`.
    pub fn new(
        sequence: u64,
        started_at: UnixMs,
        headroom: &ResourceVector,
        unreported_charges: &ResourceVector,
    ) -> Self {
        Round {
            sequence,
            started_at,
            room: headroom.saturating_sub(unreported_charges),
            admitted: 0,
        }
    }

    /// The round's number.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// When the round started.
    pub fn started_at(&self) -> UnixMs {
        self.started_at
    }

    /// The room left.
    pub fn room(&self) -> &ResourceVector {
        &self.room
    }

    /// How many admissions the round made.
    pub fn admitted(&self) -> usize {
        self.admitted
    }

    /// Admits `request` where the room left holds it, spending the room; leaves the round as it
    /// was otherwise.
    pub fn try_admit(&mut self, request: &ResourceVector) -> bool {
        if !request.fits_in(&self.room) {
            return false;
        }
        self.room = self.room.saturating_sub(request);
        self.admitted += 1;
        true
    }

    /// Whether a round is due at `now` after one at `last`: an arrival makes it due at the next
    /// turn, and a round runs at least every `round_interval_ms`.
    pub fn is_due(last: UnixMs, now: UnixMs, round_interval_ms: u64, arrival: bool) -> bool {
        arrival || now.since(last) >= round_interval_ms
    }
}

#[cfg(test)]
#[path = "turn.test.rs"]
mod tests;
