//! The placement step of the create boundary, behind a trait: the replica's placement worker in
//! production, a scripted placer in tests.
//!
//! The worker dials each admitted node's placement channel with that node's own control token,
//! read from the node table's admissions at each dial ([`AdmittedTokens`]). A create it does not
//! place carries its attempt ledger, so the boundary names every attempt's sandbox.

use std::sync::Arc;

use agentrun_cp_placement::client::{Keyring, NodeDialer, NodeTarget};
use agentrun_cp_placement::engine::{Outcome, PlaceRequest, Reason, Unplaceable};
pub use agentrun_cp_placement::worker::WarmHeld;
use agentrun_cp_placement::worker::{Membership, PlacementWorker};
use agentrun_identity::{InstanceId, TenantId};
use agentrun_scheduling::{NodeKey, TenantTerms};

use crate::error::{ApiError, Result};
use crate::nodes::{NodeClient, NodeTable};
use crate::transport::BoxFuture;

/// The placement step.
pub trait Placer: Send + Sync + std::fmt::Debug + 'static {
    /// Queues a create and answers the placed sandbox, or why it was not placed with every node
    /// an attempt of it went to. Dropping the future cancels the operation.
    fn place(&self, request: PlaceRequest) -> BoxFuture<'_, Outcome>;

    /// Whether the engine can run a round: it turned lately and one admitted node is live.
    fn is_ready(&self) -> bool;

    /// Installs a tenant's fairness terms.
    fn set_terms(&self, tenant: TenantId, terms: TenantTerms) -> Result<()>;

    /// The warm stock of `tenant` the live nodes last reported; none where the step reads no
    /// facts.
    fn warm_stock(&self, tenant: TenantId) -> Vec<WarmHeld> {
        let _ = tenant;
        Vec::new()
    }
}

/// The placement worker as the placement step.
pub struct WorkerPlacer<D: NodeDialer> {
    worker: PlacementWorker<D>,
}

impl<D: NodeDialer> std::fmt::Debug for WorkerPlacer<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPlacer")
            .field("worker", &self.worker)
            .finish()
    }
}

impl<D: NodeDialer> WorkerPlacer<D> {
    /// The step over a started worker.
    pub fn new(worker: PlacementWorker<D>) -> Self {
        WorkerPlacer { worker }
    }
}

impl<D: NodeDialer> Placer for WorkerPlacer<D> {
    fn place(&self, request: PlaceRequest) -> BoxFuture<'_, Outcome> {
        // The worker's answer carries its attempt ledger: a failed create names each attempt.
        Box::pin(self.worker.place(request))
    }

    fn is_ready(&self) -> bool {
        self.worker.is_ready()
    }

    fn warm_stock(&self, tenant: TenantId) -> Vec<WarmHeld> {
        self.worker.warm_stock(tenant)
    }

    fn set_terms(&self, tenant: TenantId, terms: TenantTerms) -> Result<()> {
        self.worker
            .set_terms(tenant, terms)
            .map_err(|source| ApiError::Placement {
                source,
                location: snafu::location!(),
            })
    }
}

/// The placement step of a replica that cannot dial a placement channel (one with no transport
/// identity): never ready, and every create answers `capacity_unavailable`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPlacement;

impl Placer for NoPlacement {
    fn place(&self, _request: PlaceRequest) -> BoxFuture<'_, Outcome> {
        Box::pin(async {
            Err(Unplaceable::before_any_attempt(Reason::Unplaced(
                agentrun_scheduling::Unplaced::NoCapacity,
            )))
        })
    }

    fn is_ready(&self) -> bool {
        false
    }

    fn set_terms(&self, _tenant: TenantId, _terms: TenantTerms) -> Result<()> {
        Ok(())
    }
}

/// The admitted nodes of the node table, as the placement worker dials them.
#[derive(Debug)]
pub struct TableMembership {
    nodes: Arc<NodeTable>,
}

impl TableMembership {
    /// The membership of `nodes`.
    pub fn new(nodes: Arc<NodeTable>) -> Self {
        TableMembership { nodes }
    }
}

impl Membership for TableMembership {
    fn admitted(&self) -> Vec<NodeTarget> {
        self.nodes
            .view()
            .nodes()
            .filter_map(|node| {
                Some(NodeTarget {
                    key: NodeKey::new(
                        node.node_id.clone(),
                        InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(
                            *node.instance.as_bytes(),
                        )),
                    ),
                    address: node.fact_address.clone()?,
                })
            })
            .collect()
    }
}

/// Each admitted node's own control token, as the node table's admissions hold it: the worker
/// reads it at each dial, so a channel to a node carries that node's token and no other's.
#[derive(Clone, Debug)]
pub struct AdmittedTokens {
    client: Arc<NodeClient>,
}

impl AdmittedTokens {
    /// The tokens of `client`'s admissions.
    pub fn new(client: Arc<NodeClient>) -> Self {
        AdmittedTokens { client }
    }
}

impl Keyring for AdmittedTokens {
    fn control_token(&self, node: &NodeKey) -> Option<String> {
        let instance = node.incarnation.uuid();
        self.client
            .admissions()
            .control_token(&node.node_id, &instance)
            .map(|token| token.to_string())
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;
