//! The control store's client: the store API over JSON/HTTP with the API server role's token,
//! every call within the fast deadline (15 s). Bodies are the generated models both ways; an
//! answer that does not decode is a store that did not answer.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    InternalError, InternalOperationView, NodeRecord, NodeRegistrySnapshot, NodeWatchBatch,
    OperationChanges, OperationCreateRequest, OperationQuery, SandboxAnchor, TenantPolicy,
    TenantPolicySnapshot, TenantRecord, TenantRegistration,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use http::{HeaderValue, Method, StatusCode, header};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::{PoisonError, RwLock};

use tokio::sync::watch;

use agentrun_error::PublicCode;

use crate::error::{ApiError, Peer, Result};
use crate::metrics::{API_EVENTS, ApiEvent};
use crate::template_catalog;
use crate::transport::{PeerReply, PeerRequest, PeerTransport};

/// The deadline of every store call.
pub const STORE_DEADLINE: Duration = Duration::from_secs(15);

/// The error a peer's non-success answer carries: its internal error body, or, when the body does
/// not decode, a peer that did not answer.
pub fn refusal_of(peer: Peer, reply: &PeerReply) -> ApiError {
    let retry_after = reply
        .headers
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    match serde_json::from_slice::<InternalError>(&reply.body) {
        Ok(body) => {
            let answered = ApiError::Answered {
                peer,
                code: body.code,
                message: body.message,
                detail: body.public_detail,
                retryable: body.retryable,
                retry_after,
                location: snafu::location!(),
            };
            if answered.is_peer_credential_refused() {
                API_EVENTS.record(ApiEvent::PeerCredentialRefused);
            }
            answered
        }
        Err(_) => ApiError::Unreachable {
            peer,
            sent: true,
            reason: format!("a {} answer whose body is not an error body", reply.status),
            location: snafu::location!(),
        },
    }
}

/// Decodes a peer's success answer as `T`.
pub fn decode_reply<T: Validated + DeserializeOwned>(peer: Peer, reply: &PeerReply) -> Result<T> {
    agentrun_internal_api::boundary::from_slice(&reply.body).map_err(|error| {
        ApiError::Unreachable {
            peer,
            sent: true,
            reason: format!("the answer does not decode: {error}"),
            location: snafu::location!(),
        }
    })
}

/// Encodes a model as a request body.
pub fn encode<T: Serialize>(what: &'static str, value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|error| ApiError::Encode {
        what,
        error,
        location: snafu::location!(),
    })
}

/// The header beside a policy snapshot, changed or not: the template generation.
const TEMPLATE_GENERATION: &str = "agentrun-template-generation";

/// The header of a write that changed what a read of a template answers: the mark it left.
pub const TEMPLATE_MARK: &str = "agentrun-template-mark";

/// The header of a write of a toolkit: the revision of the toolkit list that carries it.
pub const TOOLKIT_REVISION: &str = "agentrun-toolkit-revision";

/// The number the store gave a write in the header `header`, if it gave one.
pub(crate) fn number_in(reply: &PeerReply, header: &str) -> Option<u64> {
    reply.headers.get(header)?.to_str().ok()?.parse().ok()
}

/// The control store's client.
#[derive(Debug)]
pub struct StoreClient {
    /// The highest template generation the store has named to this replica.
    generation: watch::Sender<FeedMark>,
    transport: Arc<dyn PeerTransport>,
    origin: String,
    token: RwLock<Arc<str>>,
}

impl StoreClient {
    /// A client of the store at `origin` presenting `token`.
    pub fn new(
        transport: Arc<dyn PeerTransport>,
        origin: impl Into<String>,
        token: Arc<str>,
    ) -> Self {
        StoreClient {
            transport,
            origin: origin.into(),
            token: RwLock::new(token),
            generation: watch::Sender::new(FeedMark::default()),
        }
    }

    /// The highest template generation the store has named to this replica, for whoever follows it.
    pub fn template_generation(&self) -> watch::Sender<FeedMark> {
        self.generation.clone()
    }

    /// Installs the token a reload read.
    pub fn set_token(&self, token: Arc<str>) {
        *self.token.write().unwrap_or_else(PoisonError::into_inner) = token;
    }

    /// Sends one call and answers the store's reply as it is: a reply of any status, or the
    /// store not answering.
    pub async fn send(
        &self,
        method: Method,
        path: &InternalPath,
        body: Option<Vec<u8>>,
    ) -> Result<PeerReply> {
        self.send_with(method, path, body, None).await
    }

    async fn send_with(
        &self,
        method: Method,
        path: &InternalPath,
        body: Option<Vec<u8>>,
        held: Option<&FeedMark>,
    ) -> Result<PeerReply> {
        let token = Arc::clone(&self.token.read().unwrap_or_else(PoisonError::into_inner));
        let mut request = PeerRequest::new(method, path, STORE_DEADLINE).bearer(token);
        if let Some(body) = body {
            request = request.json(body);
        }
        if let Some(mark) = held
            && let Ok(value) = HeaderValue::from_str(&mark.etag())
        {
            request = request.header(header::IF_NONE_MATCH, value);
        }
        let reply = self
            .transport
            .send(&self.origin, request)
            .await
            .map_err(|no| ApiError::Unreachable {
                peer: Peer::Store,
                sent: no.sent(),
                reason: no.to_string(),
                location: snafu::location!(),
            })?;
        let generation = reply.headers.get(TEMPLATE_GENERATION);
        let generation = generation.and_then(|value| FeedMark::parse(value.to_str().ok()?));
        if let Some(generation) = generation {
            template_catalog::raise(&self.generation, generation);
        }
        Ok(reply)
    }

    /// One call whose success answers `T`; a non-success answer is the store's refusal.
    pub async fn call<T: Validated + DeserializeOwned>(
        &self,
        method: Method,
        path: &InternalPath,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, T)> {
        let reply = self.send(method, path, body).await?;
        if !reply.status.is_success() {
            return Err(refusal_of(Peer::Store, &reply));
        }
        Ok((reply.status, decode_reply(Peer::Store, &reply)?))
    }

    /// One write of what the replica holds a copy of: its status, its answer, and the number the
    /// store gave it in the header `numbered`, if it gave one. A copy of that number or a higher
    /// one carries the write.
    pub async fn write<T: Validated + DeserializeOwned>(
        &self,
        method: Method,
        path: &InternalPath,
        body: Option<Vec<u8>>,
        numbered: &str,
    ) -> Result<(StatusCode, T, Option<u64>)> {
        let reply = self.send(method, path, body).await?;
        if !reply.status.is_success() {
            return Err(refusal_of(Peer::Store, &reply));
        }
        let number = number_in(&reply, numbered);
        Ok((reply.status, decode_reply(Peer::Store, &reply)?, number))
    }

    /// What `path` reads now, or `None` where the revision `held` is still current. That nothing
    /// changed is no answer to a read that holds nothing.
    pub async fn changed<T: Validated + DeserializeOwned>(
        &self,
        path: &InternalPath,
        held: Option<&FeedMark>,
    ) -> Result<Option<T>> {
        let reply = self.send_with(Method::GET, path, None, held).await?;
        if reply.status == StatusCode::NOT_MODIFIED && held.is_some() {
            return Ok(None);
        }
        if !reply.status.is_success() {
            return Err(refusal_of(Peer::Store, &reply));
        }
        decode_reply(Peer::Store, &reply).map(Some)
    }

    /// One call whose answer is `T`, or `None` where the store answers `404 not_found`.
    pub async fn find<T: Validated + DeserializeOwned>(
        &self,
        path: &InternalPath,
    ) -> Result<Option<T>> {
        let reply = self.send(Method::GET, path, None).await?;
        if reply.status == StatusCode::NOT_FOUND {
            let refusal = refusal_of(Peer::Store, &reply);
            if refusal.peer_code()
                == Some(agentrun_internal_api::models::InternalErrorCode::NotFound)
            {
                return Ok(None);
            }
            return Err(refusal);
        }
        if !reply.status.is_success() {
            return Err(refusal_of(Peer::Store, &reply));
        }
        decode_reply(Peer::Store, &reply).map(Some)
    }

    /// Registers a tenant's name: the store draws its ID once, and a repeat answers the same.
    pub async fn register_tenant(&self, name: &str) -> Result<TenantRecord> {
        let body = encode(
            "tenant registration",
            &TenantRegistration {
                name: name.to_owned(),
            },
        )?;
        let (_, record) = self
            .call(
                Method::POST,
                &InternalPath::new("/internal/v1/tenants"),
                Some(body),
            )
            .await?;
        Ok(record)
    }

    /// Upserts a tenant's policy.
    pub async fn put_policy(&self, policy: &TenantPolicy) -> Result<TenantPolicy> {
        let body = encode("tenant policy", policy)?;
        let (_, policy) = self
            .call(
                Method::POST,
                &InternalPath::new("/internal/v1/tenants/policies"),
                Some(body),
            )
            .await?;
        Ok(policy)
    }

    /// The policy snapshot, or `None` when the held revision is still current.
    pub async fn policy_snapshot(
        &self,
        held: Option<&FeedMark>,
    ) -> Result<Option<TenantPolicySnapshot>> {
        self.changed(
            &InternalPath::new("/internal/v1/tenants/policies/snapshot"),
            held,
        )
        .await
    }

    /// The admitted-node snapshot.
    pub async fn nodes_snapshot(&self) -> Result<NodeRegistrySnapshot> {
        let (_, snapshot) = self
            .call(
                Method::GET,
                &InternalPath::new("/internal/v1/nodes/snapshot"),
                None,
            )
            .await?;
        Ok(snapshot)
    }

    /// What changed in the node registry after `held`: at most `limit` rows, and more only to
    /// finish a revision.
    pub async fn nodes_watch(&self, held: &FeedMark, limit: usize) -> Result<NodeWatchBatch> {
        let path = InternalPath::new("/internal/v1/nodes/watch")
            .query_opt("epoch", held.known_epoch())
            .query("after", held.revision)
            .query("limit", limit);
        let (_, batch) = self.call(Method::GET, &path, None).await?;
        Ok(batch)
    }

    /// Persists a node incarnation the server verified.
    pub async fn register_node(&self, record: &NodeRecord) -> Result<NodeRecord> {
        let body = encode("node record", record)?;
        let (_, record) = self
            .call(
                Method::POST,
                &InternalPath::new("/internal/v1/registry/nodes"),
                Some(body),
            )
            .await?;
        Ok(record)
    }

    /// A sandbox's anchor, or `None` where it has none.
    pub async fn anchor(&self, sandbox: &SandboxId) -> Result<Option<SandboxAnchor>> {
        self.find(&InternalPath::new("/internal/v1/anchors").segment(sandbox))
            .await
    }

    /// A cluster operation.
    pub async fn operation(
        &self,
        operation: agentrun_identity::Uuid,
    ) -> Result<Option<InternalOperationView>> {
        self.find(&InternalPath::new("/internal/v1/operations").segment(operation))
            .await
    }

    /// The operations of `query` that have moved past the revision it names of each.
    pub async fn changed_operations(&self, query: &OperationQuery) -> Result<OperationChanges> {
        let body = encode("operation query", query)?;
        let path = InternalPath::new("/internal/v1/operations:query");
        let (_, changes) = self.call(Method::POST, &path, Some(body)).await?;
        Ok(changes)
    }

    /// The operation that an earlier request of the same key created, where there is one: a repeat
    /// is answered by it, whatever the cell could do now. One of another request is refused.
    pub async fn replayed(
        &self,
        operation: agentrun_identity::Uuid,
        digest: &str,
    ) -> Result<Option<InternalOperationView>> {
        let found = self.operation(operation).await?;
        match &found {
            Some(view) if view.request_digest != digest => Err(ApiError::refused(
                PublicCode::IdempotencyConflict,
                "the idempotency key was used with another request",
            )),
            _ => Ok(found),
        }
    }

    /// Creates a cluster operation, or replays the one its ID names; whether it was created.
    pub async fn create_operation(
        &self,
        request: &OperationCreateRequest,
    ) -> Result<(InternalOperationView, bool)> {
        let body = encode("operation", request)?;
        let (status, view) = self
            .call(
                Method::POST,
                &InternalPath::new("/internal/v1/operations"),
                Some(body),
            )
            .await?;
        Ok((view, status == StatusCode::CREATED))
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
