//! The node registry as the store's node feed tells it: every incarnation, admitted or withdrawn.
//! The first read takes the feed from its beginning, a page at a time; each later one takes what
//! changed, which in a quiet cell is nothing.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_internal_api::models::{NodeInstanceKey, NodeRecord};

use crate::error::CallResult;
use crate::facts::NodeIdentity;
use crate::nodes::NodeTarget;
use crate::store::StoreApi;

/// The rows one read of the feed asks for.
const FEED_PAGE: u32 = 256;

/// The registry this process follows.
#[derive(Debug, Default)]
pub struct RegistryFeed {
    held: tokio::sync::Mutex<Followed>,
}

#[derive(Debug, Default)]
struct Followed {
    registry: Arc<Registry>,
    /// The revision the registry carries.
    revision: u64,
}

impl RegistryFeed {
    /// The registry with every change the store's horizon has passed. A read that fails changes
    /// nothing: the next one goes on from the same revision.
    pub async fn refresh<S: StoreApi>(&self, store: &S) -> CallResult<Arc<Registry>> {
        let mut held = self.held.lock().await;
        loop {
            let batch = store.node_changes(held.revision, FEED_PAGE).await?;
            if batch.current_revision < held.revision {
                // The database went back, as after a restore: what was read from it is another
                // history's.
                tracing::warn!(
                    held = held.revision,
                    answered = batch.current_revision,
                    "the node feed went back: reading the registry again from its beginning"
                );
                *held = Followed::default();
                continue;
            }
            let more = batch.events.len() >= FEED_PAGE as usize;
            if !batch.events.is_empty() {
                let registry = Arc::make_mut(&mut held.registry);
                for event in batch.events {
                    let node = NodeIdentity::of(&event.node);
                    registry.nodes.insert(node, event.node);
                }
            }
            held.revision = batch.current_revision;
            if !more {
                return Ok(Arc::clone(&held.registry));
            }
        }
    }
}

/// The registry at one revision.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    nodes: BTreeMap<NodeIdentity, NodeRecord>,
}

impl Registry {
    /// The registry of some rows.
    pub fn from_records(records: Vec<NodeRecord>) -> Self {
        Registry {
            nodes: records
                .into_iter()
                .map(|r| (NodeIdentity::of(&r), r))
                .collect(),
        }
    }

    /// One incarnation's row.
    pub fn get(&self, instance: &NodeInstanceKey) -> Option<&NodeRecord> {
        self.nodes.get(&NodeIdentity::of_key(instance))
    }

    /// One incarnation's row by its identity.
    pub fn get_identity(&self, node: &NodeIdentity) -> Option<&NodeRecord> {
        self.nodes.get(node)
    }

    /// Whether an incarnation is admitted.
    pub fn admitted(&self, instance: &NodeInstanceKey) -> bool {
        self.get(instance).is_some_and(|r| r.admitted)
    }

    /// Whether an incarnation is withdrawn: in the registry and no longer admitted. A node that
    /// is only silent is not withdrawn, and an incarnation the registry does not hold is not
    /// known to be withdrawn.
    pub fn withdrawn(&self, instance: &NodeInstanceKey) -> bool {
        self.get(instance).is_some_and(|r| !r.admitted)
    }

    /// Where verbs to an admitted incarnation go.
    pub fn target(&self, instance: &NodeInstanceKey) -> Option<NodeTarget> {
        self.get(instance)
            .filter(|r| r.admitted)
            .map(NodeTarget::of)
    }

    /// The newest admitted incarnation of a node.
    pub fn newest_admitted(&self, node_id: &str) -> Option<&NodeRecord> {
        self.nodes
            .values()
            .filter(|r| r.admitted && r.instance.node_id == node_id)
            .max_by_key(|r| r.instance.instance_uid)
    }

    /// Every admitted incarnation.
    pub fn admitted_records(&self) -> Vec<NodeRecord> {
        self.nodes
            .values()
            .filter(|r| r.admitted)
            .cloned()
            .collect()
    }

    /// Every withdrawn incarnation.
    pub fn withdrawn_records(&self) -> Vec<NodeRecord> {
        self.nodes
            .values()
            .filter(|r| !r.admitted)
            .cloned()
            .collect()
    }

    /// Every row.
    pub fn records(&self) -> impl Iterator<Item = &NodeRecord> {
        self.nodes.values()
    }
}

#[cfg(test)]
#[path = "registry.test.rs"]
mod tests;
