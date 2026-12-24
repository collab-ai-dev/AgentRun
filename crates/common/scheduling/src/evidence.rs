//! Evidence: how each answer of a node weighs in fault scores, and the fault entry a replica
//! keeps per node: the node's own score, at most [`MAX_SUBJECT_SCORES`] subject scores, and its
//! trial.
//!
//! | Answer | Weighed as | Against |
//! |---|---|---|
//! | No answer, or `indeterminate` | Fault | The node |
//! | Rejection `node_fault` | Fault | Its subject, else the node |
//! | Rejection `node_busy` | Busy, with its retry-after | Its subject, else the node |
//! | Failure `host_fault` or ambiguous | Fault | The node only |
//! | Every other refusal or failure | Nothing | |
//! | `creating` or `ready` | Success | The node and every subject the create carries |
//! | A take: taken | Success | The node |
//! | A take: unknown, destroyed, or `node_fault` | Fault | The node |
//! | A take: `node_busy` | Busy, retry-after 1,000 ms | The node |
//!
//! Only subjects that name a read keep a score of their own (origin, template, template
//! identity, artifact); an answer naming another subject weighs against the node. A ninth
//! subject replaces the one whose decayed level is lowest now. A template or artifact score
//! counts only while the node's holdings revision is at or below the one it was raised at.

use agentrun_identity::InstanceId;

use crate::fault::{FaultBand, FaultEvent, FaultScore, Gate};
use crate::operation::FailureClass;
use crate::refusal::{RejectionCode, Subject};
use crate::value::UnixMs;

/// The most subject scores one node's entry keeps.
pub const MAX_SUBJECT_SCORES: usize = 8;

/// The retry-after a busy take answer is weighed with.
pub const TAKE_BUSY_RETRY_AFTER_MS: u64 = 1_000;

/// An answer to weigh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer<'a> {
    /// No answer, or an `indeterminate` outcome.
    NoAnswer,
    /// A typed rejection.
    Rejected {
        /// The code, as read in its phase.
        code: RejectionCode,
        /// The subject it names.
        subject: Option<&'a Subject>,
        /// The advised wait of a busy answer.
        retry_after_ms: u64,
    },
    /// A failure after admission.
    Failed {
        /// Its class.
        class: FailureClass,
    },
    /// `creating` or `ready`.
    Accepted,
    /// A take was served.
    Taken,
    /// A take's outcome is unknown, or its stock was destroyed, or the node faulted.
    TakeFault,
    /// The node was busy for a take.
    TakeBusy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SubjectScore {
    subject: Subject,
    score: FaultScore,
    holdings_revision: u64,
}

/// What a replica knows of one node's faults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaultEntry {
    incarnation: InstanceId,
    node: FaultScore,
    subjects: Vec<SubjectScore>,
    trial_out: bool,
    last_trial: Option<UnixMs>,
}

impl FaultEntry {
    /// A clear entry for `incarnation`.
    pub fn new(incarnation: InstanceId) -> Self {
        FaultEntry {
            incarnation,
            node: FaultScore::clear(),
            subjects: Vec::new(),
            trial_out: false,
            last_trial: None,
        }
    }

    /// The incarnation the entry is about.
    pub fn incarnation(&self) -> InstanceId {
        self.incarnation
    }

    /// The node's own score.
    pub fn node_score(&self) -> &FaultScore {
        &self.node
    }

    /// The subjects scored now.
    pub fn subjects(&self) -> impl Iterator<Item = &Subject> {
        self.subjects.iter().map(|scored| &scored.subject)
    }

    /// Whether a trial is out.
    pub fn trial_out(&self) -> bool {
        self.trial_out
    }

    /// Weighs `answer` to a create that carried `carried`, at `now`, with the node's holdings at
    /// `holdings_revision`.
    pub fn weigh(
        &mut self,
        answer: Answer<'_>,
        carried: &[Subject],
        holdings_revision: u64,
        now: UnixMs,
    ) {
        match answer {
            Answer::NoAnswer | Answer::TakeFault => self.node.record(FaultEvent::Fault, now),
            Answer::Rejected {
                code: RejectionCode::NodeFault,
                subject,
                ..
            } => self.against(subject, FaultEvent::Fault, holdings_revision, now),
            Answer::Rejected {
                code: RejectionCode::NodeBusy,
                subject,
                retry_after_ms,
            } => self.against(
                subject,
                FaultEvent::Busy { retry_after_ms },
                holdings_revision,
                now,
            ),
            Answer::Rejected { .. } => {}
            Answer::Failed {
                class: FailureClass::HostFault | FailureClass::Ambiguous,
            } => self.node.record(FaultEvent::Fault, now),
            Answer::Failed { .. } => {}
            Answer::Accepted => {
                self.node.record(FaultEvent::Success, now);
                for scored in &mut self.subjects {
                    if carried.contains(&scored.subject) {
                        scored.score.record(FaultEvent::Success, now);
                    }
                }
            }
            Answer::Taken => self.node.record(FaultEvent::Success, now),
            Answer::TakeBusy => self.node.record(
                FaultEvent::Busy {
                    retry_after_ms: TAKE_BUSY_RETRY_AFTER_MS,
                },
                now,
            ),
        }
        self.tidy(now);
    }

    fn against(
        &mut self,
        subject: Option<&Subject>,
        event: FaultEvent,
        holdings_revision: u64,
        now: UnixMs,
    ) {
        let Some(subject) = subject.filter(|subject| subject.keeps_fault_score()) else {
            self.node.record(event, now);
            return;
        };
        if let Some(scored) = self
            .subjects
            .iter_mut()
            .find(|scored| &scored.subject == subject)
        {
            scored.score.record(event, now);
            scored.holdings_revision = scored.holdings_revision.max(holdings_revision);
            return;
        }
        let mut score = FaultScore::clear();
        score.record(event, now);
        let scored = SubjectScore {
            subject: subject.clone(),
            score,
            holdings_revision,
        };
        if self.subjects.len() < MAX_SUBJECT_SCORES {
            self.subjects.push(scored);
            return;
        }
        // A ninth subject replaces the one whose decayed level is lowest now.
        if let Some(lowest) = self
            .subjects
            .iter_mut()
            .min_by_key(|scored| (scored.score.level_at(now), scored.subject.clone()))
        {
            *lowest = scored;
        }
    }

    /// Drops subjects whose score is clear at `now`.
    pub fn tidy(&mut self, now: UnixMs) {
        self.subjects
            .retain(|scored| !scored.score.is_clear_at(now));
    }

    /// Whether the entry says nothing at `now`: it may be removed.
    pub fn is_clear(&self, now: UnixMs) -> bool {
        self.node.is_clear_at(now)
            && !self.node.is_tripped_at(now)
            && !self.trial_out
            && self
                .subjects
                .iter()
                .all(|scored| scored.score.is_clear_at(now))
    }

    /// A create's band at the node: the highest of the node's band and the bands of the
    /// subjects it carries that still apply.
    pub fn band(&self, carried: &[Subject], holdings_revision: u64, now: UnixMs) -> FaultBand {
        let node = self.node.band_at(now);
        self.subjects
            .iter()
            .filter(|scored| carried.contains(&scored.subject))
            .filter(|scored| {
                !scored.subject.follows_holdings() || holdings_revision <= scored.holdings_revision
            })
            .map(|scored| scored.score.band_at(now))
            .fold(node, FaultBand::max)
    }

    /// The node's gate at `now`.
    pub fn gate(&self, now: UnixMs) -> Gate {
        self.node.gate_at(now, self.trial_out, self.last_trial)
    }

    /// Takes the node's trial where its gate is a trial; answers whether it was taken.
    pub fn take_trial(&mut self, now: UnixMs) -> bool {
        if self.gate(now) != Gate::Trial {
            return false;
        }
        self.trial_out = true;
        self.last_trial = Some(now);
        true
    }

    /// Ends the trial taken at `taken_at`, once what it asked is answered; answers whether it was
    /// out. A later trial of the node stays out.
    pub fn end_trial(&mut self, taken_at: UnixMs) -> bool {
        let ends = self.trial_out && self.last_trial == Some(taken_at);
        self.trial_out &= !ends;
        ends
    }
}

#[cfg(test)]
#[path = "evidence.test.rs"]
mod tests;
