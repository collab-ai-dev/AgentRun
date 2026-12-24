//! What a tenant brings, read by a node: a registration may name an object that another tenant's
//! artifacts hold where its own new copy of it holds the bytes. The API server has no access to
//! an origin, so a node of the cell reads the copy.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::PublicCode;
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use http::Method;
use tokio::time::Instant;

use crate::clock::Clock;
use crate::error::{ApiError, Result};
use crate::nodes::NodeClient;
use crate::registry::NodeTable;
use crate::store::encode;

/// How long one registration waits for its proofs: a node reads some gigabytes in it.
const PROOF_BOUND: Duration = Duration::from_secs(120);

/// The most nodes one proof asks.
const NODES_ASKED: usize = 3;

/// The nodes that read stored objects for the API server.
pub struct ObjectProofs {
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for ObjectProofs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectProofs").finish_non_exhaustive()
    }
}

impl ObjectProofs {
    /// The proofs of the nodes of `nodes`, asked through `client`.
    pub fn new(nodes: Arc<NodeTable>, client: Arc<NodeClient>, clock: Arc<dyn Clock>) -> Self {
        ObjectProofs {
            nodes,
            client,
            clock,
        }
    }

    /// The names of `objects` whose copy at `origin` holds their bytes, as a node read them. A
    /// node that does not answer, or reads no such origin, leaves the question to the next.
    pub async fn verify(
        &self,
        origin: &str,
        objects: Vec<internal::NodeObjectCopy>,
    ) -> Result<Vec<String>> {
        let until = Instant::now() + PROOF_BOUND;
        let bound = u64::try_from(PROOF_BOUND.as_millis()).unwrap_or(u64::MAX);
        let deadline_at = i64::try_from(self.clock.unix_ms().saturating_add(bound));
        // The registrations of different images start at different nodes.
        let start = objects
            .iter()
            .flat_map(|o| o.name.bytes())
            .map(usize::from)
            .sum::<usize>();
        let body = encode(
            "object verification",
            &internal::NodeObjectVerification {
                origin: origin.to_owned(),
                objects,
                deadline_at: deadline_at.unwrap_or(i64::MAX),
            },
        )?;
        let view = self.nodes.view();
        let nodes: Vec<_> = view.nodes().cloned().collect();
        let first = start.checked_rem(nodes.len()).unwrap_or_default();
        let asked = NODES_ASKED.min(nodes.len());
        for node in nodes.iter().cycle().skip(first).take(asked) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let asked = self
                .client
                .verb::<internal::NodeObjectsVerified>(
                    node,
                    Method::POST,
                    &InternalPath::new("/internal/v1/objects:verify"),
                    Some(body.clone()),
                    left,
                )
                .await;
            match asked {
                Ok(answer) => return Ok(answer.body.verified),
                Err(error) => {
                    tracing::warn!(node = %node.node_id, %error, "a node checked no stored object");
                }
            }
        }
        Err(ApiError::refused(
            PublicCode::ArtifactUnavailable,
            "no node could read the registration's objects: send it again",
        ))
    }
}
