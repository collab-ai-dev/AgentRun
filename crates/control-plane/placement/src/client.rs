//! The client side of a node's placement service, driven over the generated tonic client, and
//! the transport it runs on.
//!
//! The transport is a trait: whatever the process composes (mutual TLS, a pooled connector, an
//! in-process service in tests) dials a node and answers a gRPC service. Every request carries
//! the contract version and that node's own control token as `authorization: Bearer`, read from
//! the keyring at each dial. A definitive refusal travels as a reply, so a create call that ends in
//! a transport status or a timeout has an unknown outcome.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::{OperationId, TenantId};
use agentrun_placement_wire::PLACEMENT;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_client::NodePlacementClient;
use agentrun_scheduling::NodeKey;
use agentrun_tls::{GrpcChannel, PooledConnector};
use snafu::{IntoError, ResultExt};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio_stream::Stream;
use tonic::codegen::http::Uri;
use tonic::codegen::{Body, Bytes, StdError};
use tonic::metadata::{Ascii, MetadataValue};

use crate::error::{PlacementError, Result, TimeoutSnafu, TransportSnafu, malformed};

/// A gRPC service a node's placement calls run over.
pub trait PlacementService:
    tonic::client::GrpcService<
        tonic::body::Body,
        Error: Into<StdError>,
        ResponseBody: Body<Data = Bytes, Error: Into<StdError> + Send> + Send + 'static,
        Future: Send,
    > + Clone
    + Send
    + Sync
    + 'static
{
}

impl<T> PlacementService for T where
    T: tonic::client::GrpcService<
            tonic::body::Body,
            Error: Into<StdError>,
            ResponseBody: Body<Data = Bytes, Error: Into<StdError> + Send> + Send + 'static,
            Future: Send,
        > + Clone
        + Send
        + Sync
        + 'static
{
}

/// Where a node is reached.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NodeTarget {
    /// The node and incarnation.
    pub key: NodeKey,
    /// Its fact address.
    pub address: String,
}

/// Dials nodes: the transport a process composes.
pub trait NodeDialer: Send + Sync + 'static {
    /// The service a dial answers.
    type Service: PlacementService;

    /// Dials `target`.
    fn dial(
        &self,
        target: &NodeTarget,
    ) -> impl Future<Output = std::result::Result<Self::Service, BoxError>> + Send;
}

/// Dials nodes over the process's mutual-TLS pool: every node's channel and calls share its
/// pooled HTTP/2 connections. A target's address is `host:port`; the host is the name the node's
/// certificate must carry.
#[derive(Clone, Debug)]
pub struct TlsDialer {
    pool: PooledConnector<tonic::body::Body>,
}

impl TlsDialer {
    /// A dialer over `pool`.
    pub fn new(pool: PooledConnector<tonic::body::Body>) -> Self {
        TlsDialer { pool }
    }
}

impl NodeDialer for TlsDialer {
    type Service = GrpcChannel<tonic::body::Body>;

    fn dial(
        &self,
        target: &NodeTarget,
    ) -> impl Future<Output = std::result::Result<Self::Service, BoxError>> + Send {
        let channel = match format!("https://{}", target.address).parse::<Uri>() {
            Ok(origin) => self.pool.grpc(&origin).map_err(BoxError::new),
            Err(_) => Err(BoxError::new(
                crate::error::MalformedSnafu {
                    what: "node address",
                    reason: "not host:port",
                }
                .build(),
            )),
        };
        async move { channel }
    }
}

/// The node control tokens, read at each dial: a cell keeps one token per node, and a channel
/// carries the token of the node it reaches.
pub trait Keyring: Send + Sync + 'static {
    /// The current token of `node`'s incarnation; `None` sends no credential, and the node
    /// refuses the channel.
    fn control_token(&self, node: &NodeKey) -> Option<String>;
}

/// The outcome of a create call.
#[derive(Debug)]
pub enum CallOutcome {
    /// The node answered.
    Answered(wire::CreateReply),
    /// No answer: a transport status, a timeout, or a reply that could not be read. The
    /// create may have happened.
    Unknown(PlacementError),
    /// The call never left: this replica had no connection to the node, or the create had no
    /// time left.
    NotSent,
}

/// How a cancel ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CancelAnswer {
    /// The attempt ended.
    Ended,
    /// Too late: the sandbox is ready.
    Ready,
}

/// The creates and takes of one node out at once. A connection carries 200 calls, the channel
/// among them: what a node that hangs has not answered leaves room for asking about it and for
/// cancels.
const CREATES_OUT: usize = 160;

/// A client of one node's placement service.
#[derive(Clone, Debug)]
pub struct NodeClient<S> {
    node: NodeKey,
    inner: NodePlacementClient<S>,
    token: Option<MetadataValue<Ascii>>,
    timeout: Duration,
    creates: Arc<Semaphore>,
}

impl<S: PlacementService> NodeClient<S> {
    /// A client of `node` over `service`, with the control `token` and the request timeout.
    pub fn new(node: NodeKey, service: S, token: Option<&str>, timeout: Duration) -> Result<Self> {
        let token = match token {
            Some(token) => match format!("Bearer {token}").parse() {
                Ok(value) => Some(value),
                Err(_) => return malformed("control token", "not a header value"),
            },
            None => None,
        };
        Ok(NodeClient {
            node,
            inner: NodePlacementClient::new(service),
            token,
            timeout,
            creates: Arc::new(Semaphore::new(CREATES_OUT)),
        })
    }

    /// The node.
    pub fn node(&self) -> &NodeKey {
        &self.node
    }

    fn request<T>(&self, message: T) -> tonic::Request<T> {
        let mut request = tonic::Request::new(message);
        if let Some(token) = &self.token {
            request
                .metadata_mut()
                .insert("authorization", token.clone());
        }
        request
    }

    /// A unary request that tells the node its bound, so the node stops as well.
    fn timed<T>(&self, message: T, bound: Duration) -> tonic::Request<T> {
        let mut request = self.request(message);
        request.set_timeout(bound);
        request
    }

    /// A create call's bound: the request timeout, or what is left of the create's budget where
    /// that is less. A create with nothing left is not sent: to a node, no budget is the
    /// workload's own.
    fn call_budget(&self, budget_ms: u64) -> Option<Duration> {
        (budget_ms > 0).then(|| self.timeout.min(Duration::from_millis(budget_ms)))
    }

    /// Waits for a place among the creates out, within the create's own bound. Answers the place
    /// and the bound of the call; `budget_ms` loses what the wait took. None: the create is not
    /// sent.
    async fn leaves(&self, budget_ms: &mut u64) -> Option<(SemaphorePermit<'_>, Duration)> {
        let bound = self.call_budget(*budget_ms)?;
        if let Ok(place) = self.creates.try_acquire() {
            return Some((place, bound));
        }
        let began = tokio::time::Instant::now();
        let place = tokio::time::timeout(bound, self.creates.acquire())
            .await
            .ok()?
            .ok()?;
        let waited = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        *budget_ms = budget_ms.saturating_sub(waited.saturating_add(1));
        Some((place, self.call_budget(*budget_ms)?))
    }

    async fn bounded<T>(
        &self,
        what: &'static str,
        call: impl Future<Output = std::result::Result<tonic::Response<T>, tonic::Status>>,
    ) -> Result<T> {
        Self::within(self.timeout, what, call).await
    }

    async fn within<T>(
        timeout: Duration,
        what: &'static str,
        call: impl Future<Output = std::result::Result<tonic::Response<T>, tonic::Status>>,
    ) -> Result<T> {
        match tokio::time::timeout(timeout, call).await {
            Ok(Ok(response)) => Ok(response.into_inner()),
            Ok(Err(status)) => Err(status).context(TransportSnafu { what }),
            Err(_) => TimeoutSnafu { what }.fail(),
        }
    }

    /// Opens the placement channel with `outbound` as the scheduler's frames.
    pub async fn open_channel(
        &self,
        outbound: impl Stream<Item = wire::SchedulerFrame> + Send + 'static,
    ) -> Result<tonic::Streaming<wire::NodeFrame>> {
        let mut client = self.inner.clone();
        let request = self.request(outbound);
        self.bounded("placement channel", client.placement_channel(request))
            .await
    }

    fn outcome(result: Result<wire::CreateReply>) -> CallOutcome {
        match result {
            Ok(reply) => CallOutcome::Answered(reply),
            Err(error) => CallOutcome::Unknown(error),
        }
    }

    /// A direct create.
    pub async fn try_create(&self, mut request: wire::TryCreateRequest) -> CallOutcome {
        request.version = Some(PLACEMENT);
        let Some((_place, budget)) = self.leaves(&mut request.budget_ms).await else {
            return CallOutcome::NotSent;
        };
        let mut client = self.inner.clone();
        let request = self.timed(request, budget);
        Self::outcome(Self::within(budget, "try create", client.try_create(request)).await)
    }

    /// Redeems a ready offer.
    pub async fn create_with_offer(
        &self,
        mut request: wire::CreateWithOfferRequest,
    ) -> CallOutcome {
        request.version = Some(PLACEMENT);
        let Some((_place, budget)) = self.leaves(&mut request.budget_ms).await else {
            return CallOutcome::NotSent;
        };
        let mut client = self.inner.clone();
        let request = self.timed(request, budget);
        Self::outcome(
            Self::within(
                budget,
                "create with offer",
                client.create_with_offer(request),
            )
            .await,
        )
    }

    /// Takes the sandbox of idle stock an offer names.
    pub async fn take_warm(&self, mut request: wire::TakeWarmRequest) -> CallOutcome {
        request.version = Some(PLACEMENT);
        let Some((_place, budget)) = self.leaves(&mut request.budget_ms).await else {
            return CallOutcome::NotSent;
        };
        let mut client = self.inner.clone();
        let request = self.timed(request, budget);
        Self::outcome(Self::within(budget, "take warm", client.take_warm(request)).await)
    }

    /// What the node knows of an operation: `None` when it knows nothing.
    pub async fn query_operation(
        &self,
        operation: OperationId,
    ) -> Result<Option<wire::CreateReply>> {
        let mut client = self.inner.clone();
        let request = self.timed(
            wire::QueryOperationRequest {
                version: Some(PLACEMENT),
                operation_id: operation.to_string(),
            },
            self.timeout,
        );
        let reply = self
            .bounded("query operation", client.query_operation(request))
            .await?;
        Ok(reply.outcome)
    }

    /// Ends the attempt of `operation` for `tenant` at the node.
    pub async fn cancel_create(
        &self,
        operation: OperationId,
        tenant: TenantId,
    ) -> Result<CancelAnswer> {
        let mut client = self.inner.clone();
        let request = self.timed(
            wire::CancelCreateRequest {
                version: Some(PLACEMENT),
                operation_id: operation.to_string(),
                node_id: self.node.node_id.to_string(),
                instance_uid: self.node.incarnation.to_string(),
                tenant_id: tenant.to_string(),
            },
            self.timeout,
        );
        let reply = self
            .bounded("cancel create", client.cancel_create(request))
            .await?;
        match wire::CancelOutcome::try_from(reply.outcome) {
            Ok(wire::CancelOutcome::Ended) => Ok(CancelAnswer::Ended),
            Ok(wire::CancelOutcome::Ready) => Ok(CancelAnswer::Ready),
            _ => malformed("cancel reply", "an unknown outcome"),
        }
    }
}

/// A dial error as a placement error.
pub fn dial_error(target: &NodeTarget, error: BoxError) -> PlacementError {
    crate::error::DialSnafu {
        node: target.key.to_string(),
    }
    .into_error(error)
}
