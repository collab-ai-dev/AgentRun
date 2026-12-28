//! A live mount's server that ended under its guest: it is started again, and the guest goes on.
//!
//! The guest's mount is hard: a call that finds no server is sent again until one answers. A
//! server that starts again for its session takes up its cache, and gives its clients the files
//! they hold open (the provider's promise, [`Provider::reacquire`]). So what the guest sees is a
//! pause. The new server mostly listens where the last one did; where it does not, the ledger
//! names its port and the network of each guest is to forward there ([`MountPlane::take_moved`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use agentrun_identity::{MountSessionId, SandboxId};
use snafu::ResultExt;

use crate::attachment::{AttachmentPhase, AttachmentRecord};
use crate::credential::Credential;
use crate::error::{LedgerSnafu, Result, TimeoutSnafu};
use crate::plane::{MountPlane, provider_error};
use crate::provider::{AcquireRequest, Health, Provider};
use crate::reconcile::within;
use crate::session::{Endpoint, SessionPhase, SessionRecord};

/// What a pass over the servers of the live mounts did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Revival {
    /// The servers it started again.
    pub started: usize,
    /// The servers that do not serve and did not start: a later pass tries them again.
    pub down: usize,
}

impl MountPlane {
    /// Asks every server of a live mount whether it serves, and starts each that does not again,
    /// several at once and each within the budget of one sandbox's mounts. It does nothing before
    /// a reconciliation has read the ledger, which starts them itself.
    pub fn revive_servers(&self) -> Result<Revival> {
        if !self.is_reconciled() {
            return Ok(Revival::default());
        }
        let sessions = self.ledger.sessions().context(LedgerSnafu {
            verb: "list sessions",
        })?;
        let served: Vec<MountSessionId> = sessions
            .into_iter()
            .filter(is_served)
            .map(|session| session.id)
            .collect();
        let (next, started, down) = (
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
        );
        std::thread::scope(|scope| {
            for _ in 0..self
                .settings
                .acquire_parallelism
                .clamp(1, 8)
                .min(served.len())
            {
                scope.spawn(|| {
                    while let Some(id) = served.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match self.revive(id) {
                            Ok(true) => started.fetch_add(1, Ordering::Relaxed),
                            Ok(false) => 0,
                            Err(error) => {
                                tracing::warn!(session = %id, %error, "a live mount's server does not serve, and did not start again");
                                down.fetch_add(1, Ordering::Relaxed)
                            }
                        };
                    }
                });
            }
        });
        let revival = Revival {
            started: started.into_inner(),
            down: down.into_inner(),
        };
        self.metrics.set_servers_down(revival.down);
        Ok(revival)
    }

    /// Has the server of session `id` serve; whether it had to be started.
    fn revive(&self, id: &MountSessionId) -> Result<bool> {
        let lock = self.session_lock(id);
        let _held = lock.lock();
        let session = self.ledger.session(id).context(LedgerSnafu {
            verb: "read a session",
        })?;
        // It was released since the pass began.
        let Some(session) = session.filter(is_served) else {
            return Ok(false);
        };
        let provider = self.provider_of(&session.identity)?;
        let deadline = Instant::now() + self.settings.acquire_budget;
        if self.serves(&session, &provider, deadline)? {
            return Ok(false);
        }
        self.serve_again(&session, provider, deadline)?;
        Ok(true)
    }

    /// Whether the endpoint of `session` serves.
    pub(crate) fn serves(
        &self,
        session: &SessionRecord,
        provider: &Arc<dyn Provider>,
        deadline: Instant,
    ) -> Result<bool> {
        let (called, probed) = (Arc::clone(provider), session.clone());
        let health = within(deadline, "a session's probe", move || called.probe(&probed))?
            .map_err(|error| provider_error(&session.identity, "probe", &error, None))?;
        Ok(health == Health::Healthy)
    }

    /// Starts the server of ready `session`, whose lock is held, for every mount that has it.
    pub(crate) fn serve_again(
        &self,
        session: &SessionRecord,
        provider: Arc<dyn Provider>,
        deadline: Instant,
    ) -> Result<Endpoint> {
        let Some(_permit) = self.workers.take(deadline) else {
            return TimeoutSnafu {
                what: "a provider worker".to_string(),
                budget: self.settings.acquire_budget,
            }
            .fail();
        };
        let rows: Vec<AttachmentRecord> = self
            .ledger
            .attachments()
            .context(LedgerSnafu {
                verb: "list attachments",
            })?
            .into_iter()
            .filter(|row| row.session == session.id && row.phase != AttachmentPhase::Releasing)
            .collect();
        let endpoint = self.make_again(session, &rows, provider, deadline)?;
        self.metrics.server_restarted();
        tracing::warn!(session = %session.id, ?endpoint, mounts = rows.len(), "a live mount's server ended under its guests and serves again");
        Ok(endpoint)
    }

    /// Has the provider make the endpoint of ready `session` again, and records it in the
    /// session and in `rows`. A sandbox that may run, and whose server listens elsewhere now, is
    /// one of [`MountPlane::take_moved`].
    pub(crate) fn make_again(
        &self,
        session: &SessionRecord,
        rows: &[AttachmentRecord],
        provider: Arc<dyn Provider>,
        deadline: Instant,
    ) -> Result<Endpoint> {
        let credential = self.credential_of(&session.identity)?;
        let inner = self.inner_endpoint(&session.identity)?;
        let asked = session.clone();
        let operation = session.operation;
        type Made = (agentrun_error::BoxError, Option<Credential>);
        let made: std::result::Result<Endpoint, Made> =
            within(deadline, "a session's rebuild", move || {
                let request = AcquireRequest {
                    session: &asked,
                    operation,
                    credential: credential.as_ref(),
                    inner: inner.as_ref(),
                    deadline,
                };
                provider
                    .reacquire(&request)
                    .map_err(|error| (error, credential))
            })?;
        let endpoint = made.map_err(|(error, credential)| {
            provider_error(&session.identity, "reacquire", &error, credential.as_ref())
        })?;
        let moved = rows.iter().filter(|row| {
            row.phase.may_hold_device() && row.endpoint.as_ref().is_some_and(|old| *old != endpoint)
        });
        self.moved.lock().extend(moved.map(|row| row.sandbox));
        self.swap_session(SessionPhase::Ready, &session.ready(endpoint.clone()))?;
        self.record_endpoint(rows, &endpoint)?;
        Ok(endpoint)
    }

    /// The sandboxes whose live mounts are served on another port than the network of their run
    /// forwards to, each answered once.
    pub fn take_moved(&self) -> Vec<SandboxId> {
        std::mem::take(&mut *self.moved.lock())
            .into_iter()
            .collect()
    }
}

/// Whether a server of the node's is behind `session`, and is to serve.
fn is_served(session: &SessionRecord) -> bool {
    session.phase == SessionPhase::Ready && session.identity.provider().is_some()
}

#[cfg(test)]
#[path = "revive.test.rs"]
mod tests;
