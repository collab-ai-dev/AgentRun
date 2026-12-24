//! What a replica keeps of each node, and what a report costs it: the memory of the view and of
//! the readers of its channels, a report read and taken, and how many bytes it is on the wire.
//!
//! The memory is what the process grew by while the nodes attached, so each shape needs a process
//! that ran nothing before it: `--shapes` names one shape for each run of the bench.

use std::hint::black_box;
use std::time::Instant;

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_placement::slot::{FactReader, Read};
use agentrun_cp_placement::view::{NodeView, Pulse};
use agentrun_fact_wire::digest::{holding_entry_hash, readiness_byte};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{FACT_PLANE, FactPayload};
use agentrun_launch::Charge;
use agentrun_scheduling::{DomainId, NodeKey};
use prost::Message as _;
use serde::Serialize;

use crate::cli::FactsArgs;
use crate::error::{IoSnafu, Result, refuse};
use crate::parts::{NOW, Source, failed};
use crate::report::{Quantiles, times};
use snafu::ResultExt;

/// What each tenant holds: some of everything a node sells.
const HELD: Charge = Charge::new(1, 100, 1_024, 1_024, 1);

/// One shape of a node: how many tenants hold something of it, and how many templates it holds.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Shaped {
    pub(crate) tenants: usize,
    pub(crate) templates: usize,
    /// What the process grew by for each node: its entry in the view and its channel's reader.
    pub(crate) kib_a_node: f64,
    /// A full report, and one of a single tenant that moved, encoded.
    pub(crate) full_bytes: usize,
    pub(crate) change_bytes: usize,
    /// Reading each and having the view take it.
    pub(crate) full_us: Quantiles,
    pub(crate) change_us: Quantiles,
}

/// The resident memory of this process, in KiB.
fn resident_kib() -> Result<f64> {
    let shown = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .context(IoSnafu {
            what: "asking for the process's memory",
        })?;
    let text = String::from_utf8_lossy(&shown.stdout);
    text.trim()
        .parse()
        .or_else(|_| refuse("the process's memory", format!("ps answered {text:?}")))
}

/// The bytes of a payload on the wire, before it is compressed.
fn encoded(payload: &FactPayload) -> usize {
    match payload {
        FactPayload::Inventory(message) => message.encoded_len(),
        FactPayload::State(message) => message.encoded_len(),
        FactPayload::Roster(message) => message.encoded_len(),
    }
}

/// The holdings of a node: `count` templates, the same names at every node.
fn holdings(count: usize) -> facts::HoldingsSection {
    let upserts: Vec<facts::TemplateHolding> = (0..count)
        .map(|at| facts::TemplateHolding {
            template: format!("tenant{:03}/template-{at:04}@{}", at % 100, at % 7 + 1),
            identity_digest: format!("sha256:{at:064x}"),
            head: true,
            encoded: true,
            ..facts::TemplateHolding::default()
        })
        .collect();
    let readiness = readiness_byte(true, true, false, false, false, false);
    let digest = upserts.iter().fold(0u64, |sum, of| {
        sum.wrapping_add(holding_entry_hash(
            &of.template,
            &of.identity_digest,
            readiness,
        ))
    });
    facts::HoldingsSection {
        revision: 1,
        upserts,
        removed: Vec::new(),
        digest,
        cut: false,
    }
}

/// A channel the replica holds: all it keeps of a node besides the view's entry.
struct Channel {
    key: NodeKey,
    reader: FactReader,
    pulse: Pulse,
}

impl Channel {
    fn feed(&mut self, view: &mut NodeView, payload: &FactPayload) -> Result<()> {
        let read = self
            .reader
            .read(payload)
            .map_err(failed("reading a report"))?;
        if let Read::Update(update) = read
            && view.put(&self.key, &self.pulse, update, NOW)
        {
            return Ok(());
        }
        refuse("a report", "the view did not take it")
    }
}

/// The node `index` and its opening frames.
fn opened(index: usize, tenants: usize, templates: usize) -> Result<(Source, [FactPayload; 2])> {
    let mut source = Source::empty(index, tenants)?;
    for tenant in source.tenants.clone() {
        source.hold(tenant, HELD)?;
    }
    let inventory = source.inventory(index)?;
    let mut report = source.report()?;
    if templates > 0
        && let FactPayload::State(state) = &mut report
    {
        state.holdings = Some(holdings(templates));
    }
    Ok((source, [inventory, report]))
}

fn shape(nodes: usize, rounds: usize, tenants: usize, templates: usize) -> Result<Shaped> {
    let mut view = NodeView::new(DomainId::default_domain(), 3);
    let keys = (0..nodes)
        .map(|index| Ok(Source::empty(index, 1)?.key))
        .collect::<Result<_>>()?;
    view.set_membership(keys);
    let mut channels = Vec::with_capacity(nodes);
    let (mut full, mut change) = (Vec::new(), Vec::new());
    let (mut full_bytes, mut change_bytes) = (0, 0);
    let mut before = 0.0;
    // One node after the other: what makes the reports is gone before the next one's are made.
    for index in 0..nodes {
        let (mut source, opening) = opened(index, tenants, templates)?;
        let mut channel = Channel {
            key: source.key.clone(),
            reader: FactReader::new(source.key.clone()),
            pulse: view.attach(source.key.clone(), NOW),
        };
        channel.feed(&mut view, &opening[0])?;
        let began = Instant::now();
        channel.feed(&mut view, &opening[1])?;
        full.push(nanos(began));
        full_bytes = encoded(&opening[1]);
        for _ in 0..rounds.div_ceil(nodes) {
            let moved = source.moved()?;
            let began = Instant::now();
            channel.feed(&mut view, &moved)?;
            change.push(nanos(began));
            change_bytes = encoded(&moved);
        }
        channels.push(channel);
        // The first ones grow what all of them share, and what the allocator keeps ready.
        if index + 1 == nodes.div_ceil(5) {
            before = resident_kib()?;
        }
    }
    let grown = resident_kib()? - before;
    black_box((&view, &channels));
    Ok(Shaped {
        tenants,
        templates,
        kib_a_node: grown / (nodes - nodes.div_ceil(5)).max(1) as f64,
        full_bytes,
        change_bytes,
        full_us: Quantiles::of(full, 1e3).unwrap_or_default(),
        change_us: Quantiles::of(change, 1e3).unwrap_or_default(),
    })
}

fn nanos(began: Instant) -> u64 {
    u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

/// Every shape at one size of the cell.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct FactsReport {
    pub(crate) nodes: usize,
    pub(crate) fact_plane: u32,
    pub(crate) shapes: Vec<Shaped>,
}

impl Figures for FactsReport {
    fn figures(&self, metrics: &mut Metrics) {
        for of in &self.shapes {
            let shape = format!("{} tenants, {} templates", of.tenants, of.templates);
            let name = |figure: &str| format!("{shape}/{figure}");
            metrics.lower(name("a node"), Some(of.kib_a_node), "KiB");
            metrics.lower(name("full report"), Some(of.full_bytes as f64), "bytes");
            metrics.lower(name("change"), Some(of.change_bytes as f64), "bytes");
            times(metrics, &name("take a full report"), &of.full_us, "us");
            times(metrics, &name("take a change"), &of.change_us, "us");
        }
    }
}

impl FactsReport {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{} nodes\ntenants  templates  KiB a node  full report: bytes, p50/p99 us  one tenant: bytes, p50/p99 us",
            self.nodes
        );
        for of in &self.shapes {
            text.push_str(&format!(
                "\n{:7}  {:9}  {:10.1}  {:7}, {:.1} / {:.1}  {:5}, {:.1} / {:.1}",
                of.tenants,
                of.templates,
                of.kib_a_node,
                of.full_bytes,
                of.full_us.p50,
                of.full_us.p99,
                of.change_bytes,
                of.change_us.p50,
                of.change_us.p99,
            ));
        }
        text
    }
}

/// A shape `TENANTS/TEMPLATES`.
fn parsed(text: &str) -> Result<(usize, usize)> {
    text.split_once('/')
        .and_then(|(tenants, templates)| Some((tenants.parse().ok()?, templates.parse().ok()?)))
        .filter(|(tenants, _)| (1..=1_000).contains(tenants))
        .map_or_else(
            || refuse("--shapes", format!("{text} is no TENANTS/TEMPLATES")),
            Ok,
        )
}

pub(crate) fn run(args: &FactsArgs) -> Result<FactsReport> {
    if args.nodes < 2 {
        return refuse("--nodes", "fewer than two");
    }
    let shapes = args
        .shapes
        .iter()
        .map(|text| {
            let (tenants, templates) = parsed(text)?;
            shape(args.nodes, args.rounds, tenants, templates)
        })
        .collect::<Result<_>>()?;
    Ok(FactsReport {
        nodes: args.nodes,
        fact_plane: FACT_PLANE.major,
        shapes,
    })
}

#[cfg(test)]
#[path = "facts.test.rs"]
mod tests;
