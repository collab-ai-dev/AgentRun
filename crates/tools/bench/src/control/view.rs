//! `view`: what an API server's replica pays for the view of where every sandbox runs, by how many
//! it holds: the bytes of one, and the time to take in a change, to find one, and to walk them all.
//!
//! Each cell runs in a process of its own: memory that an allocator keeps from the cell before
//! would hide what this one takes.

use std::hint::black_box;
use std::process::Command;
use std::time::Instant;

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::host::resident_kib;
use agentrun_bench::stats::median;
use agentrun_cp_derived::directory::{Answer, HintState, Owner};
use agentrun_cp_derived::local_view::{LocalView, Put, Write};
use agentrun_identity::{NodeTag, SandboxId, TenantId, Uuid};
use serde::{Deserialize, Serialize};
use snafu::ResultExt as _;

use crate::error::{IoSnafu, JsonSnafu, Result, ToolSnafu, refuse};

/// The lookups of one round of a cell.
const LOOKUPS: usize = 200_000;

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// How many sandboxes the view holds.
    #[arg(long, value_delimiter = ',', default_values_t = [10_000usize, 100_000, 1_000_000])]
    sandboxes: Vec<usize>,
    /// The sandboxes of one node.
    #[arg(long, default_value_t = 200)]
    per_node: usize,
    /// The changes that the view takes in together.
    #[arg(long, default_value_t = 256)]
    batch: usize,
    #[arg(long, default_value_t = 3)]
    rounds: usize,
    /// Small views, judged by what they answer.
    #[arg(long)]
    check: bool,
    /// Loses one change of each batch: the run must call itself unsound.
    #[arg(long, hide = true)]
    broken: bool,
    /// Runs the one cell that `--sandboxes` names in this process.
    #[arg(long, hide = true)]
    pub(crate) cell: bool,
}

/// One round of one size.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Cell {
    sandboxes: usize,
    /// What the process grew by for each sandbox, in bytes; `None` where nobody could say.
    bytes_each: Option<f64>,
    /// A change taken in while the view fills, and one of a sandbox that the full view holds.
    publish_ns: f64,
    renew_ns: f64,
    /// One sandbox found in the full view.
    find_ns: f64,
    /// One row of a walk over the whole view.
    walk_ns: f64,
    remove_ns: f64,
    wrong: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    per_node: usize,
    batch: usize,
    /// By size, then by round.
    cells: Vec<Cell>,
    pub(crate) unsound: Vec<String>,
}

/// A figure of a cell: its name, its unit, and where the cell has it.
type Figure = (&'static str, &'static str, fn(&Cell) -> Option<f64>);

const FIGURES: [Figure; 6] = [
    ("memory", "bytes", |cell| cell.bytes_each),
    ("publish", "ns", |cell| Some(cell.publish_ns)),
    ("renew", "ns", |cell| Some(cell.renew_ns)),
    ("find", "ns", |cell| Some(cell.find_ns)),
    ("walk", "ns", |cell| Some(cell.walk_ns)),
    ("remove", "ns", |cell| Some(cell.remove_ns)),
];

impl Report {
    fn sizes(&self) -> Vec<usize> {
        let mut sizes: Vec<usize> = self.cells.iter().map(|cell| cell.sandboxes).collect();
        sizes.dedup();
        sizes
    }

    fn middle(&self, size: usize, of: fn(&Cell) -> Option<f64>) -> Option<f64> {
        let cells = self.cells.iter().filter(|cell| cell.sandboxes == size);
        median(cells.filter_map(of))
    }

    pub(crate) fn text(&self) -> String {
        let mut text = "sandboxes".to_owned();
        for (name, unit, _) in FIGURES {
            text += &format!("{:>16}", format!("{name} {unit}"));
        }
        for size in self.sizes() {
            text += &format!("\n{size:<9}");
            for (_, _, of) in FIGURES {
                let shown = self
                    .middle(size, of)
                    .map_or("-".to_owned(), |v| format!("{v:.0}"));
                text += &format!("{shown:>16}");
            }
        }
        text
    }
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for size in self.sizes() {
            for (name, unit, of) in FIGURES {
                metrics.lower(format!("{size}/{name}"), self.middle(size, of), unit);
            }
        }
    }
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let mut args = args.clone();
    if args.check {
        args.sandboxes = vec![500, 5_000];
        args.rounds = 1;
    }
    if args.sandboxes.contains(&0) || args.per_node == 0 || args.batch == 0 {
        return refuse("--sandboxes, --per-node and --batch are above 0");
    }
    let mut report = Report {
        per_node: args.per_node,
        batch: args.batch,
        cells: Vec::new(),
        unsound: Vec::new(),
    };
    for size in &args.sandboxes {
        for _ in 0..args.rounds.max(1) {
            let cell = apart(*size, &args)?;
            report.unsound.extend(
                cell.wrong
                    .iter()
                    .map(|wrong| format!("{size} sandboxes: {wrong}")),
            );
            report.cells.push(cell);
        }
    }
    report.unsound.dedup();
    Ok(report)
}

/// Runs one cell in a process of its own.
fn apart(size: usize, args: &Args) -> Result<Cell> {
    let program = std::env::current_exe().context(IoSnafu {
        what: "looking for this program",
    })?;
    let mut command = Command::new(program);
    command.args(["view", "--cell", "--sandboxes", &size.to_string()]);
    command.args([
        "--per-node",
        &args.per_node.to_string(),
        "--batch",
        &args.batch.to_string(),
    ]);
    if args.broken {
        command.arg("--broken");
    }
    let output = command.output().context(IoSnafu {
        what: "starting a cell",
    })?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return ToolSnafu {
            what: "a cell",
            said,
        }
        .fail();
    }
    serde_json::from_slice(&output.stdout).context(JsonSnafu {
        what: "reading a cell",
    })
}

/// The one cell of this process.
pub(crate) fn cell(args: &Args) -> Result<Cell> {
    let size = args.sandboxes.first().copied().unwrap_or_default();
    let Ok(tenant) = TenantId::parse("t0a1b2c3") else {
        return refuse("the bench's tenant is no ID");
    };
    measure(size, args, tenant)
}

/// Nanoseconds of one of `count`, since `began`.
fn each(began: Instant, count: usize) -> f64 {
    began.elapsed().as_nanos() as f64 / count.max(1) as f64
}

fn measure(size: usize, args: &Args, tenant: TenantId) -> Result<Cell> {
    let owners: Vec<Owner> = (0..size.div_ceil(args.per_node))
        .map(|node| Owner {
            node_id: format!("node-{node:05}"),
            instance: Uuid::now_v7().to_string(),
        })
        .collect();
    let tags = (0..owners.len())
        .map(|node| NodeTag::parse(&format!("{node:08}")))
        .collect::<Result<Vec<_>, _>>();
    let Ok(tags) = tags else {
        return refuse("a node's number is no tag");
    };
    // Each node starts its sandboxes at its own times, so neighbours in time are on many nodes.
    let sandboxes: Vec<SandboxId> = (0..size)
        .map(|n| SandboxId::from_uuid(tenant, Uuid::now_v7(), tags[n % tags.len()]))
        .collect();
    let write = |n: usize, seq: u64| Write {
        sandbox: sandboxes[n],
        owner: &owners[n % owners.len()],
        tenancy: 0,
        seq,
        put: Some(Put {
            data_plane_address: "https://10.0.0.1:8443",
            state: HintState::Running,
            warm: None,
        }),
    };
    let lost = usize::from(args.broken);
    let mut wrong = Vec::new();
    let view = LocalView::new();
    let all: Vec<usize> = (0..size).collect();
    // The answers of a whole set of changes, in the batches a reader of the feed takes them in.
    let mut sent = |what: &str, wanted: Answer, seq: u64, removal: bool| {
        let began = Instant::now();
        let mut answered = 0;
        for batch in all.chunks(args.batch) {
            let writes: Vec<Write<'_>> = batch[..batch.len() - lost]
                .iter()
                .map(|n| Write {
                    put: write(*n, seq).put.filter(|_| !removal),
                    ..write(*n, seq)
                })
                .collect();
            answered += view
                .write(&writes)
                .into_iter()
                .filter(|answer| *answer == wanted)
                .count();
        }
        let ns = each(began, size);
        if answered != size {
            wrong.push(format!(
                "{answered} of {size} changes of a {what} were {wanted:?}"
            ));
        }
        ns
    };
    let before = resident_kib();
    let publish_ns = sent("publish", Answer::Written, 1, false);
    let after = resident_kib();
    let renew_ns = sent("renewal", Answer::Written, 2, false);
    sent("late copy", Answer::Unchanged, 1, false);
    let snapshot = view.snapshot();
    let mut at = 0;
    let mut right = 0;
    let began = Instant::now();
    for _ in 0..LOOKUPS {
        // A stride with no factor in common with the size visits every one, in no order of memory.
        at = (at + 7_919) % size;
        let held = snapshot.find(&sandboxes[at]);
        right += usize::from(
            held.is_some_and(|held| held.seq() == 2 && *held.owner() == owners[at % owners.len()]),
        );
    }
    let find_ns = each(began, LOOKUPS);
    let began = Instant::now();
    let mut walked = 0;
    for held in snapshot.rows() {
        black_box(held.tenancy());
        walked += 1;
    }
    let walk_ns = each(began, size);
    drop(snapshot);
    let remove_ns = sent("removal", Answer::Written, 3, true);
    if right != LOOKUPS {
        wrong.push(format!(
            "{} of {LOOKUPS} lookups found no owner or another",
            LOOKUPS - right
        ));
    }
    if walked != size {
        wrong.push(format!("a walk met {walked} of {size} sandboxes"));
    }
    if !view.snapshot().is_empty() {
        wrong.push("a removed sandbox is still there".to_owned());
    }
    let grown = before
        .zip(after)
        .map(|(before, after)| (after - before) * 1024.0 / size as f64);
    Ok(Cell {
        sandboxes: size,
        bytes_each: grown,
        publish_ns,
        renew_ns,
        find_ns,
        walk_ns,
        remove_ns,
        wrong,
    })
}
