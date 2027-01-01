//! The read engine alone: brokers over an origin that answers each request after a set delay and
//! then sends its bytes, at once or over a line that all its answers share. With `--stop-one-in`
//! the origin is one of HTTP on this host, asked by the client that the process asks its own with,
//! and one answer in so many stops amid the bytes that its read waits for.
//!
//! - `far`: each read asks for bytes that no broker holds, far from every other read.
//! - `row`: each thread reads an object of its own from its start to its end.
//! - `crowd`: every thread reads the same bytes, which one fetch answers.
//! - `held`: bytes that an earlier read left in the cache.
//! - `fill`: pieces that no guest waits for, as a fill of an object fetches them.
//! - `beside`: the reads of `far` while fills go on behind them.
//!
//! The settings that the engine and its brokers have are options here, each with the process's own
//! default: a run states what one value costs, and two runs what another one would.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_artifact_format::ObjectName;
use agentrun_bench::levels::error::{Result, UsageSnafu};
use agentrun_identity::ObjectDigest;
use agentrun_origin::{ClientSettings, FirstByteTimes, OriginClient};
use agentrun_remote_reads::{
    BoxFuture, BrokerConfig, BrokerSettings, ChunkStore, Engine, EngineSettings, FetchRequest,
    ObjectRef, ObjectStorageAuth, ObjectStorageSource, RangeBroker, ReadKind, RemoteSource,
    SourceBody, SourceFailure, SourceKind, SparseCache, SplitMix64,
};
use bytes::Bytes;
use parking_lot::Mutex;
use snafu::ensure;

use crate::cell::{Cell, Named, fail, together};
use crate::stopping::Stopping;

#[derive(Clone, Debug, clap::Args)]
pub struct Args {
    /// How long the origin takes until its first byte, in milliseconds.
    #[arg(long, default_value_t = 5)]
    delay_ms: u64,
    /// The bytes of one read, in KiB: a multiple of 4.
    #[arg(long, default_value_t = 64)]
    read_kib: usize,
    /// The reads of each step.
    #[arg(long, default_value_t = 1_024)]
    reads: usize,
    /// The threads that read at once.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 8])]
    threads: Vec<usize>,
    /// What is read, and how.
    #[arg(long, value_delimiter = ',', default_values_t = [Step::Far, Step::Row, Step::Crowd, Step::Held])]
    steps: Vec<Step>,
    /// What the origin's line carries in a second, all answers together, in MiB; without it an
    /// answer's bytes come at once.
    #[arg(long)]
    line_mib: Option<u64>,
    /// One request in so many is answered late.
    #[arg(long, requires = "late_ms")]
    late_one_in: Option<u64>,
    /// How long a late answer takes until its first byte, in milliseconds.
    #[arg(long, requires = "late_one_in")]
    late_ms: Option<u64>,
    /// One answer in so many stops and says nothing more, when half of a read's bytes are there.
    #[arg(long, conflicts_with_all = ["line_mib", "late_one_in"])]
    stop_one_in: Option<u64>,
    /// The fills that run at once.
    #[arg(long, default_value_t = 32)]
    fills: usize,
    /// The bytes of one piece of a fill, in KiB: a power of two from 4 to 4096.
    #[arg(long, default_value_t = 1_024)]
    fill_kib: usize,
    #[command(flatten)]
    chosen: Chosen,
}

/// What is read, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Step {
    Far,
    Row,
    Crowd,
    Held,
    Fill,
    Beside,
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Step::Far => "far",
            Step::Row => "row",
            Step::Crowd => "crowd",
            Step::Held => "held",
            Step::Fill => "fill",
            Step::Beside => "beside",
        })
    }
}

/// The settings that a run gives in place of the process's own.
#[derive(Clone, Debug, clap::Args)]
struct Chosen {
    /// The window that a first miss of a disk widens to, in KiB.
    #[arg(long)]
    first_window_kib: Option<u64>,
    /// The longest window that a row of reads widens to, in KiB
    /// (`remote_read.stream.max_window_bytes`).
    #[arg(long)]
    window_kib: Option<u64>,
    /// The share of a window that is here before the next one is asked for
    /// (`remote_read.stream.readahead_percent`).
    #[arg(long)]
    readahead_percent: Option<u8>,
    /// The quantile of the first-byte times after which a silent read is asked again
    /// (`remote_read.hedge.quantile`).
    #[arg(long)]
    hedge_quantile: Option<f64>,
    /// No read is asked again (`remote_read.hedge.enabled = false`).
    #[arg(long)]
    no_hedge: bool,
    /// The requests that guests wait for in flight (`remote.demand_ceiling`).
    #[arg(long)]
    demand_ceiling: Option<usize>,
    /// The requests in flight that no guest waits for (`remote.background_budget`).
    #[arg(long)]
    background_budget: Option<usize>,
    /// The bytes of widened windows on the line, in MiB (`remote.window_budget_mib`).
    #[arg(long)]
    window_budget_mib: Option<u64>,
    /// The share of a request's time that its body may stay silent, in percent; 0 gives none up
    /// (`remote_read.body_stall_percent`).
    #[arg(long, requires = "stop_one_in")]
    body_stall_percent: Option<u32>,
}

impl Chosen {
    fn broker(&self) -> BrokerSettings {
        let mut settings = BrokerSettings::default();
        if let Some(window) = self.window_kib {
            settings.max_window_bytes = window << 10;
            settings.first_window_bytes = settings.first_window_bytes.min(window << 10);
        }
        if let Some(first) = self.first_window_kib {
            settings.first_window_bytes = first << 10;
        }
        if let Some(percent) = self.readahead_percent {
            settings.readahead_percent = percent;
        }
        settings.hedge = !self.no_hedge;
        settings
    }

    fn engine(&self) -> EngineSettings {
        let mut settings = EngineSettings::default();
        if let Some(quantile) = self.hedge_quantile {
            settings.hedge_quantile = quantile;
        }
        if let Some(ceiling) = self.demand_ceiling {
            settings.scheduler.demand_ceiling = ceiling;
        }
        if let Some(budget) = self.background_budget {
            settings.scheduler.background_budget = budget;
        }
        if let Some(budget) = self.window_budget_mib {
            settings.window_budget = budget << 20;
        }
        settings
    }

    fn client(&self) -> ClientSettings {
        let mut settings = ClientSettings::default();
        if let Some(percent) = self.body_stall_percent {
            settings.body_stall_percent = percent;
        }
        settings
    }
}

/// The origin of one step.
enum Origin {
    /// One in this process.
    Within(Arc<Slow>),
    /// One of HTTP that stops amid some answers, and the source that asks it.
    Stopping(Arc<Stopping>, Arc<ObjectStorageSource>),
}

impl Origin {
    fn source(&self) -> Arc<dyn RemoteSource> {
        match self {
            Origin::Within(slow) => Arc::clone(slow) as Arc<dyn RemoteSource>,
            Origin::Stopping(_, source) => Arc::clone(source) as Arc<dyn RemoteSource>,
        }
    }

    fn requests(&self) -> u64 {
        match self {
            Origin::Within(slow) => slow.requests.load(Ordering::Relaxed),
            Origin::Stopping(origin, _) => origin.requests(),
        }
    }
}

/// The bytes of one object. Far reads lie this far apart.
const OBJECT: usize = 64 << 20;
const MIB: usize = 1 << 20;

/// The bytes that an answer sends at a time, where it goes over a line.
const PIECE: usize = 64 << 10;
/// The first object that fills read: no guest's read is of it or of one after it.
const FILLED: usize = 1 << 20;

/// An origin that holds one content under many names.
#[derive(Debug)]
struct Slow {
    content: Bytes,
    delay: Duration,
    /// One answer in so many takes this long instead.
    late: Option<(u64, Duration)>,
    line: Option<Arc<Line>>,
    requests: AtomicU64,
    /// What the broker reads the silence of a read from.
    times: FirstByteTimes,
}

/// A line that every answer shares.
#[derive(Debug)]
struct Line {
    /// Bytes in a second.
    rate: f64,
    /// When all that is on it has arrived.
    free: Mutex<Instant>,
}

impl Line {
    /// Puts `bytes` on the line; answers when they arrive.
    fn carry(&self, bytes: usize) -> Instant {
        let mut free = self.free.lock();
        let takes = Duration::from_secs_f64(bytes as f64 / self.rate);
        *free = (*free).max(Instant::now()) + takes;
        *free
    }
}

/// What is left of an answer.
struct Answer {
    left: Bytes,
    line: Option<Arc<Line>>,
}

impl SourceBody for Answer {
    fn next(&mut self) -> BoxFuture<'_, std::result::Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move {
            if self.left.is_empty() {
                return Ok(None);
            }
            let Some(line) = &self.line else {
                return Ok(Some(std::mem::take(&mut self.left)));
            };
            let piece = self.left.split_to(self.left.len().min(PIECE));
            tokio::time::sleep_until(line.carry(piece.len()).into()).await;
            Ok(Some(piece))
        })
    }
}

impl RemoteSource for Slow {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn first_byte_times(&self) -> Option<&FirstByteTimes> {
        Some(&self.times)
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, std::result::Result<Box<dyn SourceBody>, SourceFailure>> {
        let number = self.requests.fetch_add(1, Ordering::Relaxed) + 1;
        let delay = match self.late {
            Some((one_in, late)) if number.is_multiple_of(one_in) => late,
            _ => self.delay,
        };
        Box::pin(async move {
            let asked = Instant::now();
            tokio::time::sleep(delay).await;
            self.times.record(asked.elapsed());
            let from = request.offset as usize;
            let left = self.content.slice(from..from + request.length as usize);
            let line = self.line.clone();
            Ok(Box::new(Answer { left, line }) as Box<dyn SourceBody>)
        })
    }
}

/// The name of the object of `number`: a name is enough here, since a broker checks no whole
/// object.
fn object(number: usize) -> ObjectRef {
    let name = ObjectDigest::of_bytes(&number.to_le_bytes());
    ObjectRef::new(ObjectName::Content(name), OBJECT as u64)
}

/// The origin that `args` ask for, which holds `content` under every name.
fn origin(args: &Args, content: &Bytes, runtime: &tokio::runtime::Runtime) -> Result<Origin> {
    let delay = Duration::from_millis(args.delay_ms);
    if let Some(one_in) = args.stop_one_in {
        // An answer is as long as its window, of which a read waits for its own bytes alone.
        let stops = (one_in, (args.read_kib << 10) / 2);
        let (origin, address) = Stopping::serve(runtime.handle(), content.clone(), delay, stops)?;
        let client = OriginClient::plain(args.chosen.client()).named("the origin's client")?;
        let url = format!("http://{address}");
        let source = ObjectStorageSource::new(client, &url, "", ObjectStorageAuth::None);
        return Ok(Origin::Stopping(origin, Arc::new(source)));
    }
    Ok(Origin::Within(Arc::new(Slow {
        content: content.clone(),
        delay,
        late: args
            .late_one_in
            .zip(args.late_ms.map(Duration::from_millis)),
        line: args.line_mib.map(|mib| {
            Arc::new(Line {
                rate: (mib << 20) as f64,
                free: Mutex::new(Instant::now()),
            })
        }),
        requests: AtomicU64::new(0),
        times: FirstByteTimes::new(),
    })))
}

pub fn run(args: &Args) -> Result<Vec<Cell>> {
    let read = args.read_kib << 10;
    ensure!(
        args.read_kib > 0 && args.read_kib.is_multiple_of(4) && read <= MIB,
        UsageSnafu {
            message: "--read-kib is a multiple of 4, at most 1024"
        }
    );
    let fill = args.fill_kib << 10;
    ensure!(
        args.fill_kib.is_power_of_two() && (4..=4096).contains(&args.fill_kib) && args.fills > 0,
        UsageSnafu {
            message: "--fill-kib is a power of two from 4 to 4096, and --fills at least 1"
        }
    );
    ensure!(
        [args.line_mib, args.late_one_in, args.stop_one_in]
            .iter()
            .all(|number| *number != Some(0)),
        UsageSnafu {
            message: "--line-mib, --late-one-in and --stop-one-in are at least 1"
        }
    );
    let mut rng = SplitMix64::new(1);
    let content: Vec<u8> = (0..OBJECT / 8)
        .flat_map(|_| rng.next_u64().to_le_bytes())
        .collect();
    let content = Bytes::from(content);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .named("the runtime")?;

    let mut cells = Vec::new();
    for &threads in &args.threads {
        for &step in &args.steps {
            // The guests' threads have no part in it.
            if step == Step::Fill && Some(&threads) != args.threads.first() {
                continue;
            }
            let dir = tempfile::tempdir().named("a directory for the cache")?;
            let origin = origin(args, &content, &runtime)?;
            let broker = RangeBroker::new(
                Engine::new(args.chosen.engine()),
                BrokerConfig {
                    settings: args.chosen.broker(),
                    complete: Vec::new(),
                    cache: Some(Arc::new(SparseCache::new(dir.path())) as Arc<dyn ChunkStore>),
                    sources: vec![origin.source()],
                    peers: None,
                },
                runtime.handle().clone(),
            )
            .named("a broker")?;
            let check = |number: usize, offset: usize| -> Result<()> {
                let mut buf = vec![0u8; read];
                broker
                    .read_blocking(&object(number), offset as u64, &mut buf, ReadKind::Guest)
                    .named("a read")?;
                if buf != content[offset..offset + read] {
                    return fail("a read", format!("wrong bytes at {offset} of {number}"));
                }
                Ok(())
            };
            // A row's reads go on from one another: each thread has its share of them.
            let row = (args.reads / threads.max(1)).clamp(1, OBJECT / read);
            let far = |number: usize| (number / 64, (number % 64) * MIB);
            let warm = |number: usize| -> Result<()> {
                let (of, at) = (number * fill / OBJECT, number * fill % OBJECT);
                let object = object(FILLED + of);
                let warmed = broker.warm_as(&object, at as u64, fill as u64, ReadKind::Fill);
                runtime.block_on(warmed).named("a fill")
            };
            let mut moved = (threads, read);
            let timed = match step {
                Step::Far => together(threads, args.reads, |number| {
                    let (object, offset) = far(number);
                    check(object, offset)
                }),
                Step::Row => together_in_rows(threads, row, |thread, at| check(thread, at * read)),
                Step::Crowd => together_in_rows(threads, args.reads.min(256), |_, at| {
                    let (object, offset) = far(at);
                    check(object, offset)
                }),
                Step::Held => {
                    check(0, 0)?;
                    together(threads, args.reads * 8, |_| check(0, 0))
                }
                Step::Fill => {
                    moved = (args.fills, fill);
                    together(args.fills, (args.reads * read / fill).max(args.fills), warm)
                }
                Step::Beside => {
                    let over = AtomicBool::new(false);
                    // Each fill goes on from piece to piece until the guests have read.
                    let fills = |lane: usize| {
                        (lane..)
                            .step_by(args.fills)
                            .take_while(|_| !over.load(Ordering::Relaxed))
                            .try_for_each(warm)
                    };
                    std::thread::scope(|scope| {
                        let filling = scope.spawn(|| together(args.fills, args.fills, fills));
                        let read = together(threads, args.reads, |number| {
                            let (object, offset) = far(number);
                            check(object, offset)
                        });
                        over.store(true, Ordering::Relaxed);
                        let filled = filling.join();
                        filled.unwrap_or_else(|_| fail("the fills", "they panicked"))?;
                        read
                    })
                }
            };
            let (each, all) = timed?;
            let (at_once, bytes) = moved;
            let cell = Cell::of(step.to_string(), at_once, &each, all)
                .moving(bytes as u64)
                .asking(origin.requests());
            cells.push(cell);
        }
    }
    Ok(cells)
}

/// Has each of `threads` threads do `step` for its own numbers from 0 to `count`, in order.
fn together_in_rows(
    threads: usize,
    count: usize,
    step: impl Fn(usize, usize) -> Result<()> + Sync,
) -> Result<(Vec<Duration>, Duration)> {
    let begun = std::time::Instant::now();
    let step = &step;
    let each = std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads.max(1))
            .map(|thread| {
                scope.spawn(move || {
                    (0..count)
                        .map(|at| {
                            let started = std::time::Instant::now();
                            step(thread, at).map(|()| started.elapsed())
                        })
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();
        running
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| fail("a reader", "it panicked"))
            })
            .collect::<Result<Vec<_>>>()
    })?;
    Ok((each.concat(), begun.elapsed()))
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
