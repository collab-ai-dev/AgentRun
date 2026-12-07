//! A memory device's playback: the plan of image pages a restore over the device fetches behind
//! its guest, and the prefault that reads the plan through the device.
//!
//! - **The plan** is the spec's choice over the chain: its recorded order (the document's
//!   prefetch list), the newest generation's data runs, or the first where it holds runs, cut at
//!   the spec's budget. A part device's plan is clipped to the part and read at its packed pages.
//!   A device a recorder founds, and one a replacement takes back, play back nothing.
//! - **The prefault** reads the plan through the block device once the device is up, before the
//!   VMM restores: buffered 1 MiB reads into a buffer it discards, so each read fetches its bytes
//!   through the device's backing and leaves them in the device's page cache, where the guest's
//!   faults find them. Reads of one device in flight are bounded so the guests' faults always
//!   find half its tags free, and the node's reads by the node's bound, both waited on in arrival
//!   order. A prefault is only an optimisation: the first read that fails ends it with a warning,
//!   and the guest fills a fault at a time what it did not fill.

use std::fs::File;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_artifact_format::{MemoryChainDocument, PAGE_SIZE};
use agentrun_pager::{
    FairPermits, GenerationChain, PackedRanges, Playback, PrefaultLimit, playback_plan,
    prefault_read, prefault_reads,
};

use crate::records::backing::{MemoryBackingSpec, Playback as SpecPlayback};

/// `remote.prefault_threads`: the reads one device's prefault keeps in flight at most.
pub const PREFAULT_THREADS: u32 = 8;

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

/// The image pages a device founded over `chain` (the chain, or a part's window of it) plays
/// back, in plan order. `plays_back` is false for a device a replacement takes back.
pub fn plan(
    spec: &MemoryBackingSpec,
    document: &MemoryChainDocument,
    chain: &GenerationChain,
    plays_back: bool,
) -> Vec<Range<u64>> {
    playback_plan(
        mode(spec.playback),
        chain,
        &document.prefetch,
        spec.playback_budget_pages.div_ceil(PAGES_PER_MIB),
        plays_back,
    )
}

/// What the plan of a device founded over `document` plays back, as its log names it: the
/// recorded order where the spec takes it and the document holds one, else the newest
/// generation's data.
pub fn order(spec: &MemoryBackingSpec, document: &MemoryChainDocument) -> &'static str {
    match (mode(spec.playback), document.prefetch.is_empty()) {
        (Playback::Off, _) => "off",
        (Playback::NewestGeneration, _) | (Playback::RecordedOrNewest, true) => "newest_generation",
        (Playback::Recorded, _) | (Playback::RecordedOrNewest, false) => "recorded",
    }
}

/// The device byte ranges the prefault of `plan` reads, in plan order.
pub fn reads(plan: &[Range<u64>], packed: Option<&PackedRanges>) -> Vec<Range<u64>> {
    prefault_reads(plan, packed)
}

/// What a prefault did.
#[derive(Debug, Default)]
pub struct Prefaulted {
    /// The reads that completed.
    pub reads: usize,
    /// Their bytes.
    pub bytes: u64,
    /// The failure that ended it, where one did.
    pub failed: Option<std::io::Error>,
}

/// Reads `reads` of the device open as `device`, at most `limit.per_device` at once and under a
/// permit of `node` each, on threads of their own that end with the plan or its first failure.
pub fn prefault(
    device: &File,
    reads: &[Range<u64>],
    limit: PrefaultLimit,
    node: &Arc<FairPermits>,
) -> Prefaulted {
    let next = AtomicUsize::new(0);
    let per_device = FairPermits::new(limit.per_device);
    let failed = parking_lot::Mutex::new(None);
    let done = AtomicUsize::new(0);
    let bytes = std::sync::atomic::AtomicU64::new(0);
    let threads = usize::try_from(limit.per_device)
        .unwrap_or(1)
        .clamp(1, reads.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    if failed.lock().is_some() {
                        return;
                    }
                    let Some(range) = reads.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        return;
                    };
                    match prefault_read(device, range.clone(), node, &per_device) {
                        Ok(()) => {
                            done.fetch_add(1, Ordering::Relaxed);
                            bytes.fetch_add(range.end - range.start, Ordering::Relaxed);
                        }
                        Err(error) => {
                            failed.lock().get_or_insert(error);
                            return;
                        }
                    }
                }
            });
        }
    });
    Prefaulted {
        reads: done.into_inner(),
        bytes: bytes.into_inner(),
        failed: failed.into_inner(),
    }
}

/// Starts the prefault of `reads` of the device `device`, which play back `order`, on a thread of
/// its own; it logs how it ended. A device whose plan is empty starts none.
pub fn start(
    backing: u64,
    order: &'static str,
    device: File,
    reads: Vec<Range<u64>>,
    limit: PrefaultLimit,
    node: Arc<FairPermits>,
) {
    if reads.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("memory-prefault".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            let prefaulted = prefault(&device, &reads, limit, &node);
            let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            match prefaulted.failed {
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
        });
    if let Err(error) = spawned {
        tracing::warn!(backing, %error, "no thread prefaults a memory device");
    }
}

#[cfg(test)]
#[path = "playback.test.rs"]
mod tests;
