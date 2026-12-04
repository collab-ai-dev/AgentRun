//! Each served call as native operations: the facade's logic, apart from HTTP.

use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models::{
    self as native, ExpiryAction, IngressTicketRequest, LifecycleRequest, OperationState,
    PatchSandboxRequest, PauseKind, PauseRequest, ResumeRequest, SandboxState as NativeState,
};
use agentrun_domain::{IdempotencyKey, TTL_SECS_MAX, TemplatePin};
use agentrun_error::{BoxError, OperationKind, PublicCode};
use agentrun_identity::{SandboxId, Uuid};
use axum::http::HeaderMap;
use snafu::IntoError;
use tokio::time::Instant;

use crate::auth;
use crate::backend::{Caller, FacadeBackend, NativeListQuery, PauseOutcome};
use crate::config::{ENVD_PORT, ENVD_TICKET_TTL_SECS, FacadeConfig};
use crate::create::{self, CreatePlan};
use crate::egress::{self, Egress};
use crate::error::{
    ArchiveFailedSnafu, DeriveSnafu, FacadeError, NoDaemonFiguresSnafu, NoEnvdSnafu, Result,
    SandboxNotFoundSnafu, SandboxPausedSnafu, StillTransitioningSnafu, UnauthenticatedSnafu,
    UnknownReleaseSnafu, invalid,
};
use crate::list::{ListRequest, encode_next_token};
use crate::state::{self, Shown};
use crate::time::{NEVER, rfc3339_millis, rfc3339_seconds};
use crate::wire::models::{
    ConnectSandbox, ListedSandbox, NewSandbox, PauseSandbox, Sandbox, SandboxDetail,
    SandboxLifecycle, SandboxMetric, SandboxOnTimeout, SandboxState, SandboxTimeout,
};

/// The most bytes of a sandbox ID an answer echoes.
const ECHOED_ID_MAX_BYTES: usize = 64;

/// The facade over one backend.
#[derive(Debug)]
pub struct Facade<B> {
    pub(crate) backend: Arc<B>,
    pub(crate) config: FacadeConfig,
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
        Facade { backend, config }
    }

    /// Authenticates a request by its key: the key's form, a constant-time lookup in the current ring,
    /// then the backend's check of the tenant's credential epoch.
    pub(crate) fn authenticate(&self, headers: &HeaderMap) -> Result<Caller> {
        let presented = auth::presented_key(headers)?;
        let ring = self.backend.key_ring();
        let Some(entry) = ring.find(presented) else {
            return UnauthenticatedSnafu {
                reason: "the X-API-Key header names no configured key",
            }
            .fail();
        };
        self.backend
            .authorize(&entry)
            .map_err(|e| FacadeError::native("authorization", OperationKind::Other, e))
    }

    /// The sandbox a path names, which must be the caller's: an ID that does not parse and another
    /// tenant's sandbox answer `404`, so an answer never reveals that an ID exists.
    pub(crate) fn sandbox_id(&self, caller: &Caller, raw: &str) -> Result<SandboxId> {
        match SandboxId::parse(raw) {
            Ok(id) if id.tenant() == caller.tenant => Ok(id),
            _ => SandboxNotFoundSnafu { id: echoed(raw) }.fail(),
        }
    }

    /// `POST /sandboxes`.
    pub(crate) async fn create(&self, caller: &Caller, body: NewSandbox) -> Result<Sandbox> {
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
        let source = create::source(&template);
        let network = match &plan.egress {
            Egress::Default => None,
            Egress::Inline(policy) => {
                let default = self
                    .backend
                    .default_network(caller, &source)
                    .await
                    .map_err(|e| FacadeError::native("network lookup", OperationKind::Other, e))?;
                Some(egress::network_input(default, policy)?)
            }
        };
        let alias = plan.alias.clone();
        let record = self
            .backend
            .create(caller, plan.request(source, network))
            .await
            .map_err(|e| FacadeError::native("create", OperationKind::Create, e))?;
        let id = SandboxId::parse(&record.sandbox_id).map_err(|e| {
            DeriveSnafu {
                what: "created sandbox's ID",
            }
            .into_error(BoxError::new(e))
        })?;
        let token = match self.ticket(caller, id).await {
            Ok(token) => token,
            Err(error) => {
                // The SDK never learns of a sandbox it cannot reach: kill it, then answer the issue's error.
                match mint_key() {
                    Ok(key) => {
                        if let Err(kill) = self.backend.kill(caller, id, key).await {
                            tracing::warn!(sandbox = %id, error = ?kill, "cannot kill a sandbox whose ticket was not issued");
                        }
                    }
                    Err(mint) => {
                        tracing::warn!(sandbox = %id, error = ?mint, "cannot kill a sandbox whose ticket was not issued");
                    }
                }
                return Err(error);
            }
        };
        Ok(Sandbox {
            template_id: template.artifact_id,
            sandbox_id: record.sandbox_id,
            alias: Some(alias),
            client_id: String::new(),
            envd_version: template.envd_version,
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
            consistent: false,
        };
        let page = self
            .backend
            .list(caller, query)
            .await
            .map_err(|e| FacadeError::native("list", OperationKind::Other, e))?;
        // Each template of the page is resolved once.
        let mut templates: Vec<(String, String)> = Vec::new();
        let mut listed = Vec::with_capacity(page.sandboxes.len());
        for record in page.sandboxes {
            let Some(state) = Shown::of(record.state).listed() else {
                continue;
            };
            if !request.states.is_empty() && !request.states.contains(&state) {
                continue;
            }
            let envd_version = self.envd_version(&record)?;
            let template_id = match templates.iter().find(|(t, _)| *t == record.template) {
                Some((_, id)) => id.clone(),
                None => {
                    let id = self.template_id(caller, &record.template).await?;
                    templates.push((record.template.clone(), id.clone()));
                    id
                }
            };
            listed.push(ListedSandbox::new(
                template_id,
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
            ));
        }
        Ok((listed, page.next_cursor.as_deref().map(encode_next_token)))
    }

    /// `GET /sandboxes/{sandboxID}`, with a fresh ticket on every call.
    pub(crate) async fn get(&self, caller: &Caller, raw: &str) -> Result<SandboxDetail> {
        let id = self.sandbox_id(caller, raw)?;
        let record = self.read(caller, id).await?;
        let Some(state) = Shown::of(record.state).read() else {
            return SandboxNotFoundSnafu { id: echoed(raw) }.fail();
        };
        let envd_version = self.envd_version(&record)?;
        let template_id = self.template_id(caller, &record.template).await?;
        let token = self.ticket(caller, id).await?;
        let lifecycle = SandboxLifecycle::new(
            record.effective_lifecycle.auto_resume.unwrap_or(true),
            match record.effective_lifecycle.on_expiry {
                Some(ExpiryAction::Pause) => SandboxOnTimeout::Pause,
                Some(ExpiryAction::Kill) | None => SandboxOnTimeout::Kill,
            },
        );
        Ok(SandboxDetail::new(
            template_id,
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
        ))
    }

    /// `DELETE /sandboxes/{sandboxID}`: a second kill finds the sandbox ended and answers `404`.
    pub(crate) async fn kill(&self, caller: &Caller, raw: &str) -> Result<()> {
        let id = self.sandbox_id(caller, raw)?;
        self.backend
            .kill(caller, id, mint_key()?)
            .await
            .map_err(|e| FacadeError::native("kill", OperationKind::Other, e))?;
        Ok(())
    }

    /// `POST /sandboxes/{sandboxID}/pause`. `memory: false` takes a filesystem-only pause. An archived pause
    /// is waited for.
    pub(crate) async fn pause(
        &self,
        caller: &Caller,
        raw: &str,
        body: Option<PauseSandbox>,
    ) -> Result<()> {
        let id = self.sandbox_id(caller, raw)?;
        let mut request = PauseRequest::new();
        if body.and_then(|b| b.memory) == Some(false) {
            request.kind = Some(PauseKind::FilesystemOnly);
        }
        let outcome = self
            .backend
            .pause(caller, id, request, mint_key()?)
            .await
            .map_err(|e| FacadeError::native("pause", OperationKind::Other, e))?;
        match outcome {
            PauseOutcome::Paused(_) => Ok(()),
            PauseOutcome::Accepted(operation) => self.await_archive(caller, id, *operation).await,
        }
    }

    /// Polls an archived pause's operation until it ends or the wait runs out.
    async fn await_archive(
        &self,
        caller: &Caller,
        id: SandboxId,
        mut operation: native::Operation,
    ) -> Result<()> {
        let mut wait = Wait::new(&self.config);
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
                return StillTransitioningSnafu {
                    id: id.to_string(),
                    what: "archiving",
                    waited_secs: wait.waited_secs(),
                }
                .fail();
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
    /// timeout reaches past it, and answers a fresh ticket.
    pub(crate) async fn connect(
        &self,
        caller: &Caller,
        raw: &str,
        body: ConnectSandbox,
    ) -> Result<(Connected, Sandbox)> {
        let id = self.sandbox_id(caller, raw)?;
        let mut wait = Wait::new(&self.config);
        let mut record = self.read(caller, id).await?;
        let (connected, record) = loop {
            match record.state {
                NativeState::Running
                | NativeState::Snapshotting
                | NativeState::Forking
                | NativeState::RollingBack => break (Connected::Running, record),
                NativeState::Paused | NativeState::Restoring | NativeState::Resuming => {
                    let resumed = self
                        .backend
                        .resume(caller, id, ResumeRequest::new(), mint_key()?)
                        .await
                        .map_err(|e| FacadeError::native("resume", OperationKind::Other, e))?;
                    break (Connected::Resumed, resumed);
                }
                NativeState::Pausing | NativeState::Archiving | NativeState::Creating => {
                    if !wait.pause().await {
                        return StillTransitioningSnafu {
                            id: id.to_string(),
                            what: transition(record.state),
                            waited_secs: wait.waited_secs(),
                        }
                        .fail();
                    }
                    record = self.read(caller, id).await?;
                }
                NativeState::Killing | NativeState::Quarantined => {
                    return SandboxNotFoundSnafu { id: id.to_string() }.fail();
                }
            }
        };
        let record = self.extend(caller, id, record, body.timeout).await?;
        let envd_version = self.envd_version(&record)?;
        let template_id = self.template_id(caller, &record.template).await?;
        let token = self.ticket(caller, id).await?;
        Ok((
            connected,
            Sandbox {
                template_id,
                sandbox_id: record.sandbox_id,
                alias: None,
                client_id: String::new(),
                envd_version,
                envd_access_token: token,
                domain: self.config.sdk_domain.as_str().to_owned(),
            },
        ))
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
        let record = self.read(caller, id).await?;
        match Shown::of(record.state).read() {
            Some(SandboxState::Running) => {}
            Some(SandboxState::Paused) => return SandboxPausedSnafu { id: id.to_string() }.fail(),
            None => return SandboxNotFoundSnafu { id: id.to_string() }.fail(),
        }
        self.set_ttl(caller, id, &record, body.timeout).await?;
        self.touch(caller, id).await?;
        Ok(())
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

    /// A data-plane ticket for the SDK daemon's port, which lives 24 h.
    async fn ticket(&self, caller: &Caller, id: SandboxId) -> Result<String> {
        let mut request = IngressTicketRequest::new(ENVD_PORT);
        request.ttl_secs = Some(ENVD_TICKET_TTL_SECS);
        self.backend
            .issue_ticket(caller, id, request)
            .await
            .map(|ticket| ticket.ticket)
            .map_err(|e| FacadeError::native("ticket issue", OperationKind::Other, e))
    }

    /// The SDK daemon release of the tools the sandbox runs, from the tools catalog. A release the catalog
    /// does not know yet answers `503`.
    fn envd_version(&self, record: &native::Sandbox) -> Result<String> {
        record
            .tools_image
            .as_deref()
            .and_then(|image| self.backend.envd_release(image))
            .ok_or_else(|| {
                UnknownReleaseSnafu {
                    id: record.sandbox_id.clone(),
                }
                .build()
            })
    }

    /// The `templateID` of a sandbox: its template version's artifact ID. A reference that names no exact
    /// version, or a version the catalog no longer holds, answers as the record spells it.
    async fn template_id(&self, caller: &Caller, template: &str) -> Result<String> {
        let pin = match TemplatePin::parse(template) {
            Ok(pin @ TemplatePin::Version(_)) => pin,
            _ => return Ok(template.to_owned()),
        };
        match self.backend.resolve_template(caller, &pin).await {
            Ok(resolved) => Ok(resolved.artifact_id),
            Err(error)
                if matches!(
                    error.answer(OperationKind::Other).code,
                    PublicCode::NotFound | PublicCode::Gone
                ) =>
            {
                Ok(template.to_owned())
            }
            Err(error) => Err(FacadeError::native(
                "template lookup",
                OperationKind::Other,
                error,
            )),
        }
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

/// The name of a transition a connect waits out.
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
