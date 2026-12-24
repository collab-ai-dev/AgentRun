//! Builders for the unit tests: the fact wire's own, and an open node view.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use agentrun_fact_wire::FactPayload;
pub use agentrun_fact_wire::test_support::*;
use agentrun_scheduling::{DomainId, NodeKey, UnixMs};

use crate::slot::{FactReader, Read};
use crate::view::{NodeView, Pulse};

/// What a payload fed to a [`FedView`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fed {
    /// The view took it.
    Taken,
    /// It left a gap.
    Gap,
    /// The view dropped it.
    Dropped,
}

/// A view and the readers of its channels, on one thread.
#[derive(Clone, Debug)]
pub struct FedView {
    view: NodeView,
    readers: BTreeMap<NodeKey, (FactReader, Pulse)>,
}

impl std::ops::Deref for FedView {
    type Target = NodeView;

    fn deref(&self) -> &NodeView {
        &self.view
    }
}

impl std::ops::DerefMut for FedView {
    fn deref_mut(&mut self) -> &mut NodeView {
        &mut self.view
    }
}

impl FedView {
    /// An empty view.
    pub fn new() -> Self {
        FedView {
            view: NodeView::new(DomainId::default_domain(), 3),
            readers: BTreeMap::new(),
        }
    }

    /// The view alone.
    pub fn into_view(self) -> NodeView {
        self.view
    }

    /// Opens a channel to `node`.
    pub fn attach(&mut self, node: NodeKey, now: UnixMs) -> Pulse {
        let pulse = self.view.attach(node.clone(), now);
        self.readers
            .insert(node.clone(), (FactReader::new(node, 3), pulse.clone()));
        pulse
    }

    /// Reads a payload of `node`'s channel and has the view take it.
    pub fn apply(
        &mut self,
        node: &NodeKey,
        payload: &FactPayload,
        now: UnixMs,
    ) -> crate::error::Result<Fed> {
        let Some((reader, pulse)) = self.readers.get_mut(node) else {
            return Ok(Fed::Dropped);
        };
        pulse.beat(now);
        Ok(match reader.read(payload, now)? {
            Read::Update(update) => {
                if self.view.put(node, pulse, update, now) {
                    Fed::Taken
                } else {
                    Fed::Dropped
                }
            }
            Read::Resync(_) | Read::Waiting => Fed::Gap,
        })
    }
}

/// A view of `n` live nodes `node-0`.. at incarnation 1, each with a full report at `now`
/// committing `committed` memory.
pub fn open_view(n: usize, committed: u64, now: UnixMs) -> FedView {
    let mut view = FedView::new();
    let keys: Vec<NodeKey> = (0..n).map(|i| key(&format!("node-{i}"), 1)).collect();
    view.set_membership(keys.iter().cloned().collect());
    for node in &keys {
        view.attach(node.clone(), now);
        view.apply(
            node,
            &FactPayload::inventory(inventory(node.node_id.as_str(), 1)),
            now,
        )
        .unwrap();
        let report = committed_report(1, 1, committed);
        view.apply(node, &FactPayload::state(report), now).unwrap();
    }
    view
}

/// A full report of a node whose sandboxes, all of [`tenant`] 3, commit `memory`.
pub fn committed_report(
    state_seq: u64,
    capacity_revision: u64,
    memory: u64,
) -> agentrun_fact_wire::node::v1::StateReport {
    let held = [(MEMORY, memory)];
    let tenants: &[TenantHeld<'_>] = &[(3, tenant(3), &held)];
    full_report(
        state_seq,
        capacity_revision,
        if memory > 0 { tenants } else { &[] },
        &[],
    )
}

/// A full report of the state `state_seq` of a node that commits `committed` memory and holds
/// `ready` idle sandboxes of [`tenant`] 0 under the warm key `key`.
pub fn stock_report(state_seq: u64, committed: u64, key: &str, ready: u64) -> FactPayload {
    use agentrun_fact_wire::node::v1 as facts;
    let mut report = committed_report(state_seq, 1, committed);
    report.tenant_dict.push(facts::TenantDictEntry {
        ordinal: 0,
        tenant_id: tenant(0).to_string(),
    });
    report.warm_keys_reset = true;
    report.warm_keys = vec![facts::WarmKeyDictEntry {
        ordinal: 0,
        key: key.to_owned(),
    }];
    report.warm = Some(facts::WarmSection {
        upserts: vec![facts::WarmStockEntry {
            tenant_ordinal: 0,
            key_ordinal: 0,
            ready,
            creating: 0,
            oldest_ready_age_secs: None,
        }],
        removed: Vec::new(),
        digest: warm_digest(&[(&tenant(0).to_string(), key, ready, 0, None)]),
    });
    FactPayload::state(report)
}
