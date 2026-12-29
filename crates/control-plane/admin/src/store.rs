//! The control store as the admin worker calls it: the routes of its role, behind a trait so each
//! job's decisions are tested against a fake ([`HttpStore`] in production).

use std::future::Future;
use std::time::Duration;

use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorCommand, AnchorPruneAnswer, AnchorPruneRequest, AnchorStateQuery, AnchorStates,
    AnchorWrite, ArchivedAnchorCounts, ArtifactReadyAnswer, ArtifactReadyRequest,
    ArtifactSealRequest, DiskVersionExpiryAnswer, DiskVersionExpiryRequest, Evacuation,
    EvacuationPage, EvacuationProgress, ExpiredOperationPage, HandoffRecoveryPage,
    InternalArtifactRecord, InternalOperationView, NodeContactQuery, NodeContactStates,
    NodeContacts, NodeContactsRecorded, NodeInstanceKey, NodeNotice, NodeNoticeBatch,
    NodeNoticePage, NodeWatchBatch, OperationEventBatch, OperationFailureRequest, OperationKind,
    OperationLease, OperationLeaseRequest, OperationUpdateRequest, PushedToolkits, ReapLease,
    ReapLeaseClaim, RetiredIncarnations, RetiredRunsRequest, RetiredRunsSettled, SandboxAnchor,
    SandboxAnchorSnapshot, StoreDistributedTemplates, StoreTemplateRecord,
    StoreTemplateRegistration, StoreTemplateStartupRecord, StoreToolkit, StoreWarmFailureRecord,
    StoreWarmProfile, TenantPolicySnapshot, ToolkitReadyRequest, ToolsReleases,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_secret_file::Token;
use http::Method;
use http::header::IF_NONE_MATCH;

use crate::error::{CallError, CallResult};
use crate::http::{Call, HttpClient, decode, encode};

/// The header beside a policy snapshot that carries the template generation.
pub const TEMPLATE_GENERATION_HEADER: &str = "agentrun-template-generation";

/// What a read of the policy snapshot found.
#[derive(Clone, Debug, PartialEq)]
pub enum PolicyRead {
    /// The revision held is current.
    Unchanged {
        /// The template generation.
        template_generation: u64,
    },
    /// A newer snapshot.
    Changed(Box<TenantPolicySnapshot>),
}

/// The control store's routes the admin worker calls.
pub trait StoreApi: Send + Sync + 'static {
    /// Claims or renews a tenure.
    fn claim_tenure(
        &self,
        name: &str,
        claim: &ReapLeaseClaim,
    ) -> impl Future<Output = CallResult<ReapLease>> + Send;

    /// The registry's rows written after `after`, `limit` of them and more only to finish a
    /// revision.
    fn node_changes(
        &self,
        after: &FeedMark,
        limit: u32,
    ) -> impl Future<Output = CallResult<NodeWatchBatch>> + Send;

    /// Records nodes' contacts under the tenure's fence; answers the incarnations the registry
    /// does not admit.
    fn record_contacts(
        &self,
        contacts: &NodeContacts,
    ) -> impl Future<Output = CallResult<NodeContactsRecorded>> + Send;

    /// When each of some incarnations was last heard of.
    fn last_contacts(
        &self,
        query: &NodeContactQuery,
    ) -> impl Future<Output = CallResult<NodeContactStates>> + Send;

    /// A page of the open operations of `kinds` written after the stamp `after`, oldest last
    /// write first; its `next` is where the page that follows starts.
    fn pending_operations(
        &self,
        kinds: &[OperationKind],
        after: i64,
        limit: u32,
    ) -> impl Future<Output = CallResult<OperationEventBatch>> + Send;

    /// A page of the open operations whose deadline is before `before`, earliest deadline first,
    /// after the `next` of the page before.
    fn expired_operations(
        &self,
        before: i64,
        after: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = CallResult<ExpiredOperationPage>> + Send;

    /// One operation.
    fn operation(
        &self,
        operation_id: agentrun_identity::Uuid,
    ) -> impl Future<Output = CallResult<InternalOperationView>> + Send;

    /// A milestone fenced by the operation's revision and lease.
    fn update_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        update: &OperationUpdateRequest,
    ) -> impl Future<Output = CallResult<InternalOperationView>> + Send;

    /// Ends an operation with an error.
    fn fail_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        failure: &OperationFailureRequest,
    ) -> impl Future<Output = CallResult<InternalOperationView>> + Send;

    /// Acquires or renews a pass's lease.
    fn lease_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        request: &OperationLeaseRequest,
    ) -> impl Future<Output = CallResult<OperationLease>> + Send;

    /// A page of anchors with a pending restore, after a sandbox ID.
    fn pending_anchors(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = CallResult<SandboxAnchorSnapshot>> + Send;

    /// A page of replicated anchors owned by one incarnation.
    fn replicated_anchors(
        &self,
        node_id: &str,
        instance_uid: agentrun_identity::Uuid,
        after: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = CallResult<SandboxAnchorSnapshot>> + Send;

    /// The retired incarnations that may still have an active anchor.
    fn retired_incarnations(&self) -> impl Future<Output = CallResult<RetiredIncarnations>> + Send;

    /// Ends the sandboxes of a page of the anchors at the retired incarnation `node` that nothing
    /// is left of, under the fence of `cell`'s tenure.
    fn settle_retired(
        &self,
        node: &NodeInstanceKey,
        cell: &str,
        fence: u64,
        after: Option<&str>,
    ) -> impl Future<Output = CallResult<RetiredRunsSettled>> + Send;

    /// One anchor.
    fn anchor(&self, sandbox_id: &str) -> impl Future<Output = CallResult<SandboxAnchor>> + Send;

    /// Applies an anchor command.
    fn put_anchor(
        &self,
        sandbox_id: &str,
        command: &AnchorCommand,
    ) -> impl Future<Output = CallResult<AnchorWrite>> + Send;

    /// Archived anchors per tenant.
    fn archived_counts(&self) -> impl Future<Output = CallResult<ArchivedAnchorCounts>> + Send;

    /// Which of some sandboxes are archived or ended.
    fn anchor_states(
        &self,
        query: &AnchorStateQuery,
    ) -> impl Future<Output = CallResult<AnchorStates>> + Send;

    /// Drops tombstones (and ended operations) past their retention.
    fn prune(
        &self,
        request: &AnchorPruneRequest,
    ) -> impl Future<Output = CallResult<AnchorPruneAnswer>> + Send;

    /// Ends the durable disk versions of one page that are past their end time.
    fn expire_disk_versions(
        &self,
        request: &DiskVersionExpiryRequest,
    ) -> impl Future<Output = CallResult<DiskVersionExpiryAnswer>> + Send;

    /// A page of unfinished handoff recoveries.
    fn handoffs(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = CallResult<HandoffRecoveryPage>> + Send;

    /// A page of evacuations.
    fn evacuations(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = CallResult<EvacuationPage>> + Send;

    /// Records an evacuation's progress.
    fn evacuation_progress(
        &self,
        node_id: &str,
        progress: &EvacuationProgress,
    ) -> impl Future<Output = CallResult<Evacuation>> + Send;

    /// A page of notices owed to nodes, after a notice ID.
    fn notices(
        &self,
        after: u64,
        limit: u32,
    ) -> impl Future<Output = CallResult<NodeNoticePage>> + Send;

    /// Owes notices.
    fn owe_notices(&self, batch: &NodeNoticeBatch) -> impl Future<Output = CallResult<()>> + Send;

    /// Forgets the notice a node answered.
    fn forget_notice(&self, notice: &NodeNotice) -> impl Future<Output = CallResult<()>> + Send;

    /// One artifact.
    fn artifact(
        &self,
        artifact_id: &str,
    ) -> impl Future<Output = CallResult<InternalArtifactRecord>> + Send;

    /// Seals a staged artifact.
    fn seal_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactSealRequest,
    ) -> impl Future<Output = CallResult<InternalArtifactRecord>> + Send;

    /// Readies a sealed artifact, or answers the objects whose named copy a collection took.
    fn ready_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactReadyRequest,
    ) -> impl Future<Output = CallResult<ArtifactReadyAnswer>> + Send;

    /// The distributed template set.
    fn distributed_templates(
        &self,
    ) -> impl Future<Output = CallResult<StoreDistributedTemplates>> + Send;

    /// Records a template's startup checkpoint.
    fn record_startup(
        &self,
        record: &StoreTemplateStartupRecord,
    ) -> impl Future<Output = CallResult<StoreTemplateRecord>> + Send;

    /// Registers a template's next version, or answers the version that holds the same
    /// content; a store client that registers none refuses it.
    fn register_template(
        &self,
        registration: &StoreTemplateRegistration,
    ) -> impl Future<Output = CallResult<StoreTemplateRecord>> + Send {
        let _ = registration;
        async {
            Err(CallError::refused(
                "register a template",
                501,
                agentrun_internal_api::models::InternalErrorCode::UnsupportedCombination,
                "this store client registers no template",
            ))
        }
    }

    /// The pushed toolkits.
    fn pushed_toolkits(&self) -> impl Future<Output = CallResult<PushedToolkits>> + Send;

    /// Settles a toolkit's build as ready and completes its operation, in one write.
    fn toolkit_ready(
        &self,
        artifact_id: &str,
        request: &ToolkitReadyRequest,
    ) -> impl Future<Output = CallResult<StoreToolkit>> + Send;

    /// Every tools release.
    fn tools_releases(&self) -> impl Future<Output = CallResult<ToolsReleases>> + Send;

    /// The policy snapshot, unless `held` is where its feed stands.
    fn policy_snapshot(
        &self,
        held: Option<&FeedMark>,
    ) -> impl Future<Output = CallResult<PolicyRead>> + Send;

    /// Records (or clears) a warm profile's last failure.
    fn put_warm_failure(
        &self,
        tenant_id: &str,
        profile_id: &str,
        record: &StoreWarmFailureRecord,
    ) -> impl Future<Output = CallResult<StoreWarmProfile>> + Send;
}

/// The store over its HTTP API.
#[derive(Clone)]
pub struct HttpStore {
    client: HttpClient,
    base: String,
    token: Token,
    timeout: Duration,
}

impl std::fmt::Debug for HttpStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpStore")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl HttpStore {
    /// A store at `base` (`http://host:port`), every call bounded by `timeout`.
    pub fn new(client: HttpClient, base: &str, token: Token, timeout: Duration) -> Self {
        HttpStore {
            client,
            base: base.trim_end_matches('/').to_owned(),
            token,
            timeout,
        }
    }

    fn call(&self, what: &'static str, method: Method, path: InternalPath) -> Call {
        Call {
            what,
            method,
            url: path.at(&self.base),
            token: self.token.get(),
            body: None,
            headers: Vec::new(),
            timeout: self.timeout,
        }
    }

    async fn json<T, B>(
        &self,
        what: &'static str,
        method: Method,
        path: InternalPath,
        body: Option<&B>,
    ) -> CallResult<T>
    where
        T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned,
        B: serde::Serialize,
    {
        let mut call = self.call(what, method, path);
        if let Some(body) = body {
            call.body = Some(encode(what, body)?);
        }
        let raw = self.client.call(call).await?;
        decode(what, &raw)
    }

    async fn empty<B: serde::Serialize>(
        &self,
        what: &'static str,
        method: Method,
        path: InternalPath,
        body: Option<&B>,
    ) -> CallResult<()> {
        let mut call = self.call(what, method, path);
        if let Some(body) = body {
            call.body = Some(encode(what, body)?);
        }
        self.client.call(call).await.map(|_| ())
    }
}

/// The path of one page: what follows `after`, `limit` items at most.
fn page(path: InternalPath, after: Option<&str>, limit: u32) -> InternalPath {
    path.query_opt("after", after).query("limit", limit)
}

const NO_BODY: Option<&()> = None;

impl StoreApi for HttpStore {
    async fn claim_tenure(&self, name: &str, claim: &ReapLeaseClaim) -> CallResult<ReapLease> {
        let path = InternalPath::new("/internal/v1/reap-leases").segment(name);
        self.json("claim the tenure", Method::PUT, path, Some(claim))
            .await
    }

    async fn node_changes(&self, after: &FeedMark, limit: u32) -> CallResult<NodeWatchBatch> {
        let path = InternalPath::new("/internal/v1/nodes/watch")
            .query("after", after.revision)
            .query("limit", limit)
            .query_opt("epoch", after.known_epoch());
        self.json("read the node registry", Method::GET, path, NO_BODY)
            .await
    }

    async fn record_contacts(&self, contacts: &NodeContacts) -> CallResult<NodeContactsRecorded> {
        let path = InternalPath::new("/internal/v1/nodes/contacts");
        self.json("record contacts", Method::POST, path, Some(contacts))
            .await
    }

    async fn last_contacts(&self, query: &NodeContactQuery) -> CallResult<NodeContactStates> {
        let path = InternalPath::new("/internal/v1/nodes/contacts:query");
        self.json("read the last contacts", Method::POST, path, Some(query))
            .await
    }

    async fn pending_operations(
        &self,
        kinds: &[OperationKind],
        after: i64,
        limit: u32,
    ) -> CallResult<OperationEventBatch> {
        let kinds: Vec<String> = kinds.iter().map(ToString::to_string).collect();
        let kinds = (!kinds.is_empty()).then(|| kinds.join(","));
        let path = InternalPath::new("/internal/v1/operations/pending")
            .query("after", after)
            .query("limit", limit)
            .query_opt("kind", kinds);
        self.json("read pending operations", Method::GET, path, NO_BODY)
            .await
    }

    async fn expired_operations(
        &self,
        before: i64,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<ExpiredOperationPage> {
        let path = InternalPath::new("/internal/v1/operations/expired").query("before", before);
        let path = page(path, after, limit);
        self.json("read expired operations", Method::GET, path, NO_BODY)
            .await
    }

    async fn operation(
        &self,
        operation_id: agentrun_identity::Uuid,
    ) -> CallResult<InternalOperationView> {
        let path = InternalPath::new("/internal/v1/operations").segment(operation_id);
        self.json("read an operation", Method::GET, path, NO_BODY)
            .await
    }

    async fn update_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        update: &OperationUpdateRequest,
    ) -> CallResult<InternalOperationView> {
        let path = InternalPath::new("/internal/v1/operations").segment(operation_id);
        self.json("update an operation", Method::PATCH, path, Some(update))
            .await
    }

    async fn fail_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        failure: &OperationFailureRequest,
    ) -> CallResult<InternalOperationView> {
        let path = InternalPath::new("/internal/v1/operations")
            .segment(operation_id)
            .fixed("failure");
        self.json("fail an operation", Method::POST, path, Some(failure))
            .await
    }

    async fn lease_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        request: &OperationLeaseRequest,
    ) -> CallResult<OperationLease> {
        let path = InternalPath::new("/internal/v1/operations")
            .segment(operation_id)
            .fixed("lease");
        self.json("lease an operation", Method::POST, path, Some(request))
            .await
    }

    async fn pending_anchors(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let path = page(
            InternalPath::new("/internal/v1/anchors/pending"),
            after,
            limit,
        );
        self.json("read pending anchors", Method::GET, path, NO_BODY)
            .await
    }

    async fn replicated_anchors(
        &self,
        node_id: &str,
        instance_uid: agentrun_identity::Uuid,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let path = page(
            InternalPath::new("/internal/v1/anchors/replicated")
                .query("node_id", node_id)
                .query("instance_uid", instance_uid),
            after,
            limit,
        );
        self.json("read replicated anchors", Method::GET, path, NO_BODY)
            .await
    }

    async fn retired_incarnations(&self) -> CallResult<RetiredIncarnations> {
        let path = InternalPath::new("/internal/v1/registry/retired");
        self.json("read the retired incarnations", Method::GET, path, NO_BODY)
            .await
    }

    async fn settle_retired(
        &self,
        node: &NodeInstanceKey,
        cell: &str,
        fence: u64,
        after: Option<&str>,
    ) -> CallResult<RetiredRunsSettled> {
        let path = InternalPath::new("/internal/v1/registry/nodes")
            .segment(&node.node_id)
            .segment("incarnations")
            .segment(node.instance_uid)
            .verb("settle");
        let request = RetiredRunsRequest {
            cell_id: cell.to_owned(),
            fence,
            after: after.map(str::to_owned),
        };
        let what = "settle a retired incarnation";
        self.json(what, Method::POST, path, Some(&request)).await
    }

    async fn anchor(&self, sandbox_id: &str) -> CallResult<SandboxAnchor> {
        let path = InternalPath::new("/internal/v1/anchors").segment(sandbox_id);
        self.json("read an anchor", Method::GET, path, NO_BODY)
            .await
    }

    async fn put_anchor(
        &self,
        sandbox_id: &str,
        command: &AnchorCommand,
    ) -> CallResult<AnchorWrite> {
        let path = InternalPath::new("/internal/v1/anchors").segment(sandbox_id);
        self.json("write an anchor", Method::PUT, path, Some(command))
            .await
    }

    async fn archived_counts(&self) -> CallResult<ArchivedAnchorCounts> {
        let path = InternalPath::new("/internal/v1/anchors/archived-counts");
        self.json("read archived counts", Method::GET, path, NO_BODY)
            .await
    }

    async fn anchor_states(&self, query: &AnchorStateQuery) -> CallResult<AnchorStates> {
        let path = InternalPath::new("/internal/v1/anchors/states");
        self.json("read anchor states", Method::POST, path, Some(query))
            .await
    }

    async fn prune(&self, request: &AnchorPruneRequest) -> CallResult<AnchorPruneAnswer> {
        let path = InternalPath::new("/internal/v1/anchors/prune");
        self.json("prune tombstones", Method::POST, path, Some(request))
            .await
    }

    async fn expire_disk_versions(
        &self,
        request: &DiskVersionExpiryRequest,
    ) -> CallResult<DiskVersionExpiryAnswer> {
        let path = InternalPath::new("/internal/v1/disk-versions/expirations");
        self.json("end disk versions", Method::POST, path, Some(request))
            .await
    }

    async fn handoffs(&self, after: Option<&str>, limit: u32) -> CallResult<HandoffRecoveryPage> {
        let path = page(InternalPath::new("/internal/v1/handoffs"), after, limit);
        self.json("read handoffs", Method::GET, path, NO_BODY).await
    }

    async fn evacuations(&self, after: Option<&str>, limit: u32) -> CallResult<EvacuationPage> {
        let path = page(
            InternalPath::new("/internal/v1/node-evacuations"),
            after,
            limit,
        );
        self.json("read evacuations", Method::GET, path, NO_BODY)
            .await
    }

    async fn evacuation_progress(
        &self,
        node_id: &str,
        progress: &EvacuationProgress,
    ) -> CallResult<Evacuation> {
        let path = InternalPath::new("/internal/v1/node-evacuations")
            .segment(node_id)
            .verb("progress");
        self.json(
            "record an evacuation's progress",
            Method::POST,
            path,
            Some(progress),
        )
        .await
    }

    async fn notices(&self, after: u64, limit: u32) -> CallResult<NodeNoticePage> {
        let path = InternalPath::new("/internal/v1/node-notices")
            .query("after", after)
            .query("limit", limit);
        self.json("read node notices", Method::GET, path, NO_BODY)
            .await
    }

    async fn owe_notices(&self, batch: &NodeNoticeBatch) -> CallResult<()> {
        let path = InternalPath::new("/internal/v1/node-notices");
        self.empty("owe node notices", Method::POST, path, Some(batch))
            .await
    }

    async fn forget_notice(&self, notice: &NodeNotice) -> CallResult<()> {
        let path = InternalPath::new("/internal/v1/node-notices")
            .segment(notice.notice_id)
            .query("kind", notice.notice.kind)
            .query("subject", &notice.notice.subject)
            .query("node_id", &notice.notice.node_id);
        self.empty("forget a node notice", Method::DELETE, path, NO_BODY)
            .await
    }

    async fn artifact(&self, artifact_id: &str) -> CallResult<InternalArtifactRecord> {
        let path = InternalPath::new("/internal/v1/artifacts").segment(artifact_id);
        self.json("read an artifact", Method::GET, path, NO_BODY)
            .await
    }

    async fn seal_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactSealRequest,
    ) -> CallResult<InternalArtifactRecord> {
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(artifact_id)
            .verb("seal");
        self.json("seal an artifact", Method::POST, path, Some(request))
            .await
    }

    async fn ready_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactReadyRequest,
    ) -> CallResult<ArtifactReadyAnswer> {
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(artifact_id)
            .verb("ready");
        self.json("ready an artifact", Method::POST, path, Some(request))
            .await
    }

    async fn distributed_templates(&self) -> CallResult<StoreDistributedTemplates> {
        let path = InternalPath::new("/internal/v1/templates/distributed");
        self.json("read the distributed templates", Method::GET, path, NO_BODY)
            .await
    }

    async fn register_template(
        &self,
        registration: &StoreTemplateRegistration,
    ) -> CallResult<StoreTemplateRecord> {
        self.json(
            "register a template",
            Method::POST,
            InternalPath::new("/internal/v1/templates"),
            Some(registration),
        )
        .await
    }

    async fn record_startup(
        &self,
        record: &StoreTemplateStartupRecord,
    ) -> CallResult<StoreTemplateRecord> {
        let path = InternalPath::new("/internal/v1/templates:startup");
        self.json(
            "record a startup checkpoint",
            Method::POST,
            path,
            Some(record),
        )
        .await
    }

    async fn pushed_toolkits(&self) -> CallResult<PushedToolkits> {
        let path = InternalPath::new("/internal/v1/toolkits/pushed");
        self.json("read the pushed toolkits", Method::GET, path, NO_BODY)
            .await
    }

    async fn toolkit_ready(
        &self,
        artifact_id: &str,
        request: &ToolkitReadyRequest,
    ) -> CallResult<StoreToolkit> {
        let path = InternalPath::new("/internal/v1/toolkits")
            .segment(artifact_id)
            .verb("ready");
        self.json("settle a toolkit ready", Method::POST, path, Some(request))
            .await
    }

    async fn tools_releases(&self) -> CallResult<ToolsReleases> {
        let path = InternalPath::new("/internal/v1/tools-releases");
        self.json("read the tools releases", Method::GET, path, NO_BODY)
            .await
    }

    async fn policy_snapshot(&self, held: Option<&FeedMark>) -> CallResult<PolicyRead> {
        let what = "read the policy snapshot";
        let mut call = self.call(
            what,
            Method::GET,
            InternalPath::new("/internal/v1/tenants/policies/snapshot"),
        );
        if let Some(mark) = held {
            call.headers.push((IF_NONE_MATCH, mark.etag()));
        }
        let raw = self.client.call(call).await?;
        let generation = raw
            .headers
            .get(TEMPLATE_GENERATION_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(FeedMark::parse)
            .map_or(0, |mark| mark.revision);
        if raw.status == 304 {
            return Ok(PolicyRead::Unchanged {
                template_generation: generation,
            });
        }
        let snapshot: TenantPolicySnapshot = decode(what, &raw)?;
        Ok(PolicyRead::Changed(Box::new(snapshot)))
    }

    async fn put_warm_failure(
        &self,
        tenant_id: &str,
        profile_id: &str,
        record: &StoreWarmFailureRecord,
    ) -> CallResult<StoreWarmProfile> {
        let path = InternalPath::new("/internal/v1/tenants")
            .segment(tenant_id)
            .fixed("warm-profiles")
            .segment(profile_id)
            .fixed("failure");
        self.json(
            "record a warm profile's failure",
            Method::PUT,
            path,
            Some(record),
        )
        .await
    }
}
