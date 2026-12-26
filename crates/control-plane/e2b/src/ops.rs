//! Each served call as native operations: the facade's logic, apart from HTTP.

use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models::{
    self as native, ExpiryAction, IngressTicketRequest, LifecycleRequest, OperationState,
    PatchSandboxRequest, PauseKind, PauseRequest, ResumeRequest, SandboxState as NativeState,
};
use agentrun_domain::{IdempotencyKey, TTL_SECS_MAX};
use agentrun_error::{BoxError, OperationKind};
use agentrun_identity::{SandboxId, Uuid};
use axum::http::HeaderMap;
use snafu::IntoError;
use tokio::runtime::Handle;
use tokio::time::Instant;
use tracing::Instrument as _;

use crate::auth;
use crate::backend::{Caller, FacadeBackend, ImageDaemon, NativeListQuery, PauseOutcome, Size};
use crate::config::{ENVD_PORT, ENVD_TICKET_TTL_SECS, FacadeConfig};
use crate::create::{self, AskedSize, CreatePlan};
use crate::egress::{self, Egress};
use crate::error::{
    ArchiveFailedSnafu, DeriveSnafu, FacadeError, FieldNotServedSnafu, KeyInProgressSnafu,
    KeyMismatchSnafu, KeyOutcomeUnknownSnafu, KeysTakenSnafu, LeftBehindSnafu, NativeError,
    NoDaemonFiguresSnafu, NoEnvdSnafu, NoReleaseSnafu, PauseRefusedSnafu, Result,
    ResumesAsItWasSnafu, RunsNoEnvdSnafu, SandboxNotFoundSnafu, SandboxPausedSnafu,
    StillTransitioningSnafu, UnauthenticatedSnafu, UnknownReleaseSnafu, invalid,
};
use crate::list::{ListRequest, encode_next_token};
use crate::matrix;
use crate::named::{Asked, CreateKey, Fate, NAMED_PER_TENANT_MAX, Named, NamedCreates};
use crate::state::{self, Shown};
use crate::time::{NEVER, rfc3339_millis, rfc3339_seconds};
use crate::wire::models::{
    ListedSandbox, NewSandbox, PauseSandbox, Sandbox, SandboxDetail, SandboxLifecycle,
    SandboxMetric, SandboxOnTimeout, SandboxState, SandboxTimeout,
};

/// The release a read and a list give for a sandbox whose own is not known, or that runs no SDK daemon.
const NO_RELEASE: &str = "0.0.0";

/// How often a call that a change of the sandbox's state overtook is made again, where the native refusal does not
/// say that it passes by itself.
const OVERTAKEN_MAX: u32 = 3;

/// The status of a sandbox that is no more.
const NOT_FOUND: u16 = 404;

/// The status the SDK reads on a pause as "it is paused already".
const CONFLICT: u16 = 409;

/// The most bytes of a sandbox ID an answer echoes.
const ECHOED_ID_MAX_BYTES: usize = 64;

/// The facade over one backend.
#[derive(Debug)]
pub struct Facade<B> {
    pub(crate) backend: Arc<B>,
    pub(crate) config: FacadeConfig,
    named: Arc<NamedCreates>,
}

/// How a connect asks a paused sandbox to resume; a running one goes on as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AskedResume {
    /// `memory`: false asks for a boot of the disk.
    pub memory: Option<bool>,
    /// `cpuCount` and `memoryMB`.
    pub size: AskedSize,
}

/// What a connect found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connected {
    /// The sandbox was running: `200`.
    Running,
    /// The sandbox was resumed: `201`.
    Resumed,
}

impl<B: FacadeBackend> Facade<B> {
    /// The facade over `backend`.
    pub fn new(backend: Arc<B>, config: FacadeConfig) -> Self {
        Facade {
            backend,
            config,
            named: Arc::default(),
        }
    }

    pub(crate) fn backend(&self) -> &B {
        &self.backend
    }

    /// Authenticates a request by its key: the key's form, then whose it is and whether that tenant's
    /// credentials stand, which the backend answers.
    pub(crate) fn authenticate(&self, headers: &HeaderMap) -> Result<Caller> {
        let presented = auth::presented_key(headers)?;
        self.backend
            .authorize(&presented)
            .map_err(|e| FacadeError::native("authorization", OperationKind::Other, e))?
            .ok_or_else(|| {
                UnauthenticatedSnafu {
                    reason: "the X-API-Key header names no configured key",
                }
                .build()
            })
    }

    /// The sandbox a path names, which must be the caller's: an ID that does not parse and another
    /// tenant's sandbox answer `404`, so an answer never reveals that an ID exists.
    pub(crate) fn sandbox_id(&self, caller: &Caller, raw: &str) -> Result<SandboxId> {
        match SandboxId::parse(raw) {
            Ok(id) if id.tenant() == caller.tenant => Ok(id),
            _ => SandboxNotFoundSnafu { id: echoed(raw) }.fail(),
        }
    }

    /// A create under the client's own `key`: the same call sent again gets the sandbox of the first, with a
    /// ticket of its own. The create goes on when its client leaves.
    pub(crate) async fn create_named(
        self: &Arc<Self>,
        caller: &Caller,
        key: CreateKey,
        body: NewSandbox,
        size: AskedSize,
    ) -> Result<Sandbox> {
        let wait = Wait::new(&self.config);
        let asked = Asked::of(&(&body, size.vcpus, size.mem_mib))?;
        let named = || key.as_str().to_owned();
        loop {
            let mut fate = match self.named.name(caller.tenant, &key, asked) {
                Named::New(entry) => {
                    let (facade, caller) = (Arc::clone(self), *caller);
                    let create = async move {
                        let made = facade.create(&caller, body, size).await;
                        entry.settle(&made);
                        made
                    };
                    let request = agentrun_telemetry::request_id_or_new();
                    let create = agentrun_telemetry::with_request_id(request, create);
                    return tokio::spawn(create.in_current_span())
                        .await
                        .unwrap_or_else(|error| {
                            tracing::error!(error = %error, "a create ended before its answer");
                            KeyOutcomeUnknownSnafu {
                                key: named(),
                                message: "it ended without an answer",
                            }
                            .fail()
                        });
                }
                Named::Same(fate) => fate,
                Named::Other => return KeyMismatchSnafu { key: named() }.fail(),
                Named::Full => {
                    return KeysTakenSnafu {
                        running: NAMED_PER_TENANT_MAX,
                    }
                    .fail();
                }
            };
            let ended = fate.wait_for(|fate| !matches!(fate, Fate::Running));
            let fate = match tokio::time::timeout_at(wait.deadline, ended).await {
                Ok(Ok(fate)) => fate.clone(),
                // The create was refused, and nothing is kept of it: this call runs one.
                Ok(Err(_)) => continue,
                Err(_) => Fate::Running,
            };
            return match fate {
                Fate::Running => KeyInProgressSnafu {
                    key: named(),
                    waited_secs: wait.waited_secs(),
                }
                .fail(),
                Fate::InDoubt(message) => KeyOutcomeUnknownSnafu {
                    key: named(),
                    message,
                }
                .fail(),
                Fate::Made(mut sandbox) => {
                    let id = created_id(&sandbox.sandbox_id)?;
                    sandbox.envd_access_token = self.ticket(caller, id).await?;
                    Ok(*sandbox)
                }
            };
        }
    }

    /// `POST /sandboxes`.
    pub(crate) async fn create(
        self: &Arc<Self>,
        caller: &Caller,
        body: NewSandbox,
        size: AskedSize,
    ) -> Result<Sandbox> {
        let plan = CreatePlan::new(body, caller.tenant)?;
        let template = self
            .backend
            .resolve_template(caller, &plan.template)
            .await
            .map_err(|e| FacadeError::native("template lookup", OperationKind::Other, e))?;
        if !template.envd {
            return NoEnvdSnafu {
                template: template.version.to_string(),
            }
            .fail();
        }
        // The SDK reads the release from the answer, when the sandbox runs already.
        let Some(envd_version) = template.envd_version.clone().filter(|v| !v.is_empty()) else {
            return NoReleaseSnafu {
                template: template.version.to_string(),
            }
            .fail();
        };
        let (from, start) = create::start(&template, size)?;
        self.backend.starts_from(from);
        let default = self
            .backend
            .default_network(caller, &create::source(start, plan.template.to_string()))
            .map_err(|e| FacadeError::native("network lookup", OperationKind::Other, e))?;
        let network = match &plan.egress {
            Egress::Default => default,
            Egress::Inline(policy) => egress::network_input(default, policy)?,
        };
        let alias = plan.alias.clone();
        let record = self
            .backend
            .create(caller, plan.request(&template, start, network)?)
            .await
            .map_err(|e| FacadeError::native("create", OperationKind::Create, e))?;
        let id = created_id(&record.sandbox_id)?;
        let unanswered = Unanswered::new(self, caller, id);
        let issued = self.issue(caller, id).await;
        let token = match issued {
            Ok(token) => token,
            Err(error) => {
                // The SDK never learns of a sandbox it cannot reach: kill it, then answer the issue's error.
                let killed = self.kill_sandbox(caller, id).await;
                unanswered.told();
                return Err(match killed {
                    Ok(()) => FacadeError::native("ticket issue", OperationKind::Other, error),
                    // It has ended by itself.
                    Err(kill) if kill.answer().status == NOT_FOUND => {
                        FacadeError::native("ticket issue", OperationKind::Other, error)
                    }
                    Err(kill) => {
                        tracing::warn!(sandbox = %id, error = ?kill, "cannot kill a sandbox whose ticket was not issued");
                        LeftBehindSnafu { id }.into_error(error)
                    }
                });
            }
        };
        unanswered.told();
        Ok(Sandbox {
            template_id: template.artifact_id,
            sandbox_id: record.sandbox_id,
            alias: Some(alias),
            client_id: String::new(),
            envd_version,
            envd_access_token: token,
            domain: self.config.sdk_domain.as_str().to_owned(),
        })
    }

    /// `GET /v2/sandboxes`: one page, and the token of the next.
    pub(crate) async fn list(
        &self,
        caller: &Caller,
        request: ListRequest,
    ) -> Result<(Vec<ListedSandbox>, Option<String>)> {
        let query = NativeListQuery {
            states: state::native_states(&request.states),
            labels: request.labels,
            limit: request.limit,
            cursor: request.cursor,
        };
        let page = self
            .backend
            .list(caller, query)
            .await
            .map_err(|e| FacadeError::native("list", OperationKind::Other, e))?;
        let mut listed = Vec::with_capacity(page.sandboxes.len());
        for record in page.sandboxes {
            let Some(state) = Shown::of_record(&record).listed() else {
                continue;
            };
            if !request.states.is_empty() && !request.states.contains(&state) {
                continue;
            }
            // One sandbox whose release is not known hides no other of the page.
            let envd_version = self.shown_release(&record);
            listed.push(ListedSandbox::new(
                template_id(&record.template),
                record.sandbox_id.clone(),
                String::new(),
                rfc3339_millis(record.created_at_ms),
                end_at(&record, state),
                u64::from(record.vcpus),
                record.mem_mib,
                record.disk_mib,
                record.labels,
                state,
                envd_version,
                // No paused sandbox is deleted by its age.
                None,
                None,
            ));
        }
        Ok((listed, page.next_cursor.as_deref().map(encode_next_token)))
    }

    /// `GET /sandboxes/{sandboxID}`, with a fresh ticket on every call.
    pub(crate) async fn get(&self, caller: &Caller, raw: &str) -> Result<SandboxDetail> {
        let id = self.sandbox_id(caller, raw)?;
        let record = self.read(caller, id).await?;
        let Some(state) = Shown::of_record(&record).read() else {
            return SandboxNotFoundSnafu { id: echoed(raw) }.fail();
        };
        let envd_version = self.shown_release(&record);
        let token = self.ticket(caller, id).await?;
        let lifecycle = SandboxLifecycle::new(
            record.effective_lifecycle.auto_resume.unwrap_or(true),
            match record.effective_lifecycle.on_expiry {
                Some(ExpiryAction::Pause) => SandboxOnTimeout::Pause,
                Some(ExpiryAction::Kill) | None => SandboxOnTimeout::Kill,
            },
        );
        Ok(SandboxDetail::new(
            template_id(&record.template),
            record.sandbox_id.clone(),
            String::new(),
            rfc3339_millis(record.created_at_ms),
            end_at(&record, state),
            u64::from(record.vcpus),
            record.mem_mib,
            record.disk_mib,
            record.labels,
            state,
            envd_version,
            token,
            self.config.sdk_domain.as_str().to_owned(),
            lifecycle,
            None,
            None,
        ))
    }

    /// `DELETE /sandboxes/{sandboxID}`: a second kill finds the sandbox ended and answers `404`.
    pub(crate) async fn kill(&self, caller: &Caller, raw: &str) -> Result<()> {
        let id = self.sandbox_id(caller, raw)?;
        self.kill_sandbox(caller, id).await
    }

    async fn kill_sandbox(&self, caller: &Caller, id: SandboxId) -> Result<()> {
        self.backend
            .kill(caller, id, mint_key()?)
            .await
            .map(|_| ())
            .map_err(|e| FacadeError::native("kill", OperationKind::Other, e))
    }

    /// `POST /sandboxes/{sandboxID}/pause`. `memory: false` takes a filesystem-only pause. An archived pause
    /// is waited for. The SDK reads a `409` as "it is paused", so a conflict answers one only where that is so.
    pub(crate) async fn pause(
        &self,
        caller: &Caller,
        raw: &str,
        body: Option<PauseSandbox>,
    ) -> Result<()> {
        let id = self.sandbox_id(caller, raw)?;
        let mut request = PauseRequest::new();
        if let Some(PauseSandbox {
            memory,
            require_healthy_guest,
        }) = body
        {
            if require_healthy_guest == Some(true) {
                return FieldNotServedSnafu {
                    field: "requireHealthyGuest",
                }
                .fail();
            }
            if memory == Some(false) {
                request.kind = Some(PauseKind::FilesystemOnly);
            }
        }
        let mut wait = Wait::new(&self.config);
        // The guest's hook may take longer than the SDK waits. The node goes on with the pause, and the
        // next call finds it under way or done.
        let pause = self.backend.pause(caller, id, request, mint_key()?);
        let Ok(outcome) = tokio::time::timeout_at(wait.deadline, pause).await else {
            return Err(still(id, "pausing", &wait));
        };
        let outcome = outcome.map_err(|e| FacadeError::native("pause", OperationKind::Other, e));
        let paused = match outcome {
            Ok(PauseOutcome::Paused(_)) => Ok(()),
            Ok(PauseOutcome::Accepted(operation)) => {
                self.await_archive(caller, id, *operation, &mut wait).await
            }
            Err(error) => Err(error),
        };
        match paused {
            Err(FacadeError::Native { kind, source, .. })
                if matrix::e2b_status(source.answer(kind)) == CONFLICT =>
            {
                self.settle_refused_pause(caller, id, source, &mut wait)
                    .await
            }
            other => other,
        }
    }

    /// What a pause answers whose native call met a conflict, `refused`: the conflict where the sandbox is
    /// paused, a refusal the SDK raises where it goes on.
    async fn settle_refused_pause(
        &self,
        caller: &Caller,
        id: SandboxId,
        refused: NativeError,
        wait: &mut Wait,
    ) -> Result<()> {
        loop {
            let record = self.read(caller, id).await?;
            // Every state is named: one added later fails the build here, and is not read as paused.
            match record.state {
                NativeState::Paused => {
                    return Err(FacadeError::native("pause", OperationKind::Other, refused));
                }
                // The archive holds it, and its restore is pending.
                NativeState::Restoring if record.archived => {
                    return Err(FacadeError::native("pause", OperationKind::Other, refused));
                }
                NativeState::Pausing | NativeState::Archiving => {}
                NativeState::Killing | NativeState::Quarantined => {
                    return SandboxNotFoundSnafu { id: id.to_string() }.fail();
                }
                NativeState::Creating
                | NativeState::Restoring
                | NativeState::Running
                | NativeState::Snapshotting
                | NativeState::Forking
                | NativeState::Resuming
                | NativeState::RollingBack => {
                    return Err(PauseRefusedSnafu { id }.into_error(refused));
                }
            }
            if !wait.pause().await {
                return Err(still(id, transition(record.state), wait));
            }
        }
    }

    /// Polls an archived pause's operation until it ends or the wait runs out.
    async fn await_archive(
        &self,
        caller: &Caller,
        id: SandboxId,
        mut operation: native::Operation,
        wait: &mut Wait,
    ) -> Result<()> {
        loop {
            match operation.state {
                OperationState::Succeeded => return Ok(()),
                OperationState::Failed | OperationState::Cancelled => {
                    let (message, retryable, retry_after) = match &operation.error {
                        Some(error) => (
                            error.message.clone(),
                            error.retryable,
                            error.retry_after_ms.map(Duration::from_millis),
                        ),
                        None if operation.state == OperationState::Cancelled => {
                            ("the operation was cancelled".to_owned(), false, None)
                        }
                        None => ("the operation failed".to_owned(), false, None),
                    };
                    return ArchiveFailedSnafu {
                        id: id.to_string(),
                        message,
                        retryable,
                        retry_after,
                    }
                    .fail();
                }
                OperationState::Accepted | OperationState::Running => {}
            }
            if !wait.pause().await {
                return Err(still(id, "archiving", wait));
            }
            operation = self
                .backend
                .operation(caller, &operation)
                .await
                .map_err(|e| FacadeError::native("pause", OperationKind::Other, e))?;
        }
    }

    /// `POST /sandboxes/{sandboxID}/connect`: waits out a pause or an archive, resumes a paused sandbox
    /// (whatever its auto-resume setting) or joins a restore in flight, extends the deadline where the
    /// timeout reaches past it, and answers a fresh ticket. All of the waiting ends before the SDK gives
    /// its request up; a restore goes on after it, and the next connect joins it.
    ///
    /// What the SDK cannot use is refused before anything changes: a sandbox whose daemon cannot be named stays
    /// as it was. One whose state changes under the call (it pauses at its deadline) is read again.
    pub(crate) async fn connect(
        &self,
        caller: &Caller,
        raw: &str,
        timeout: u64,
        asked: AskedResume,
    ) -> Result<(Connected, Sandbox)> {
        let id = self.sandbox_id(caller, raw)?;
        let mut wait = Wait::new(&self.config);
        let mut record = self.read(caller, id).await?;
        if Shown::of_record(&record).read().is_none() {
            return SandboxNotFoundSnafu { id: id.to_string() }.fail();
        }
        let envd_version = self.release(&record)?;
        let mut connected = Connected::Running;
        let mut overtaken = 0;
        let mut waits_for = None;
        let record = loop {
            let running = match record.state {
                NativeState::Pausing | NativeState::Archiving | NativeState::Creating => {
                    if waits_for.replace(record.state) != Some(record.state) {
                        self.backend.waits_for(record.state);
                    }
                    if !wait.pause().await {
                        return Err(still(id, transition(record.state), &wait));
                    }
                    record = self.read(caller, id).await?;
                    continue;
                }
                NativeState::Killing | NativeState::Quarantined => {
                    return SandboxNotFoundSnafu { id: id.to_string() }.fail();
                }
                NativeState::Running
                | NativeState::Snapshotting
                | NativeState::Forking
                | NativeState::RollingBack => Ok(record),
                NativeState::Paused | NativeState::Restoring | NativeState::Resuming => {
                    let request = resume_request(id, &record, asked)?;
                    let resumed = self.resume_within(caller, id, request, &wait).await;
                    if resumed.is_ok() {
                        connected = Connected::Resumed;
                    }
                    resumed
                }
            };
            let extended = match running {
                Ok(running) => self.extend(caller, id, running, timeout).await,
                Err(error) => Err(error),
            };
            match extended {
                Ok(extended) => break extended,
                Err(error) => {
                    overtaken += 1;
                    let is_passing = overtaken <= OVERTAKEN_MAX || error.answer().should_retry;
                    if !(error.is_conflict() && is_passing && wait.pause().await) {
                        return Err(error);
                    }
                    record = self.read(caller, id).await?;
                }
            }
        };
        // The run that a resume began names its own tools.
        let envd_version = self.release(&record).unwrap_or(envd_version);
        let token = self.ticket(caller, id).await?;
        Ok((
            connected,
            Sandbox {
                template_id: template_id(&record.template),
                sandbox_id: record.sandbox_id,
                alias: None,
                client_id: String::new(),
                envd_version,
                envd_access_token: token,
                domain: self.config.sdk_domain.as_str().to_owned(),
            },
        ))
    }

    /// Resumes a paused sandbox, or joins its restore, until the end of `wait`.
    async fn resume_within(
        &self,
        caller: &Caller,
        id: SandboxId,
        request: ResumeRequest,
        wait: &Wait,
    ) -> Result<native::Sandbox> {
        let resume = self.backend.resume(caller, id, request, mint_key()?);
        match tokio::time::timeout_at(wait.deadline, resume).await {
            Ok(resumed) => {
                resumed.map_err(|e| FacadeError::native("resume", OperationKind::Other, e))
            }
            Err(_) => Err(still(id, "restoring", wait)),
        }
    }

    /// Moves the deadline to now plus `timeout` where that is later than the deadline the sandbox holds; a
    /// timeout of 0, or one that does not reach past the deadline, changes nothing. Extending rewrites the
    /// TTL, so a later resume restarts with it.
    async fn extend(
        &self,
        caller: &Caller,
        id: SandboxId,
        record: native::Sandbox,
        timeout: u64,
    ) -> Result<native::Sandbox> {
        if timeout == 0 {
            return Ok(record);
        }
        // No deadline: the sandbox never expires, so nothing extends it.
        let Some(deadline) = record.expires_at_ms else {
            return Ok(record);
        };
        let target = self
            .backend
            .now_unix_ms()
            .saturating_add(timeout.saturating_mul(1_000));
        if target <= deadline {
            return Ok(record);
        }
        self.set_ttl(caller, id, &record, timeout).await?;
        self.touch(caller, id).await
    }

    /// `POST /sandboxes/{sandboxID}/timeout`: the TTL becomes the timeout and the deadline moves to now plus
    /// it, sooner or later. A paused sandbox answers `404`.
    pub(crate) async fn set_timeout(
        &self,
        caller: &Caller,
        raw: &str,
        body: SandboxTimeout,
    ) -> Result<()> {
        let id = self.sandbox_id(caller, raw)?;
        if body.timeout == 0 {
            return invalid("timeout: 0 is refused");
        }
        let mut is_overtaken = false;
        loop {
            let record = self.read(caller, id).await?;
            match Shown::of_record(&record).read() {
                Some(SandboxState::Running) => {}
                Some(SandboxState::Paused) => {
                    return SandboxPausedSnafu { id: id.to_string() }.fail();
                }
                None => return SandboxNotFoundSnafu { id: id.to_string() }.fail(),
            }
            let moved = match self.set_ttl(caller, id, &record, body.timeout).await {
                Ok(()) => self.touch(caller, id).await.map(|_| ()),
                Err(error) => Err(error),
            };
            match moved {
                // It paused or ended since it was read: the next read says which.
                Err(error) if error.is_conflict() && !is_overtaken => is_overtaken = true,
                other => return other,
            }
        }
    }

    /// `GET /sandboxes/{sandboxID}/metrics`: one sample of the SDK daemon's figures, taken at the call.
    pub(crate) async fn metrics(&self, caller: &Caller, raw: &str) -> Result<Vec<SandboxMetric>> {
        let id = self.sandbox_id(caller, raw)?;
        let usage = self
            .backend
            .usage(caller, id)
            .await
            .map_err(|e| FacadeError::native("metrics", OperationKind::Other, e))?;
        let Some(envd) = usage.envd else {
            return NoDaemonFiguresSnafu { id: id.to_string() }.fail();
        };
        let secs = usage.sampled_at_ms / 1_000;
        Ok(vec![SandboxMetric::new(
            rfc3339_seconds(secs),
            secs,
            u64::from(envd.cpu_count),
            f64::from(envd.cpu_used_pct),
            envd.mem_used,
            envd.mem_total,
            envd.mem_cache.unwrap_or(0),
            envd.disk_used.unwrap_or(0),
            envd.disk_total.unwrap_or(0),
        )])
    }

    /// Patches the lifecycle's TTL to `timeout` where it differs. The patch carries the rest of the
    /// lifecycle in force unchanged.
    async fn set_ttl(
        &self,
        caller: &Caller,
        id: SandboxId,
        record: &native::Sandbox,
        timeout: u64,
    ) -> Result<()> {
        if timeout > TTL_SECS_MAX {
            return invalid("timeout: at most 604,800 seconds");
        }
        let current = &record.effective_lifecycle;
        if current.ttl_secs == Some(timeout) {
            return Ok(());
        }
        let mut lifecycle = LifecycleRequest::new();
        lifecycle.ttl_secs = Some(timeout);
        lifecycle.on_expiry = current.on_expiry;
        lifecycle.expiry_pause_kind = current.expiry_pause_kind;
        lifecycle.auto_resume = current.auto_resume;
        lifecycle.idle_timeout_secs = current.idle_timeout_secs;
        let mut patch = PatchSandboxRequest::new();
        patch.lifecycle = Some(lifecycle);
        self.backend
            .patch(caller, id, patch, mint_key()?)
            .await
            .map_err(|e| FacadeError::native("timeout", OperationKind::Other, e))?;
        Ok(())
    }

    async fn touch(&self, caller: &Caller, id: SandboxId) -> Result<native::Sandbox> {
        self.backend
            .touch(caller, id, mint_key()?)
            .await
            .map_err(|e| FacadeError::native("timeout", OperationKind::Other, e))
    }

    async fn read(&self, caller: &Caller, id: SandboxId) -> Result<native::Sandbox> {
        self.backend
            .get(caller, id)
            .await
            .map_err(|e| FacadeError::native("read", OperationKind::Other, e))
    }

    async fn ticket(&self, caller: &Caller, id: SandboxId) -> Result<String> {
        self.issue(caller, id)
            .await
            .map_err(|e| FacadeError::native("ticket issue", OperationKind::Other, e))
    }

    /// A data-plane ticket for the SDK daemon's port, which lives 24 h.
    async fn issue(
        &self,
        caller: &Caller,
        id: SandboxId,
    ) -> std::result::Result<String, NativeError> {
        let mut request = IngressTicketRequest::new(ENVD_PORT);
        request.ttl_secs = Some(ENVD_TICKET_TTL_SECS);
        let ticket = self.backend.issue_ticket(caller, id, request).await?;
        Ok(ticket.ticket)
    }

    /// The SDK daemon of the tools the sandbox runs, from the tools catalog.
    fn daemon(&self, record: &native::Sandbox) -> ImageDaemon {
        match record.tools_image.as_deref() {
            Some(image) => self.backend.image_daemon(image),
            None => ImageDaemon::Unknown,
        }
    }

    /// The release of the SDK daemon that the sandbox runs. The SDK cannot use a sandbox that runs none; one the
    /// catalog does not know yet answers `503`.
    fn release(&self, record: &native::Sandbox) -> Result<String> {
        let id = record.sandbox_id.clone();
        match self.daemon(record) {
            ImageDaemon::Release(release) => Ok(release),
            ImageDaemon::Absent => RunsNoEnvdSnafu { id }.fail(),
            ImageDaemon::Unknown => UnknownReleaseSnafu { id }.fail(),
        }
    }

    /// The release a read shows: a sandbox is read whatever it runs.
    fn shown_release(&self, record: &native::Sandbox) -> String {
        match self.daemon(record) {
            ImageDaemon::Release(release) => release,
            ImageDaemon::Absent | ImageDaemon::Unknown => NO_RELEASE.to_owned(),
        }
    }
}

/// A sandbox that runs and that its caller was not told of: dropped so, because the client left or because the
/// kill of it was cut short, it is ended.
struct Unanswered<B: FacadeBackend> {
    facade: Arc<Facade<B>>,
    caller: Caller,
    id: Option<SandboxId>,
}

impl<B: FacadeBackend> Unanswered<B> {
    fn new(facade: &Arc<Facade<B>>, caller: &Caller, id: SandboxId) -> Self {
        Unanswered {
            facade: Arc::clone(facade),
            caller: *caller,
            id: Some(id),
        }
    }

    /// The caller has its answer, or the sandbox its end.
    fn told(mut self) {
        self.id = None;
    }
}

impl<B: FacadeBackend> Drop for Unanswered<B> {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else { return };
        let Ok(runtime) = Handle::try_current() else {
            return;
        };
        let (facade, caller) = (Arc::clone(&self.facade), self.caller);
        facade.backend.ends_unanswered();
        runtime.spawn(async move {
            match facade.kill_sandbox(&caller, id).await {
                Ok(()) => {
                    tracing::info!(sandbox = %id, "ended a sandbox whose client left before its answer");
                }
                Err(error) => {
                    tracing::warn!(sandbox = %id, ?error, "cannot end a sandbox whose client left before its answer");
                }
            }
        });
    }
}

/// The ID a native create answered.
fn created_id(text: &str) -> Result<SandboxId> {
    SandboxId::parse(text).map_err(|e| {
        DeriveSnafu {
            what: "created sandbox's ID",
        }
        .into_error(BoxError::new(e))
    })
}

/// The native resume of the sandbox `id` as a connect asks for it. A sandbox that was paused with its memory
/// resumes as it was; one that is resuming already does so as its first caller asked.
fn resume_request(
    id: SandboxId,
    record: &native::Sandbox,
    asked: AskedResume,
) -> Result<ResumeRequest> {
    let mut request = ResumeRequest::new();
    if record.state != NativeState::Paused {
        return Ok(request);
    }
    let has = Size {
        vcpus: record.vcpus,
        mem_mib: record.mem_mib,
    };
    let differs = asked.size.differs_from(has);
    if record.pause_kind == Some(PauseKind::FilesystemOnly) {
        if differs.is_some() {
            request.vcpus = asked.size.vcpus;
            request.mem_mib = asked.size.mem_mib;
        }
        return Ok(request);
    }
    if asked.memory == Some(false) {
        return ResumesAsItWasSnafu {
            field: "memory",
            id,
            why: "which a resume does not drop",
        }
        .fail();
    }
    if let Some(field) = differs {
        return ResumesAsItWasSnafu {
            field,
            id,
            why: format!(
                "and resumes with its {} vCPUs and {} MiB",
                has.vcpus, has.mem_mib
            ),
        }
        .fail();
    }
    Ok(request)
}

/// The `templateID` of a sandbox: the version its record names, as the SDK spells one. It asks nobody,
/// so a sandbox that runs is read while the store is away.
fn template_id(template: &str) -> String {
    match template.rsplit_once('@') {
        Some((name, version)) => format!("{name}:{version}"),
        None => template.to_owned(),
    }
}

/// The `endAt` of a sandbox: the running deadline, the last change time when paused, [`NEVER`] for none.
fn end_at(record: &native::Sandbox, state: SandboxState) -> String {
    match state {
        SandboxState::Paused => rfc3339_millis(record.updated_at_ms),
        SandboxState::Running => record
            .expires_at_ms
            .map_or_else(|| NEVER.to_owned(), rfc3339_millis),
    }
}

/// The error of a call that waited out `wait` while sandbox `id` was still `what`.
fn still(id: SandboxId, what: &'static str, wait: &Wait) -> FacadeError {
    StillTransitioningSnafu {
        id: id.to_string(),
        what,
        waited_secs: wait.waited_secs(),
    }
    .build()
}

/// The name of a transition a call waits out.
fn transition(state: NativeState) -> &'static str {
    match state {
        NativeState::Archiving => "archiving",
        NativeState::Creating => "creating",
        _ => "pausing",
    }
}

/// A fresh idempotency key, `e2b-{uuidv7}`, for one native mutation: the SDK sends none.
pub fn mint_key() -> Result<IdempotencyKey> {
    IdempotencyKey::parse(&format!("e2b-{}", Uuid::now_v7())).map_err(|e| {
        DeriveSnafu {
            what: "idempotency key",
        }
        .into_error(BoxError::new(e))
    })
}

/// An ID as an answer may echo it: at most 64 bytes of it.
fn echoed(raw: &str) -> String {
    if raw.len() <= ECHOED_ID_MAX_BYTES {
        return raw.to_owned();
    }
    let mut end = ECHOED_ID_MAX_BYTES;
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &raw[..end])
}

/// The polls of one wait: a backoff that doubles from the first pause up to the longest, until the deadline.
struct Wait {
    started: Instant,
    deadline: Instant,
    backoff: Duration,
    max: Duration,
}

impl Wait {
    fn new(config: &FacadeConfig) -> Self {
        let started = Instant::now();
        Wait {
            started,
            deadline: started + config.wait.deadline,
            backoff: config.wait.first,
            max: config.wait.max,
        }
    }

    /// Sleeps before the next poll; `false` once the deadline has passed, without sleeping.
    async fn pause(&mut self) -> bool {
        let now = Instant::now();
        if now >= self.deadline {
            return false;
        }
        tokio::time::sleep(self.backoff.min(self.deadline - now)).await;
        self.backoff = (self.backoff * 2).min(self.max);
        true
    }

    fn waited_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
}

#[cfg(test)]
#[path = "ops.test.rs"]
mod tests;
