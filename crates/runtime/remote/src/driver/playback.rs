//! A memory device's playback: the plan of image pages a restore over the device fetches behind
//! its guest, and the prefault that reads the plan through the device.
//!
//! - **The plan** is the spec's choice over the chain: its recorded order (the first reads that
//!   the spec names, else the document's prefetch list), the newest generation's data runs, or
//!   the first where it holds runs, cut at the spec's budget. A part device's plan is clipped to the part and read at its packed pages.
//!   A device a recorder founds, and one a replacement takes back, play back nothing.
//! - **The fetch** starts as the device's source opens, before the device is up: the prefault's
//!   reads named in object space (a generation's data runs lie end to end there, where zero
//!   pages part them on the device), joined where they touch, in whatever order the plan names
//!   them, into whole chunks up to 4 MiB, the plan's first read first, and warmed into the
//!   sparse cache in the Startup class as many at once as the scheduler's background budget
//!   allows, copying nothing out. Each read is marked landed as its warms end, failed or not,
//!   and every read as the fetch ends or is dropped; a device that does not come up drops it.
//! - **The prefault** reads the plan through the block device once the device is up, before the
//!   VMM restores, each read once it has landed, in the order reads land and the rest in plan
//!   order once the fetch ends: buffered 1 MiB reads into a buffer it discards, so each read
//!   leaves its bytes in the device's page cache, where the guest's faults find them. Every
//!   device's reads run on the node's prefault pool (at most 32 threads, each with one buffer,
//!   ended after 2 s idle); one device's reads in flight are bounded so the guests' faults always
//!   find half its tags free, its permit taken before a place in the pool, both handed on in
//!   arrival order. It ends the fetch as it ends. A prefault is only an optimisation: the first
//!   read that fails ends it with a warning, and the guest fills a fault at a time what it did
//!   not fill.

use std::borrow::Cow;
use std::io;
use std::ops::Range;
use std::sync::Arc;

use agentrun_artifact_format::{MemoryChainDocument, PAGE_SIZE, PageRun};
use agentrun_layer_codec::ByteSource;
pub use agentrun_pager::Prefaulted;
use agentrun_pager::{
    DataReader, DeviceSource, GenerationChain, LARGEST_WARM, Landed, PackedRanges, Playback,
    PlaybackFetch, PrefaultDevice, PrefaultLimit, PrefaultPool, PrefaultStop, join_warms,
    playback_plan, playback_plan_below, prefault_device, prefault_reads,
};
use agentrun_remote_reads::SettlingHold;
use agentrun_ublk::BlockFile;

use crate::records::backing::{MemoryBackingSpec, Playback as SpecPlayback};

/// The reads one device's prefault keeps in flight at most.
pub const PREFAULT_THREADS: u32 = 8;
/// The stack of a thread that plays a memory device back: each device has one while it does.
pub const PLAYBACK_STACK: usize = 512 << 10;

/// The pages of one MiB.
const PAGES_PER_MIB: u64 = (1 << 20) / PAGE_SIZE;

/// The pager's playback the spec names; a value this process does not know plays nothing back.
fn mode(playback: SpecPlayback) -> Playback {
    match playback {
        SpecPlayback::Off | SpecPlayback::Unknown => Playback::Off,
        SpecPlayback::NewestGeneration => Playback::NewestGeneration,
        SpecPlayback::Recorded => Playback::Recorded,
        SpecPlayback::RecordedOrNewest => Playback::RecordedOrNewest,
    }
}

/// The recorded order of a device founded over `document`: the first reads that the spec names,
/// else the document's.
fn recorded<'a>(spec: &MemoryBackingSpec, document: &'a MemoryChainDocument) -> Cow<'a, [PageRun]> {
    if spec.first_reads.is_empty() {
        Cow::Borrowed(&document.prefetch)
    } else {
        Cow::Owned(super::shared::page_runs(&spec.first_reads))
    }
}

/// The image pages a device founded over `chain` (the chain, or a part's window of it) plays
/// back, in plan order; `part` is what a part above it presents, for the device below one.
/// `plays_back` is false for a device a replacement takes back.
pub fn plan(
    spec: &MemoryBackingSpec,
    document: &MemoryChainDocument,
    chain: &GenerationChain,
    part: Option<&GenerationChain>,
    plays_back: bool,
) -> Vec<Range<u64>> {
    let (mode, prefetch) = (mode(spec.playback), &*recorded(spec, document));
    let budget_mib = spec.playback_budget_pages.div_ceil(PAGES_PER_MIB);
    match part {
        Some(part) if plays_back => playback_plan_below(mode, chain, part, prefetch, budget_mib),
        _ => playback_plan(mode, chain, prefetch, budget_mib, plays_back),
    }
}

/// The name of a plan that is the reads that an earlier guest was recorded with.
pub const RECORDED: &str = "recorded";

/// What the plan of a device founded over `document` plays back, as its log names it: the
/// recorded order where the spec takes it and there is one, else the newest
/// generation's data.
pub fn order(spec: &MemoryBackingSpec, document: &MemoryChainDocument) -> &'static str {
    match (mode(spec.playback), recorded(spec, document).is_empty()) {
        (Playback::Off, _) => "off",
        (Playback::NewestGeneration, _) | (Playback::RecordedOrNewest, true) => "newest_generation",
        (Playback::Recorded, _) | (Playback::RecordedOrNewest, false) => RECORDED,
    }
}

/// The device byte ranges the prefault of `plan` reads, in plan order.
pub fn reads(plan: &[Range<u64>], packed: Option<&PackedRanges>) -> Vec<Range<u64>> {
    prefault_reads(plan, packed)
}

/// Starts the fetch of `reads` of `source` through `reader` on `runtime`, at most `at_once`
/// warms at a time; none for an empty plan.
pub fn fetch<S>(
    source: &Arc<DeviceSource<S>>,
    reader: Arc<dyn DataReader>,
    reads: &[Range<u64>],
    at_once: usize,
    runtime: &tokio::runtime::Handle,
) -> Option<PlaybackFetch>
where
    S: ByteSource + Send + Sync + 'static,
{
    if reads.is_empty() {
        return None;
    }
    let named: Vec<_> = reads
        .iter()
        .map(|read| source.object_ranges(read.start, read.end - read.start))
        .collect();
    let warms = join_warms(
        &named,
        |generation| source.object_size(generation),
        LARGEST_WARM,
    );
    Some(PlaybackFetch::start(
        Arc::clone(source),
        reader,
        reads.len(),
        warms,
        at_once,
        runtime,
    ))
}

/// A started device's block device, open for its prefault.
#[derive(Debug)]
pub struct Block(pub BlockFile);

impl PrefaultDevice for Block {
    fn read_range(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        self.0.read_exact_at(buf, offset)
    }
}

/// Reads `reads` of the device open as `device` on the node's `pool`, each once `landed` says
/// its bytes have landed (in the order they land; in plan order where no fetch runs), at most
/// `limit.per_device` at once, ending at the first failure or by `stop`. Blocking.
pub fn prefault(
    device: &Arc<dyn PrefaultDevice>,
    reads: &[Range<u64>],
    limit: PrefaultLimit,
    pool: &Arc<PrefaultPool>,
    landed: Option<&Landed>,
    stop: &PrefaultStop,
) -> Prefaulted {
    prefault_device(device, reads, limit.per_device, pool, landed, stop)
}

/// Starts the prefault of `reads` of the device `device`, which play back `order`, on a thread of
/// its own, behind `fetch` where one runs (its runtime waits for the fetch's end); it ends the
/// fetch as it ends, lets `hold` go, and logs how both ended. Answers what ends it early, which
/// the device's stop needs; none for a device whose plan is empty, which starts none.
#[allow(clippy::too_many_arguments)]
pub fn start(
    backing: u64,
    order: &'static str,
    device: BlockFile,
    reads: Vec<Range<u64>>,
    limit: PrefaultLimit,
    pool: Arc<PrefaultPool>,
    fetch: Option<(PlaybackFetch, tokio::runtime::Handle)>,
    hold: Option<SettlingHold>,
) -> Option<PrefaultStop> {
    if reads.is_empty() {
        return None;
    }
    let landed = fetch.as_ref().map(|(fetch, _)| Arc::clone(fetch.landed()));
    let stop = PrefaultStop::new(landed.clone());
    let ended = stop.clone();
    let spawned = std::thread::Builder::new()
        .name("memory-prefault".into())
        .stack_size(PLAYBACK_STACK)
        .spawn(move || {
            let started = std::time::Instant::now();
            let device: Arc<dyn PrefaultDevice> = Arc::new(Block(device));
            let prefaulted = prefault(&device, &reads, limit, &pool, landed.as_deref(), &ended);
            // A device that stops waits for this open. The close of another one may wait for the
            // guests' reads, so it comes last.
            let device = (!prefaulted.stopped).then_some(device);
            let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            if let Some((fetch, runtime)) = fetch {
                if prefaulted.stopped {
                    drop(fetch);
                } else if prefaulted.failed.is_none() {
                    // Every read landed: every warm has ended, so this waits for nothing.
                    let fetched = runtime.block_on(fetch.finish());
                    log_fetch(backing, &fetched);
                } else {
                    // The fetch is ended unfinished; a warm that failed before names the cause
                    // the guest's reads of its bytes will meet.
                    if let Some(error) = fetch.first_failure() {
                        tracing::warn!(
                            backing,
                            %error,
                            "a memory device's fetch had warms that failed before its prefault stopped"
                        );
                    }
                    drop(fetch);
                }
            }
            match prefaulted.failed {
                None if prefaulted.stopped => tracing::debug!(
                    backing,
                    order,
                    reads = prefaulted.reads,
                    of = reads.len(),
                    took_ms,
                    "a memory device's prefault ended with its device"
                ),
                None => tracing::info!(
                    backing,
                    order,
                    reads = prefaulted.reads,
                    bytes = prefaulted.bytes,
                    took_ms,
                    "a memory device's prefault ended"
                ),
                Some(error) => tracing::warn!(
                    backing,
                    order,
                    reads = prefaulted.reads,
                    of = reads.len(),
                    %error,
                    took_ms,
                    "a memory device's prefault stopped: the guest faults in the rest"
                ),
            }
            // Fills of the chain's objects wait no longer.
            drop(hold);
            drop(device);
        });
    match spawned {
        Ok(_) => Some(stop),
        Err(error) => {
            tracing::warn!(backing, %error, "no thread prefaults a memory device");
            None
        }
    }
}

/// Logs how a device's fetch ended; a failed warm's log carries its whole error chain.
fn log_fetch(backing: u64, fetched: &agentrun_pager::Fetched) {
    match &fetched.first_failure {
        None => tracing::info!(
            backing,
            warms = fetched.warms,
            bytes = fetched.bytes,
            "a memory device's fetch ended"
        ),
        Some(error) => tracing::warn!(
            backing,
            warms = fetched.warms,
            failed = fetched.failed,
            bytes = fetched.bytes,
            error = %error,
            "a memory device's fetch ended with warms that failed: the prefault reads their bytes itself"
        ),
    }
}

#[cfg(test)]
#[path = "playback.test.rs"]
mod tests;
