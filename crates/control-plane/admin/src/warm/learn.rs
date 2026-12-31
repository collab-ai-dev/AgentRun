//! What the warm controller learns from a create's answer, and the failures it shows on a profile.
//!
//! | Answer | The key's backoff | The profile's failure | The round's other creates |
//! |---|---|---|---|
//! | Made | Forgotten | Cleared | Go on |
//! | None, or that nobody knows | As it was | As it was | Go on: it is asked about again under its own operation |
//! | The source names another key now | As it was | As it was | The profile's are dropped |
//! | The quota is used up, or there is no room | As it was | Written if it changed | The profile's are dropped |
//! | Any other refusal | One step a round | Written if it changed | The key's are dropped |
//!
//! A renewal says nothing about the profile, whose stock is full: its refusal writes no failure.

use std::collections::BTreeMap;

use agentrun_internal_api::models::{
    InternalErrorCode, StoreWarmFailureRecord, StoreWarmProfile, WarmFailure, WarmResolutionState,
    warm_failure::Reason,
};

use super::KeyOf;
use super::plan::clip;
use crate::error::{CallError, CallResult};
use crate::join::join_limited;
use crate::store::StoreApi;

/// What a create that made nothing says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lesson {
    /// The sandbox may be there.
    InDoubt,
    /// The profile's source names another key now.
    Moved,
    /// The tenant's quota is used up, or no node has room: nothing is wrong with the profile.
    NoRoom(Reason),
    /// Nothing was made, and the next one would fare no better.
    Refused(Reason),
}

/// The lesson of a create's error.
pub fn lesson(error: &CallError) -> Lesson {
    error.code().map_or(Lesson::InDoubt, lesson_of)
}

fn lesson_of(code: InternalErrorCode) -> Lesson {
    use InternalErrorCode as Code;
    match code {
        Code::CreateOutcomeAmbiguous | Code::OperationOutcomeAmbiguous => Lesson::InDoubt,
        Code::LifecycleConflict => Lesson::Moved,
        Code::QuotaExceeded => Lesson::NoRoom(Reason::QuotaExhausted),
        Code::CapacityUnavailable | Code::WarmCeiling => {
            Lesson::NoRoom(Reason::CapacityUnavailable)
        }
        Code::SnapshotNotReady => Lesson::Refused(Reason::SnapshotNotReady),
        Code::SnapshotNotRestorable => Lesson::Refused(Reason::SnapshotNotRestorable),
        Code::NotFound => Lesson::Refused(Reason::TemplateUnavailable),
        Code::WarmNotReady | Code::SandboxNotReady => Lesson::Refused(Reason::NotReady),
        Code::InvalidRequest
        | Code::UnsupportedCombination
        | Code::Unauthenticated
        | Code::Forbidden
        | Code::NotCapturable
        | Code::NodeRegistrationRequired
        | Code::IdempotencyConflict
        | Code::OperationSuperseded
        | Code::AnchorSuperseded
        | Code::AuthEpochConflict
        | Code::ExplicitResumeRequired
        | Code::Gone
        | Code::OwnerUnavailable
        | Code::ArtifactUnavailable
        | Code::PublicationFailed
        | Code::Restoring
        | Code::RevisionGap
        | Code::NodeTagConflict
        | Code::NodeTagTaken
        | Code::NotHere
        | Code::AttemptCancelled
        | Code::AttemptExpired
        | Code::NoWarm
        | Code::StockHeld
        | Code::Internal => Lesson::Refused(Reason::CreateFailed),
    }
}

/// The failure a source that names no key shows.
pub fn source_failure(state: WarmResolutionState) -> Reason {
    match state {
        WarmResolutionState::SnapshotNotRestorable => Reason::SnapshotNotRestorable,
        WarmResolutionState::TemplateUnavailable => Reason::TemplateUnavailable,
        WarmResolutionState::SnapshotNotReady | WarmResolutionState::Ready => {
            Reason::SnapshotNotReady
        }
    }
}

/// Whether a source that names a key again ends the failure.
fn is_of_the_source(reason: Reason) -> bool {
    match reason {
        Reason::SnapshotNotReady | Reason::SnapshotNotRestorable | Reason::TemplateUnavailable => {
            true
        }
        Reason::QuotaExhausted
        | Reason::CapacityUnavailable
        | Reason::NotReady
        | Reason::CreateFailed => false,
    }
}

/// What a message says without its IDs, addresses and times: words with a digit differ from one
/// attempt to the next, and a failure that differs in them alone is no news.
fn gist(message: &str) -> String {
    let has_digit = |word: &str| word.bytes().any(|b| b.is_ascii_digit());
    let words = message.split_whitespace();
    let plain: Vec<&str> = words.map(|w| if has_digit(w) { "#" } else { w }).collect();
    plain.join(" ")
}

type Shown = Option<(Reason, String)>;

fn shown(failure: Option<&WarmFailure>) -> Shown {
    failure.map(|failure| (failure.reason, gist(&failure.message)))
}

async fn put<S: StoreApi>(
    store: &S,
    id: KeyOf,
    failure: Option<WarmFailure>,
) -> (KeyOf, Option<WarmFailure>, CallResult<StoreWarmProfile>) {
    let record = StoreWarmFailureRecord { failure };
    let answer = store.put_warm_failure(&id.0, &id.1, &record).await;
    (id, record.failure, answer)
}

/// The failures the profiles show, and the changes of them that are to be written. Each write
/// makes every reader of the policies read the cell's again, so only a change is one.
#[derive(Debug, Default)]
pub struct Failures {
    /// What this controller wrote, until the policies it reads are as new.
    written: BTreeMap<KeyOf, (i64, Shown)>,
    changes: BTreeMap<KeyOf, Option<WarmFailure>>,
}

impl Failures {
    fn now_shown(&self, profile: &StoreWarmProfile, id: &KeyOf) -> Shown {
        if let Some(change) = self.changes.get(id) {
            return shown(change.as_ref());
        }
        match self.written.get(id) {
            Some((updated_at, failure)) if *updated_at > profile.updated_at => failure.clone(),
            _ => shown(profile.last_failure.as_ref()),
        }
    }

    /// A profile failed at `now_ms`.
    pub fn failed(&mut self, profile: &StoreWarmProfile, reason: Reason, text: &str, now_ms: i64) {
        let id = (profile.tenant_id.clone(), profile.id.clone());
        let failure = WarmFailure {
            reason,
            message: clip(text),
            at: now_ms,
        };
        if self.now_shown(profile, &id) != shown(Some(&failure)) {
            self.changes.insert(id, Some(failure));
        }
    }

    /// A profile's stock is as it should be, or a create of it succeeded.
    pub fn over(&mut self, profile: &StoreWarmProfile) {
        self.clear(profile, |_| true);
    }

    /// A profile's source names a key.
    pub fn resolved(&mut self, profile: &StoreWarmProfile) {
        self.clear(profile, is_of_the_source);
    }

    fn clear(&mut self, profile: &StoreWarmProfile, ends: impl Fn(Reason) -> bool) {
        let id = (profile.tenant_id.clone(), profile.id.clone());
        let now = self.now_shown(profile, &id);
        if now.is_some_and(|(reason, _)| ends(reason)) {
            self.changes.insert(id, None);
        }
    }

    /// Forgets the profiles that are gone.
    pub fn keep(&mut self, is_there: impl Fn(&KeyOf) -> bool) {
        self.written.retain(|id, _| is_there(id));
        self.changes.retain(|id, _| is_there(id));
    }

    /// Writes the changes, `at_once` at a time. One that fails is found again by the next round
    /// that sees the same.
    pub async fn write<S: StoreApi>(&mut self, store: &S, at_once: usize) {
        let changes = std::mem::take(&mut self.changes);
        let calls: Vec<_> = (changes.into_iter())
            .map(|(id, failure)| put(store, id, failure))
            .collect();
        for (id, failure, answer) in join_limited(calls, at_once).await {
            match answer {
                Ok(profile) => {
                    let now = shown(failure.as_ref());
                    self.written.insert(id, (profile.updated_at, now));
                }
                Err(error) => {
                    tracing::debug!(tenant = %id.0, profile = %id.1, error = %error, "a warm profile's failure was not written");
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "learn.test.rs"]
mod tests;
