//! An in-memory backend for the facade: sandboxes, templates and the tools catalog in maps, the native
//! operations' semantics as the native routes answer them, scripted failures, and a log of every native call.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_api::models::{
    CreateSandboxRequest, CreateSource, EgressMode, ExpiryAction, IngressTicket,
    IngressTicketRequest, LifecyclePolicy, NetworkInput, NetworkInspectionProfile,
    NetworkPolicySelection, Operation, OperationState, PatchSandboxRequest, PauseKind,
    PauseRequest, ResumeRequest, Sandbox, SandboxEnvdUsage, SandboxList, SandboxState,
    SandboxUsage,
};
use agentrun_cp_e2b::{
    Caller, E2bKey, FacadeBackend, FacadeConfig, ImageDaemon, NativeError, NativeListQuery,
    PathPrefix, PauseOutcome, RateDecision, RateGroup, RateHeaders, RateVerdict, ResolvedTemplate,
    SdkDomain, Size, Startup, router,
};
use agentrun_domain::{IdempotencyKey, TemplatePin};
use agentrun_error::PublicCode;
use agentrun_identity::{NodeTag, SandboxId, TemplateVersion, TenantId};
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tower::ServiceExt;

pub const SDK_DOMAIN: &str = "sdk.cell.example";
pub const TOOLS_IMAGE: &str =
    "sha256:1111111111111111111111111111111111111111111111111111111111111111";
/// A tools image without the SDK daemon.
pub const PLAIN_IMAGE: &str =
    "sha256:2222222222222222222222222222222222222222222222222222222222222222";
pub const ENVD_RELEASE: &str = "0.8.0";
pub const BASE_ARTIFACT: &str = "art1-tenant01-0123456789ab7123a123456789abcdef0";
pub const CARRIED_ARTIFACT: &str = "art1-tenant01-0123456789ab7123a123456789abcdef5";
/// The size that every version's start gives.
pub const SIZE: Size = Size {
    vcpus: 2,
    mem_mib: 2_048,
};
pub const SNAP_ARTIFACT: &str = "art1-tenant01-0123456789ab7123a123456789abcdef1";
pub const PLAIN_ARTIFACT: &str = "art1-tenant01-0123456789ab7123a123456789abcdef2";
pub const SLOTTED_ARTIFACT: &str = "art1-tenant01-0123456789ab7123a123456789abcdef3";
pub const UNNAMED_ARTIFACT: &str = "art1-tenant01-0123456789ab7123a123456789abcdef4";
/// The start of the in-memory clock, in Unix milliseconds.
pub const START_MS: u64 = 1_780_000_000_000;

pub fn key(digit: char) -> String {
    format!("e2b_{}", digit.to_string().repeat(64))
}

/// The key of tenant `tenant01`.
pub fn alice() -> String {
    key('a')
}

/// The key `tenant01` moves to: it works beside the one in use.
pub fn alice_next() -> String {
    key('5')
}

/// The key of tenant `tenant02`.
pub fn bob() -> String {
    key('b')
}

/// The key of a revoked tenant.
pub fn revoked() -> String {
    key('c')
}

/// A key loaded at an epoch the tenant has since rotated.
pub fn stale() -> String {
    key('d')
}

pub fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

/// One native call, as the backend saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub op: &'static str,
    pub sandbox: Option<String>,
    pub key: Option<String>,
}

#[derive(Debug, Default)]
struct State {
    sandboxes: BTreeMap<String, Sandbox>,
    ended: Vec<String>,
    templates: Vec<(String, ResolvedTemplate)>,
    releases: HashMap<String, String>,
    default_network: Option<NetworkInput>,
    network_sources: Vec<CreateSource>,
    starts: Vec<Startup>,
    waits: Vec<SandboxState>,
    unanswered: usize,
    refused_fields: Vec<String>,
    epochs: HashMap<TenantId, u64>,
    revoked: Vec<TenantId>,
    rate: Option<RateDecision>,
    is_crowded: bool,
    rate_checks: Vec<RateGroup>,
    failures: HashMap<&'static str, VecDeque<NativeError>>,
    /// The states that sandboxes come to just before a call of an operation; none is its end.
    overtaken: HashMap<&'static str, VecDeque<Option<SandboxState>>>,
    calls: Vec<Call>,
    creates: Vec<CreateSandboxRequest>,
    pauses: Vec<PauseRequest>,
    patches: Vec<PatchSandboxRequest>,
    tickets: Vec<IngressTicketRequest>,
    lists: Vec<NativeListQuery>,
    archive: Option<VecDeque<Operation>>,
    transitions: HashMap<String, VecDeque<SandboxState>>,
    envd: Option<SandboxEnvdUsage>,
    /// How long a call of an operation takes.
    takes: HashMap<&'static str, std::time::Duration>,
    resumes: Vec<ResumeRequest>,
    next_id: u128,
    next_ticket: u64,
}

/// The in-memory backend.
#[derive(Debug)]
pub struct Memory {
    /// Each key's tenant, under the credential epoch it was configured at.
    keys: HashMap<String, (TenantId, u64)>,
    now_ms: AtomicU64,
    state: Mutex<State>,
}

impl Default for Memory {
    fn default() -> Self {
        Memory::new()
    }
}

impl Memory {
    pub fn new() -> Self {
        let keys = [
            (alice(), "tenant01"),
            (alice_next(), "tenant01"),
            (bob(), "tenant02"),
            (revoked(), "tenant03"),
            (stale(), "tenant04"),
        ]
        .into_iter()
        .map(|(key, t)| (key, (tenant(t), 1)))
        .collect();
        let mut state = State::default();
        for (t, epoch) in [
            ("tenant01", 1),
            ("tenant02", 1),
            ("tenant03", 1),
            ("tenant04", 2),
        ] {
            state.epochs.insert(tenant(t), epoch);
        }
        state.revoked.push(tenant("tenant03"));
        state
            .releases
            .insert(TOOLS_IMAGE.to_owned(), ENVD_RELEASE.to_owned());
        let work = json!([{"name": "work", "provider": "s3", "access": "exclusive",
            "guest_path": "/mnt/work"}]);
        for (name, artifact, envd, startup, slots) in [
            ("base", BASE_ARTIFACT, true, Startup::NoNode, json!([])),
            ("snap", SNAP_ARTIFACT, true, Startup::Restorable, json!([])),
            (
                "carried",
                CARRIED_ARTIFACT,
                true,
                Startup::Restorable,
                json!([]),
            ),
            (
                "plain",
                PLAIN_ARTIFACT,
                false,
                Startup::Unprepared,
                json!([]),
            ),
            ("slotted", SLOTTED_ARTIFACT, true, Startup::Unprepared, work),
            // Its pin names no release of the daemon that its start runs.
            (
                "unnamed",
                UNNAMED_ARTIFACT,
                true,
                Startup::Unprepared,
                json!([]),
            ),
        ] {
            let resolved = ResolvedTemplate {
                version: TemplateVersion::parse(&format!("tenant01/{name}@2")).unwrap(),
                artifact_id: artifact.to_owned(),
                envd,
                envd_version: (envd && name != "unnamed").then(|| ENVD_RELEASE.to_owned()),
                startup,
                size: Some(SIZE),
                boots: name != "carried",
                mount_slots: serde_json::from_value(slots).unwrap(),
            };
            state
                .templates
                .push((format!("tenant01/{name}"), resolved.clone()));
            state
                .templates
                .push((format!("tenant01/{name}@2"), resolved));
        }
        state.envd = Some(SandboxEnvdUsage {
            cpu_count: 2,
            cpu_used_pct: 12.5,
            mem_total: 2_147_483_648,
            mem_used: 536_870_912,
            mem_cache: Some(1_048_576),
            disk_used: None,
            disk_total: Some(4_294_967_296),
        });
        state.rate = Some(RateDecision {
            verdict: RateVerdict::Admitted,
            headers: Some(RateHeaders {
                limit: 10,
                remaining: 9,
                reset_secs: 1,
            }),
        });
        state.next_id = 1;
        Memory {
            keys,
            now_ms: AtomicU64::new(START_MS),
            state: Mutex::new(state),
        }
    }

    pub fn now(&self) -> u64 {
        self.now_ms.load(Ordering::SeqCst)
    }

    /// Makes each later call of `op` take `wait`: of a create, a resume or a ticket's issue.
    pub fn takes(&self, op: &'static str, wait: std::time::Duration) {
        self.state.lock().takes.insert(op, wait);
    }

    fn time_of(&self, op: &'static str) -> std::time::Duration {
        self.state.lock().takes.get(op).copied().unwrap_or_default()
    }

    pub fn advance_ms(&self, ms: u64) {
        self.now_ms.fetch_add(ms, Ordering::SeqCst);
    }

    /// Acts on every running sandbox whose deadline the clock has passed, as its node would: one whose
    /// policy pauses on expiry is paused (filesystem only where the policy says so), any other ends.
    #[allow(dead_code)] // the SDK suite's clock; the facade tests move no deadline past
    pub fn expire_due(&self) {
        let now = self.now();
        let mut s = self.state.lock();
        let due: Vec<String> = s
            .sandboxes
            .iter()
            .filter(|(_, r)| r.state == SandboxState::Running)
            .filter(|(_, r)| r.expires_at_ms.is_some_and(|at| at <= now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            let Some(record) = s.sandboxes.get_mut(&id) else {
                continue;
            };
            if record.effective_lifecycle.on_expiry == Some(ExpiryAction::Pause) {
                let kind = record
                    .effective_lifecycle
                    .expiry_pause_kind
                    .unwrap_or(PauseKind::Memory);
                set_state(record, SandboxState::Paused, now);
                record.pause_kind = Some(kind);
            } else {
                s.sandboxes.remove(&id);
                s.ended.push(id);
            }
        }
    }

    /// Makes the next call of `op` find its sandbox in `state`, which it came to since it was read.
    pub fn overtake(&self, op: &'static str, state: Option<SandboxState>) {
        self.state
            .lock()
            .overtaken
            .entry(op)
            .or_default()
            .push_back(state);
    }

    /// Makes the next call of `op` fail with `error`.
    pub fn fail(&self, op: &'static str, error: NativeError) {
        self.state
            .lock()
            .failures
            .entry(op)
            .or_default()
            .push_back(error);
    }

    pub fn set_rate(&self, decision: RateDecision) {
        self.state.lock().rate = Some(decision);
    }

    /// The tenant has as many calls open as it may.
    pub fn crowd(&self) {
        self.state.lock().is_crowded = true;
    }

    pub fn set_default_network(&self, network: NetworkInput) {
        self.state.lock().default_network = Some(network);
    }

    /// The fields requests were refused for, which the qualified SDK release does not send.
    pub fn refused_fields(&self) -> Vec<String> {
        self.state.lock().refused_fields.clone()
    }

    /// The transitions that connects were counted as waiting out, in order.
    pub fn waits(&self) -> Vec<SandboxState> {
        self.state.lock().waits.clone()
    }

    /// The sandboxes counted as ended because their clients left.
    pub fn unanswered(&self) -> usize {
        self.state.lock().unanswered
    }

    /// What each create was counted as starting from, in order.
    pub fn starts(&self) -> Vec<Startup> {
        self.state.lock().starts.clone()
    }

    /// The sources whose network was asked, in order.
    pub fn network_sources(&self) -> Vec<CreateSource> {
        self.state.lock().network_sources.clone()
    }

    pub fn set_envd(&self, envd: Option<SandboxEnvdUsage>) {
        self.state.lock().envd = envd;
    }

    pub fn forget_release(&self) {
        self.state.lock().releases.clear();
    }

    /// Makes each pause archive, and the operation's successive polls answer `polls`.
    pub fn archive_with(&self, polls: Vec<Operation>) {
        self.state.lock().archive = Some(polls.into());
    }

    /// Makes the successive reads of `id` find these states, before its own.
    pub fn transitions(&self, id: &str, states: Vec<SandboxState>) {
        self.state
            .lock()
            .transitions
            .insert(id.to_owned(), states.into());
    }

    /// Inserts a sandbox of `tenant01` in `state`, and answers its ID.
    pub fn insert(&self, state: SandboxState) -> String {
        self.insert_for("tenant01", state)
    }

    pub fn insert_for(&self, owner: &str, state: SandboxState) -> String {
        let now = self.now();
        let mut s = self.state.lock();
        let id = mint(&mut s, owner);
        let mut record = record(&id, owner, "tenant01/base@2", now, 300);
        set_state(&mut record, state, now);
        s.sandboxes.insert(id.clone(), record);
        id
    }

    pub fn update(&self, id: &str, change: impl FnOnce(&mut Sandbox)) {
        let mut s = self.state.lock();
        if let Some(record) = s.sandboxes.get_mut(id) {
            change(record);
        }
    }

    pub fn sandbox(&self, id: &str) -> Option<Sandbox> {
        self.state.lock().sandboxes.get(id).cloned()
    }

    pub fn is_ended(&self, id: &str) -> bool {
        self.state.lock().ended.iter().any(|e| e == id)
    }

    pub fn calls(&self) -> Vec<Call> {
        self.state.lock().calls.clone()
    }

    pub fn ops(&self) -> Vec<&'static str> {
        self.state.lock().calls.iter().map(|c| c.op).collect()
    }

    pub fn creates(&self) -> Vec<CreateSandboxRequest> {
        self.state.lock().creates.clone()
    }

    pub fn pauses(&self) -> Vec<PauseRequest> {
        self.state.lock().pauses.clone()
    }

    pub fn resumes(&self) -> Vec<ResumeRequest> {
        self.state.lock().resumes.clone()
    }

    pub fn patches(&self) -> Vec<PatchSandboxRequest> {
        self.state.lock().patches.clone()
    }

    pub fn tickets(&self) -> Vec<IngressTicketRequest> {
        self.state.lock().tickets.clone()
    }

    pub fn lists(&self) -> Vec<NativeListQuery> {
        self.state.lock().lists.clone()
    }

    pub fn rate_checks(&self) -> Vec<RateGroup> {
        self.state.lock().rate_checks.clone()
    }

    fn begin(
        &self,
        op: &'static str,
        sandbox: Option<SandboxId>,
        key: Option<&IdempotencyKey>,
    ) -> Result<parking_lot::MutexGuard<'_, State>, NativeError> {
        let mut s = self.state.lock();
        s.calls.push(Call {
            op,
            sandbox: sandbox.map(|id| id.to_string()),
            key: key.map(|k| k.as_str().to_owned()),
        });
        if let (Some(id), Some(state)) = (
            sandbox,
            s.overtaken.get_mut(op).and_then(VecDeque::pop_front),
        ) {
            let id = id.to_string();
            match state {
                Some(state) => {
                    let now = self.now();
                    set_state(s.sandboxes.get_mut(&id).unwrap(), state, now);
                }
                None => {
                    s.sandboxes.remove(&id);
                    s.ended.push(id);
                }
            }
        }
        if let Some(error) = s.failures.get_mut(op).and_then(VecDeque::pop_front) {
            return Err(error);
        }
        Ok(s)
    }
}

fn mint(s: &mut State, owner: &str) -> String {
    let n = s.next_id;
    s.next_id += 1;
    SandboxId::new(tenant(owner), n, NodeTag::parse("node0001").unwrap()).to_string()
}

fn record(id: &str, owner: &str, template: &str, now: u64, ttl: u64) -> Sandbox {
    Sandbox {
        sandbox_id: id.to_owned(),
        tenant_id: owner.to_owned(),
        template: template.to_owned(),
        tools_image: Some(TOOLS_IMAGE.to_owned()),
        state: SandboxState::Running,
        vcpus: 2,
        mem_mib: 2_048,
        disk_mib: 4_096,
        labels: HashMap::from([("app".to_owned(), "web".to_owned())]),
        effective_lifecycle: LifecyclePolicy {
            ttl_secs: Some(ttl),
            on_expiry: Some(ExpiryAction::Kill),
            auto_resume: None,
            expiry_pause_kind: None,
            idle_timeout_secs: None,
        },
        created_at_ms: now,
        updated_at_ms: now,
        expires_at_ms: Some(now + ttl * 1_000),
        ..Sandbox::default()
    }
}

fn set_state(record: &mut Sandbox, state: SandboxState, now: u64) {
    record.state = state;
    record.updated_at_ms = now;
    match state {
        SandboxState::Pausing | SandboxState::Paused | SandboxState::Archiving => {
            record.expires_at_ms = None;
            record.pause_kind = Some(PauseKind::Memory);
        }
        _ => {
            let ttl = record.effective_lifecycle.ttl_secs.unwrap_or(300);
            record.expires_at_ms = Some(now + ttl * 1_000);
            record.pause_kind = None;
        }
    }
}

fn refuse(code: PublicCode, message: &str) -> NativeError {
    NativeError::code(code, message)
}

/// The record of `id`, as a native read finds it: another tenant's and an unknown sandbox are `not_found`,
/// an ended one `gone`.
fn find<'a>(
    s: &'a mut State,
    caller: &Caller,
    id: SandboxId,
) -> Result<&'a mut Sandbox, NativeError> {
    let text = id.to_string();
    if id.tenant() != caller.tenant {
        return Err(refuse(PublicCode::NotFound, "no such sandbox"));
    }
    if s.ended.contains(&text) {
        return Err(refuse(PublicCode::Gone, "the sandbox ended"));
    }
    s.sandboxes
        .get_mut(&text)
        .ok_or_else(|| refuse(PublicCode::NotFound, "no such sandbox"))
}

impl FacadeBackend for Memory {
    type Place = ();

    fn authorize(&self, key: &E2bKey) -> Result<Option<Caller>, NativeError> {
        let key = std::str::from_utf8(key.as_bytes()).unwrap();
        let Some((tenant, credential_epoch)) = self.keys.get(key).copied() else {
            return Ok(None);
        };
        let s = self.state.lock();
        if s.revoked.contains(&tenant) {
            return Err(refuse(PublicCode::Forbidden, "the tenant is revoked"));
        }
        if s.epochs.get(&tenant) != Some(&credential_epoch) {
            return Err(refuse(
                PublicCode::Forbidden,
                "the credential epoch rotated",
            ));
        }
        Ok(Some(Caller {
            tenant,
            credential_epoch,
        }))
    }

    fn check_rate(&self, _caller: &Caller, group: RateGroup) -> RateDecision {
        let mut s = self.state.lock();
        s.rate_checks.push(group);
        s.rate.unwrap_or(RateDecision::UNLIMITED)
    }

    fn enter(&self, _caller: &Caller, _group: RateGroup) -> Result<(), NativeError> {
        if self.state.lock().is_crowded {
            return Err(refuse(PublicCode::RateLimited, "too many requests open")
                .with_retry_after(std::time::Duration::from_secs(1)));
        }
        Ok(())
    }

    fn now_unix_ms(&self) -> u64 {
        self.now()
    }

    fn image_daemon(&self, tools_image: &str) -> ImageDaemon {
        if tools_image == PLAIN_IMAGE {
            return ImageDaemon::Absent;
        }
        match self.state.lock().releases.get(tools_image) {
            Some(release) => ImageDaemon::Release(release.clone()),
            None => ImageDaemon::Unknown,
        }
    }

    async fn resolve_template(
        &self,
        caller: &Caller,
        template: &TemplatePin,
    ) -> Result<ResolvedTemplate, NativeError> {
        let s = self.begin("resolve_template", None, None)?;
        let text = template.to_string();
        let readable =
            template.owner() == Some(caller.tenant) || template.owner() == Some(tenant("tenant01"));
        s.templates
            .iter()
            .find(|(name, _)| *name == text)
            .filter(|_| readable)
            .map(|(_, resolved)| resolved.clone())
            .ok_or_else(|| refuse(PublicCode::NotFound, &format!("no template {text}")))
    }

    fn refuses_field(&self, field: &str) {
        self.state.lock().refused_fields.push(field.to_owned());
    }

    fn starts_from(&self, startup: Startup) {
        self.state.lock().starts.push(startup);
    }

    fn waits_for(&self, state: SandboxState) {
        self.state.lock().waits.push(state);
    }

    fn ends_unanswered(&self) {
        self.state.lock().unanswered += 1;
    }

    fn default_network(
        &self,
        _caller: &Caller,
        source: &CreateSource,
    ) -> Result<NetworkInput, NativeError> {
        let mut s = self.begin("default_network", None, None)?;
        s.network_sources.push(source.clone());
        Ok(s.default_network.clone().unwrap_or_else(|| {
            NetworkInput::new(
                EgressMode::Native,
                1,
                NetworkInspectionProfile::HttpTlsSni,
                NetworkPolicySelection::new(Vec::new()),
            )
        }))
    }

    async fn create(
        &self,
        caller: &Caller,
        request: CreateSandboxRequest,
    ) -> Result<Sandbox, NativeError> {
        let now = self.now();
        self.begin("create", None, None)?
            .creates
            .push(request.clone());
        tokio::time::sleep(self.time_of("create")).await;
        let mut s = self.state.lock();
        let owner = caller.tenant.to_string();
        let id = mint(&mut s, &owner);
        let template = match &request.source {
            CreateSource::BootSource(boot) => boot.template.clone(),
            CreateSource::RestoreSource(restore) => restore.template.clone(),
        };
        let lifecycle = request.lifecycle.clone().unwrap_or_default();
        let mut sandbox = record(
            &id,
            &owner,
            &template,
            now,
            lifecycle.ttl_secs.unwrap_or(300),
        );
        sandbox.effective_lifecycle.on_expiry = lifecycle.on_expiry;
        sandbox.effective_lifecycle.auto_resume = lifecycle.auto_resume;
        sandbox.effective_lifecycle.expiry_pause_kind = lifecycle.expiry_pause_kind;
        sandbox.labels = request.labels.clone().unwrap_or_default();
        s.sandboxes.insert(id, sandbox.clone());
        Ok(sandbox)
    }

    async fn get(&self, caller: &Caller, sandbox: SandboxId) -> Result<Sandbox, NativeError> {
        let now = self.now();
        let mut s = self.begin("get", Some(sandbox), None)?;
        let next = s
            .transitions
            .get_mut(&sandbox.to_string())
            .and_then(VecDeque::pop_front);
        let record = find(&mut s, caller, sandbox)?;
        if let Some(state) = next {
            set_state(record, state, now);
        }
        Ok(record.clone())
    }

    async fn list(
        &self,
        caller: &Caller,
        query: NativeListQuery,
    ) -> Result<SandboxList, NativeError> {
        let mut s = self.begin("list", None, None)?;
        s.lists.push(query.clone());
        let matching: Vec<Sandbox> = s
            .sandboxes
            .values()
            .filter(|r| r.tenant_id == caller.tenant.to_string())
            .filter(|r| query.states.contains(&r.state))
            .filter(|r| query.labels.iter().all(|(k, v)| r.labels.get(k) == Some(v)))
            .cloned()
            .collect();
        let start: usize = match &query.cursor {
            Some(cursor) => cursor
                .strip_prefix("after:")
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| {
                    refuse(
                        PublicCode::InvalidRequest,
                        "a cursor this server did not issue",
                    )
                })?,
            None => 0,
        };
        let limit = query.limit.get() as usize;
        let page: Vec<Sandbox> = matching.iter().skip(start).take(limit).cloned().collect();
        let next = (start + limit < matching.len()).then(|| format!("after:{}", start + limit));
        Ok(SandboxList::new(page, next, 0, false))
    }

    async fn kill(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        key: IdempotencyKey,
    ) -> Result<Sandbox, NativeError> {
        let mut s = self.begin("kill", Some(sandbox), Some(&key))?;
        let mut record = find(&mut s, caller, sandbox)?.clone();
        let text = sandbox.to_string();
        s.sandboxes.remove(&text);
        s.ended.push(text);
        record.state = SandboxState::Killing;
        Ok(record)
    }

    async fn pause(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: PauseRequest,
        key: IdempotencyKey,
    ) -> Result<PauseOutcome, NativeError> {
        let now = self.now();
        self.begin("pause", Some(sandbox), Some(&key))?
            .pauses
            .push(request.clone());
        tokio::time::sleep(self.time_of("pause")).await;
        let mut s = self.state.lock();
        let (state, archived) = {
            let record = find(&mut s, caller, sandbox)?;
            (record.state, record.archived)
        };
        match state {
            SandboxState::Paused if archived => Err(refuse(
                PublicCode::ExplicitResumeRequired,
                "the sandbox is archived",
            )),
            SandboxState::Paused => Ok(PauseOutcome::Paused(Box::new(
                find(&mut s, caller, sandbox)?.clone(),
            ))),
            SandboxState::Running => {
                if let Some(polls) = s.archive.as_mut() {
                    let first = polls.pop_front().unwrap_or_default();
                    set_state(find(&mut s, caller, sandbox)?, SandboxState::Archiving, now);
                    return Ok(PauseOutcome::Accepted(Box::new(first)));
                }
                let record = find(&mut s, caller, sandbox)?;
                set_state(record, SandboxState::Paused, now);
                record.pause_kind = Some(request.kind.unwrap_or(PauseKind::Memory));
                Ok(PauseOutcome::Paused(Box::new(record.clone())))
            }
            _ => Err(refuse(
                PublicCode::LifecycleConflict,
                "the state does not accept a pause",
            )),
        }
    }

    async fn operation(
        &self,
        _caller: &Caller,
        operation: &Operation,
    ) -> Result<Operation, NativeError> {
        let mut s = self.begin("operation", None, None)?;
        let next = s
            .archive
            .as_mut()
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(|| operation.clone());
        Ok(next)
    }

    async fn resume(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: ResumeRequest,
        key: IdempotencyKey,
    ) -> Result<Sandbox, NativeError> {
        let now = self.now();
        self.begin("resume", Some(sandbox), Some(&key))?
            .resumes
            .push(request);
        tokio::time::sleep(self.time_of("resume")).await;
        let mut s = self.state.lock();
        let record = find(&mut s, caller, sandbox)?;
        match record.state {
            SandboxState::Paused
            | SandboxState::Restoring
            | SandboxState::Resuming
            | SandboxState::Running => {
                if record.state != SandboxState::Running {
                    record.archived = false;
                    set_state(record, SandboxState::Running, now);
                }
                Ok(record.clone())
            }
            _ => Err(refuse(
                PublicCode::LifecycleConflict,
                "the state does not accept a resume",
            )),
        }
    }

    async fn patch(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: PatchSandboxRequest,
        key: IdempotencyKey,
    ) -> Result<Sandbox, NativeError> {
        let mut s = self.begin("patch", Some(sandbox), Some(&key))?;
        s.patches.push(request.clone());
        let record = find(&mut s, caller, sandbox)?;
        if let Some(lifecycle) = request.lifecycle {
            record.effective_lifecycle = LifecyclePolicy {
                ttl_secs: lifecycle.ttl_secs,
                on_expiry: lifecycle.on_expiry,
                auto_resume: lifecycle.auto_resume,
                expiry_pause_kind: lifecycle.expiry_pause_kind,
                idle_timeout_secs: lifecycle.idle_timeout_secs,
            };
        }
        Ok(record.clone())
    }

    async fn touch(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        key: IdempotencyKey,
    ) -> Result<Sandbox, NativeError> {
        let now = self.now();
        let mut s = self.begin("touch", Some(sandbox), Some(&key))?;
        let record = find(&mut s, caller, sandbox)?;
        if record.state != SandboxState::Running {
            return Err(refuse(
                PublicCode::LifecycleConflict,
                "a touch needs a running sandbox",
            ));
        }
        let ttl = record.effective_lifecycle.ttl_secs.unwrap_or(300);
        record.expires_at_ms = Some(now + ttl * 1_000);
        Ok(record.clone())
    }

    async fn usage(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
    ) -> Result<SandboxUsage, NativeError> {
        let now = self.now();
        let mut s = self.begin("usage", Some(sandbox), None)?;
        let envd = s.envd.clone();
        let record = find(&mut s, caller, sandbox)?;
        if record.state != SandboxState::Running {
            return Err(refuse(
                PublicCode::ExplicitResumeRequired,
                "the sandbox is paused",
            ));
        }
        Ok(SandboxUsage {
            sandbox_id: record.sandbox_id.clone(),
            sampled_at_ms: now + 750,
            envd,
            ..SandboxUsage::default()
        })
    }

    async fn issue_ticket(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: IngressTicketRequest,
    ) -> Result<IngressTicket, NativeError> {
        drop(self.begin("issue_ticket", Some(sandbox), None)?);
        tokio::time::sleep(self.time_of("issue_ticket")).await;
        let mut s = self.state.lock();
        if sandbox.tenant() != caller.tenant {
            return Err(refuse(PublicCode::NotFound, "no such sandbox"));
        }
        s.tickets.push(request.clone());
        s.next_ticket += 1;
        Ok(IngressTicket::new(
            format!("ticket-{}", s.next_ticket),
            self.now() + request.ttl_secs.unwrap_or(300) * 1_000,
            format!("https://{}-{sandbox}.{SDK_DOMAIN}", request.port),
        ))
    }
}

/// One answer of the facade.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// The E2B error body: its `code` must be the status.
    pub fn error_message(&self) -> &str {
        assert_eq!(self.body["code"], self.status, "{:?}", self.body);
        assert_eq!(
            self.header("content-type"),
            Some("application/json"),
            "{self:?}"
        );
        self.body["message"].as_str().unwrap()
    }
}

/// The facade over an in-memory backend.
pub struct Harness {
    pub backend: Arc<Memory>,
    app: Router,
}

impl Harness {
    pub fn new() -> Self {
        Self::mounted(None)
    }

    /// The facade nested under `prefix` on an outer router, as an API server mounts it.
    pub fn mounted(prefix: Option<&str>) -> Self {
        let backend = Arc::new(Memory::new());
        let config = FacadeConfig::new(SdkDomain::parse(SDK_DOMAIN).unwrap());
        let facade = router(Arc::clone(&backend), config);
        let app = match prefix {
            Some(prefix) => Router::new().nest(PathPrefix::parse(prefix).unwrap().as_str(), facade),
            None => facade,
        };
        Harness { backend, app }
    }

    /// The router, to serve it on a listener.
    #[allow(dead_code)] // the SDK suite serves it; the facade tests call it in process
    pub fn app(&self) -> Router {
        self.app.clone()
    }

    pub async fn send(&self, request: Request<Body>) -> Reply {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        Reply {
            status,
            headers,
            body,
        }
    }

    /// A call by tenant `tenant01`.
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        self.call_as(Some(&alice()), method, path, body).await
    }

    pub async fn call_as(
        &self,
        key: Option<&str>,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Reply {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(key) = key {
            request = request.header("X-API-KEY", key);
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.send(request.body(body).unwrap()).await
    }

    /// A call with a raw body.
    pub async fn call_raw(&self, method: &str, path: &str, body: &str) -> Reply {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("X-API-KEY", alice())
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        self.send(request).await
    }
}

/// An operation in `state`, with an error where one is given.
pub fn operation(state: OperationState, error: Option<(&str, bool)>) -> Operation {
    let mut op = Operation {
        state,
        ..Operation::default()
    };
    op.error = error.map(|(message, retryable)| agentrun_api::models::ErrorBody {
        code: agentrun_api::models::ErrorCode::Internal,
        message: message.to_owned(),
        retryable,
        request_id: Default::default(),
        sandbox_ids: None,
        retry_after_ms: retryable.then_some(2_500),
        replicated_at_ms: None,
        reason: None,
    });
    op
}
