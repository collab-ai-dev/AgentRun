//! The node control verbs the admin worker sends, behind a trait so each job's decisions are
//! tested against a fake ([`HttpNodes`] in production). Every verb names the node it goes to; a
//! verb that may land on a restarted node carries its incarnation in its body.

use std::future::Future;
use std::time::Duration;

use agentrun_internal_api::models::{
    NodeArtifactReleaseRequest, NodeArtifactReleaseResult, NodeCancelCreateAnswer,
    NodeCancelCreateRequest, NodeForkSourceRequest, NodeMaterializeRequest, NodeMaterializeResult,
    NodeOperationAccepted, NodeOperationDisposition, NodePublicationRequest, NodePublicationStatus,
    NodeRecord, NodeRestoreAttempt, NodeRestoreFence, NodeRestoreFenceAnswer, NodeRestoreStatus,
    NodeTemplatePrepareRequest, NodeTemplatePublishRequest, NodeToolkitBuild,
    NodeToolkitBuildRequest, TemplateTargetAck, TemplateTargetPush,
};
use agentrun_internal_api::path::{InternalPath, InternalUrl};
use agentrun_secret_file::NodeTokens;
use bytes::Bytes;
use http::Method;

use crate::error::{CallError, CallResult};
use crate::http::{Call, HttpClient, decode, encode};

/// Where a verb goes: one node incarnation's control address.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeTarget {
    /// The node.
    pub node_id: String,
    /// Its incarnation.
    pub instance_uid: agentrun_identity::Uuid,
    /// `host:port` of its control listener.
    pub control_address: String,
}

impl NodeTarget {
    /// The target of a registry row.
    pub fn of(record: &NodeRecord) -> Self {
        NodeTarget {
            node_id: record.instance.node_id.clone(),
            instance_uid: record.instance.instance_uid,
            control_address: record.control_address.clone(),
        }
    }
}

/// A push of the template targets as it is sent: it goes to each node of the cell and is encoded
/// once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedPush {
    /// The JSON document.
    pub body: Bytes,
}

impl EncodedPush {
    /// Encodes `push`.
    pub fn of(push: &TemplateTargetPush) -> CallResult<Self> {
        let body = encode("push template targets", push)?;
        Ok(EncodedPush { body })
    }
}

/// The node control verbs the admin worker sends.
pub trait NodeApi: Send + Sync + 'static {
    /// Whether this process holds a token for the node: one that joined after the file was written
    /// has none, and nothing here reaches it.
    fn holds_token(&self, _node_id: &str) -> bool {
        true
    }

    /// Pushes the template targets.
    fn push_targets(
        &self,
        node: &NodeTarget,
        push: &EncodedPush,
    ) -> impl Future<Output = CallResult<TemplateTargetAck>> + Send;

    /// Reads where a restore attempt stands; writes nothing.
    fn restore_status(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        attempt: &NodeRestoreAttempt,
    ) -> impl Future<Output = CallResult<NodeRestoreStatus>> + Send;

    /// Settles a restore attempt, refusing it where it has not begun.
    fn fence_restore(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        fence: &NodeRestoreFence,
    ) -> impl Future<Output = CallResult<NodeRestoreFenceAnswer>> + Send;

    /// Drops the node's copy of an artifact nothing will consume there again.
    fn release_artifact(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
        request: &NodeArtifactReleaseRequest,
    ) -> impl Future<Output = CallResult<NodeArtifactReleaseResult>> + Send;

    /// Ends an unborn create attempt (a fork child).
    fn cancel_create(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeCancelCreateRequest,
    ) -> impl Future<Output = CallResult<NodeCancelCreateAnswer>> + Send;

    /// Captures a fork's parent.
    fn fork_source(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeForkSourceRequest,
    ) -> impl Future<Output = CallResult<NodeOperationAccepted>> + Send;

    /// Builds a template's startup checkpoint.
    fn prepare_startup(
        &self,
        node: &NodeTarget,
        request: &NodeTemplatePrepareRequest,
    ) -> impl Future<Output = CallResult<NodeOperationAccepted>> + Send;

    /// Reads whether an operation's side effect happened.
    fn disposition(
        &self,
        node: &NodeTarget,
        operation_id: agentrun_identity::Uuid,
    ) -> impl Future<Output = CallResult<NodeOperationDisposition>> + Send;

    /// Publishes a running sandbox as a template version's images, with its startup
    /// checkpoint; a node that publishes none refuses it.
    fn publish_template(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeTemplatePublishRequest,
    ) -> impl Future<Output = CallResult<NodeOperationAccepted>> + Send {
        let _ = (node, sandbox_id, request);
        async {
            Err(CallError::refused(
                "publish a template",
                501,
                agentrun_internal_api::models::InternalErrorCode::UnsupportedCombination,
                "this node client publishes no template",
            ))
        }
    }

    /// Starts a fork child; waits on its VM start.
    fn materialize(
        &self,
        node: &NodeTarget,
        request: &NodeMaterializeRequest,
    ) -> impl Future<Output = CallResult<NodeMaterializeResult>> + Send;

    /// Starts or joins the publication of an artifact the node holds.
    fn start_publication(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
        request: &NodePublicationRequest,
    ) -> impl Future<Output = CallResult<NodePublicationStatus>> + Send;

    /// Reads a publication's status.
    fn publication(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
    ) -> impl Future<Output = CallResult<NodePublicationStatus>> + Send;

    /// Reads a toolkit build's result.
    fn toolkit_build(
        &self,
        node: &NodeTarget,
        operation_id: agentrun_identity::Uuid,
    ) -> impl Future<Output = CallResult<NodeToolkitBuild>> + Send;

    /// Sends a toolkit build, with its source's key; the node answers the build its operation
    /// started, or starts it.
    fn send_toolkit_build(
        &self,
        node: &NodeTarget,
        request: &NodeToolkitBuildRequest,
    ) -> impl Future<Output = CallResult<NodeToolkitBuild>> + Send;
}

/// The node control verbs over HTTP: `https` with the process's identity, `http` without. Each
/// call presents the control token of the node it goes to.
#[derive(Clone)]
pub struct HttpNodes {
    client: HttpClient,
    tokens: NodeTokens,
    call_timeout: Duration,
    start_timeout: Duration,
}

impl std::fmt::Debug for HttpNodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpNodes")
            .field("tls", &self.client.speaks_tls())
            .finish_non_exhaustive()
    }
}

impl HttpNodes {
    /// Verbs bounded by `call_timeout`; a materialize, which waits on a VM start, by
    /// `start_timeout`. A node's verb presents its token of `tokens`.
    pub fn new(
        client: HttpClient,
        tokens: NodeTokens,
        call_timeout: Duration,
        start_timeout: Duration,
    ) -> Self {
        HttpNodes {
            client,
            tokens,
            call_timeout,
            start_timeout,
        }
    }

    /// The URL of `path` on the node: an address the node registered with its scheme as it is,
    /// `host:port` under this process's own scheme.
    fn url(&self, node: &NodeTarget, path: &InternalPath) -> InternalUrl {
        if node.control_address.contains("://") {
            return path.at(&node.control_address);
        }
        let scheme = if self.client.speaks_tls() {
            "https"
        } else {
            "http"
        };
        path.at(&format!("{scheme}://{}", node.control_address))
    }

    async fn json<T, B>(
        &self,
        what: &'static str,
        method: Method,
        node: &NodeTarget,
        url: InternalUrl,
        body: Option<&B>,
        timeout: Duration,
    ) -> CallResult<T>
    where
        T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned,
        B: serde::Serialize,
    {
        let body = match body {
            Some(b) => Some(encode(what, b)?),
            None => None,
        };
        self.send(what, method, node, url, body, timeout).await
    }

    async fn send<T>(
        &self,
        what: &'static str,
        method: Method,
        node: &NodeTarget,
        url: InternalUrl,
        body: Option<Bytes>,
        timeout: Duration,
    ) -> CallResult<T>
    where
        T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned,
    {
        // Nothing is sent without the node's own token.
        let token = self.tokens.of(&node.node_id).ok_or_else(|| {
            CallError::transport(
                what,
                format!("no control token is held for node {}", node.node_id),
            )
        })?;
        self.client.expect(&url, &node.node_id);
        let raw = self
            .client
            .call(Call {
                what,
                method,
                url,
                token,
                body,
                headers: Vec::new(),
                timeout,
            })
            .await?;
        decode(what, &raw)
    }
}

const NO_BODY: Option<&()> = None;

impl NodeApi for HttpNodes {
    fn holds_token(&self, node_id: &str) -> bool {
        self.tokens.of(node_id).is_some()
    }

    async fn push_targets(
        &self,
        node: &NodeTarget,
        push: &EncodedPush,
    ) -> CallResult<TemplateTargetAck> {
        let url = self.url(node, &InternalPath::new("/internal/v1/template-targets"));
        self.send(
            "push template targets",
            Method::PUT,
            node,
            url,
            Some(push.body.clone()),
            self.call_timeout,
        )
        .await
    }

    async fn restore_status(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        attempt: &NodeRestoreAttempt,
    ) -> CallResult<NodeRestoreStatus> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox_id)
            .verb("restore-status");
        let url = self.url(node, &path);
        self.json(
            "read a restore's status",
            Method::POST,
            node,
            url,
            Some(attempt),
            self.call_timeout,
        )
        .await
    }

    async fn fence_restore(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        fence: &NodeRestoreFence,
    ) -> CallResult<NodeRestoreFenceAnswer> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox_id)
            .verb("fence-restore");
        let url = self.url(node, &path);
        self.json(
            "fence a restore",
            Method::POST,
            node,
            url,
            Some(fence),
            self.call_timeout,
        )
        .await
    }

    async fn release_artifact(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
        request: &NodeArtifactReleaseRequest,
    ) -> CallResult<NodeArtifactReleaseResult> {
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(artifact_id)
            .verb("release");
        let url = self.url(node, &path);
        self.json(
            "release an artifact",
            Method::POST,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }

    async fn cancel_create(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeCancelCreateRequest,
    ) -> CallResult<NodeCancelCreateAnswer> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox_id)
            .verb("cancel-create");
        let url = self.url(node, &path);
        self.json(
            "cancel a create",
            Method::POST,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }

    async fn fork_source(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeForkSourceRequest,
    ) -> CallResult<NodeOperationAccepted> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox_id)
            .verb("fork-source");
        let url = self.url(node, &path);
        self.json(
            "capture a fork source",
            Method::POST,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }

    async fn prepare_startup(
        &self,
        node: &NodeTarget,
        request: &NodeTemplatePrepareRequest,
    ) -> CallResult<NodeOperationAccepted> {
        let url = self.url(
            node,
            &InternalPath::new("/internal/v1/templates:prepare-startup"),
        );
        self.json(
            "prepare a startup checkpoint",
            Method::POST,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }

    async fn publish_template(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeTemplatePublishRequest,
    ) -> CallResult<NodeOperationAccepted> {
        let url = self.url(
            node,
            &InternalPath::new("/internal/v1/sandboxes")
                .segment(sandbox_id)
                .verb("publish-template"),
        );
        self.json(
            "publish a template",
            Method::POST,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }

    async fn disposition(
        &self,
        node: &NodeTarget,
        operation_id: agentrun_identity::Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        let path = InternalPath::new("/internal/v1/operations")
            .segment(operation_id)
            .fixed("disposition");
        let url = self.url(node, &path);
        self.json(
            "read a disposition",
            Method::GET,
            node,
            url,
            NO_BODY,
            self.call_timeout,
        )
        .await
    }

    async fn materialize(
        &self,
        node: &NodeTarget,
        request: &NodeMaterializeRequest,
    ) -> CallResult<NodeMaterializeResult> {
        let url = self.url(
            node,
            &InternalPath::new("/internal/v1/sandboxes:materialize"),
        );
        self.json(
            "materialize a child",
            Method::POST,
            node,
            url,
            Some(request),
            self.start_timeout,
        )
        .await
    }

    async fn start_publication(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
        request: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(artifact_id)
            .fixed("publication");
        let url = self.url(node, &path);
        self.json(
            "start a publication",
            Method::PUT,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }

    async fn publication(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
    ) -> CallResult<NodePublicationStatus> {
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(artifact_id)
            .fixed("publication");
        let url = self.url(node, &path);
        self.json(
            "read a publication",
            Method::GET,
            node,
            url,
            NO_BODY,
            self.call_timeout,
        )
        .await
    }

    async fn toolkit_build(
        &self,
        node: &NodeTarget,
        operation_id: agentrun_identity::Uuid,
    ) -> CallResult<NodeToolkitBuild> {
        let path = InternalPath::new("/internal/v1/toolkits/builds").segment(operation_id);
        let url = self.url(node, &path);
        self.json(
            "read a toolkit build",
            Method::GET,
            node,
            url,
            NO_BODY,
            self.call_timeout,
        )
        .await
    }

    async fn send_toolkit_build(
        &self,
        node: &NodeTarget,
        request: &NodeToolkitBuildRequest,
    ) -> CallResult<NodeToolkitBuild> {
        let url = self.url(node, &InternalPath::new("/internal/v1/toolkits:build"));
        self.json(
            "send a toolkit build",
            Method::POST,
            node,
            url,
            Some(request),
            self.call_timeout,
        )
        .await
    }
}
