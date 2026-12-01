//! The node registry as one read of the store found it: every incarnation, admitted or withdrawn.

use std::collections::BTreeMap;

use agentrun_internal_api::models::{NodeInstanceKey, NodeRecord, NodeRegistrySnapshot};

use crate::facts::NodeIdentity;
use crate::nodes::NodeTarget;

/// One read of the registry.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    nodes: BTreeMap<NodeIdentity, NodeRecord>,
}

impl Registry {
    /// The registry of a snapshot.
    pub fn of(snapshot: NodeRegistrySnapshot) -> Self {
        Registry::from_records(snapshot.nodes)
    }

    /// The registry of some rows.
    pub fn from_records(records: Vec<NodeRecord>) -> Self {
        Registry {
            nodes: records
                .into_iter()
                .map(|r| (NodeIdentity::of(&r), r))
                .collect(),
        }
    }

    fn key(instance: &NodeInstanceKey) -> NodeIdentity {
        NodeIdentity {
            node_id: instance.node_id.clone(),
            instance_uid: instance.instance_uid,
        }
    }

    /// One incarnation's row.
    pub fn get(&self, instance: &NodeInstanceKey) -> Option<&NodeRecord> {
        self.nodes.get(&Registry::key(instance))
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
