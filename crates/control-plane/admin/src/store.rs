//! The control store as the admin worker calls it: the routes of its role, behind a trait so each
//! job's decisions are tested against a fake ([`HttpStore`] in production).

use std::future::Future;
use std::time::Duration;

use agentrun_internal_api::models::{
    AnchorCommand, AnchorPruneAnswer, AnchorPruneRequest, AnchorStateQuery, AnchorStates,
    AnchorWrite, ArchivedAnchorCounts, ArtifactReadyRequest, ArtifactSealRequest, Evacuation,
    EvacuationPage, EvacuationProgress, HandoffRecoveryPage, InternalArtifactRecord,
    InternalOperationView, NodeContactRecord, NodeNoticeBatch, NodeNoticePage,
    NodeRegistrySnapshot, OperationEventBatch, OperationFailureRequest, OperationLease,
    OperationLeaseRequest, OperationUpdateRequest, PushedToolkits, ReapLease, ReapLeaseClaim,
    SandboxAnchor, SandboxAnchorSnapshot, StoreArtifactIndex, StoreDistributedTemplates,
    StoreTemplateRecord, StoreTemplateRegistration, StoreTemplateStartupRecord, StoreToolkit,
    StoreWarmFailureRecord, StoreWarmProfile, TenantPolicySnapshot, ToolkitFailRequest,
    ToolkitReadyRequest, ToolsReleases,
};
use http::Method;
use http::header::IF_NONE_MATCH;

use crate::error::{CallError, CallResult};
use crate::http::{Call, HttpClient, decode, encode, escape};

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

    /// The admitted-node registry.
    fn node_snapshot(&self) -> impl Future<Output = CallResult<NodeRegistrySnapshot>> + Send;

    /// Records a node's contact under the tenure's fence.
    fn record_contact(
        &self,
        contact: &NodeContactRecord,
    ) -> impl Future<Output = CallResult<()>> + Send;

    /// Open operations, oldest last write first.
    fn pending_operations(
        &self,
        limit: u32,
    ) -> impl Future<Output = CallResult<OperationEventBatch>> + Send;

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

    /// Forgets an answered notice.
    fn forget_notice(&self, notice_id: u64) -> impl Future<Output = CallResult<()>> + Send;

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

    /// Indexes a batch of an artifact's objects. No pass calls it yet, and the store grants its
    /// route to the API server alone: a pass that comes to call it needs the grant first.
    fn index_objects(
        &self,
        artifact_id: &str,
        request: &StoreArtifactIndex,
    ) -> impl Future<Output = CallResult<()>> + Send;

    /// Readies a sealed artifact.
    fn ready_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactReadyRequest,
    ) -> impl Future<Output = CallResult<InternalArtifactRecord>> + Send;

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

    /// Settles a toolkit's build as ready.
    fn toolkit_ready(
        &self,
        artifact_id: &str,
        request: &ToolkitReadyRequest,
    ) -> impl Future<Output = CallResult<StoreToolkit>> + Send;

    /// Settles a toolkit's build as failed.
    fn toolkit_fail(
        &self,
        artifact_id: &str,
        request: &ToolkitFailRequest,
    ) -> impl Future<Output = CallResult<StoreToolkit>> + Send;

    /// Every tools release.
    fn tools_releases(&self) -> impl Future<Output = CallResult<ToolsReleases>> + Send;

    /// The policy snapshot, unless `held` is its current revision.
    fn policy_snapshot(
        &self,
        held: Option<u64>,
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
    token: String,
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
    pub fn new(client: HttpClient, base: &str, token: String, timeout: Duration) -> Self {
        HttpStore {
            client,
            base: base.trim_end_matches('/').to_owned(),
            token,
            timeout,
        }
    }

    fn call(&self, what: &'static str, method: Method, path: String) -> Call<'_> {
        Call {
            what,
            method,
            url: format!("{}{}", self.base, path),
            token: &self.token,
            body: None,
            headers: Vec::new(),
            timeout: self.timeout,
        }
    }

    async fn json<T, B>(
        &self,
        what: &'static str,
        method: Method,
        path: String,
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
        path: String,
        body: Option<&B>,
    ) -> CallResult<()> {
        let mut call = self.call(what, method, path);
        if let Some(body) = body {
            call.body = Some(encode(what, body)?);
        }
        self.client.call(call).await.map(|_| ())
    }
}

fn page(after: Option<&str>, limit: u32) -> String {
    match after {
        Some(after) => format!("after={}&limit={limit}", escape(after)),
        None => format!("limit={limit}"),
    }
}

const NO_BODY: Option<&()> = None;

impl StoreApi for HttpStore {
    async fn claim_tenure(&self, name: &str, claim: &ReapLeaseClaim) -> CallResult<ReapLease> {
        let path = format!("/internal/v1/reap-leases/{}", escape(name));
        self.json("claim the tenure", Method::PUT, path, Some(claim))
            .await
    }

    async fn node_snapshot(&self) -> CallResult<NodeRegistrySnapshot> {
        let path = "/internal/v1/nodes/snapshot".to_owned();
        self.json("read the node registry", Method::GET, path, NO_BODY)
            .await
    }

    async fn record_contact(&self, contact: &NodeContactRecord) -> CallResult<()> {
        let path = "/internal/v1/nodes/contact".to_owned();
        self.empty("record a node's contact", Method::POST, path, Some(contact))
            .await
    }

    async fn pending_operations(&self, limit: u32) -> CallResult<OperationEventBatch> {
        let path = format!("/internal/v1/operations/pending?limit={limit}");
        self.json("read pending operations", Method::GET, path, NO_BODY)
            .await
    }

    async fn operation(
        &self,
        operation_id: agentrun_identity::Uuid,
    ) -> CallResult<InternalOperationView> {
        let path = format!("/internal/v1/operations/{operation_id}");
        self.json("read an operation", Method::GET, path, NO_BODY)
            .await
    }

    async fn update_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        update: &OperationUpdateRequest,
    ) -> CallResult<InternalOperationView> {
        let path = format!("/internal/v1/operations/{operation_id}");
        self.json("update an operation", Method::PATCH, path, Some(update))
            .await
    }

    async fn fail_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        failure: &OperationFailureRequest,
    ) -> CallResult<InternalOperationView> {
        let path = format!("/internal/v1/operations/{operation_id}/failure");
        self.json("fail an operation", Method::POST, path, Some(failure))
            .await
    }

    async fn lease_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        request: &OperationLeaseRequest,
    ) -> CallResult<OperationLease> {
        let path = format!("/internal/v1/operations/{operation_id}/lease");
        self.json("lease an operation", Method::POST, path, Some(request))
            .await
    }

    async fn pending_anchors(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let path = format!("/internal/v1/anchors/pending?{}", page(after, limit));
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
        let path = format!(
            "/internal/v1/anchors/replicated?node_id={}&instance_uid={instance_uid}&{}",
            escape(node_id),
            page(after, limit)
        );
        self.json("read replicated anchors", Method::GET, path, NO_BODY)
            .await
    }

    async fn anchor(&self, sandbox_id: &str) -> CallResult<SandboxAnchor> {
        let path = format!("/internal/v1/anchors/{}", escape(sandbox_id));
        self.json("read an anchor", Method::GET, path, NO_BODY)
            .await
    }

    async fn put_anchor(
        &self,
        sandbox_id: &str,
        command: &AnchorCommand,
    ) -> CallResult<AnchorWrite> {
        let path = format!("/internal/v1/anchors/{}", escape(sandbox_id));
        self.json("write an anchor", Method::PUT, path, Some(command))
            .await
    }

    async fn archived_counts(&self) -> CallResult<ArchivedAnchorCounts> {
        let path = "/internal/v1/anchors/archived-counts".to_owned();
        self.json("read archived counts", Method::GET, path, NO_BODY)
            .await
    }

    async fn anchor_states(&self, query: &AnchorStateQuery) -> CallResult<AnchorStates> {
        let path = "/internal/v1/anchors/states".to_owned();
        self.json("read anchor states", Method::POST, path, Some(query))
            .await
    }

    async fn prune(&self, request: &AnchorPruneRequest) -> CallResult<AnchorPruneAnswer> {
        let path = "/internal/v1/anchors/prune".to_owned();
        self.json("prune tombstones", Method::POST, path, Some(request))
            .await
    }

    async fn handoffs(&self, after: Option<&str>, limit: u32) -> CallResult<HandoffRecoveryPage> {
        let path = format!("/internal/v1/handoffs?{}", page(after, limit));
        self.json("read handoffs", Method::GET, path, NO_BODY).await
    }

    async fn evacuations(&self, after: Option<&str>, limit: u32) -> CallResult<EvacuationPage> {
        let path = format!("/internal/v1/node-evacuations?{}", page(after, limit));
        self.json("read evacuations", Method::GET, path, NO_BODY)
            .await
    }

    async fn evacuation_progress(
        &self,
        node_id: &str,
        progress: &EvacuationProgress,
    ) -> CallResult<Evacuation> {
        let path = format!("/internal/v1/node-evacuations/{}:progress", escape(node_id));
        self.json(
            "record an evacuation's progress",
            Method::POST,
            path,
            Some(progress),
        )
        .await
    }

    async fn notices(&self, after: u64, limit: u32) -> CallResult<NodeNoticePage> {
        let path = format!("/internal/v1/node-notices?after={after}&limit={limit}");
        self.json("read node notices", Method::GET, path, NO_BODY)
            .await
    }

    async fn owe_notices(&self, batch: &NodeNoticeBatch) -> CallResult<()> {
        let path = "/internal/v1/node-notices".to_owned();
        self.empty("owe node notices", Method::POST, path, Some(batch))
            .await
    }

    async fn forget_notice(&self, notice_id: u64) -> CallResult<()> {
        let path = format!("/internal/v1/node-notices/{notice_id}");
        self.empty("forget a node notice", Method::DELETE, path, NO_BODY)
            .await
    }

    async fn artifact(&self, artifact_id: &str) -> CallResult<InternalArtifactRecord> {
        let path = format!("/internal/v1/artifacts/{}", escape(artifact_id));
        self.json("read an artifact", Method::GET, path, NO_BODY)
            .await
    }

    async fn seal_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactSealRequest,
    ) -> CallResult<InternalArtifactRecord> {
        let path = format!("/internal/v1/artifacts/{}:seal", escape(artifact_id));
        self.json("seal an artifact", Method::POST, path, Some(request))
            .await
    }

    async fn index_objects(
        &self,
        artifact_id: &str,
        request: &StoreArtifactIndex,
    ) -> CallResult<()> {
        let path = format!("/internal/v1/artifacts/{}/objects", escape(artifact_id));
        self.empty(
            "index an artifact's objects",
            Method::POST,
            path,
            Some(request),
        )
        .await
    }

    async fn ready_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactReadyRequest,
    ) -> CallResult<InternalArtifactRecord> {
        let path = format!("/internal/v1/artifacts/{}:ready", escape(artifact_id));
        self.json("ready an artifact", Method::POST, path, Some(request))
            .await
    }

    async fn distributed_templates(&self) -> CallResult<StoreDistributedTemplates> {
        let path = "/internal/v1/templates/distributed".to_owned();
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
            "/internal/v1/templates".to_owned(),
            Some(registration),
        )
        .await
    }

    async fn record_startup(
        &self,
        record: &StoreTemplateStartupRecord,
    ) -> CallResult<StoreTemplateRecord> {
        let path = "/internal/v1/templates:startup".to_owned();
        self.json(
            "record a startup checkpoint",
            Method::POST,
            path,
            Some(record),
        )
        .await
    }

    async fn pushed_toolkits(&self) -> CallResult<PushedToolkits> {
        let path = "/internal/v1/toolkits/pushed".to_owned();
        self.json("read the pushed toolkits", Method::GET, path, NO_BODY)
            .await
    }

    async fn toolkit_ready(
        &self,
        artifact_id: &str,
        request: &ToolkitReadyRequest,
    ) -> CallResult<StoreToolkit> {
        let path = format!("/internal/v1/toolkits/{}:ready", escape(artifact_id));
        self.json("settle a toolkit ready", Method::POST, path, Some(request))
            .await
    }

    async fn toolkit_fail(
        &self,
        artifact_id: &str,
        request: &ToolkitFailRequest,
    ) -> CallResult<StoreToolkit> {
        let path = format!("/internal/v1/toolkits/{}:fail", escape(artifact_id));
        self.json("settle a toolkit failed", Method::POST, path, Some(request))
            .await
    }

    async fn tools_releases(&self) -> CallResult<ToolsReleases> {
        let path = "/internal/v1/tools-releases".to_owned();
        self.json("read the tools releases", Method::GET, path, NO_BODY)
            .await
    }

    async fn policy_snapshot(&self, held: Option<u64>) -> CallResult<PolicyRead> {
        let what = "read the policy snapshot";
        let mut call = self.call(
            what,
            Method::GET,
            "/internal/v1/tenants/policies/snapshot".to_owned(),
        );
        if let Some(revision) = held {
            call.headers
                .push((IF_NONE_MATCH, format!("\"{revision}\"")));
        }
        let raw = self.client.call(call).await?;
        let generation = raw
            .headers
            .get(TEMPLATE_GENERATION_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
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
        let path = format!(
            "/internal/v1/tenants/{}/warm-profiles/{}/failure",
            escape(tenant_id),
            escape(profile_id)
        );
        self.json(
            "record a warm profile's failure",
            Method::PUT,
            path,
            Some(record),
        )
        .await
    }
}
