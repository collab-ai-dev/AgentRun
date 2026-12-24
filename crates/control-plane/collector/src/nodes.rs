//! What the collector asks of nodes, each with its own control token: hold a condemnation and
//! answer what the node may still read of it, and forget the purged ones. [`NodeFleet`] is the seam
//! a test fakes; [`HttpNodes`] calls each node's control API.

use std::future::Future;
use std::sync::Arc;

use agentrun_internal_api::models::{NodeCondemnation, NodeCondemnationAck};
use agentrun_internal_api::path::{InternalPath, InternalUrl};
use agentrun_secret_file::NodeTokens;
use http::Method;

use crate::error::{CallError, NoTokenSnafu};
use crate::http::HttpCaller;
use crate::store::AdmittedNode;

/// The nodes of the cell, as the collector calls them.
pub trait NodeFleet: Send + Sync + 'static {
    /// Asks `node` to hold the condemnation and to answer the candidates it may still read. The
    /// node records it before it answers.
    fn hold(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
        body: &NodeCondemnation,
    ) -> impl Future<Output = Result<NodeCondemnationAck, CallError>> + Send;

    /// Tells `node` that the condemnation, and every earlier one of the origin, is purged.
    fn forget(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
    ) -> impl Future<Output = Result<(), CallError>> + Send;
}

impl<N: NodeFleet> NodeFleet for Arc<N> {
    fn hold(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
        body: &NodeCondemnation,
    ) -> impl Future<Output = Result<NodeCondemnationAck, CallError>> + Send {
        (**self).hold(node, origin, condemnation, body)
    }

    fn forget(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
    ) -> impl Future<Output = Result<(), CallError>> + Send {
        (**self).forget(node, origin, condemnation)
    }
}

/// The nodes' control APIs over HTTP.
#[derive(Debug)]
pub struct HttpNodes {
    caller: Arc<HttpCaller>,
    tokens: NodeTokens,
}

impl HttpNodes {
    /// Nodes called each with its own token of `tokens`.
    pub fn new(caller: Arc<HttpCaller>, tokens: NodeTokens) -> Self {
        HttpNodes { caller, tokens }
    }

    /// The token of `node`, which is expected where it said that it is: nothing is sent to a node
    /// without its own.
    fn token(&self, what: &'static str, node: &AdmittedNode) -> Result<Arc<str>, CallError> {
        self.caller
            .expect(&node.control_address, &node.instance.node_id);
        self.tokens.of(&node.instance.node_id).ok_or_else(|| {
            NoTokenSnafu {
                what,
                node: node.instance.node_id.clone(),
            }
            .build()
        })
    }

    fn url(node: &AdmittedNode, origin: &str, condemnation: u64) -> InternalUrl {
        InternalPath::new("/internal/v1/condemnations")
            .segment(origin)
            .segment(condemnation)
            .at(&node.control_address)
    }
}

impl NodeFleet for HttpNodes {
    async fn hold(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
        body: &NodeCondemnation,
    ) -> Result<NodeCondemnationAck, CallError> {
        let what = "a condemnation's delivery";
        let token = self.token(what, node)?;
        self.caller
            .call(
                what,
                Method::PUT,
                &Self::url(node, origin, condemnation),
                &token,
                Some(body),
            )
            .await
    }

    async fn forget(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
    ) -> Result<(), CallError> {
        let what = "a purged condemnation's release";
        let token = self.token(what, node)?;
        self.caller
            .call_empty(
                what,
                Method::DELETE,
                &Self::url(node, origin, condemnation),
                &token,
            )
            .await
    }
}
