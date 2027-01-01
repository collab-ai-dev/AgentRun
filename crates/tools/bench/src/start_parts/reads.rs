//! The read engine alone: brokers over an origin that answers each request after a set delay and
//! then sends its bytes at once.
//!
//! - `far`: each read asks for bytes that no broker holds, far from every other read.
//! - `row`: each thread reads an object of its own from its start to its end.
//! - `crowd`: every thread reads the same bytes, which one fetch answers.
//! - `held`: bytes that an earlier read left in the cache.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_bench::levels::error::{Result, UsageSnafu};
use agentrun_identity::ObjectDigest;
use agentrun_remote_reads::{
    BoxFuture, BrokerConfig, BrokerSettings, ChunkStore, Engine, EngineSettings, FetchRequest,
    ObjectRef, RangeBroker, ReadKind, RemoteSource, SourceBody, SourceFailure, SourceKind,
    SparseCache, SplitMix64,
};
use bytes::Bytes;
use snafu::ensure;

use crate::cell::{Cell, Named, fail, together};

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
    /// The longest window that a row of reads widens to, in KiB; the engine's own without it.
    #[arg(long)]
    window_kib: Option<u64>,
}

/// The bytes of one object. Far reads lie this far apart.
const OBJECT: usize = 64 << 20;
const MIB: usize = 1 << 20;

/// An origin that holds one content under many names.
#[derive(Debug)]
struct Slow {
    content: Bytes,
    delay: Duration,
    requests: AtomicU64,
}

struct Whole(Option<Bytes>);

impl SourceBody for Whole {
    fn next(&mut self) -> BoxFuture<'_, std::result::Result<Option<Bytes>, SourceFailure>> {
        let bytes = self.0.take();
        Box::pin(async move { Ok(bytes) })
    }
}

impl RemoteSource for Slow {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, std::result::Result<Box<dyn SourceBody>, SourceFailure>> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            tokio::time::sleep(self.delay).await;
            let from = request.offset as usize;
            let bytes = self.content.slice(from..from + request.length as usize);
            Ok(Box::new(Whole(Some(bytes))) as Box<dyn SourceBody>)
        })
    }
}

/// The name of the object of `number`: a name is enough here, since a broker checks no whole
/// object.
fn object(number: usize) -> ObjectRef {
    let name = ObjectDigest::of_bytes(&number.to_le_bytes());
    ObjectRef::new(ObjectName::Content(name), OBJECT as u64)
}

pub fn run(args: &Args) -> Result<Vec<Cell>> {
    let read = args.read_kib << 10;
    ensure!(
        args.read_kib > 0 && args.read_kib.is_multiple_of(4) && read <= MIB,
        UsageSnafu {
            message: "--read-kib is a multiple of 4, at most 1024"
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
    let mut settings = BrokerSettings::default();
    if let Some(window) = args.window_kib {
        settings.max_window_bytes = window << 10;
        settings.first_window_bytes = settings.first_window_bytes.min(window << 10);
    }

    let mut cells = Vec::new();
    for &threads in &args.threads {
        for step in ["far", "row", "crowd", "held"] {
            let dir = tempfile::tempdir().named("a directory for the cache")?;
            let source = Arc::new(Slow {
                content: content.clone(),
                delay: Duration::from_millis(args.delay_ms),
                requests: AtomicU64::new(0),
            });
            let broker = RangeBroker::new(
                Engine::new(EngineSettings::default()),
                BrokerConfig {
                    settings,
                    complete: Vec::new(),
                    cache: Some(Arc::new(SparseCache::new(dir.path())) as Arc<dyn ChunkStore>),
                    sources: vec![Arc::clone(&source) as Arc<dyn RemoteSource>],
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
            let timed = match step {
                "far" => together(threads, args.reads, |number| {
                    let (object, offset) = far(number);
                    check(object, offset)
                }),
                "row" => together_in_rows(threads, row, |thread, at| check(thread, at * read)),
                "crowd" => together_in_rows(threads, args.reads.min(256), |_, at| {
                    let (object, offset) = far(at);
                    check(object, offset)
                }),
                _ => {
                    check(0, 0)?;
                    together(threads, args.reads * 8, |_| check(0, 0))
                }
            };
            let (each, all) = timed?;
            let cell = Cell::of(step, threads, &each, all).moving(read as u64);
            eprintln!(
                "{step} by {threads}: {} reads, {} requests",
                cell.done,
                source.requests.load(Ordering::Relaxed)
            );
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
