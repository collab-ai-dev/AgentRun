//! The cost of one placement's parts, on one thread and with nothing else running: the choice of
//! a node, the census of a shape, a node's report applied, the node list of a round.

use std::collections::BTreeSet;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_placement::board::FaultBoard;
use agentrun_cp_placement::claims::InFlightClaims;
use agentrun_cp_placement::nodes::NodeList;
use agentrun_cp_placement::planner::{Children, Planner, PlannerSettings, Start};
use agentrun_cp_placement::sample::{Lookup, Probe, assess_node, census, sample};
use agentrun_cp_placement::slot::{FactReader, Read};
use agentrun_cp_placement::view::{NodeView, Pulse};
use agentrun_fact_wire::convert::wire_resource_vector;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{FACT_PLANE, FactPayload};
use agentrun_identity::{InstanceId, NodeId, NodeTag, OperationId, TenantId};
use agentrun_launch::{AdmitConditions, CapacityLedger, Charge};
use agentrun_node::{HostStanding, RoomStanding, RowTally};
use agentrun_node_api::{FeedStream, StateFeed};
use agentrun_scheduling::{
    Answer, AttemptSummary, CreateDemand, DomainId, NodeKey, NodeSnapshot, PlacementConstraints,
    PlacementSettings, Pressure, RefusalQuery, ResourceMeaning, ResourceVector, Selection,
    Selector, UnixMs, WorkloadDigest, reach, shape_digest, standard_catalog,
};
use serde::Serialize;

use crate::cli::PartsArgs;
use crate::draw::{mix, uuid};
use crate::ended::{self, Remembered};
use crate::error::{PartSnafu, Result};
use crate::report::{Quantiles, times};

pub(crate) const NOW: UnixMs = UnixMs(1_800_000_000_000);

/// What a node of the bench has: 1,000 sandboxes, 128 vCPUs, 512 GiB, 1,000 network slots.
const NODE: Charge = Charge::new(1_000, 128_000, 512 * 1_024, 4_000 * 1_024, 1_000);

/// What a create asks: 2 vCPUs and 2 GiB.
const CREATE: Charge = Charge::new(1, 2_000, 2_048, 4_096, 1);

/// One size of the cell.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Sized {
    nodes: usize,
    /// The nodes ranked whole, for each of them.
    rank_whole_ns_a_node: f64,
    /// A create's choice by its sample.
    choice_us: Quantiles,
    /// The same where a tenth of the nodes holds this replica's claims.
    choice_with_claims_us: Quantiles,
    /// The same where a tenth of the nodes answered with a fault.
    choice_with_faults_us: Quantiles,
    /// The same where no node has room and nobody knows it yet.
    choice_full_us: Quantiles,
    /// The same where that is known and the create leaves tickets.
    choice_tickets_us: Quantiles,
    nodes_looked_at: f64,
    nodes_looked_at_full: f64,
    census_us: Quantiles,
    census_full_us: Quantiles,
    /// The targets of a restore, which ranks every node.
    plan_us: Quantiles,
    /// The layout of a fork of 100 children.
    plan_children_us: Quantiles,
    /// A report that moves one tenant, at a node that holds `tenants` of them: read by its
    /// channel's task, and taken by the view under its lock.
    read_us: Quantiles,
    put_us: Quantiles,
    tenants: usize,
    /// The node list of a round after one such report.
    list_us: Quantiles,
    /// One create for each node, chosen one after another with their claims and no report: how
    /// many nodes got any, and the most one got.
    burst_nodes: usize,
    burst_most: usize,
}

/// A node of the bench: its room, and its reports as production encodes them.
pub(crate) struct Source {
    pub(crate) key: NodeKey,
    ledger: CapacityLedger,
    feed: StateFeed,
    stream: FeedStream,
    revision: u64,
    pub(crate) tenants: Vec<TenantId>,
    /// The replica's end of its channel, once it has one.
    pub(crate) reader: FactReader,
    pub(crate) pulse: Option<Pulse>,
}

pub(crate) fn failed<E>(what: &'static str) -> impl FnOnce(E) -> crate::error::Error
where
    E: agentrun_error::ErrorExt + Send + Sync + 'static,
{
    use snafu::IntoError as _;
    move |error| PartSnafu { what }.into_error(agentrun_error::BoxError::new(error))
}

impl Source {
    fn new(index: usize, tenants: usize, full: bool) -> Result<Self> {
        let mut source = Source::empty(index, tenants)?;
        // Use in steps over the cell, or all of it.
        let used = if full { 64 } else { index % 61 };
        for held in 0..used {
            let tenant = source.tenants[held % source.tenants.len()];
            source.hold(tenant, CREATE)?;
        }
        // Every tenant holds something, or its report would not name it.
        for tenant in source.tenants.clone() {
            source.hold(tenant, Charge::new(1, 0, 1, 0, 0))?;
        }
        Ok(source)
    }

    /// The node `index`, of which `tenants` tenants hold nothing yet.
    pub(crate) fn empty(index: usize, tenants: usize) -> Result<Self> {
        let id = NodeId::parse(&format!("node-{index:06}")).map_err(failed("naming a node"))?;
        let incarnation = InstanceId::from_uuid(uuid(0x0190_f5a8_0000, index as u64));
        Ok(Source {
            key: NodeKey::new(id.clone(), incarnation),
            reader: FactReader::new(NodeKey::new(id, incarnation)),
            pulse: None,
            ledger: CapacityLedger::new(NODE),
            feed: StateFeed::new(1).map_err(failed("building a catalog"))?,
            stream: FeedStream::new(
                [
                    facts::StateSection::Totals,
                    facts::StateSection::Tenants,
                    facts::StateSection::Host,
                    facts::StateSection::Counts,
                ]
                .map(|section| section as i32),
            ),
            revision: 1,
            tenants: (0..tenants as u64)
                .filter_map(|tenant| TenantId::from_value(1_000 + tenant))
                .collect(),
        })
    }

    pub(crate) fn hold(&mut self, tenant: TenantId, charge: Charge) -> Result<()> {
        self.ledger
            .accept(
                OperationId::new_create(),
                tenant,
                charge,
                AdmitConditions::OPEN,
            )
            .or_else(|refusal| crate::error::refuse("a tenant's room", refusal.to_string()))
    }

    pub(crate) fn report(&mut self) -> Result<FactPayload> {
        self.revision += 1;
        let room = RoomStanding {
            revision: self.revision,
            view: self.ledger.view(),
            tenants: self
                .ledger
                .tenants()
                .map(|(of, held)| (*of, *held))
                .collect(),
            rows: RowTally::default(),
        };
        let state = self
            .feed
            .publish((0, 0, 0), &HostStanding::default(), &room, true)
            .map_err(failed("building a state"))?;
        let Some(state) = state else {
            return crate::error::refuse("a beat", "published nothing");
        };
        let report = self
            .stream
            .report(&state, false)
            .map_err(failed("encoding a state"))?;
        Ok(FactPayload::state(report))
    }

    /// The report of a node one tenant of which moved.
    pub(crate) fn moved(&mut self) -> Result<FactPayload> {
        let tenant = self.tenants[self.revision as usize % self.tenants.len()];
        self.hold(tenant, Charge::new(1, 0, 1, 0, 0))?;
        self.report()
    }

    /// Has the channel's reader read `payload` and `view` take what it made.
    fn feed(&mut self, view: &mut NodeView, payload: &FactPayload) -> Result<()> {
        let read = self
            .reader
            .read(payload)
            .map_err(failed("reading a report"))?;
        if let (Read::Update(update), Some(pulse)) = (read, &self.pulse)
            && view.put(&self.key, pulse, update, NOW)
        {
            return Ok(());
        }
        crate::error::refuse("a report", "the view did not take it")
    }

    pub(crate) fn inventory(&self, index: usize) -> Result<FactPayload> {
        let sells = NODE
            .to_resource_vector()
            .map_err(failed("naming what a node sells"))?;
        Ok(FactPayload::inventory(facts::NodeInventory {
            version: Some(FACT_PLANE),
            node_id: self.key.node_id.to_string(),
            instance_uid: self.key.incarnation.to_string(),
            node_tag: NodeTag::from_value(index as u64)
                .map(|tag| tag.to_string())
                .unwrap_or_default(),
            inventory_revision: 1,
            catalog: Some(self.feed.catalog().clone()),
            allocatable: Some(wire_resource_vector(&sells)),
            beat_interval_secs: 5,
            cpu: Some(facts::NodeCpu {
                current_template: "t2".to_owned(),
                qualified_templates: Vec::new(),
            }),
            ..facts::NodeInventory::default()
        }))
    }
}

/// A view of `nodes` nodes, and what reports to it.
pub(crate) fn cell(nodes: usize, tenants: usize, full: bool) -> Result<(NodeView, Vec<Source>)> {
    let mut sources = (0..nodes)
        .map(|index| Source::new(index, tenants, full))
        .collect::<Result<Vec<_>>>()?;
    let mut view = NodeView::new(DomainId::default_domain(), 3);
    view.set_membership(sources.iter().map(|source| source.key.clone()).collect());
    for (index, source) in sources.iter_mut().enumerate() {
        source.pulse = Some(view.attach(source.key.clone(), NOW));
        for payload in [source.inventory(index)?, source.report()?] {
            source.feed(&mut view, &payload)?;
        }
    }
    view.refresh(NOW);
    Ok((view, sources))
}

/// The creates of the bench: one shape, an operation each.
pub(crate) struct Creates {
    domain: DomainId,
    pub(crate) request: ResourceVector,
    pub(crate) meanings: Vec<ResourceMeaning>,
    pub(crate) constraints: PlacementConstraints,
    shape: agentrun_scheduling::ShapeDigest,
}

impl Creates {
    pub(crate) fn new() -> Result<Self> {
        let request = CREATE
            .to_resource_vector()
            .map_err(failed("naming what a create asks"))?;
        let meanings: Vec<ResourceMeaning> = standard_catalog()
            .and_then(|catalog| catalog.iter().map(|of| of.meaning()).collect())
            .map_err(failed("naming the resources"))?;
        let constraints = PlacementConstraints::default();
        Ok(Creates {
            domain: DomainId::default_domain(),
            shape: shape_digest(&request, &meanings, &constraints),
            request,
            meanings,
            constraints,
        })
    }

    pub(crate) fn demand(&self, operation: OperationId) -> CreateDemand<'_> {
        CreateDemand {
            operation,
            domain: &self.domain,
            request: &self.request,
            meanings: &self.meanings,
            constraints: &self.constraints,
            template_key: None,
            refusal: RefusalQuery {
                shape: self.shape,
                workload: WorkloadDigest([0; 16]),
                subjects: &[],
                holds_image: false,
            },
            stock_key: None,
        }
    }
}

pub(crate) fn operation(index: usize) -> OperationId {
    OperationId::from_uuid(uuid(7, index as u64))
}

/// Times `rounds` calls after a tenth more to warm up.
fn timed(rounds: usize, mut call: impl FnMut(usize)) -> Quantiles {
    let warm = rounds.div_ceil(10);
    for round in 0..warm {
        call(round);
    }
    let times = (warm..warm + rounds)
        .map(|round| {
            let began = Instant::now();
            call(round);
            u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX)
        })
        .collect();
    Quantiles::of(times, 1e3).unwrap_or_default()
}

fn size(nodes: usize, args: &PartsArgs) -> Result<Sized> {
    let rounds = args.rounds.max(1);
    let creates = Creates::new()?;
    let settings = PlacementSettings::default();
    let tried = BTreeSet::new();
    let (mut view, mut sources) = cell(nodes, args.tenants, false)?;
    let list = view.nodes();
    let (board, claims) = (FaultBoard::new(), InFlightClaims::new());
    let (claimed, faulted) = (InFlightClaims::new(), FaultBoard::new());
    for (index, source) in sources
        .iter()
        .enumerate()
        .filter(|(index, _)| mix(*index as u64).is_multiple_of(10))
    {
        claimed.claim(
            &source.key,
            operation(1_000_000 + index),
            Arc::new(creates.request.clone()),
            None,
            NOW,
        );
        faulted.weigh(&source.key, Answer::NoAnswer, &[], 0, NOW);
    }
    let choose = |list: &NodeList, lookup: &Lookup<'_>, pressure: Pressure, round: usize| {
        let probe = Probe {
            look: 0,
            demand: creates.demand(operation(round)),
            tried: &tried,
            carried: &[],
            taken: None,
        };
        let reach = reach(pressure, 2, 2_048, &settings);
        black_box(sample(
            list,
            &probe,
            lookup,
            reach,
            AttemptSummary::default(),
        ))
        .looked
    };
    let count = |list: &NodeList, round: usize| {
        black_box(census(
            list,
            &creates.demand(operation(round)),
            list.len(),
            0,
        ));
    };
    let lookup = |board, claims| Lookup {
        board,
        claims,
        settings: &settings,
        now: NOW,
    };
    let clear = lookup(&board, &claims);
    let whole = timed(rounds.div_ceil(10), |round| {
        let probe = Probe {
            look: 0,
            demand: creates.demand(operation(round)),
            tried: &tried,
            carried: &[],
            taken: None,
        };
        let mut selector = Selector::new();
        for node in list.iter() {
            let assessment = assess_node(node, &probe, &clear);
            selector.offer(&probe.demand.operation, &node.key, assessment);
        }
        black_box(selector.finish(AttemptSummary::default()));
    });
    let mut walked = 0;
    let choice = timed(rounds, |round| {
        walked += choose(&list, &clear, Pressure::Low, round)
    });
    let calls = (rounds + rounds.div_ceil(10)) as f64;
    let nodes_looked_at = walked as f64 / calls;
    let with_claims = lookup(&board, &claimed);
    let choice_with_claims = timed(rounds, |round| {
        choose(&list, &with_claims, Pressure::Low, round);
    });
    let with_faults = lookup(&faulted, &claims);
    let choice_with_faults = timed(rounds, |round| {
        choose(&list, &with_faults, Pressure::Low, round);
    });
    let census_open = timed(rounds, |round| count(&list, round));

    // The bench's nodes state no disk, and a restore goes to none that does not.
    let with_disks: NodeList = list
        .iter()
        .map(|node| {
            Arc::new(NodeSnapshot {
                free_disk_mib: Some(1 << 20),
                ..(**node).clone()
            })
        })
        .collect();
    let planner = Planner {
        nodes: &with_disks,
        board: &board,
        claims: &claims,
        settings: &PlannerSettings::default(),
        domain: &DomainId::default_domain(),
        now: NOW,
    };
    let start = |round| {
        let constraints = PlacementConstraints::default();
        Start::new(operation(round), creates.request.clone(), constraints)
            .map_err(failed("naming a restore"))
    };
    let slow = rounds.div_ceil(10);
    let starts = (0..slow + slow.div_ceil(10))
        .map(start)
        .collect::<Result<Vec<_>>>()?;
    let plan = timed(slow, |round| {
        black_box(planner.targets(&starts[round], &|_| true));
    });
    let children = Children {
        count: 100,
        max_per_node: None,
        relax: false,
    };
    let plan_children = timed(slow, |round| {
        black_box(planner.children(&starts[round], children, &|_| true));
    });

    let (mut full_view, _) = cell(nodes, 1, true)?;
    let full = full_view.nodes();
    let tickets = timed(rounds, |round| {
        choose(&full, &clear, Pressure::High, round);
    });
    let mut walked = 0;
    let choice_full = timed(slow, |round| {
        walked += choose(&full, &clear, Pressure::Low, round);
    });
    let nodes_looked_at_full = walked as f64 / (slow + slow.div_ceil(10)) as f64;
    let census_full = timed(slow, |round| count(&full, round));

    // One create for each node, each seeing the claims before it.
    let burst = InFlightClaims::new();
    let mut got = vec![0usize; nodes];
    let place: std::collections::BTreeMap<_, _> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| (source.key.clone(), index))
        .collect();
    let seen = lookup(&board, &burst);
    for round in 0..nodes {
        let probe = Probe {
            look: 0,
            demand: creates.demand(operation(round)),
            tried: &tried,
            carried: &[],
            taken: None,
        };
        let reach = reach(Pressure::Low, 2, 2_048, &settings);
        let sample = sample(&list, &probe, &seen, reach, AttemptSummary::default());
        if let Selection::Candidates { immediate, .. } = sample.selection
            && let Some(best) = immediate.first()
        {
            burst.claim(
                best.node(),
                operation(round),
                Arc::new(creates.request.clone()),
                None,
                NOW,
            );
            got[place[best.node()]] += 1;
        }
    }

    // Reports that move one tenant each, made before they are timed.
    let mut reports = Vec::new();
    for round in 0..rounds + rounds.div_ceil(10) {
        let source = &mut sources[round % nodes];
        let tenant = source.tenants[round % source.tenants.len()];
        source.hold(tenant, Charge::new(1, 0, 1, 0, 0))?;
        reports.push((round % nodes, source.report()?));
    }
    let mut lists = Vec::with_capacity(reports.len());
    let (mut reads, mut puts) = (Vec::with_capacity(rounds), Vec::with_capacity(rounds));
    let nanos = |began: Instant| u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
    for (round, (at, payload)) in reports.iter().enumerate() {
        let source = &mut sources[*at];
        let began = Instant::now();
        let read = source.reader.read(payload);
        let took = nanos(began);
        let (Read::Update(update), Some(pulse)) =
            (read.map_err(failed("reading a report"))?, &source.pulse)
        else {
            return crate::error::refuse("a report", "it left a gap");
        };
        let began = Instant::now();
        black_box(view.put(&source.key, pulse, update, NOW));
        // The first ones warm the memory.
        if round >= rounds.div_ceil(10) {
            reads.push(took);
            puts.push(nanos(began));
        }
    }
    for round in 0..rounds {
        // One node moved since the last list.
        let source = &mut sources[round % nodes];
        let tenant = source.tenants[round % source.tenants.len()];
        source.hold(tenant, Charge::new(1, 0, 1, 0, 0))?;
        let payload = source.report()?;
        source.feed(&mut view, &payload)?;
        let began = Instant::now();
        black_box(view.nodes());
        lists.push(nanos(began));
    }
    Ok(Sized {
        nodes,
        rank_whole_ns_a_node: whole.p50 * 1e3 / nodes as f64,
        choice_us: choice,
        choice_with_claims_us: choice_with_claims,
        choice_with_faults_us: choice_with_faults,
        choice_full_us: choice_full,
        choice_tickets_us: tickets,
        nodes_looked_at,
        nodes_looked_at_full,
        census_us: census_open,
        census_full_us: census_full,
        plan_us: plan,
        plan_children_us: plan_children,
        read_us: Quantiles::of(reads, 1e3).unwrap_or_default(),
        put_us: Quantiles::of(puts, 1e3).unwrap_or_default(),
        tenants: args.tenants,
        list_us: Quantiles::of(lists, 1e3).unwrap_or_default(),
        burst_nodes: got.iter().filter(|creates| **creates > 0).count(),
        burst_most: got.iter().copied().max().unwrap_or_default(),
    })
}

/// The parts at each size.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct PartsReport {
    pub(crate) sizes: Vec<Sized>,
    pub(crate) remembered: Vec<Remembered>,
}

impl Figures for PartsReport {
    fn figures(&self, metrics: &mut Metrics) {
        for of in &self.sizes {
            let name = |part: &str| format!("{} nodes/{part}", of.nodes);
            let whole = Some(of.rank_whole_ns_a_node);
            metrics.lower(name("rank whole, a node"), whole, "ns");
            for (part, took) in [
                ("choice", &of.choice_us),
                ("choice with claims", &of.choice_with_claims_us),
                ("choice with faults", &of.choice_with_faults_us),
                ("choice, full", &of.choice_full_us),
                ("choice, tickets", &of.choice_tickets_us),
                ("census", &of.census_us),
                ("census, full", &of.census_full_us),
                ("plan", &of.plan_us),
                ("plan 100 children", &of.plan_children_us),
                ("read a report", &of.read_us),
                ("take a report", &of.put_us),
                ("list", &of.list_us),
            ] {
                times(metrics, &name(part), took, "us");
            }
        }
        for of in &self.remembered {
            let name = |part: &str| format!("{} nodes/{part}", of.nodes);
            times(metrics, &name("round"), &of.fresh_us, "us");
            times(
                metrics,
                &name("round beside ended"),
                &of.remembering_us,
                "us",
            );
        }
    }
}

impl PartsReport {
    pub(crate) fn text(&self) -> String {
        let mut text = String::from(
            "nodes  choice p50/p99 us  full p50/p99 us (looked at)  census p50 us (full)  \
             plan p50 us (100 children)  read p50, put p50/p99 us  list p50 us  burst (nodes, most)",
        );
        for of in &self.sizes {
            text.push_str(&format!(
                "\n{:5}  {:7.1} / {:7.1}  {:7.1} / {:7.1} ({:.0} / {:.0})  {:7.1} ({:.1})  \
                 {:7.1} ({:.1})  {:5.1}, {:5.1} / {:5.1}  {:7.1}  {} / {}",
                of.nodes,
                of.choice_us.p50,
                of.choice_us.p99,
                of.choice_full_us.p50,
                of.choice_full_us.p99,
                of.nodes_looked_at,
                of.nodes_looked_at_full,
                of.census_us.p50,
                of.census_full_us.p50,
                of.plan_us.p50,
                of.plan_children_us.p50,
                of.read_us.p50,
                of.put_us.p50,
                of.put_us.p99,
                of.list_us.p50,
                of.burst_nodes,
                of.burst_most,
            ));
        }
        for of in &self.remembered {
            text.push_str(&format!(
                "\n{} nodes: a round of one create {:.1} / {:.1} us, beside {} ended operations \
                 {:.1} / {:.1} us",
                of.nodes,
                of.fresh_us.p50,
                of.fresh_us.p99,
                of.ended,
                of.remembering_us.p50,
                of.remembering_us.p99,
            ));
        }
        text
    }
}

pub(crate) fn run(args: &PartsArgs) -> Result<PartsReport> {
    let sizes = args
        .nodes
        .iter()
        .map(|nodes| size(*nodes as usize, args))
        .collect::<Result<_>>()?;
    let remembered = args
        .nodes
        .iter()
        .map(|nodes| ended::rounds(*nodes as usize, args))
        .collect::<Result<_>>()?;
    Ok(PartsReport { sizes, remembered })
}

#[cfg(test)]
#[path = "parts.test.rs"]
mod tests;
