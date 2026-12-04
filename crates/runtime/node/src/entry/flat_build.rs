//! The build of flat memory images, on a background loop of its own: the most wanted chain whose
//! objects the node holds whole is decoded by the remote process into the catalog's staging,
//! admitted by its bytes under `capacity.disk.evict_above`, watched every second for disk
//! pressure, described with its `read_first` and installed. One decode runs at a time, and only
//! where a remote process serves.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{GenerationData, MemoryChainDocument, PAGE_SIZE};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::jobs::{FlattenEnd, FlattenJob};
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::flat::{
    BuildEnd, DiskReading, DiskWatermarks, FlatEntry, GenerationNames, IMAGE_FILE, Installed,
    Wanted, read_first_of,
};
use crate::metrics::METRICS;

/// The period of the build's loop.
pub const FLAT_BUILD_TICK: Duration = Duration::from_secs(5);

/// How often a running decode's disk is looked at.
pub const FLATTEN_WATCH: Duration = Duration::from_secs(1);

/// The least room a running decode leaves in its output directory.
pub const FLATTEN_ROOM: u64 = 4 << 20;

/// What one pass of the build did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlatBuildReport {
    /// Chains due for a build.
    pub due: usize,
    /// Of those, the ones that could not run now.
    pub waiting: usize,
    /// Images decoded and installed.
    pub built: usize,
    /// Decodes that failed or were cancelled.
    pub failed: usize,
}

/// How one chain's build ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// An image of the chain is offered already.
    Offered,
    /// Decoded and installed.
    Installed,
    Waiting,
    Failed,
    Corrupt,
}

impl Step {
    fn end(self) -> BuildEnd {
        match self {
            Step::Offered | Step::Installed => BuildEnd::Built,
            Step::Waiting => BuildEnd::Waiting,
            Step::Failed => BuildEnd::Failed,
            Step::Corrupt => BuildEnd::Corrupt,
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// One pass of the build: the chains due, the most recently restored first, until one
    /// decode ran. Nothing runs before the catalog's reconcile or where no remote process
    /// serves; `stop` cancels a running decode.
    pub fn build_flat(&self, stop: &dyn Fn() -> bool) -> FlatBuildReport {
        let core = &self.core;
        let mut report = FlatBuildReport::default();
        if core.check_alive().is_err() || !core.flat.reconciled() || !core.remote.flattens() {
            return report;
        }
        // What a build of a previous life left staged is gone before the first build.
        if core.flat_builds.first_pass() {
            let cleared = core.flat.clear_staging();
            if cleared > 0 {
                tracing::info!(cleared, "unfinished flat memory builds were removed");
            }
        }
        let due = core.flat_builds.due(Instant::now());
        report.due = due.len();
        for wanted in due {
            if stop() {
                break;
            }
            let step = build_one(core, &wanted, stop);
            core.flat_builds
                .ended(wanted.chain, step.end(), Instant::now());
            match step {
                Step::Offered => {}
                Step::Waiting => report.waiting += 1,
                Step::Installed => {
                    report.built += 1;
                    break;
                }
                Step::Failed | Step::Corrupt => {
                    report.failed += 1;
                    METRICS.flat_memory_build_failures_total.inc();
                    break;
                }
            }
        }
        report
    }
}

/// Builds the image of one wanted chain.
fn build_one<D: Driver + 'static>(
    core: &Core<D>,
    wanted: &Wanted,
    stop: &dyn Fn() -> bool,
) -> Step {
    let Some((manifest, document)) = core.chain_document(wanted.chain) else {
        return Step::Waiting;
    };
    let generations = GenerationNames::of_chain(&document);
    if core
        .flat
        .offer(&generations)
        .is_some_and(|offer| offer.generations == generations.len())
    {
        return Step::Offered;
    }
    let dirs = core.chain_object_dirs();
    if !held_whole(&dirs, &document) {
        return Step::Waiting;
    }
    let memory = document.total_pages().saturating_mul(PAGE_SIZE);
    let bytes = image_bytes(&document).min(memory);
    let Some(root) = core.flat.roots().first() else {
        return Step::Waiting;
    };
    let marks = core.settings.disk_watermarks;
    if !admits(core.disk.measure(root), bytes, marks) {
        return Step::Waiting;
    }
    let (id, staged) = match core.flat.stage() {
        Ok(staged) => staged,
        Err(error) => {
            tracing::warn!(%error, "a flat memory image was not staged");
            return Step::Failed;
        }
    };
    let job = FlattenJob {
        version: RecordVersion::CURRENT,
        key: format!("flat-memory-{id}"),
        manifest,
        source: "node".to_owned(),
        tenant_id: wanted.tenant,
        grants: Vec::new(),
        roots: dirs,
        output: staged.join(IMAGE_FILE),
        onto: None,
        keep_writable: false,
        into: None,
    };
    let failed = |step: Step, why: &str| {
        tracing::warn!(chain = %wanted.chain, image = %id, why, "a flat memory image's build failed");
        let _ = std::fs::remove_dir_all(&staged);
        step
    };
    match flatten_watched(core, &job, root, marks, stop) {
        Ok(FlattenEnd::Flattened { .. }) => {}
        Ok(FlattenEnd::Failed {
            reason,
            retryable: false,
            ..
        }) => return failed(Step::Corrupt, &reason),
        Ok(FlattenEnd::Failed { reason, .. }) => return failed(Step::Failed, &reason),
        Ok(FlattenEnd::Cancelled) => return failed(Step::Failed, "cancelled"),
        Err(error) => return failed(Step::Failed, &error),
    }
    // The image is sealed: no write bit, whoever decoded it.
    if let Err(error) = seal(&job.output) {
        return failed(Step::Failed, &error.to_string());
    }
    let read_first = read_first_of(&document.prefetch, memory);
    let entry = match FlatEntry::describe(
        &staged,
        id,
        wanted.chain,
        generations,
        IMAGE_FILE,
        read_first,
    ) {
        Ok(entry) => entry,
        Err(error) => return failed(Step::Failed, &error.to_string()),
    };
    if let Err(error) = entry.write(&staged) {
        return failed(Step::Failed, &error.to_string());
    }
    match core.flat.install(&staged) {
        Ok(Installed::Offered(_)) => {
            tracing::info!(chain = %wanted.chain, image = %id, "a flat memory image is built");
            Step::Installed
        }
        Ok(Installed::Duplicate(_)) => Step::Offered,
        Err(error) => failed(Step::Failed, &error.to_string()),
    }
}

/// Whether one of `dirs` holds each object of `document` whole.
fn held_whole(dirs: &[PathBuf], document: &MemoryChainDocument) -> bool {
    let held = |object: &agentrun_artifact_format::ChainObject| {
        let name = object.name.to_string();
        dirs.iter().any(|dir| {
            std::fs::symlink_metadata(dir.join(&name))
                .is_ok_and(|meta| meta.is_file() && meta.len() == object.size)
        })
    };
    held(&document.state)
        && document.generations.iter().all(|generation| {
            let mut objects = vec![&generation.owned, &generation.zero];
            match &generation.data {
                GenerationData::Empty => {}
                GenerationData::Raw { object } => objects.push(object),
                GenerationData::Zfile { object, index, .. } => {
                    objects.push(object);
                    objects.push(index);
                }
            }
            objects.into_iter().all(held)
        })
}

/// The most bytes the image of `document` writes: every page some generation holds data of.
fn image_bytes(document: &MemoryChainDocument) -> u64 {
    document
        .generations
        .iter()
        .map(|generation| generation.data_pages().saturating_mul(PAGE_SIZE))
        .fold(0u64, u64::saturating_add)
}

fn seal(image: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(image, std::fs::Permissions::from_mode(0o444))
}

/// Whether a decode of `bytes` fits the filesystem `reading` measured: used bytes plus the new
/// ones stay under `evict_above`, and the available bytes cover them. A filesystem not
/// measured admits it.
pub(crate) fn admits(reading: Option<DiskReading>, bytes: u64, marks: DiskWatermarks) -> bool {
    let Some(reading) = reading else {
        return true;
    };
    let ceiling =
        u128::from(reading.size) * u128::from(marks.evict_above_ppm) / u128::from(1_000_000u64);
    u128::from(reading.used()) + u128::from(bytes) <= ceiling && reading.available >= bytes
}

/// Whether a running decode stops for its disk: above `evict_above`, or no room left.
pub(crate) fn pressed(reading: Option<DiskReading>, marks: DiskWatermarks) -> bool {
    reading.is_some_and(|reading| {
        reading.used_ppm() > marks.evict_above_ppm || reading.available < FLATTEN_ROOM
    })
}

/// Runs `job` on the remote process while the disk of `root` is looked at every second;
/// pressure, no room, or `stop` cancels it, which ends it `Cancelled`.
fn flatten_watched<D: Driver + 'static>(
    core: &Core<D>,
    job: &FlattenJob,
    root: &Path,
    marks: DiskWatermarks,
    stop: &dyn Fn() -> bool,
) -> Result<FlattenEnd, String> {
    let remote = &core.remote;
    let (send, receive) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let _ = send.send(remote.flatten(job));
        });
        let mut cancelled = false;
        loop {
            match receive.recv_timeout(FLATTEN_WATCH) {
                Ok(answer) => {
                    return answer
                        .map(|outcome| outcome.end)
                        .map_err(|error| error.to_string());
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("the flatten ended with no answer".to_owned());
                }
                Err(RecvTimeoutError::Timeout) => {
                    if !cancelled && (stop() || pressed(core.disk.measure(root), marks)) {
                        cancelled = true;
                        if let Err(error) = remote.cancel_flatten(&job.key) {
                            tracing::warn!(%error, key = %job.key, "a flatten's cancel failed");
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
#[path = "flat_build.test.rs"]
mod tests;
