//! The build of flat memory images, on a background loop of its own: the most wanted chain whose
//! objects the node holds whole is decoded by the remote process into the catalog's staging,
//! admitted by the maintenance ledger as a background job (its image's bytes its output, the
//! chain's objects pinned), watched every second for disk pressure, described with its
//! `read_first` and installed. One decode runs at a time, and only
//! where a remote process serves. The image of a checkpoint whose chain a publication encoded
//! from it is linked instead, on every node.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{GenerationData, MemoryChainDocument, PAGE_SIZE};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::jobs::{FlattenEnd, FlattenJob, IntoLayer, Onto};
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::flat::{
    BuildEnd, DiskReading, DiskWatermarks, FlatEntry, GenerationNames, IMAGE_FILE, Installed,
    Wanted, read_first_of,
};
use crate::ledger::Need;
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
    /// Images of checkpoints linked as they lie.
    pub linked: usize,
}

/// What a link of a checkpoint's own image did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Linked {
    /// The image is offered.
    Offered,
    /// An image of the chain was offered already.
    Already,
    /// Nothing was linked.
    Skipped,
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
    /// The startup checkpoints the cell's last accepted push names at the `full` distribution
    /// level, by their memory chains, each with whether the push asks a flat memory image of
    /// it: each is wanted by the build ahead of every restored chain (the asked first), and the
    /// disk guard evicts an asked chain's image last. Each push replaces the one before.
    pub fn distribute_flat(&self, chains: &[(agentrun_identity::ChainIdentity, bool)]) {
        let core = &self.core;
        match crate::entry::startup::node_tenant() {
            Ok(tenant) => core.flat_builds.distributed(chains, tenant),
            Err(error) => tracing::warn!(%error, "a push's flat memory images are not wanted"),
        }
        core.flat.set_asked(
            chains
                .iter()
                .filter(|(_, asked)| *asked)
                .map(|(chain, _)| *chain),
        );
    }

    /// One pass of the build: the chains due, the most recently restored first, until one
    /// decode ran. Nothing runs before the catalog's reconcile or where no remote process
    /// serves; `stop` cancels a running decode.
    pub fn build_flat(&self, stop: &dyn Fn() -> bool) -> FlatBuildReport {
        let core = &self.core;
        let mut report = FlatBuildReport::default();
        if core.check_alive().is_err() || !core.flat.reconciled() {
            return report;
        }
        crate::entry::round_part::sweep(core);
        // What a build of a previous life left staged is gone before the first build, and every
        // image a publication encoded its chain from is linked, as a crash may have left one
        // unlinked. A link needs no remote process.
        if core.flat_builds.first_pass() {
            let cleared = core.flat.clear_staging() + core.parts.clear_staging();
            if cleared > 0 {
                tracing::info!(cleared, "unfinished flat memory builds were removed");
            }
            // So is every startup image whose recording ended: a stop between its record and its
            // link, or a recording that ended before the reconcile, left it unlinked.
            let recorded = crate::entry::recorder::recorded_images(core);
            for (chain, image) in crate::entry::publish::own_images(core)
                .into_iter()
                .chain(recorded)
            {
                if link_image(core, chain, &image) == Linked::Offered {
                    report.linked += 1;
                }
            }
        }
        if !core.remote.flattens() {
            return report;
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
    // The image is made in the data directory of the checkpoint it realizes, the first where
    // none is named: a restore maps only an image of its own checkpoint's.
    let root = match wanted.beside.as_deref() {
        Some(checkpoint) => core.flat.root_for(checkpoint),
        None => core.flat.roots().first().map(PathBuf::as_path),
    };
    let Some(root) = root.map(Path::to_path_buf) else {
        return Step::Waiting;
    };
    let offer = core.flat.offer_in(&generations, &root);
    if offer
        .as_ref()
        .is_some_and(|offer| offer.generations == generations.len())
    {
        return Step::Offered;
    }
    let dirs = core.chain_object_dirs();
    if !held_whole(&dirs, &document) {
        return Step::Waiting;
    }
    // An image of a prefix is there: the newer generations are filled into a part laid over it,
    // which writes only their pages and shares the image's page cache with every chain over it.
    if let Some((first, last)) = offer
        .as_ref()
        .and_then(|offer| crate::engine::part_after(offer.generations, generations.len()))
        && core.assembly.lays_parts()
    {
        // The part goes beside the image it lies over. One that a run of another data directory
        // had filled is copied from there, which reads no object and decodes nothing.
        let parts = core.parts.root_for(&root).to_path_buf();
        return match core.parts.find(wanted.chain, first, last, Some(&root)) {
            Some(part) if !core.parts.is_apart(&part, &parts) => Step::Offered,
            Some(part) => match core.part_beside(&part, &root) {
                Ok(_) => Step::Installed,
                Err(error) => {
                    tracing::debug!(chain = %wanted.chain, %error, "a filled part's copy waits for room");
                    Step::Waiting
                }
            },
            None => {
                let part = (first, last, parts);
                build_part(core, wanted, manifest, &document, part, dirs, stop)
            }
        };
    }
    let memory = document.total_pages().saturating_mul(PAGE_SIZE);
    let bytes = image_bytes(&document).min(memory);
    let marks = core.settings.disk_watermarks;
    let need = Need {
        staging: 0,
        output: bytes,
        pins: chain_objects(&document)
            .into_iter()
            .map(|object| (object.name.to_string(), object.size))
            .collect(),
    };
    // Held until the image is installed or its staging removed.
    let _charge = match core.ledger.background(&root, &need) {
        Ok(charge) => charge,
        Err(refused) => {
            tracing::debug!(chain = %wanted.chain, %refused, "a flat memory build waits for room");
            return Step::Waiting;
        }
    };
    let (id, staged) = match core.flat.stage_in(&root) {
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
    METRICS.flat_memory_decoding.inc();
    let flattened = flatten_watched(core, &job, &root, marks, stop);
    METRICS.flat_memory_decoding.dec();
    match flattened {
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
            let artifact = core.checkpoint_of(&wanted.chain);
            tracing::info!(
                artifact = artifact.map(tracing::field::display),
                chain = %wanted.chain,
                image = %id,
                pushed = wanted.pushed,
                "a flat memory image is built"
            );
            Step::Installed
        }
        Ok(Installed::Duplicate(_)) => Step::Offered,
        Err(error) => failed(Step::Failed, &error.to_string()),
    }
}

/// Fills the part of `wanted`'s chain from `first` to `last` into an empty layer in the part
/// store's root `root`, through the remote process, and installs it: a background job of the
/// maintenance ledger whose output is the part's data pages, its chain's objects pinned.
fn build_part<D: Driver + 'static>(
    core: &Core<D>,
    wanted: &Wanted,
    manifest: String,
    document: &MemoryChainDocument,
    (first, last, root): (u32, u32, PathBuf),
    dirs: Vec<PathBuf>,
    stop: &dyn Fn() -> bool,
) -> Step {
    let marks = core.settings.disk_watermarks;
    let memory = document.total_pages().saturating_mul(PAGE_SIZE);
    let bytes = document
        .generations
        .iter()
        .skip(first as usize)
        .map(|generation| generation.data_pages().saturating_mul(PAGE_SIZE))
        .fold(0u64, u64::saturating_add);
    let need = Need {
        staging: 0,
        output: bytes,
        pins: chain_objects(document)
            .into_iter()
            .map(|object| (object.name.to_string(), object.size))
            .collect(),
    };
    let _charge = match core.ledger.background(&root, &need) {
        Ok(charge) => charge,
        Err(refused) => {
            tracing::debug!(chain = %wanted.chain, %refused, "a filled part waits for room");
            return Step::Waiting;
        }
    };
    let staged = crate::flat::PartStore::stage_in(&root);
    if let Err(error) = empty_layer(&staged, memory) {
        tracing::warn!(chain = %wanted.chain, %error, "a filled part's layer was not made");
        return Step::Failed;
    }
    let failed = |step: Step, why: &str| {
        tracing::warn!(chain = %wanted.chain, first, last, why, "a filled part's build failed");
        let _ = std::fs::remove_file(&staged);
        step
    };
    let key = staged
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map_or_else(
            || "memory-part".to_owned(),
            |stem| format!("memory-part-{stem}"),
        );
    let job = FlattenJob {
        version: RecordVersion::CURRENT,
        key,
        manifest,
        source: "node".to_owned(),
        tenant_id: wanted.tenant,
        grants: Vec::new(),
        roots: dirs,
        output: staged.clone(),
        onto: Some(Onto {
            generations: (first..=last).collect(),
        }),
        keep_writable: false,
        into: Some(IntoLayer {
            payload: staged.clone(),
            chain: wanted.chain.to_string(),
            steps: None,
        }),
    };
    METRICS.flat_memory_decoding.inc();
    let flattened = flatten_watched(core, &job, &root, marks, stop);
    METRICS.flat_memory_decoding.dec();
    match flattened {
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
    if let Err(error) = seal(&staged) {
        return failed(Step::Failed, &error.to_string());
    }
    match core.parts.install(&staged, wanted.chain, first, last) {
        Ok(_) => {
            tracing::info!(chain = %wanted.chain, first, last, "a filled memory part is built");
            Step::Installed
        }
        Err(error) => failed(Step::Failed, &error.to_string()),
    }
}

/// Makes the empty layer a filled part is flattened into: a writer of `size` bytes over the
/// memory base a restore links beside it.
pub(crate) fn empty_layer(path: &Path, size: u64) -> Result<(), agentrun_cow::EngineError> {
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};
    agentrun_cow::file::create_delta(
        path,
        &agentrun_cow::DeltaHeader {
            size,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: crate::subsystems::MEMORY_BASE.to_owned(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        },
    )
    .map(drop)
}

/// Links `image`, the memory image of a checkpoint whose chain `chain` the node encoded from it
/// whole, into the catalog: the image directory's file is a second name of the checkpoint's own
/// inode, so every restore of either maps one page cache and no byte is copied. The image loses
/// its write bits, as a sealed checkpoint's files never change. Nothing is linked before the
/// reconcile, where the chain's document is not held, where the image is not of the chain's
/// length, or where the catalog lies on another filesystem.
pub(crate) fn link_image<D: Driver + 'static>(
    core: &Core<D>,
    chain: agentrun_identity::ChainIdentity,
    image: &Path,
) -> Linked {
    let skipped = |why: &str| {
        tracing::info!(%chain, image = %image.display(), why, "a checkpoint's image is not linked as a flat memory image");
        Linked::Skipped
    };
    if !core.flat.reconciled() {
        return skipped("the catalog is not reconciled");
    }
    let Some((_, document)) = core.chain_document(chain) else {
        return skipped("the chain's document is not held");
    };
    let generations = GenerationNames::of_chain(&document);
    let root = core.flat.root_for(image);
    let offered = match root {
        Some(root) => core.flat.offer_in(&generations, root),
        None => core.flat.offer(&generations),
    };
    if offered.is_some_and(|offer| offer.generations == generations.len()) {
        return Linked::Already;
    }
    let memory = document.total_pages().saturating_mul(PAGE_SIZE);
    if !std::fs::metadata(image).is_ok_and(|meta| meta.is_file() && meta.len() == memory) {
        return skipped("the image is not of the chain's length");
    }
    // The image is linked in its own shard's catalog: a link stays on one filesystem, and a
    // restore of the checkpoint maps an image of its own shard.
    let staged = match root {
        Some(root) => core.flat.stage_in(root),
        None => core.flat.stage(),
    };
    let (id, staged) = match staged {
        Ok(staged) => staged,
        Err(error) => return skipped(&error.to_string()),
    };
    let fail = |why: &str| {
        let _ = std::fs::remove_dir_all(&staged);
        skipped(why)
    };
    let linked = staged.join(IMAGE_FILE);
    if let Err(error) = std::fs::hard_link(image, &linked) {
        return fail(&error.to_string());
    }
    if let Err(error) = unwritable(&linked) {
        return fail(&error.to_string());
    }
    let read_first = read_first_of(&document.prefetch, memory);
    let entry = match FlatEntry::describe(&staged, id, chain, generations, IMAGE_FILE, read_first) {
        Ok(entry) => entry,
        Err(error) => return fail(&error.to_string()),
    };
    if let Err(error) = entry.write(&staged) {
        return fail(&error.to_string());
    }
    match core.flat.install(&staged) {
        Ok(Installed::Offered(_)) => {
            tracing::info!(%chain, image = %id, "a checkpoint's image is linked as a flat memory image");
            Linked::Offered
        }
        Ok(Installed::Duplicate(_)) => Linked::Already,
        Err(error) => fail(&error.to_string()),
    }
}

/// Takes every write bit off the file `path`, keeping its other bits.
fn unwritable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & !0o222))
}

/// Whether one of `dirs` holds each object of `document` whole.
fn held_whole(dirs: &[PathBuf], document: &MemoryChainDocument) -> bool {
    chain_objects(document).into_iter().all(|object| {
        let name = object.name.to_string();
        dirs.iter().any(|dir| {
            std::fs::symlink_metadata(dir.join(&name))
                .is_ok_and(|meta| meta.is_file() && meta.len() == object.size)
        })
    })
}

/// Every object a decode of `document` reads: each generation's. The VMM state is not one, and
/// no fill brings it.
pub(crate) fn chain_objects(
    document: &MemoryChainDocument,
) -> Vec<&agentrun_artifact_format::ChainObject> {
    let mut objects = Vec::with_capacity(document.generations.len() * 4);
    for generation in &document.generations {
        objects.push(&generation.owned);
        objects.push(&generation.zero);
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object } => objects.push(object),
            GenerationData::Zfile { object, index, .. } => {
                objects.push(object);
                objects.push(index);
            }
        }
    }
    objects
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

/// Whether a running decode stops for its disk: above `evict_above`, or no room left.
pub(crate) fn pressed(reading: Option<DiskReading>, marks: DiskWatermarks) -> bool {
    reading.is_some_and(|reading| {
        reading.used_ppm() > marks.evict_above_ppm || reading.available < FLATTEN_ROOM
    })
}

/// Runs `job` on the remote process while the disk of `root` is looked at every second;
/// pressure, no room, or `stop` cancels it, which ends it `Cancelled`.
pub(crate) fn flatten_watched<D: Driver + 'static>(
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
