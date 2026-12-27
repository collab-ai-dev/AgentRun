//! The in-process interface the API server implements for the facade: authorization, the rate check, the
//! catalogs the facade reads, and the native sandbox operations, each run through the server's service layer
//! with no network hop. The facade holds no state, no limiter and no credential store of its own.

use std::future::Future;

use agentrun_api::models::{
    CreateSandboxRequest, CreateSource, IngressTicket, IngressTicketRequest, NetworkInput,
    Operation, PatchSandboxRequest, PauseRequest, ResumeRequest, Sandbox, SandboxList,
    SandboxState, SandboxUsage,
};
use agentrun_domain::{IdempotencyKey, MountSlots, PageLimit, TemplatePin};
use agentrun_identity::{SandboxId, TemplateVersion, TenantId};

use crate::auth::E2bKey;
use crate::error::NativeError;

/// An authenticated caller: the tenant a key authorizes, under the credential epoch it was checked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Caller {
    /// The tenant.
    pub tenant: TenantId,
    /// The tenant's credential epoch the key was checked against.
    pub credential_epoch: u64,
}

/// The native rate group of a call, which the backend checks against the tenant's budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RateGroup {
    /// A create.
    Create,
    /// A list.
    List,
    /// A read: a sandbox's record or its metrics.
    Read,
    /// A kill.
    Delete,
    /// A pause, against the budget of the one sandbox.
    Pause(SandboxId),
    /// A connect, which issues a ticket.
    Ticket,
    /// Every other mutation: a timeout.
    Mutate,
}

/// The backend's verdict on a rate check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateDecision {
    /// Whether the call may run.
    pub verdict: RateVerdict,
    /// The `RateLimit-*` headers of the answer; `None` where the limiter only counts (shadow mode) or the
    /// group is unlimited.
    pub headers: Option<RateHeaders>,
}

impl RateDecision {
    /// A call admitted with no `RateLimit-*` headers.
    pub const UNLIMITED: RateDecision = RateDecision {
        verdict: RateVerdict::Admitted,
        headers: None,
    };
}

/// Whether a call may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateVerdict {
    /// The call runs.
    Admitted,
    /// The budget is spent: the call answers `429` with `Retry-After`.
    Limited {
        /// Whole seconds until a retry may pass, at least 1.
        retry_after_secs: u64,
    },
}

/// The values of the `RateLimit-*` headers of a rate-checked answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateHeaders {
    /// `RateLimit-Limit`: the burst this replica allows.
    pub limit: u64,
    /// `RateLimit-Remaining`: the requests left in the burst.
    pub remaining: u64,
    /// `RateLimit-Reset`: whole seconds until the budget is full again.
    pub reset_secs: u64,
}

/// What a create that names a template version alone starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    /// A ready startup checkpoint of the version, which a live node restores under the network of such a
    /// create.
    Restorable,
    /// The version's disk: it has no ready startup checkpoint.
    Unprepared,
    /// The version's disk: its ready checkpoints were built under another guest network.
    OtherNetwork,
    /// The version's disk: no live node the tenant may use restores its ready checkpoints.
    NoNode,
    /// The version's disk: the create names another size than its ready checkpoints have, and a restore
    /// starts at the size of its checkpoint.
    OtherSize,
}

/// The size of a guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Its vCPUs.
    pub vcpus: u32,
    /// Its memory, in MiB.
    pub mem_mib: u64,
}

/// The SDK daemon of a tools image, as far as the replica's catalog tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageDaemon {
    /// The image holds this release of it.
    Release(String),
    /// The image holds none.
    Absent,
    /// The catalog does not know the image: it may be in the next read.
    Unknown,
}

/// A template version as a create resolves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedTemplate {
    /// The exact version, `owner/name@N`.
    pub version: TemplateVersion,
    /// The version's artifact ID, which E2B answers as `templateID`.
    pub artifact_id: String,
    /// Whether the version's start runs the SDK daemon (`start.envd`).
    pub envd: bool,
    /// The SDK daemon release the version pins; `None` where its pin names none.
    pub envd_version: Option<String>,
    /// What a create of it starts from: a restore, which never falls back to a boot, or a boot.
    pub startup: Startup,
    /// The size that start gives; `None` where nothing states it.
    pub size: Option<Size>,
    /// Whether the version boots as well: one whose checkpoint carries its source's memory does not.
    pub boots: bool,
    /// The mounts the version leaves for a create to bind.
    pub mount_slots: MountSlots,
}

/// A native list query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeListQuery {
    /// The native states to list; never empty.
    pub states: Vec<SandboxState>,
    /// Label filters, each `key` equal to `value`; every one must match.
    pub labels: Vec<(String, String)>,
    /// The page size.
    pub limit: PageLimit,
    /// The native cursor of the page, or `None` for the first.
    pub cursor: Option<String>,
}

/// What a native pause answered.
#[derive(Clone, Debug, PartialEq)]
pub enum PauseOutcome {
    /// A local pause (or a pause of a sandbox its node holds paused): the record.
    Paused(Box<Sandbox>),
    /// An archived pause: the operation the node commits.
    Accepted(Box<Operation>),
}

/// The API server's side of the facade.
///
/// Each native operation is the one a native route runs, with the caller's authorization, and fails with the
/// native route's answer ([`NativeError`]). A mutation carries the idempotency key the facade minted for it.
pub trait FacadeBackend: Send + Sync + 'static {
    /// A place among the calls that are open, given back when dropped.
    type Place: Send;

    /// Authorizes the tenant `key` belongs to, of the keys configured now: none where nobody has it, and
    /// `forbidden` for a stale credential epoch or a revoked tenant. The time a lookup takes says nothing of
    /// a configured key.
    fn authorize(&self, key: &E2bKey) -> Result<Option<Caller>, NativeError>;

    /// Checks one call against the tenant's budget of its group, in the replica's own limiter.
    fn check_rate(&self, caller: &Caller, group: RateGroup) -> RateDecision;

    /// Takes a place for a call whose rate was admitted; refuses where the tenant, or the replica, has as
    /// many calls open as it may.
    fn enter(&self, caller: &Caller, group: RateGroup) -> Result<Self::Place, NativeError>;

    /// The current time, in Unix milliseconds.
    fn now_unix_ms(&self) -> u64;

    /// The SDK daemon of a tools image, from the replica's in-memory tools catalog.
    fn image_daemon(&self, tools_image: &str) -> ImageDaemon;

    /// Resolves a template reference the caller may read: its latest version, or the version it names.
    fn resolve_template(
        &self,
        caller: &Caller,
        template: &TemplatePin,
    ) -> impl Future<Output = Result<ResolvedTemplate, NativeError>> + Send;

    /// The network a create of `source` takes when it names none: that of the tenant's warm profile of the
    /// same source, else the deployment's default. `source` spells the template as the SDK sent it: a
    /// profile is written for a name, and the start pins the version the name resolved to.
    fn default_network(
        &self,
        caller: &Caller,
        source: &CreateSource,
    ) -> Result<NetworkInput, NativeError>;

    /// Counts a request refused for `field`, which the qualified SDK release does not send, and names a
    /// field seen for the first time in the log. The name is the client's own text.
    fn refuses_field(&self, field: &str);

    /// Counts a create by what it starts from.
    fn starts_from(&self, startup: Startup);

    /// Counts a connect that waits for a sandbox to leave `state`.
    fn waits_for(&self, state: SandboxState);

    /// Counts a sandbox whose client left before it was told of it, and which is ended.
    fn ends_unanswered(&self);

    /// Creates a sandbox and answers its record once the guest is ready.
    fn create(
        &self,
        caller: &Caller,
        request: CreateSandboxRequest,
    ) -> impl Future<Output = Result<Sandbox, NativeError>> + Send;

    /// Reads a sandbox's record.
    fn get(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
    ) -> impl Future<Output = Result<Sandbox, NativeError>> + Send;

    /// Lists sandboxes.
    fn list(
        &self,
        caller: &Caller,
        query: NativeListQuery,
    ) -> impl Future<Output = Result<SandboxList, NativeError>> + Send;

    /// Kills a running sandbox or deletes a paused one, and answers the final record.
    fn kill(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Sandbox, NativeError>> + Send;

    /// Pauses a sandbox.
    fn pause(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: PauseRequest,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<PauseOutcome, NativeError>> + Send;

    /// Reads the latest snapshot of an operation a pause answered.
    fn operation(
        &self,
        caller: &Caller,
        operation: &Operation,
    ) -> impl Future<Output = Result<Operation, NativeError>> + Send;

    /// Resumes a paused sandbox, or joins a restore of it in flight; a running sandbox answers its record.
    fn resume(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: ResumeRequest,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Sandbox, NativeError>> + Send;

    /// Changes a sandbox's labels or lifecycle.
    fn patch(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: PatchSandboxRequest,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Sandbox, NativeError>> + Send;

    /// Sets a running sandbox's deadline to now plus its TTL.
    fn touch(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Sandbox, NativeError>> + Send;

    /// Reads a running sandbox's counters, the SDK daemon's figures included where it reports them.
    fn usage(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
    ) -> impl Future<Output = Result<SandboxUsage, NativeError>> + Send;

    /// Issues a data-plane ticket for one port of a sandbox.
    fn issue_ticket(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: IngressTicketRequest,
    ) -> impl Future<Output = Result<IngressTicket, NativeError>> + Send;
}
