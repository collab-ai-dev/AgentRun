//! What the collector asks of the control store, under its role's token: its origin's tenure,
//! which objects a record reaches, the condemnations (record, decide, purge) and the admitted node
//! incarnations it must hear from. [`ControlStore`] is the seam a test fakes; [`HttpStore`] calls
//! the store API.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    Condemnation, CondemnationDecisionRequest, CondemnationList, CondemnationPurgeRequest,
    CondemnationRecordRequest, LostArtifactPage, NodeInstanceKey, NodeWatchBatch, NodeWatchEvent,
    ObjectReachAnswer, ObjectReachQuery, OriginCopyPage, OriginMissingAnswer, OriginMissingCopies,
    ReapLease, ReapLeaseClaim,
};
use agentrun_internal_api::path::{InternalPath, InternalUrl};
use agentrun_secret_file::Token;
use http::Method;

use crate::error::CallError;
use crate::http::HttpCaller;

/// The prefix of a collector tenure's name: an origin's tenure is `collector:<origin>`.
pub const TENURE_PREFIX: &str = "collector:";

/// The objects one reach question names at most.
pub const REACH_BATCH: usize = 1_000;

/// The nodes one page of the registry asks for.
const NODE_PAGE: usize = 256;

/// The copies, or the artifacts, one page of an origin's asks for.
const COPY_PAGE: usize = 1_000;

/// The name of `origin`'s collection tenure.
pub fn tenure_name(origin: &str) -> String {
    format!("{TENURE_PREFIX}{origin}")
}

/// An admitted node incarnation: who must acknowledge a condemnation, and where to ask it.
#[derive(Clone, Debug, PartialEq)]
pub struct AdmittedNode {
    /// The incarnation.
    pub instance: NodeInstanceKey,
    /// Its control API's origin (`http://` or `https://`).
    pub control_address: String,
}

/// The control store, as the collector calls it.
pub trait ControlStore: Send + Sync + 'static {
    /// Claims or renews the tenure `name`; the answer names whoever holds it.
    fn claim_tenure(
        &self,
        name: &str,
        claim: ReapLeaseClaim,
    ) -> impl Future<Output = Result<ReapLease, CallError>> + Send;

    /// The origin's unfinished condemnations and its latest purged one.
    fn condemnations(
        &self,
        origin: &str,
    ) -> impl Future<Output = Result<CondemnationList, CallError>> + Send;

    /// Which of these objects a record still reaches.
    fn reached(
        &self,
        origin: &str,
        query: ObjectReachQuery,
    ) -> impl Future<Output = Result<ObjectReachAnswer, CallError>> + Send;

    /// A page of the copies the origin must hold: those a record named before `before`, in Unix
    /// milliseconds, in the order of their keys.
    fn copies(
        &self,
        origin: &str,
        before: i64,
        after: Option<&str>,
    ) -> impl Future<Output = Result<OriginCopyPage, CallError>> + Send;

    /// Says that the origin does not hold these copies.
    fn missing(
        &self,
        origin: &str,
        request: OriginMissingCopies,
    ) -> impl Future<Output = Result<OriginMissingAnswer, CallError>> + Send;

    /// A page of the ready artifacts that may name a copy the origin lost.
    fn lost_artifacts(
        &self,
        origin: &str,
        after: Option<&str>,
    ) -> impl Future<Output = Result<LostArtifactPage, CallError>> + Send;

    /// Records a condemnation under the tenure.
    fn record(
        &self,
        origin: &str,
        request: CondemnationRecordRequest,
    ) -> impl Future<Output = Result<Condemnation, CallError>> + Send;

    /// Decides a condemnation from the acknowledgements of exactly the admitted incarnations.
    fn decide(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationDecisionRequest,
    ) -> impl Future<Output = Result<Condemnation, CallError>> + Send;

    /// Finishes a condemnation, with its doomed copies deleted or given up.
    fn purge(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationPurgeRequest,
    ) -> impl Future<Output = Result<Condemnation, CallError>> + Send;

    /// Every admitted node incarnation.
    fn admitted_nodes(&self) -> impl Future<Output = Result<Vec<AdmittedNode>, CallError>> + Send;
}

impl<S: ControlStore> ControlStore for Arc<S> {
    fn copies(
        &self,
        origin: &str,
        before: i64,
        after: Option<&str>,
    ) -> impl Future<Output = Result<OriginCopyPage, CallError>> + Send {
        (**self).copies(origin, before, after)
    }

    fn missing(
        &self,
        origin: &str,
        request: OriginMissingCopies,
    ) -> impl Future<Output = Result<OriginMissingAnswer, CallError>> + Send {
        (**self).missing(origin, request)
    }

    fn lost_artifacts(
        &self,
        origin: &str,
        after: Option<&str>,
    ) -> impl Future<Output = Result<LostArtifactPage, CallError>> + Send {
        (**self).lost_artifacts(origin, after)
    }

    fn claim_tenure(
        &self,
        name: &str,
        claim: ReapLeaseClaim,
    ) -> impl Future<Output = Result<ReapLease, CallError>> + Send {
        (**self).claim_tenure(name, claim)
    }

    fn condemnations(
        &self,
        origin: &str,
    ) -> impl Future<Output = Result<CondemnationList, CallError>> + Send {
        (**self).condemnations(origin)
    }

    fn reached(
        &self,
        origin: &str,
        query: ObjectReachQuery,
    ) -> impl Future<Output = Result<ObjectReachAnswer, CallError>> + Send {
        (**self).reached(origin, query)
    }

    fn record(
        &self,
        origin: &str,
        request: CondemnationRecordRequest,
    ) -> impl Future<Output = Result<Condemnation, CallError>> + Send {
        (**self).record(origin, request)
    }

    fn decide(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationDecisionRequest,
    ) -> impl Future<Output = Result<Condemnation, CallError>> + Send {
        (**self).decide(origin, condemnation, request)
    }

    fn purge(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationPurgeRequest,
    ) -> impl Future<Output = Result<Condemnation, CallError>> + Send {
        (**self).purge(origin, condemnation, request)
    }

    fn admitted_nodes(&self) -> impl Future<Output = Result<Vec<AdmittedNode>, CallError>> + Send {
        (**self).admitted_nodes()
    }
}

/// The store API over HTTP, with the collector role's token.
#[derive(Debug)]
pub struct HttpStore {
    caller: Arc<HttpCaller>,
    base: String,
    token: Token,
    /// Whether the store answered the last claim of the tenure.
    is_answered: AtomicBool,
}

impl HttpStore {
    /// The store at `base` (`http://host:port`), called with `token`.
    pub fn new(caller: Arc<HttpCaller>, base: &str, token: Token) -> Self {
        HttpStore {
            caller,
            base: base.trim_end_matches('/').to_owned(),
            token,
            is_answered: AtomicBool::new(false),
        }
    }

    /// Whether the store answered the last claim of the tenure, whoever holds it.
    pub fn is_answered(&self) -> bool {
        self.is_answered.load(Ordering::Relaxed)
    }

    fn url(&self, path: &InternalPath) -> InternalUrl {
        path.at(&self.base)
    }
}

impl ControlStore for HttpStore {
    async fn claim_tenure(
        &self,
        name: &str,
        claim: ReapLeaseClaim,
    ) -> Result<ReapLease, CallError> {
        let answer = self
            .caller
            .call(
                "a tenure claim",
                Method::PUT,
                &self.url(&InternalPath::new("/internal/v1/reap-leases").segment(name)),
                &self.token.get(),
                Some(&claim),
            )
            .await;
        self.is_answered.store(answer.is_ok(), Ordering::Relaxed);
        answer
    }

    async fn condemnations(&self, origin: &str) -> Result<CondemnationList, CallError> {
        self.caller
            .call::<_, ()>(
                "a read of the condemnations",
                Method::GET,
                &self.url(
                    &InternalPath::new("/internal/v1/origins")
                        .segment(origin)
                        .fixed("condemnations"),
                ),
                &self.token.get(),
                None,
            )
            .await
    }

    async fn reached(
        &self,
        origin: &str,
        query: ObjectReachQuery,
    ) -> Result<ObjectReachAnswer, CallError> {
        self.caller
            .call(
                "a reach question",
                Method::POST,
                &self.url(
                    &InternalPath::new("/internal/v1/origins")
                        .segment(origin)
                        .fixed("reached"),
                ),
                &self.token.get(),
                Some(&query),
            )
            .await
    }

    async fn copies(
        &self,
        origin: &str,
        before: i64,
        after: Option<&str>,
    ) -> Result<OriginCopyPage, CallError> {
        let path = InternalPath::new("/internal/v1/origins")
            .segment(origin)
            .fixed("copies")
            .query("before", before)
            .query("limit", COPY_PAGE)
            .query_opt("after", after);
        self.caller
            .call::<_, ()>(
                "a read of an origin's copies",
                Method::GET,
                &self.url(&path),
                &self.token.get(),
                None,
            )
            .await
    }

    async fn missing(
        &self,
        origin: &str,
        request: OriginMissingCopies,
    ) -> Result<OriginMissingAnswer, CallError> {
        self.caller
            .call(
                "a report of missing copies",
                Method::POST,
                &self.url(
                    &InternalPath::new("/internal/v1/origins")
                        .segment(origin)
                        .fixed("missing-copies"),
                ),
                &self.token.get(),
                Some(&request),
            )
            .await
    }

    async fn lost_artifacts(
        &self,
        origin: &str,
        after: Option<&str>,
    ) -> Result<LostArtifactPage, CallError> {
        let path = InternalPath::new("/internal/v1/origins")
            .segment(origin)
            .fixed("lost-artifacts")
            .query("limit", COPY_PAGE)
            .query_opt("after", after);
        self.caller
            .call::<_, ()>(
                "a read of the artifacts with lost copies",
                Method::GET,
                &self.url(&path),
                &self.token.get(),
                None,
            )
            .await
    }

    async fn record(
        &self,
        origin: &str,
        request: CondemnationRecordRequest,
    ) -> Result<Condemnation, CallError> {
        self.caller
            .call(
                "a condemnation's record",
                Method::POST,
                &self.url(
                    &InternalPath::new("/internal/v1/origins")
                        .segment(origin)
                        .fixed("condemnations"),
                ),
                &self.token.get(),
                Some(&request),
            )
            .await
    }

    async fn decide(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationDecisionRequest,
    ) -> Result<Condemnation, CallError> {
        self.caller
            .call(
                "a condemnation's decision",
                Method::PUT,
                &self.url(
                    &InternalPath::new("/internal/v1/origins")
                        .segment(origin)
                        .fixed("condemnations")
                        .segment(condemnation)
                        .fixed("decision"),
                ),
                &self.token.get(),
                Some(&request),
            )
            .await
    }

    async fn purge(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationPurgeRequest,
    ) -> Result<Condemnation, CallError> {
        self.caller
            .call(
                "a condemnation's purge",
                Method::PUT,
                &self.url(
                    &InternalPath::new("/internal/v1/origins")
                        .segment(origin)
                        .fixed("condemnations")
                        .segment(condemnation)
                        .fixed("purge"),
                ),
                &self.token.get(),
                Some(&request),
            )
            .await
    }

    async fn admitted_nodes(&self) -> Result<Vec<AdmittedNode>, CallError> {
        let mut nodes = BTreeMap::new();
        let mut read = FeedMark::default();
        loop {
            let path = InternalPath::new("/internal/v1/nodes/watch")
                .query("after", read.revision)
                .query("limit", NODE_PAGE)
                .query_opt("epoch", read.known_epoch());
            let page: NodeWatchBatch = self
                .caller
                .call::<_, ()>(
                    "a read of the admitted nodes",
                    Method::GET,
                    &self.url(&path),
                    &self.token.get(),
                    None,
                )
                .await?;
            if page.reset {
                // The store's database was replaced between two pages.
                nodes.clear();
                read = FeedMark::default();
                continue;
            }
            // Rows come in the order they were written: a node withdrawn between two pages is
            // answered again as withdrawn.
            for NodeWatchEvent { node, .. } in page.events {
                let key = (node.instance.node_id.clone(), node.instance.instance_uid);
                if node.admitted {
                    nodes.insert(key, node);
                } else {
                    nodes.remove(&key);
                }
            }
            if !page.more {
                break;
            }
            read = FeedMark::new(page.epoch, page.current_revision);
        }
        Ok(nodes
            .into_values()
            .map(|node| AdmittedNode {
                instance: node.instance,
                control_address: node.control_address,
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
