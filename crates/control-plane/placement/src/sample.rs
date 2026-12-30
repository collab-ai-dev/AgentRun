//! The sample a create ranks, and the census its shape's pressure observes.
//!
//! A create looks at a sample, not every node: a pseudo-random walk of the node list picked by
//! the operation applies the filters and stops once it found what the create can use, or at the
//! end of the list. What that is, its [`Reach`] says: nodes with room now for one that is sent at
//! once, any node that could ever hold it for one that leaves tickets, so a cell without room is
//! not read whole for each create. A create ranks the whole list when the list holds 16 nodes or
//! fewer, or builds stock. A restore walks the nodes that hold its checkpoint's memory decoded
//! first, then those that hold the memory it is based on; a create that names a template then
//! walks the template's holders; and each then the list without the nodes it looked at.
//!
//! "No node can ever hold it" is an answer only of a walk that reached the end.

use std::collections::BTreeSet;

use agentrun_scheduling::{
    Assessment, AttemptSummary, CENSUS_NODES, CENSUS_WHOLE_BELOW_FEASIBLE,
    CENSUS_WHOLE_BELOW_IMMEDIATE, Census, CreateDemand, HOLDERS_WITHIN, Need, NodeContext, NodeKey,
    NodeSnapshot, NodeTraits, PlacementSettings, Reach, ResourceVector, SampleWalk, Selection,
    Selector, Subject, UnixMs, assess, catalog_agrees, ranks_whole_list, settled_by_traits,
    spread_places, unmet_constraint, unmet_trait,
};
use ahash::AHashMap;

use crate::board::FaultBoard;
use crate::claims::InFlightClaims;
use crate::metrics::{PLACEMENT_METRICS, WalkEnd};
use crate::nodes::{Ask, NodeList};

/// What a sample reads besides the node list.
#[derive(Clone, Copy, Debug)]
pub struct Lookup<'a> {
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
    /// Which look of the create it is: each walks the list in another order, so that a create that
    /// found no room comes by nodes it has not seen.
    pub look: u64,
    /// Of the stock it builds, what takes left each node short of since its last report.
    pub taken: Option<&'a AHashMap<NodeKey, u64>>,
}

/// What a create's walk came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// What the create does.
    pub selection: Selection,
    /// How many nodes it looked at.
    pub looked: usize,
    /// How it ended.
    pub end: WalkEnd,
}

/// Assesses one node for one create.
pub fn assess_node(node: &NodeSnapshot, probe: &Probe<'_>, lookup: &Lookup<'_>) -> Assessment {
    let nothing = ResourceVector::new();
    let held = lookup.claims.held(&node.key);
    // Asked only for a create that mounts something: few do.
    let mounts_claimed = match probe.demand.constraints.mounts.is_empty() {
        true => Vec::new(),
        false => lookup.claims.mounts(&node.key),
    };
    let refusals = &*node.refusals;
    let (gate, band) =
        lookup
            .board
            .look(&node.key, probe.carried, node.holdings_revision, lookup.now);
    let stock = probe.demand.stock_key.map(|key| {
        (
            lookup.claims.stock_sent(&node.key, key, lookup.now),
            probe
                .taken
                .and_then(|taken| taken.get(&node.key))
                .copied()
                .unwrap_or_default(),
        )
    });
    let (stock_sent, stock_taken) = stock.unwrap_or_default();
    let context = NodeContext {
        now: lookup.now,
        claims: held.as_deref().unwrap_or(&nothing),
        mounts_claimed: &mounts_claimed,
        refusals,
        band,
        gate,
        tried: probe.tried.contains(&node.key),
        at_warm_ceiling: stock.is_some() && refusals.at_warm_ceiling(lookup.now),
        stock_sent,
        stock_taken,
    };
    assess(node, &context, &probe.demand, lookup.settings)
}

/// One walk under way.
struct Walk<'a> {
    nodes: &'a NodeList,
    probe: &'a Probe<'a>,
    lookup: &'a Lookup<'a>,
    selector: Selector,
    looked: usize,
}

impl Walk<'_> {
    /// The walk of one of the four lists of `len` nodes a look goes through.
    fn walk(&self, list: u64, len: usize) -> SampleWalk {
        let salt = self.probe.look.wrapping_mul(4).wrapping_add(list);
        SampleWalk::new(&self.probe.demand.operation, salt, len)
    }

    fn look(&mut self, place: usize) {
        let node = &self.nodes[place];
        self.looked += 1;
        self.selector.offer(
            &self.probe.demand.operation,
            &node.key,
            assess_node(node, self.probe, self.lookup),
        );
    }

    /// The holders of what the create reads, until enough of them serve it: their places, in
    /// order.
    fn holders(&mut self, reach: Reach) -> Vec<usize> {
        let constraints = self.probe.demand.constraints;
        let nodes = self.nodes;
        let images = [&constraints.memory_image, &constraints.memory_base];
        let lists = images
            .map(|image| image.as_ref().map(|image| nodes.image_holders(image)))
            .into_iter()
            .chain([self.probe.demand.template_key.map(|key| nodes.holders(key))]);
        let most = match reach.need {
            Need::Immediate => HOLDERS_WITHIN,
            Need::ImmediateWithin(most) => most,
        };
        let mut visited = Vec::new();
        for (list, holders) in (1..).zip(lists) {
            let Some(holders) = holders else { continue };
            let mut looked = 0;
            for step in self.walk(list, holders.len()) {
                if looked >= most || self.selector.immediate_found() >= reach.count {
                    break;
                }
                if let Some(place) = holders.place(step)
                    && let Err(at) = visited.binary_search(&place)
                {
                    visited.insert(at, place);
                    looked += 1;
                    self.look(place);
                }
            }
        }
        visited
    }

    /// The list without the nodes in `visited`. Answers whether it ended before the list did.
    fn list(&mut self, reach: Reach, visited: &[usize]) -> bool {
        let usable_before = self.selector.usable_found();
        let immediate_before = self.selector.immediate_found();
        let looked_before = self.looked;
        for place in self.walk(0, self.nodes.len()) {
            let usable = self.selector.usable_found() - usable_before;
            let immediate = self.selector.immediate_found() - immediate_before;
            let looked = self.looked - looked_before;
            let served = match reach.need {
                Need::Immediate => immediate >= reach.count,
                Need::ImmediateWithin(most) => immediate >= reach.count || looked >= most,
            };
            if served && usable >= reach.count {
                return true;
            }
            if visited.binary_search(&place).is_err() {
                self.look(place);
            }
        }
        false
    }
}

/// The walk of one create over `nodes`, as far as `reach` says.
pub fn sample(
    nodes: &NodeList,
    probe: &Probe<'_>,
    lookup: &Lookup<'_>,
    reach: Reach,
    attempts: AttemptSummary,
) -> Sample {
    let mut walk = Walk {
        nodes,
        probe,
        lookup,
        selector: Selector::new(),
        looked: 0,
    };
    let whole = ranks_whole_list(nodes.len(), probe.demand.stock_key.is_some());
    let end = if let Some(pinned) = &probe.demand.constraints.pinned_node {
        // Only the node it names can take it: no walk finds another.
        for place in nodes.places_of(pinned) {
            walk.look(place);
        }
        WalkEnd::Whole
    } else if whole {
        for place in 0..nodes.len() {
            walk.look(place);
        }
        WalkEnd::Whole
    } else {
        let visited = walk.holders(reach);
        if walk.list(reach, &visited) {
            WalkEnd::Found
        } else {
            WalkEnd::Exhausted
        }
    };
    PLACEMENT_METRICS
        .nodes_assessed_total
        .add(walk.looked as u64);
    PLACEMENT_METRICS.walks_total.with(end).inc();
    Sample {
        selection: walk.selector.finish(attempts),
        looked: walk.looked,
        end,
    }
}

/// How many kinds of node a census keeps the verdict of: a cell whose nodes are all of a kind of
/// their own costs no search.
const VERDICTS: usize = 16;

/// Whether the nodes of each kind can serve a create at all. Nodes of one kind share their
/// traits, so it is asked once for each.
struct Verdicts<'a> {
    demand: &'a CreateDemand<'a>,
    settled: bool,
    last: Option<(usize, bool)>,
    known: Vec<(usize, bool)>,
}

impl<'a> Verdicts<'a> {
    fn new(demand: &'a CreateDemand<'a>) -> Self {
        Verdicts {
            demand,
            settled: settled_by_traits(demand.constraints),
            last: None,
            known: Vec::new(),
        }
    }

    fn serve(&mut self, nodes: &NodeList, place: usize) -> bool {
        let kind = nodes.traits_at(place);
        let verdict = match self.last {
            Some((last, verdict)) if last == kind => verdict,
            _ => {
                let known = self.known.iter().find(|(known, _)| *known == kind);
                let verdict = match known {
                    Some((_, verdict)) => *verdict,
                    None => {
                        let verdict = self.kind_serves(&nodes[place].traits);
                        if self.known.len() < VERDICTS {
                            self.known.push((kind, verdict));
                        }
                        verdict
                    }
                };
                self.last = Some((kind, verdict));
                verdict
            }
        };
        verdict
            && (self.settled
                || unmet_constraint(
                    &nodes[place],
                    self.demand.constraints,
                    self.demand.template_key,
                )
                .is_none())
    }

    fn kind_serves(&self, traits: &NodeTraits) -> bool {
        traits.domain == *self.demand.domain
            && catalog_agrees(&traits.catalog, self.demand.meanings)
            && (!self.settled || unmet_trait(traits, self.demand.constraints).is_none())
    }
}

/// What a census counted.
#[derive(Clone, Copy, Debug, Default)]
struct Count {
    feasible: u64,
    immediate: u64,
    copies: u64,
}

impl Count {
    fn of(
        places: impl Iterator<Item = usize>,
        nodes: &NodeList,
        ask: &Ask<'_>,
        verdicts: &mut Verdicts<'_>,
    ) -> Self {
        let mut count = Count::default();
        for place in places {
            let Some(copies) = nodes.copies(place, ask) else {
                continue;
            };
            if !verdicts.serve(nodes, place) {
                continue;
            }
            count.feasible += 1;
            count.immediate += u64::from(copies > 0);
            count.copies = count.copies.saturating_add(copies);
        }
        count
    }

    fn scaled(self, total: usize, looked: usize) -> Self {
        let scale = |value: u64| {
            u64::try_from(u128::from(value) * total as u128 / looked as u128).unwrap_or(u64::MAX)
        };
        Count {
            feasible: scale(self.feasible),
            immediate: scale(self.immediate),
            copies: scale(self.copies),
        }
    }
}

/// The census a grant's shape observes: how many nodes could host the create, how many have room
/// for it and for how many copies, as their reports say. What this replica has on its way and
/// what nodes refused are not in it: a refusal reaches the pressure as its own signal.
///
/// It counts [`CENSUS_NODES`] nodes and scales them to the list. Where few of those could host
/// the shape a guess says little, and every node is counted.
pub fn census(
    nodes: &NodeList,
    demand: &CreateDemand<'_>,
    membership: usize,
    parked: u64,
) -> Census {
    let ask = nodes.ask(demand.request);
    let mut verdicts = Verdicts::new(demand);
    let total = nodes.len();
    let sampled = (total > CENSUS_NODES && demand.constraints.pinned_node.is_none())
        .then(|| {
            let places = spread_places(&demand.operation, total, CENSUS_NODES);
            Count::of(places, nodes, &ask, &mut verdicts)
        })
        .filter(|count| {
            count.feasible as usize >= CENSUS_WHOLE_BELOW_FEASIBLE
                && count.immediate as usize >= CENSUS_WHOLE_BELOW_IMMEDIATE
        })
        .map(|count| count.scaled(total, CENSUS_NODES));
    let count = sampled.unwrap_or_else(|| {
        let places = match &demand.constraints.pinned_node {
            Some(pinned) => nodes.places_of(pinned),
            None => 0..total,
        };
        Count::of(places, nodes, &ask, &mut verdicts)
    });
    Census {
        fit_slots: count.copies,
        parked,
        listed: total as u64,
        membership: membership as u64,
        immediate: count.immediate,
        feasible: count.feasible,
    }
}

#[cfg(test)]
#[path = "sample.test.rs"]
mod tests;
