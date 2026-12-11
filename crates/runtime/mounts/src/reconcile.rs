//! Reconciliation at start, after the VMM inventory: a session's outcome depends on whether a VM
//! still holds its device. The pass finishes each teardown a crash left, then takes each session
//! in turn within its budget. Only an unreadable ledger fails the pass; until a pass has read the
//! whole ledger, a start that declares a device mount is refused as `mounts_unreconciled`.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::{MountSessionId, SandboxId};
use snafu::ResultExt;

use crate::attachment::{AttachmentPhase, AttachmentRecord, Binding};
use crate::credential::Credential;
use crate::error::{LedgerSnafu, MountError, Result, TimeoutSnafu};
use crate::metrics::ReconcileClass;
use crate::plane::{MountPlane, provider_error};
use crate::provider::{AcquireDisposition, AcquireRequest, Health, Provider};
use crate::session::{Endpoint, SessionIdentity, SessionPhase, SessionRecord};

/// The first wait before a failed pass runs again.
pub const RECONCILE_RETRY_FIRST: Duration = Duration::from_secs(1);
/// The longest wait between passes.
pub const RECONCILE_RETRY_MAX: Duration = Duration::from_secs(60);

/// The wait before the pass after `failures` failed ones: 1 s doubling to 60 s.
pub fn reconcile_retry_delay(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(6);
    RECONCILE_RETRY_FIRST
        .saturating_mul(1 << doublings)
        .min(RECONCILE_RETRY_MAX)
}

/// What a pass did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Each session the pass took, with its class.
    pub sessions: Vec<(MountSessionId, ReconcileClass)>,
    /// The attachments a crash left in `releasing`, now removed.
    pub attachments_removed: usize,
}

impl ReconcileReport {
    /// The class of a session, where the pass took it.
    pub fn class_of(&self, id: &MountSessionId) -> Option<ReconcileClass> {
        self.sessions
            .iter()
            .find(|(session, _)| session == id)
            .map(|(_, class)| *class)
    }
}

fn within<T: Send + 'static>(
    deadline: Instant,
    what: &str,
    call: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    let budget = deadline.saturating_duration_since(Instant::now());
    let (send, receive) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("mount-reconcile".to_string())
        .spawn(move || {
            let _ = send.send(call());
        });
    if spawned.is_err() {
        return TimeoutSnafu {
            what: format!("{what}: no thread to run it"),
            budget,
        }
        .fail();
    }
    receive.recv_timeout(budget).map_err(|_| {
        TimeoutSnafu {
            what: what.to_string(),
            budget,
        }
        .build()
    })
}

impl MountPlane {
    /// Runs one reconciliation pass. `vm_holds` answers whether a sandbox's VM still runs after
    /// the VMM inventory: an attachment whose device such a VM may hold is live, and no session
    /// under a live attachment is reacquired.
    pub fn reconcile(&self, vm_holds: &dyn Fn(&SandboxId) -> bool) -> Result<ReconcileReport> {
        let result = self.reconcile_pass(vm_holds);
        if result.is_err() {
            self.metrics.reconciliation_failed();
        }
        result
    }

    fn reconcile_pass(&self, vm_holds: &dyn Fn(&SandboxId) -> bool) -> Result<ReconcileReport> {
        let mut report = ReconcileReport::default();
        let attachments = self.ledger.attachments().context(LedgerSnafu {
            verb: "list attachments",
        })?;
        for row in attachments
            .iter()
            .filter(|row| row.phase == AttachmentPhase::Releasing)
        {
            match self.finish_attachment(row) {
                Ok(true) => report.attachments_removed += 1,
                Ok(false) => {}
                Err(error @ MountError::Ledger { .. }) => return Err(error),
                Err(error) => {
                    tracing::warn!(sandbox = %row.sandbox, mount = %row.name(), %error,
                        "a teardown a crash left could not be finished");
                }
            }
        }
        let mut by_session: BTreeMap<MountSessionId, Vec<AttachmentRecord>> = BTreeMap::new();
        for row in attachments
            .into_iter()
            .filter(|row| row.phase != AttachmentPhase::Releasing)
        {
            by_session.entry(row.session.clone()).or_default().push(row);
        }
        let sessions = self.ledger.sessions().context(LedgerSnafu {
            verb: "list sessions",
        })?;
        for session in &sessions {
            let rows = by_session.get(&session.id).map_or(&[][..], Vec::as_slice);
            let live: Vec<&AttachmentRecord> = rows
                .iter()
                .filter(|row| row.phase.may_hold_device() && vm_holds(&row.sandbox))
                .collect();
            let deadline = Instant::now() + self.settings.reconcile_budget;
            let class = match self.reconcile_session(session, rows, &live, deadline) {
                Ok(class) => class,
                Err(error @ MountError::Ledger { .. }) => return Err(error),
                Err(error) => {
                    tracing::warn!(session = %session.id, %error, "a mount session is unrecoverable");
                    ReconcileClass::Unrecoverable
                }
            };
            self.metrics.reconciled(class);
            report.sessions.push((session.id.clone(), class));
        }
        self.count_sessions()?;
        self.reconciled.store(true, Ordering::Release);
        self.metrics.ledger_reconciled();
        Ok(report)
    }

    fn count_sessions(&self) -> Result<()> {
        let mut counts = [0i64; 4];
        for session in self.ledger.sessions().context(LedgerSnafu {
            verb: "list sessions",
        })? {
            let index = match session.phase {
                SessionPhase::Acquiring => 0,
                SessionPhase::Ready => 1,
                SessionPhase::Releasing => 2,
                SessionPhase::Quarantined => 3,
            };
            counts[index] += 1;
        }
        self.metrics.set_sessions(counts);
        Ok(())
    }

    fn reconcile_session(
        &self,
        session: &SessionRecord,
        rows: &[AttachmentRecord],
        live: &[&AttachmentRecord],
        deadline: Instant,
    ) -> Result<ReconcileClass> {
        let lock = self.session_lock(&session.id);
        let _held = lock.lock();
        let Some(provider) = self.providers.for_identity(&session.identity) else {
            tracing::warn!(session = %session.id, "the session's provider is not registered");
            return Ok(ReconcileClass::Unrecoverable);
        };
        match session.phase {
            SessionPhase::Acquiring | SessionPhase::Quarantined => {
                self.reconcile_disposition(session, rows, live, provider, deadline)
            }
            SessionPhase::Ready => self.reconcile_probe(session, rows, live, provider, deadline),
            SessionPhase::Releasing => {
                if !live.is_empty() {
                    return Ok(ReconcileClass::Unrecoverable);
                }
                let releasing = session.clone();
                let called = Arc::clone(&provider);
                let released = within(deadline, "a session's release", move || {
                    called.release(&releasing)
                })?;
                released
                    .map_err(|error| provider_error(&session.identity, "release", &error, None))?;
                self.delete_session(&session.id, SessionPhase::Releasing)?;
                Ok(ReconcileClass::Released)
            }
        }
    }

    fn reconcile_disposition(
        &self,
        session: &SessionRecord,
        rows: &[AttachmentRecord],
        live: &[&AttachmentRecord],
        provider: Arc<dyn Provider>,
        deadline: Instant,
    ) -> Result<ReconcileClass> {
        let asked = session.clone();
        let disposition = within(deadline, "a session's disposition", move || {
            provider.disposition(&asked)
        })?;
        match disposition {
            Ok(AcquireDisposition::Applied(endpoint)) => {
                self.swap_session(session.phase, &session.ready(endpoint.clone()))?;
                self.record_endpoint(rows, &endpoint)?;
                Ok(ReconcileClass::Adopted)
            }
            Ok(AcquireDisposition::NotApplied) if live.is_empty() => {
                self.delete_session(&session.id, session.phase)?;
                self.forget_endpoint(rows)?;
                Ok(ReconcileClass::Freed)
            }
            Ok(AcquireDisposition::NotApplied | AcquireDisposition::Unknown) | Err(_) => {
                if session.phase != SessionPhase::Quarantined {
                    self.swap_session(
                        session.phase,
                        &session.with_phase(SessionPhase::Quarantined),
                    )?;
                }
                Ok(ReconcileClass::Unrecoverable)
            }
        }
    }

    fn reconcile_probe(
        &self,
        session: &SessionRecord,
        rows: &[AttachmentRecord],
        live: &[&AttachmentRecord],
        provider: Arc<dyn Provider>,
        deadline: Instant,
    ) -> Result<ReconcileClass> {
        let probed = session.clone();
        let called = Arc::clone(&provider);
        let health = within(deadline, "a session's probe", move || called.probe(&probed))?
            .map_err(|error| provider_error(&session.identity, "probe", &error, None))?;
        if health == Health::Healthy {
            return Ok(ReconcileClass::Healthy);
        }
        if !live.is_empty() {
            // vhost-user-fs has no transparent reconnect: a live device is never repaired.
            for row in live {
                if row.phase != AttachmentPhase::Degraded {
                    self.swap_attachment(row.phase, &row.with_phase(AttachmentPhase::Degraded))?;
                }
            }
            return Ok(ReconcileClass::Degraded);
        }
        let credential = self.credential_of(&session.identity)?;
        let inner = self.inner_endpoint(&session.identity)?;
        let asked = session.clone();
        let operation = session.operation;
        let rebuilt: std::result::Result<Endpoint, (BoxError, Option<Credential>)> =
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
        let endpoint = rebuilt.map_err(|(error, credential)| {
            provider_error(&session.identity, "reacquire", &error, credential.as_ref())
        })?;
        self.swap_session(SessionPhase::Ready, &session.ready(endpoint.clone()))?;
        self.record_endpoint(rows, &endpoint)?;
        Ok(ReconcileClass::Reacquired)
    }

    fn credential_of(&self, identity: &SessionIdentity) -> Result<Option<Credential>> {
        match identity {
            SessionIdentity::Provider {
                credential: Some(secret),
                domain,
                ..
            } => Ok(Some(self.credentials.read(*domain, secret)?)),
            _ => Ok(None),
        }
    }

    fn inner_endpoint(&self, identity: &SessionIdentity) -> Result<Option<Endpoint>> {
        let Some(inner) = identity.inner() else {
            return Ok(None);
        };
        Ok(self
            .ledger
            .session(inner)
            .context(LedgerSnafu {
                verb: "read a session",
            })?
            .and_then(|session| session.endpoint))
    }

    /// Records a session's new endpoint in the rows that recorded the old one; none of them
    /// holds a live device.
    fn record_endpoint(&self, rows: &[AttachmentRecord], endpoint: &Endpoint) -> Result<()> {
        for row in rows.iter().filter(|row| row.endpoint.is_some()) {
            if row.endpoint.as_ref() == Some(endpoint) {
                continue;
            }
            let binding = match (&row.binding, endpoint) {
                (Some(Binding::LiveMount { .. }), Endpoint::NfsServer { port }) => {
                    Some(Binding::LiveMount { server_port: *port })
                }
                (binding, _) => binding.clone(),
            };
            let updated = AttachmentRecord {
                endpoint: Some(endpoint.clone()),
                binding,
                ..row.clone()
            };
            self.swap_attachment(row.phase, &updated)?;
        }
        Ok(())
    }

    /// Clears what rows recorded of a session whose identity was freed, so their acquire runs
    /// again.
    fn forget_endpoint(&self, rows: &[AttachmentRecord]) -> Result<()> {
        for row in rows
            .iter()
            .filter(|row| row.phase == AttachmentPhase::Prepared && row.binding.is_some())
        {
            let cleared = AttachmentRecord {
                endpoint: None,
                binding: None,
                ..row.clone()
            };
            self.swap_attachment(AttachmentPhase::Prepared, &cleared)?;
        }
        Ok(())
    }

    /// The sessions the ledger holds, by phase: what the sessions gauge reports.
    pub fn sessions_by_phase(&self) -> Result<BTreeMap<&'static str, usize>> {
        let mut counts = BTreeMap::new();
        for session in self.ledger.sessions().context(LedgerSnafu {
            verb: "list sessions",
        })? {
            *counts.entry(session.phase.as_str()).or_default() += 1;
        }
        Ok(counts)
    }

    /// The sandboxes the ledger holds attachments of.
    pub fn sandboxes(&self) -> Result<HashSet<SandboxId>> {
        Ok(self
            .ledger
            .attachments()
            .context(LedgerSnafu {
                verb: "list attachments",
            })?
            .into_iter()
            .map(|row| row.sandbox)
            .collect())
    }

    /// Starts again the node's exporter daemon of each filesystem of `sandbox` whose daemon
    /// ended, at the same socket, and answers how many it started. A virtiofsd serves one
    /// connection and ends with it, so a run that adds its devices again (a restore, a capture's
    /// reattach) meets no daemon otherwise. It runs only while none of the sandbox's devices is
    /// attached; an external socket's daemon is its owner's and is never started here.
    pub fn rebind_filesystems(&self, sandbox: SandboxId) -> Result<usize> {
        let rows = self.ledger.attachments_of(&sandbox).context(LedgerSnafu {
            verb: "list a sandbox's attachments",
        })?;
        let mut seen: HashSet<MountSessionId> = HashSet::new();
        let mut started = 0;
        for row in rows
            .iter()
            .filter(|row| matches!(row.binding, Some(Binding::Filesystem { .. })))
        {
            if !seen.insert(row.session.clone()) {
                continue;
            }
            let lock = self.session_lock(&row.session);
            let _held = lock.lock();
            let Some(session) = self.ledger.session(&row.session).context(LedgerSnafu {
                verb: "read a session",
            })?
            else {
                continue;
            };
            if session.phase != SessionPhase::Ready
                || !matches!(session.identity, SessionIdentity::Exporter { .. })
            {
                continue;
            }
            let Some(provider) = self.providers.for_identity(&session.identity) else {
                continue;
            };
            let deadline = Instant::now() + self.settings.acquire_budget;
            let probed = session.clone();
            let called = Arc::clone(&provider);
            let health = within(deadline, "a session's probe", move || called.probe(&probed))?
                .map_err(|error| provider_error(&session.identity, "probe", &error, None))?;
            if health == Health::Healthy {
                continue;
            }
            let inner = self.inner_endpoint(&session.identity)?;
            let asked = session.clone();
            let operation = session.operation;
            let rebuilt = within(deadline, "a filesystem daemon's start", move || {
                provider.reacquire(&AcquireRequest {
                    session: &asked,
                    operation,
                    credential: None,
                    inner: inner.as_ref(),
                    deadline,
                })
            })?;
            let endpoint = rebuilt
                .map_err(|error| provider_error(&session.identity, "reacquire", &error, None))?;
            self.swap_session(SessionPhase::Ready, &session.ready(endpoint.clone()))?;
            let holders: Vec<AttachmentRecord> = self
                .ledger
                .attachments()
                .context(LedgerSnafu {
                    verb: "list attachments",
                })?
                .into_iter()
                .filter(|holder| holder.session == session.id)
                .collect();
            self.record_endpoint(&holders, &endpoint)?;
            tracing::info!(%sandbox, session = %session.id,
                "an exporter's daemon started again for a run's devices");
            started += 1;
        }
        Ok(started)
    }
}

#[cfg(test)]
#[path = "reconcile.test.rs"]
mod tests;
