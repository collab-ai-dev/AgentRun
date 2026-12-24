//! What many threads of a replica do at once: choices beside each other and beside reports, takes
//! of one key's stock beside each other and beside reports of it, reports of many channels into
//! one view. Each thread works in a closed loop for a set time.

use std::collections::BTreeSet;
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_placement::board::FaultBoard;
use agentrun_cp_placement::claims::InFlightClaims;
use agentrun_cp_placement::sample::{Lookup, Probe, sample};
use agentrun_cp_placement::slot::{Read, Update};
use agentrun_cp_placement::takes::{StockView, TakeAnswer, TakeBoard};
use agentrun_cp_placement::view::Pulse;
use agentrun_identity::TenantId;
use agentrun_scheduling::{
    AttemptSummary, PlacementSettings, Pressure, PressureLevel, Selection, StockKey, WarmKeyText,
    WarmStock, reach,
};
use parking_lot::Mutex;
use serde::Serialize;

use crate::cli::ThreadsArgs;
use crate::draw::mix;
use crate::error::{Result, refuse};
use crate::parts::{Creates, NOW, Source, cell, failed, operation};
use crate::report::{Quantiles, times};

/// The creates of one thread that are on their way at once.
const ON_THEIR_WAY: usize = 64;
/// The calls of one thread that are timed, at most.
const TIMED: usize = 1 << 20;

/// What `threads` threads did together.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Raced {
    pub(crate) part: &'static str,
    pub(crate) threads: usize,
    /// The calls of all threads.
    pub(crate) per_second: f64,
    /// Of one call.
    pub(crate) us: Quantiles,
    /// The calls of the thread that did something else beside them.
    pub(crate) beside_per_second: Option<f64>,
}

/// Has `threads` threads call `work` with their number and round for `millis`, and one more call
/// `beside`, where there is one.
fn race(
    part: &'static str,
    threads: usize,
    millis: u64,
    work: impl Fn(usize, usize) + Sync,
    beside: Option<&(dyn Fn(usize) + Sync)>,
) -> Raced {
    let stop = AtomicBool::new(false);
    let others = AtomicU64::new(0);
    let began = Instant::now();
    let done: Vec<(usize, Vec<u64>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|thread| {
                let (stop, work) = (&stop, &work);
                scope.spawn(move || {
                    let mut times = Vec::with_capacity(TIMED);
                    let mut round = 0;
                    while !stop.load(Ordering::Relaxed) {
                        let began = Instant::now();
                        work(thread, round);
                        if times.len() < TIMED {
                            let took = began.elapsed().as_nanos();
                            times.push(u64::try_from(took).unwrap_or(u64::MAX));
                        }
                        round += 1;
                    }
                    (round, times)
                })
            })
            .collect();
        if let Some(beside) = beside {
            let (stop, others) = (&stop, &others);
            scope.spawn(move || {
                let mut round = 0;
                while !stop.load(Ordering::Relaxed) {
                    beside(round);
                    round += 1;
                }
                others.store(round as u64, Ordering::Relaxed);
            });
        }
        std::thread::sleep(Duration::from_millis(millis));
        stop.store(true, Ordering::Relaxed);
        workers
            .into_iter()
            .filter_map(|worker| worker.join().ok())
            .collect()
    });
    let seconds = began.elapsed().as_secs_f64();
    let calls: usize = done.iter().map(|(calls, _)| calls).sum();
    let times = done.into_iter().flat_map(|(_, times)| times).collect();
    Raced {
        part,
        threads,
        per_second: calls as f64 / seconds,
        us: Quantiles::of(times, 1e3).unwrap_or_default(),
        beside_per_second: beside.map(|_| others.load(Ordering::Relaxed) as f64 / seconds),
    }
}

/// Each thread chooses a node for a create, claims its room, and gives the oldest of its claims
/// back; beside them, reports that end the claims of a node.
fn ranks(args: &ThreadsArgs, raced: &mut Vec<Raced>) -> Result<()> {
    let creates = Creates::new()?;
    let settings = PlacementSettings::default();
    let (tried, board) = (BTreeSet::new(), FaultBoard::new());
    let (mut view, _) = cell(args.nodes as usize, 1, false)?;
    let list = view.nodes();
    let request = Arc::new(creates.request.clone());
    for threads in args.threads.iter().map(|threads| *threads as usize) {
        for reports in [false, true] {
            let claims = InFlightClaims::new();
            let held: Vec<Mutex<std::collections::VecDeque<_>>> =
                (0..threads).map(|_| Mutex::default()).collect();
            let work = |thread: usize, round: usize| {
                let operation = operation(round * threads + thread);
                let probe = Probe {
                    look: 0,
                    demand: creates.demand(operation),
                    tried: &tried,
                    carried: &[],
                    taken: None,
                };
                let lookup = Lookup {
                    board: &board,
                    claims: &claims,
                    settings: &settings,
                    now: NOW,
                };
                let reach = reach(Pressure::Low, 2, 2_048, &settings);
                let sample = sample(&list, &probe, &lookup, reach, AttemptSummary::default());
                let Selection::Candidates { immediate, .. } = sample.selection else {
                    return;
                };
                let Some(best) = immediate.first() else {
                    return;
                };
                claims.claim(best.node(), operation, Arc::clone(&request), None, NOW);
                let mut held = held[thread].lock();
                held.push_back((best.node().clone(), operation));
                if held.len() > ON_THEIR_WAY
                    && let Some((node, operation)) = held.pop_front()
                {
                    claims.release(&node, operation);
                }
            };
            let report = |round: usize| {
                let node = &list[mix(round as u64) as usize % list.len()];
                claims.settle(&node.key, 1, NOW);
            };
            let part = if reports {
                "rank beside reports"
            } else {
                "rank"
            };
            let beside: Option<&(dyn Fn(usize) + Sync)> =
                if reports { Some(&report) } else { None };
            raced.push(race(part, threads, args.millis, work, beside));
        }
    }
    Ok(())
}

/// Each thread reserves a sandbox of the one key every node holds, and gives it back; beside
/// them, reports of a stock that changed.
fn takes(args: &ThreadsArgs, raced: &mut Vec<Raced>) -> Result<()> {
    let (mut view, _) = cell(args.nodes as usize, 1, false)?;
    let list = view.nodes();
    let Some(tenant) = TenantId::from_value(1) else {
        return refuse("a tenant", "one is no value of a tenant");
    };
    let text = WarmKeyText::parse("k1").map_err(failed("naming a stock"))?;
    let key: StockKey = (tenant, text);
    let faults = FaultBoard::new();
    let board = TakeBoard::new();
    let pulses: Vec<Pulse> = list.iter().map(|_| Pulse::new(NOW)).collect();
    let publish = |at: usize, ready: u64| {
        let stock = WarmStock {
            ready,
            creating: 0,
            oldest_ready_age_secs: None,
        };
        let view = StockView {
            pulse: pulses[at].clone(),
            quiet_after_ms: 7_500,
            silent_after_ms: 15_000,
            stock: [(key.clone(), stock)].into_iter().collect(),
            draining: false,
            pressure: PressureLevel::Normal,
            traffic_degraded: false,
        };
        board.publish(&list[at].key, view);
    };
    for (at, pulse) in pulses.iter().enumerate() {
        board.open(list[at].key.clone(), pulse.clone());
        publish(at, 1_000);
    }
    let work = |thread: usize, round: usize| {
        let operation = operation(round * 64 + thread);
        let reserved = board.reserve(&faults, &key, &operation, &[], NOW);
        if let Some(reserved) = black_box(reserved) {
            board.answered(&faults, reserved, TakeAnswer::NotSent, NOW);
        }
    };
    let report = |round: usize| {
        publish(
            mix(round as u64) as usize % list.len(),
            1_000 + round as u64 % 7,
        );
        // The reports of a second in which every node's stock changed twice in a beat.
        std::thread::sleep(Duration::from_micros(500));
    };
    for threads in args.threads.iter().map(|threads| *threads as usize) {
        raced.push(race("take", threads, args.millis, work, None));
        raced.push(race(
            "take beside reports",
            threads,
            args.millis,
            work,
            Some(&report),
        ));
    }
    let count = |_: usize, _: usize| {
        black_box(board.count(&key, NOW));
    };
    raced.push(race("count a key's stock", 1, args.millis, count, None));
    Ok(())
}

/// A node of the bench as its channel's reader holds it, and what it read that the view has not
/// taken.
struct Channel {
    source: Source,
    waiting: Option<Update>,
}

/// Each thread is the reader of its own share of the channels: it reads reports that move one
/// tenant and leaves what they made. One more thread has the view take it, as the worker does.
fn reports(args: &ThreadsArgs, raced: &mut Vec<Raced>) -> Result<()> {
    /// The reports of each node, made before they are timed.
    const REPORTS: usize = 4;
    for threads in args.threads.iter().map(|threads| *threads as usize) {
        let (mut view, mut sources) = cell(args.nodes as usize, args.tenants, false)?;
        // Each node's reports stay in order: all of them are of one thread's share.
        let mut shares: Vec<Vec<_>> = (0..threads).map(|_| Vec::new()).collect();
        for _ in 0..REPORTS {
            for (at, source) in sources.iter_mut().enumerate() {
                shares[at % threads].push((at, source.moved()?));
            }
        }
        let channels: Vec<Mutex<Channel>> = sources
            .into_iter()
            .map(|source| {
                Mutex::new(Channel {
                    source,
                    waiting: None,
                })
            })
            .collect();
        let (inbox, arrived) = std::sync::mpsc::channel::<usize>();
        let began = Instant::now();
        let (times, read_in, taken) = std::thread::scope(|scope| {
            let channels = &channels;
            let readers: Vec<_> = shares
                .into_iter()
                .map(|share| {
                    let inbox = inbox.clone();
                    scope.spawn(move || {
                        let mut times = Vec::with_capacity(share.len());
                        for (at, report) in share {
                            let began = Instant::now();
                            let mut channel = channels[at].lock();
                            if let Ok(Read::Update(update)) = channel.source.reader.read(&report) {
                                let older = channel.waiting.take();
                                if older.is_none() {
                                    let _ = inbox.send(at);
                                }
                                channel.waiting = Some(match older {
                                    Some(older) => older.then(update),
                                    None => update,
                                });
                            }
                            drop(channel);
                            let took = began.elapsed().as_nanos();
                            times.push(u64::try_from(took).unwrap_or(u64::MAX));
                        }
                        times
                    })
                })
                .collect();
            drop(inbox);
            let applier = scope.spawn(|| {
                let mut taken = 0usize;
                for at in arrived {
                    let mut channel = channels[at].lock();
                    let (update, pulse) = (channel.waiting.take(), channel.source.pulse.clone());
                    let key = channel.source.key.clone();
                    drop(channel);
                    if let (Some(update), Some(pulse)) = (update, pulse) {
                        taken += usize::from(view.put(&key, &pulse, update, NOW));
                    }
                }
                taken
            });
            let times: Vec<u64> = readers
                .into_iter()
                .filter_map(|reader| reader.join().ok())
                .flatten()
                .collect();
            let read_in = began.elapsed().as_secs_f64();
            (times, read_in, applier.join().unwrap_or_default())
        });
        raced.push(Raced {
            part: "report",
            threads,
            per_second: times.len() as f64 / read_in,
            us: Quantiles::of(times, 1e3).unwrap_or_default(),
            beside_per_second: Some(taken as f64 / began.elapsed().as_secs_f64()),
        });
    }
    Ok(())
}

/// What the threads did, part by part.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct ThreadsReport {
    pub(crate) nodes: u32,
    pub(crate) raced: Vec<Raced>,
}

impl Figures for ThreadsReport {
    fn figures(&self, metrics: &mut Metrics) {
        for of in &self.raced {
            let name = format!("{}/{}", of.part, of.threads);
            metrics.higher(format!("{name}/rate"), Some(of.per_second), "1/s");
            times(metrics, &name, &of.us, "us");
            metrics.higher(format!("{name}/beside"), of.beside_per_second, "1/s");
        }
    }
}

impl ThreadsReport {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{} nodes\npart                  threads   calls a second   p50 / p99 us   beside, a second",
            self.nodes
        );
        for of in &self.raced {
            let beside = of
                .beside_per_second
                .map(|calls| format!("{calls:.0}"))
                .unwrap_or_default();
            text.push_str(&format!(
                "\n{:20} {:8} {:16.0}   {:6.2} / {:6.2}   {beside}",
                of.part, of.threads, of.per_second, of.us.p50, of.us.p99,
            ));
        }
        text
    }
}

pub(crate) fn run(args: &ThreadsArgs) -> Result<ThreadsReport> {
    if args.nodes == 0 || args.threads.contains(&0) || args.tenants == 0 {
        return refuse("--nodes, --threads, --tenants", "none may be zero");
    }
    let mut raced = Vec::new();
    ranks(args, &mut raced)?;
    takes(args, &mut raced)?;
    reports(args, &mut raced)?;
    Ok(ThreadsReport {
        nodes: args.nodes,
        raced,
    })
}

#[cfg(test)]
#[path = "threads.test.rs"]
mod tests;
