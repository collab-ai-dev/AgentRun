//! Work on one image that several threads share: a decode of a template's disk, the copy of a
//! disk into a file of this node.
//!
//! A job is its caller's thread and the helpers that are free when it begins. The helpers are the
//! node's: a quarter of its CPUs for all such jobs together, so that a burst of starts keeps the
//! rest.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use agentrun_cow::delta::BLOCK;

use crate::error::{EngineError, Result};

/// The bytes that a job reads and writes at once.
pub(crate) const CHUNK: u64 = 1 << 20;

/// The threads that one job has at most.
pub(crate) const THREADS: usize = 8;

/// The places of the threads that work beside their callers' own, for all jobs of the node together.
static HELPERS: LazyLock<AtomicUsize> = LazyLock::new(|| {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    AtomicUsize::new(image_helpers(cpus))
});

/// The threads that help with images on a node of `cpus` CPUs.
pub fn image_helpers(cpus: usize) -> usize {
    cpus / 4
}

/// A place among [`HELPERS`].
struct Helper;

impl Helper {
    /// A place, where one is free: nobody waits for one.
    fn take() -> Option<Helper> {
        HELPERS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |free| {
                free.checked_sub(1)
            })
            .ok()
            .map(|_| Helper)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        HELPERS.fetch_add(1, Ordering::AcqRel);
    }
}

/// A stretch of a disk, in bytes, and what its job has to know of it.
pub(crate) type Stretch<K> = (Range<u64>, K);

/// `stretches` of a disk, which lie in its order, in pieces of at most [`CHUNK`] bytes and batches of
/// about as many. Pieces that lie side by side are one thread's, since the encoded blocks they lie in
/// are often the same; no block of the disk is in two batches.
pub(crate) fn batches<K: Copy>(
    stretches: impl Iterator<Item = Stretch<K>>,
) -> Vec<Vec<Stretch<K>>> {
    let mut batches: Vec<Vec<Stretch<K>>> = Vec::new();
    let mut bytes = CHUNK;
    let mut last_block = None;
    for (stretch, kept) in stretches {
        let mut at = stretch.start;
        while at < stretch.end {
            // Cut where a block ends, whatever the stretch begins at.
            let end = stretch.end.min((at / CHUNK + 1) * CHUNK);
            if bytes >= CHUNK && last_block != Some(at / BLOCK) {
                batches.push(Vec::new());
                bytes = 0;
            }
            bytes += end - at;
            last_block = Some((end - 1) / BLOCK);
            if let Some(batch) = batches.last_mut() {
                batch.push((at..end, kept));
            }
            at = end;
        }
    }
    batches
}

/// Has `work` done for each of `batches`, each by one thread: the caller's, and as many helpers as
/// there are places for, up to [`THREADS`] in all. The first failure ends the others after the batch
/// they are at.
pub(crate) fn share_out<T: Sync>(
    batches: &[T],
    work: impl Fn(&mut dyn Iterator<Item = &T>) -> Result<()> + Sync,
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let run = || {
        let mut own = std::iter::from_fn(|| {
            if failed.load(Ordering::Acquire) {
                return None;
            }
            batches.get(next.fetch_add(1, Ordering::AcqRel))
        });
        work(&mut own).inspect_err(|_| failed.store(true, Ordering::Release))
    };
    std::thread::scope(|scope| {
        let helpers: Vec<_> = (1..THREADS.min(batches.len()))
            .map_while(|_| Helper::take())
            .map_while(|place| {
                let help = || {
                    let _place = place;
                    run()
                };
                // One that does not start leaves its share to the others.
                std::thread::Builder::new()
                    .name("image-work".to_owned())
                    .spawn_scoped(scope, help)
                    .ok()
            })
            .collect();
        let mut ended = run();
        for helper in helpers {
            let helped = helper.join().unwrap_or_else(|_| {
                Err(EngineError::Io {
                    what: "work on an image",
                    path: PathBuf::new(),
                    error: std::io::Error::other("a helping thread panicked"),
                    location: snafu::location!(),
                })
            });
            ended = ended.and(helped);
        }
        ended
    })
}

#[cfg(test)]
#[path = "shared_work.test.rs"]
mod tests;
