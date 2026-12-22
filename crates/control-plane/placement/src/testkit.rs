//! Builders for the unit tests: the fact wire's own, and an open node view.

#![allow(clippy::unwrap_used, clippy::expect_used)]

pub use agentrun_fact_wire::test_support::*;
use agentrun_scheduling::NodeKey;

/// A view of `n` live nodes `node-0`.. at incarnation 1, each with a full report at `now`
/// committing `committed` memory.
pub fn open_view(
    n: usize,
    committed: u64,
    now: agentrun_scheduling::UnixMs,
) -> crate::view::NodeView {
    use agentrun_fact_wire::FactPayload;
    let mut view = crate::view::NodeView::new(agentrun_scheduling::DomainId::default_domain(), 3);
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
        let tenants: Vec<TenantHeld<'_>> = Vec::new();
        let mut report = full_report(1, 1, &tenants, &[]);
        report.totals.as_mut().unwrap().committed = Some(occupancy(&[(MEMORY, committed)]));
        report.tenants = None;
        view.apply(node, &FactPayload::state(report), now).unwrap();
    }
    view
}

/// A full report of the state `state_seq` of a node that commits `committed` memory and holds
/// `ready` idle sandboxes of [`tenant`] 0 under the warm key `key`.
pub fn stock_report(
    state_seq: u64,
    committed: u64,
    key: &str,
    ready: u64,
) -> agentrun_fact_wire::FactPayload {
    use agentrun_fact_wire::node::v1 as facts;
    let mut report = full_report(state_seq, 1, &[], &[]);
    report.totals.as_mut().unwrap().committed = Some(occupancy(&[(MEMORY, committed)]));
    report.tenants = None;
    report.tenant_dict = vec![facts::TenantDictEntry {
        ordinal: 0,
        tenant_id: tenant(0).to_string(),
    }];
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
    agentrun_fact_wire::FactPayload::state(report)
}
