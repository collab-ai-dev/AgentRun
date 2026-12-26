//! `store-load`: what the control store's logic costs, by the number of callers, over a store that
//! holds a cell's rows already.
//!
//! A call is one transaction in this process and nothing of HTTP; `store-calls` has the hop. The
//! report names each call of each case with its rate, its times, the statements of its transaction
//! (each a round trip to a server) and the transactions that ran again.

mod bodies;
mod cases;
mod cell;
mod drive;

use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_store::{CallBounds, Store};
use serde::Serialize;

use self::cell::{Cell, Fill};
use self::drive::Measured;
use crate::database::{DatabaseArgs, fresh};
use crate::error::{Result, refuse};

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    #[command(flatten)]
    database: DatabaseArgs,
    /// The transactions that run at once in the store.
    #[arg(long, default_value_t = CallBounds::default().call_threads)]
    call_threads: usize,
    /// The callers of each case.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 4, 16, 64])]
    callers: Vec<usize>,
    /// How long one round of a case runs.
    #[arg(long, default_value_t = 5_000)]
    case_ms: u64,
    /// The rounds. The cases of one round run one after the other, so that a change of the host's
    /// load meets each alike.
    #[arg(long, default_value_t = 3)]
    rounds: usize,
    /// The cases, by name; all of them where none is named.
    #[arg(long, value_delimiter = ',')]
    cases: Vec<String>,
    #[command(flatten)]
    fill: Fill,
    /// A short run over a small store, judged by what the calls answered.
    #[arg(long)]
    check: bool,
    /// Confirms each resume before it is asked: the run must call itself unsound.
    #[arg(long, hide = true)]
    broken: bool,
}

/// What a run came to.
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    backend: &'static str,
    /// The schema left on a server that is not the bench's own.
    schema_left: Option<String>,
    call_threads: usize,
    fill: Fill,
    fill_seconds: f64,
    cases: Vec<Measured>,
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for case in &self.cases {
            case.figures(metrics);
        }
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{}, filled in {:.1} s\ncase          call                    callers    calls     p50 us     p99 us   a second  statements",
            self.backend, self.fill_seconds
        );
        for case in &self.cases {
            text += &case.text();
        }
        text
    }
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let mut args = args.clone();
    if args.check {
        args.callers = vec![2];
        args.case_ms = 300;
        args.rounds = 1;
        args.fill = Fill {
            tombstones: 300,
            active: 5,
            archived: 5,
            objects: 3,
            templates: 5,
            nodes: 3,
            candidates: 40,
        };
    }
    let named =
        |case: &&cases::Case| args.cases.is_empty() || args.cases.iter().any(|c| c == case.name);
    let mut plan: Vec<(&cases::Case, Measured)> = Vec::new();
    for case in cases::ALL.iter().filter(named) {
        let callers = case
            .callers
            .map_or_else(|| args.callers.clone(), |fixed| vec![fixed]);
        plan.extend(
            callers
                .into_iter()
                .map(|n| (case, Measured::new(case.name, n))),
        );
    }
    if plan.is_empty()
        || args
            .cases
            .iter()
            .any(|named| cases::ALL.iter().all(|c| c.name != named))
    {
        let known: Vec<&str> = cases::ALL.iter().map(|case| case.name).collect();
        return refuse(format!("--cases names none of these: {}", known.join(", ")));
    }
    if plan.iter().any(|(_, measured)| measured.callers() == 0) || args.call_threads == 0 {
        return refuse("--callers and --call-threads are above 0");
    }
    let (database, held) = fresh(&args.database, args.call_threads)?;
    let bounds = CallBounds {
        call_threads: args.call_threads,
        ..CallBounds::default()
    };
    let store = Store::new(database, bounds);
    let began = Instant::now();
    let mut cell = Cell::fill(&store, &args.fill)?;
    cell.broken = args.broken;
    let fill_seconds = began.elapsed().as_secs_f64();
    let time = Duration::from_millis(args.case_ms);
    for _ in 0..args.rounds.max(1) {
        for (case, measured) in &mut plan {
            measured.add(drive::drive(measured.callers(), time, |caller, samples| {
                (case.step)(&cell, caller, samples)
            }));
        }
    }
    let cases: Vec<Measured> = plan.into_iter().map(|(_, m)| m.summed()).collect();
    Ok(Report {
        backend: store.database().backend(),
        schema_left: held.schema.clone(),
        call_threads: args.call_threads,
        fill: args.fill,
        fill_seconds,
        unsound: cases.iter().filter_map(Measured::unsound).collect(),
        cases,
    })
}
