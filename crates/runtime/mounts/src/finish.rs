//! The end of a release that failed. A sandbox's end releases its mounts once; what is left of
//! that (a server whose store did not take its upload, a file that could not be deleted) is
//! finished here, by passes over the ledger that a thread of the node runs after 1 s doubling to
//! 60 s while something is left. With nothing left there is no thread and no timer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_identity::{MountSessionId, SandboxId};
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::attachment::AttachmentPhase;
use crate::credential::Credential;
use crate::error::{
    CredentialFault, LedgerSnafu, MountError, ProviderFault, QuarantinedSnafu, Result, misplaced,
};
use crate::metrics::ReleaseOutcome;
use crate::plane::{MountPlane, Teardown, provider_error};
use crate::provider::{AcquireRequest, Provider, Release};
use crate::reconcile::reconcile_retry_delay;
use crate::session::{SessionIdentity, SessionPhase, SessionRecord};

/// The wait between a release that failed and the pass that finishes it.
pub const FINISH_FIRST: Duration = Duration::from_secs(1);

/// What a pass left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unfinished {
    /// The attachments whose rows are still there.
    pub attachments: usize,
    /// The sessions still to be released: a later pass may.
    pub sessions: Vec<MountSessionId>,
    /// The sessions that no pass releases as the node is: quarantined, or of a provider it does
    /// not register. They are asked again at each pass, and start none.
    pub parked: Vec<MountSessionId>,
}

impl Unfinished {
    /// Whether another pass has something to do.
    pub fn is_empty(&self) -> bool {
        self.attachments == 0 && self.sessions.is_empty()
    }
}

/// The thread that finishes releases, where one runs.
#[derive(Debug, Default)]
pub(crate) struct Finisher {
    state: Mutex<FinisherState>,
    wake: Condvar,
}

#[derive(Debug, Default)]
struct FinisherState {
    /// Whether the thread runs.
    running: bool,
    /// When the next pass is due; none ends the thread.
    due: Option<Instant>,
    /// The passes in a row that left something.
    passes: u32,
}

impl MountPlane {
    /// Has the releases that fail finished on a thread of the plane's own from now on. The
    /// thread runs while something is left, and ends with the plane.
    pub fn finish_in_background(self: &Arc<Self>) {
        // A second call names the same plane.
        let _ = self.background.set(Arc::downgrade(self));
    }

    /// Whether the thread that finishes releases runs.
    pub fn is_finishing(&self) -> bool {
        self.finisher.state.lock().running
    }

    /// Has a pass run `after` from now, on the thread that runs or on a new one.
    pub(crate) fn releases_owed(&self, after: Duration) {
        let Some(plane) = self.background.get() else {
            return;
        };
        let due = Instant::now() + after;
        let mut state = self.finisher.state.lock();
        state.due = Some(state.due.map_or(due, |at| at.min(due)));
        state.passes = 0;
        if state.running {
            self.finisher.wake.notify_one();
            return;
        }
        let plane = Weak::clone(plane);
        let finisher = Arc::clone(&self.finisher);
        let spawned = std::thread::Builder::new()
            .name("mount-finish".to_owned())
            .spawn(move || finish(&plane, &finisher));
        match spawned {
            Ok(_) => state.running = true,
            Err(error) => {
                tracing::error!(%error, "no thread finishes the mount releases that are owed");
            }
        }
    }

    /// One pass over what is left of the releases: each attachment that is `releasing` or whose
    /// sandbox has ended, then each session that no attachment holds and no session stands on.
    /// One session's failure holds back no other, each with the plane's release budget of its
    /// own, and only an unreadable ledger ends the pass. It may run beside every other call.
    pub fn finish_releases(&self) -> Result<Unfinished> {
        let mut left = Unfinished::default();
        // The sandbox each session was held by until now, whose place it keeps if it must.
        let mut of_ended: HashMap<MountSessionId, SandboxId> = HashMap::new();
        let mut done: Vec<SandboxId> = Vec::new();
        {
            // A start of the same sandbox waits here before it writes its rows.
            let ended = self.ended.lock();
            let mut rows_left: HashSet<SandboxId> = HashSet::new();
            for row in self.ledger.attachments().context(LedgerSnafu {
                verb: "list attachments",
            })? {
                let of_an_ended = ended.contains(&row.sandbox);
                if row.phase != AttachmentPhase::Releasing && !of_an_ended {
                    continue;
                }
                let finished = self.finish_attachment(&row).unwrap_or_else(|error| {
                    tracing::warn!(sandbox = %row.sandbox, mount = %row.name(), %error,
                        "a mount's row could not be ended");
                    false
                });
                if !finished {
                    left.attachments += 1;
                    rows_left.insert(row.sandbox);
                } else if of_an_ended {
                    of_ended.insert(row.session.clone(), row.sandbox);
                }
            }
            done.extend(ended.iter().filter(|s| !rows_left.contains(s)));
        }
        let sessions = self.ledger.sessions().context(LedgerSnafu {
            verb: "list sessions",
        })?;
        for session in &sessions {
            if self.is_held(&session.id)? {
                continue;
            }
            let ended = of_ended.get(&session.id).copied();
            let mut one = Teardown::default();
            if let Err(error) = self.release_if_unheld(&session.id, ended, &mut one) {
                if matches!(error, MountError::Ledger { .. }) {
                    return Err(error);
                }
                tracing::warn!(session = %session.id, %error, "a session could not be released");
                one.failed.push(session.id.clone());
            }
            for id in one.released {
                tracing::info!(session = %id, "a mount session's owed release is done");
            }
            for id in one.failed {
                if self.is_parked(&id)? {
                    left.parked.push(id);
                } else {
                    left.sessions.push(id);
                }
            }
        }
        for sandbox in done {
            self.give_back_ended(&sandbox);
        }
        self.settle_places()?;
        Ok(left)
    }

    fn is_parked(&self, id: &MountSessionId) -> Result<bool> {
        let session = self.ledger.session(id).context(LedgerSnafu {
            verb: "read a session",
        })?;
        Ok(session.is_some_and(|session| {
            session.phase == SessionPhase::Quarantined
                || self.providers.for_identity(&session.identity).is_none()
        }))
    }

    /// Gives back each place a session keeps that is gone, or that another sandbox holds by now.
    fn settle_places(&self) -> Result<()> {
        for id in self.room.owed() {
            let lock = self.session_lock(&id);
            let _held = lock.lock();
            let session = self.ledger.session(&id).context(LedgerSnafu {
                verb: "read a session",
            })?;
            let keeps = match session {
                None => false,
                Some(session) => match session.phase {
                    SessionPhase::Releasing | SessionPhase::Quarantined => true,
                    SessionPhase::Acquiring | SessionPhase::Ready => !self.is_held(&id)?,
                },
            };
            if !keeps {
                self.room.settled(&id);
            }
        }
        Ok(())
    }

    /// Settles one release under the session's lock: its provider's server ends by `deadline`
    /// and the row is deleted, which gives back the place the session kept. The row stays
    /// `releasing` until then, so what a crash or a failure interrupts is taken up from the top.
    ///
    /// A server that ended with changes its store lacks is started again with the session's
    /// credential, which takes them up, and released once more; so is one whose store refused the
    /// credential it began with, for that one may have ended. Where the credential is gone or
    /// the store refuses it, the session is quarantined with the reason: the changes are on this
    /// node's disk alone, and an operator has to give the credential back.
    ///
    /// `ended` says that the sandbox which held the session has ended: the row records from its
    /// first change that the session keeps the place.
    pub(crate) fn settle_release(
        &self,
        session: &SessionRecord,
        provider: &dyn Provider,
        deadline: Instant,
        ended: bool,
    ) -> Result<()> {
        let released = self.end_session(session, provider, deadline, ended);
        self.metrics.released(match &released {
            Ok(()) => ReleaseOutcome::Done,
            Err(MountError::Quarantined { .. }) => ReleaseOutcome::Quarantined,
            Err(_) => ReleaseOutcome::Failed,
        });
        released
    }

    fn end_session(
        &self,
        session: &SessionRecord,
        provider: &dyn Provider,
        deadline: Instant,
        ended: bool,
    ) -> Result<()> {
        let mut releasing = session.with_phase(SessionPhase::Releasing);
        releasing.owes_place |= ended && session.identity.provider().is_some();
        if session.phase != SessionPhase::Releasing || releasing != *session {
            self.swap_session(session.phase, &releasing)?;
        }
        match self.release_once(&releasing, provider, deadline) {
            Ok(Release::Done) => {}
            Ok(Release::Owes { changes }) => {
                tracing::info!(session = %session.id, changes,
                    "a mount session's server ended owing its store; it is started again to send them");
                let owed = format!("{changes} changes");
                self.adopt_and_release(&releasing, provider, deadline, &owed)?;
            }
            Err(
                error @ MountError::Provider {
                    fault: ProviderFault::Request,
                    ..
                },
            ) => {
                tracing::warn!(session = %session.id, %error,
                    "a mount session's store refuses what it is owed; the credential is read again");
                self.adopt_and_release(&releasing, provider, deadline, "changes")?;
            }
            Err(error) => return Err(error),
        }
        self.delete_session(&session.id, SessionPhase::Releasing)?;
        self.room.settled(&session.id);
        Ok(())
    }

    fn release_once(
        &self,
        session: &SessionRecord,
        provider: &dyn Provider,
        deadline: Instant,
    ) -> Result<Release> {
        provider
            .release(session, deadline)
            .map_err(|error| provider_error(&session.identity, "release", &error, None))
    }

    /// Starts the server of a session that has its store `owed` with the credential as it is now,
    /// and releases it again.
    fn adopt_and_release(
        &self,
        session: &SessionRecord,
        provider: &dyn Provider,
        deadline: Instant,
        owed: &str,
    ) -> Result<()> {
        let quarantine = |why: &MountError| {
            let reason = format!("its store lacks {owed}, which this node keeps: {why}");
            self.swap_session(
                SessionPhase::Releasing,
                &session.quarantined(reason.clone()),
            )?;
            QuarantinedSnafu {
                session: session.id.to_string(),
                reason,
            }
            .fail()
        };
        let credential = match self.credential_of(&session.identity) {
            Ok(credential) => credential,
            Err(
                error @ MountError::Credential {
                    fault: CredentialFault::Unreadable,
                    ..
                },
            ) => return Err(error),
            Err(error @ MountError::Credential { .. }) => return quarantine(&error),
            Err(error) => return Err(error),
        };
        let sent = provider
            .acquire(&AcquireRequest {
                session,
                operation: session.operation,
                credential: credential.as_ref(),
                inner: None,
                deadline,
            })
            .map_err(|error| {
                provider_error(&session.identity, "acquire", &error, credential.as_ref())
            })
            .and_then(|_| self.release_once(session, provider, deadline));
        match sent {
            Ok(Release::Done) => Ok(()),
            Ok(Release::Owes { changes }) => misplaced(
                format!(
                    "session {}, whose store lacks {changes} changes",
                    session.id
                ),
                "its server ended again before it sent them",
            ),
            Err(
                error @ MountError::Provider {
                    fault: ProviderFault::Request,
                    ..
                },
            ) => quarantine(&error),
            Err(error) => Err(error),
        }
    }

    /// The credential of a session's store, where its identity names one.
    pub(crate) fn credential_of(&self, identity: &SessionIdentity) -> Result<Option<Credential>> {
        match identity {
            SessionIdentity::Provider {
                credential: Some(secret),
                domain,
                ..
            } => Ok(Some(self.credentials.read(*domain, secret)?)),
            _ => Ok(None),
        }
    }
}

/// The thread's work: a pass whenever one is due, until none is.
fn finish(plane: &Weak<MountPlane>, finisher: &Finisher) {
    loop {
        {
            let mut state = finisher.state.lock();
            loop {
                let Some(due) = state.due else {
                    state.running = false;
                    return;
                };
                if Instant::now() >= due {
                    state.due = None;
                    break;
                }
                finisher.wake.wait_until(&mut state, due);
            }
        }
        let Some(plane) = plane.upgrade() else {
            finisher.state.lock().running = false;
            return;
        };
        // Before a pass of the reconciliation has read the ledger, the VMs that hold what it
        // names are not known.
        let left = !plane.is_reconciled()
            || match plane.finish_releases() {
                Ok(left) => {
                    if !left.is_empty() || !left.parked.is_empty() {
                        tracing::warn!(?left, "mount releases are still owed");
                    }
                    !left.is_empty()
                }
                Err(error) => {
                    tracing::warn!(%error, "a pass over the owed mount releases failed");
                    true
                }
            };
        drop(plane);
        if left {
            let mut state = finisher.state.lock();
            state.passes = state.passes.saturating_add(1);
            let due = Instant::now() + reconcile_retry_delay(state.passes);
            state.due = Some(state.due.map_or(due, |at| at.min(due)));
        }
    }
}

#[cfg(test)]
#[path = "finish.test.rs"]
mod tests;
