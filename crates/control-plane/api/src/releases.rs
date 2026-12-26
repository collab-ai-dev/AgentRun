//! What a deleted snapshot leaves on its node.
//!
//! The store lets go of a deleted snapshot's objects. The node that sealed it holds the files too,
//! a guest's whole memory among them, and nobody can read them any more: it is told once to drop
//! them. A sandbox that still runs from them keeps them until it ends. The caller's delete is done
//! without this: a release that is lost costs room on the node until its disk guard evicts the
//! copy, so none is waited for, and none is repeated but by a repeat of the delete.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::NodeId;
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use axum::http::Method;
use tokio::sync::Semaphore;

use crate::metrics::{REPLICA_METRICS, SnapshotRelease};
use crate::nodes::{NodeClient, NodeTable};
use crate::store::encode;

/// The releases under way at most. A tenant that deletes ten thousand snapshots starts no more
/// calls than this: what finds no place is dropped.
const AT_ONCE: usize = 64;

/// How long a node may take.
const PATIENCE: Duration = Duration::from_secs(5);

/// Tells nodes that a snapshot they sealed is deleted.
#[derive(Debug)]
pub struct SnapshotReleases {
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    places: Arc<Semaphore>,
}

impl SnapshotReleases {
    /// Releases that go to the nodes of `nodes` through `client`.
    pub fn new(nodes: Arc<NodeTable>, client: Arc<NodeClient>) -> Self {
        SnapshotReleases {
            nodes,
            client,
            places: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// Has the node that sealed the deleted `record` drop its files, whatever its incarnation is
    /// now: they outlive its restarts.
    pub fn deleted(&self, record: &internal::InternalArtifactRecord) {
        let count = |outcome| REPLICA_METRICS.snapshot_releases_total.with(outcome).inc();
        let Some(origin) = &record.origin else {
            return;
        };
        let node = NodeId::parse(&origin.node_id).ok();
        let Some(node) = node.and_then(|node| self.nodes.view().get(&node).cloned()) else {
            return count(SnapshotRelease::UnknownNode);
        };
        let Ok(place) = Arc::clone(&self.places).try_acquire_owned() else {
            return count(SnapshotRelease::Dropped);
        };
        let body = internal::NodeArtifactReleaseRequest {
            tenant_id: record.tenant_id.clone(),
        };
        let Ok(body) = encode("snapshot release", &body) else {
            return;
        };
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(&record.artifact_id)
            .verb("release");
        let client = Arc::clone(&self.client);
        tokio::spawn(async move {
            let _place = place;
            let sent = client.send(&node, Method::POST, &path, Some(body), PATIENCE);
            count(match sent.await {
                Ok(_) => SnapshotRelease::Released,
                Err(error) if error.peer_code().is_some() => SnapshotRelease::Refused,
                Err(error) => {
                    tracing::debug!(node = %node.node_id, %error, "a deleted snapshot stays on its node until the node evicts it");
                    SnapshotRelease::Unreached
                }
            });
        });
    }
}
