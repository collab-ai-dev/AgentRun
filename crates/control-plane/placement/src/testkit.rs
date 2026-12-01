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
