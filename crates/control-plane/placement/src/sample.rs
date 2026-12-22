//! The sample a create ranks, and the census its shape's pressure observes.
//!
//! A create looks at a sample, not every node: a pseudo-random walk of the node list picked by
//! the operation applies the filters and stops at the fourth node that can host the create now,
//! or at the end of the list. A create ranks the whole list when the list holds 16 nodes or
//! fewer, names a memory image, or builds stock. A create that names a template walks the
//! template's holders first until it has found the sample size of them, then walks the list.

use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_scheduling::{
    Assessment, AttemptSummary, CENSUS_NODES, CENSUS_WHOLE_BELOW_FEASIBLE,
    CENSUS_WHOLE_BELOW_IMMEDIATE, Census, CreateDemand, NodeContext, NodeKey, NodeSnapshot,
    PlacementSettings, RefusalMemory, SAMPLE_IMMEDIATE, SampleWalk, Selection, Selector, Standing,
    Subject, UnixMs, assess, ranks_whole_list,
};

use crate::board::FaultBoard;
use crate::claims::InFlightClaims;
use crate::view::NodeView;

/// What a sample reads besides the node list.
#[derive(Clone, Copy, Debug)]
pub struct Lookup<'a> {
    /// The node view: refusal memory per node.
    pub view: &'a NodeView,
    /// The fault board.
    pub board: &'a FaultBoard,
    /// The in-flight account.
    pub claims: &'a InFlightClaims,
    /// The placement settings.
    pub settings: &'a PlacementSettings,
    /// The instant of the round.
    pub now: UnixMs,
}

/// One create's part in a sample.
#[derive(Clone, Copy, Debug)]
pub struct Probe<'a> {
    /// The create.
    pub demand: CreateDemand<'a>,
    /// The nodes the operation tried.
    pub tried: &'a BTreeSet<NodeKey>,
    /// The subjects whose fault scores the create carries.
    pub carried: &'a [Subject],
}

static NO_REFUSALS: std::sync::LazyLock<RefusalMemory> =
    std::sync::LazyLock::new(RefusalMemory::new);

/// Assesses one node for one create.
pub fn assess_node(node: &NodeSnapshot, probe: &Probe<'_>, lookup: &Lookup<'_>) -> Assessment {
    let claims = lookup.claims.sum(&node.key, lookup.now);
    let refusals = lookup.view.refusals(&node.key).unwrap_or(&NO_REFUSALS);
    let context = NodeContext {
        now: lookup.now,
        claims: &claims,
        refusals,
        band: lookup
            .board
            .band(&node.key, probe.carried, node.holdings_revision, lookup.now),
        gate: lookup.board.gate(&node.key, lookup.now),
        tried: probe.tried.contains(&node.key),
        at_warm_ceiling: probe.demand.stock_key.is_some() && refusals.at_warm_ceiling(lookup.now),
        stock_sent: probe.demand.stock_key.map_or(0, |key| {
            lookup.claims.stock_sent(&node.key, key, lookup.now)
        }),
        stock_taken: probe.demand.stock_key.map_or(0, |key| {
            lookup.claims.stock_taken(&node.key, key, lookup.now)
        }),
    };
    assess(node, &context, &probe.demand, lookup.settings)
}

/// The walk of one create over `nodes`: the selection, and how many nodes it looked at.
pub fn sample(
    nodes: &[Arc<NodeSnapshot>],
    probe: &Probe<'_>,
    lookup: &Lookup<'_>,
    attempts: AttemptSummary,
) -> (Selection, usize) {
    let mut selector = Selector::new();
    let whole = ranks_whole_list(
        nodes.len(),
        probe.demand.constraints.memory_image.is_some(),
        probe.demand.stock_key.is_some(),
    );
    let mut walked = 0;
    if whole {
        for node in nodes {
            selector.offer(assess_node(node, probe, lookup));
        }
        return (selector.finish(attempts), nodes.len());
    }
    let mut visited = vec![false; nodes.len()];
    if let Some(template) = probe.demand.template_key {
        let holders: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| {
                node.holdings
                    .as_ref()
                    .is_some_and(|holdings| holdings.contains_key(template))
            })
            .map(|(index, _)| index)
            .collect();
        for step in SampleWalk::new(&probe.demand.operation, 1, holders.len()) {
            if selector.immediate_found() >= SAMPLE_IMMEDIATE {
                break;
            }
            let index = holders[step];
            visited[index] = true;
            walked += 1;
            selector.offer(assess_node(&nodes[index], probe, lookup));
        }
    }
    let found_before = selector.immediate_found();
    for index in SampleWalk::new(&probe.demand.operation, 0, nodes.len()) {
        if selector.immediate_found() >= found_before + SAMPLE_IMMEDIATE {
            break;
        }
        if visited[index] {
            continue;
        }
        walked += 1;
        selector.offer(assess_node(&nodes[index], probe, lookup));
    }
    (selector.finish(attempts), walked)
}

/// The census a grant's shape observes: up to [`CENSUS_NODES`] nodes, or every node where few
/// could host the shape; a sampled census is scaled to the whole list.
pub fn census(
    nodes: &[Arc<NodeSnapshot>],
    probe: &Probe<'_>,
    lookup: &Lookup<'_>,
    membership: usize,
    parked: u64,
) -> Census {
    let mut census = Census {
        parked,
        membership: membership as u64,
        ..Census::default()
    };
    let mut listed = 0u64;
    for index in SampleWalk::new(&probe.demand.operation, 2, nodes.len()) {
        if listed as usize >= CENSUS_NODES
            && census.feasible as usize >= CENSUS_WHOLE_BELOW_FEASIBLE
            && census.immediate as usize >= CENSUS_WHOLE_BELOW_IMMEDIATE
        {
            break;
        }
        listed += 1;
        let node = &nodes[index];
        let Assessment::Feasible(candidate) = assess_node(node, probe, lookup) else {
            continue;
        };
        census.feasible += 1;
        if candidate.standing == Standing::Immediate {
            census.immediate += 1;
            let room = node
                .free
                .saturating_sub(&lookup.claims.sum(&node.key, lookup.now));
            census.fit_slots += probe.demand.request.copies_in(&room).unwrap_or(0);
        }
    }
    let total = nodes.len() as u64;
    if listed > 0 && listed < total {
        let scale = |value: u64| {
            u64::try_from(u128::from(value) * u128::from(total) / u128::from(listed))
                .unwrap_or(u64::MAX)
        };
        census.fit_slots = scale(census.fit_slots);
        census.immediate = scale(census.immediate);
        census.feasible = scale(census.feasible);
    }
    census.listed = total;
    census
}

#[cfg(test)]
#[path = "sample.test.rs"]
mod tests;
