//! The build of flat memory images, on a background loop of its own: the most wanted chain whose
//! objects the node holds, whole or with every chunk in its sparse cache, is decoded by the remote process into the catalog's staging,
//! admitted by the maintenance ledger as a background job (its image's bytes its output, the
//! chain's objects pinned), watched every second for disk pressure, described with its
//! `read_first` and installed. One decode runs at a time, and only
//! where a remote process serves. The image of a checkpoint whose chain a publication encoded
//! from it is linked instead, on every node.
//!
//! A checkpoint's chain stands on its template's generations. An image of the whole chain would hold
//! the template's pages once for each checkpoint, on disk and in the page cache, so what is decoded is the
//! template's part, once two chains over it are restored here or a push asks for one, and over it a
//! part of what each guest wrote. Until then the restores read the remote process's devices. A chain
//! that stands on nothing the node knows, or that a restore needs as one file, is decoded whole.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{GenerationData, MemoryChainDocument, PAGE_SIZE};
use agentrun_identity::ChainIdentity;
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::jobs::{FlattenEnd, FlattenJob, IntoLayer, Onto};
use agentrun_remote_reads::{ObjectRef, present_runs};
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::flat::{
    BuildEnd, DiskReading, DiskWatermarks, FlatEntry, GenerationNames, IMAGE_FILE, Installed,
    Wanted, read_first_of,
};
use crate::ledger::Need;
use crate::metrics::METRICS;

/// The longest sleep of the build's loop.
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
    /// Nothing else that is restored here stands on what the chain stands on.
    Alone,
    Failed,
    Corrupt,
}

/// What is made of a chain that no image here is a beginning of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Below {
    /// An image of the whole chain.
    Whole,
    /// An image of so many of its lowest generations, and a part over it.
    Base(usize),
    /// Nothing: its restores share the device of what it stands on.
    Device,
}

impl Step {
    fn end(self) -> BuildEnd {
        match self {
            Step::Offered | Step::Installed => BuildEnd::Built,
            Step::Waiting => BuildEnd::Waiting,
            Step::Alone => BuildEnd::Alone,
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
        core.flats.nudge();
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
            core.flat_builds.leave(core.flat.left_staged());
            core.flat_builds.leave(core.parts.left_staged());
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
        // The room that a decode of a previous life still fills is counted nowhere: no other starts
        // until the remote process says that none of them runs.
        if !clear_left(core) || !core.remote.flattens() {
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
                Step::Waiting | Step::Alone => report.waiting += 1,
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
    let Some(held) = core.chain_document(wanted.chain) else {
        return Step::Waiting;
    };
    let (manifest, document) = (&held.manifest, &held.document);
    let generations = GenerationNames::of_chain(document);
    // The image is made in the data directory of the checkpoint it realizes: a restore maps only an
    // image of its own checkpoint's. One that no restore named is a pushed checkpoint's, whose
    // closure comes with its template; the first where the node knows neither.
    let beside = (wanted.beside.clone())
        .or_else(|| crate::entry::hydration::pushed_closure(core, wanted.chain));
    let root = match beside.as_deref() {
        Some(checkpoint) => core.flat.root_for(checkpoint),
        None => core.flat.roots().first().map(PathBuf::as_path),
    };
    let Some(root) = root.map(Path::to_path_buf) else {
        return Step::Waiting;
    };
    let mut offer = core.flat.offer_in(&generations, &root);
    if offer
        .as_ref()
        .is_some_and(|offer| offer.generations == generations.len())
    {
        return Step::Offered;
    }
    let dirs = core.chain_object_dirs();
    // The generations of an image that is here are read no more: what lies over them is filled.
    let first = offer.as_ref().map_or(0, |offer| offer.generations);
    let first = if core.assembly.lays_parts() { first } else { 0 };
    let chunks = core.settings.sparse_cache_dir.as_deref();
    if !held_here(&dirs, chunks, document, first) {
        return Step::Waiting;
    }
    if offer.is_none() {
        match below(core, wanted, &generations) {
            Below::Whole => {}
            Below::Device => return Step::Alone,
            Below::Base(base) => {
                match build_base(core, wanted, document, base, &root, stop) {
                    Step::Installed | Step::Offered => {}
                    ended => return ended,
                }
                core.flat_builds
                    .image_of(generations.get(..base).unwrap_or_default());
                offer = core.flat.offer_in(&generations, &root);
                if offer.is_none() {
                    return Step::Waiting;
                }
            }
        }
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
                build_part(core, wanted, manifest.clone(), document, part, dirs, stop)
            }
        };
    }
    build_image(
        core,
        wanted,
        wanted.chain,
        (manifest.clone(), document),
        &root,
        stop,
    )
}

/// What to make of the chain `wanted` of `generations`, of which no image is a beginning.
fn below<D: Driver + 'static>(
    core: &Core<D>,
    wanted: &Wanted,
    generations: &[GenerationNames],
) -> Below {
    if wanted.whole || !core.assembly.lays_parts() {
        return Below::Whole;
    }
    let template = core
        .template_part(wanted.chain)
        .and_then(|part| usize::try_from(part.first).ok());
    let shared = core
        .flat_builds
        .shared(wanted.chain, generations, template.unwrap_or(1));
    match (template, shared) {
        (Some(template), shared) if shared.is_some() || wanted.pushed => Below::Base(template),
        (Some(_), _) => Below::Device,
        (None, Some(shared)) if shared < generations.len() => Below::Base(shared),
        (None, None) if !wanted.pushed && stands_on_a_template(core, wanted.chain) => Below::Device,
        (None, _) => Below::Whole,
    }
}

/// Whether the checkpoint of `chain` says that its memory lies over a startup checkpoint's.
fn stands_on_a_template<D: Driver + 'static>(core: &Core<D>, chain: ChainIdentity) -> bool {
    core.checkpoint_of(&chain)
        .and_then(|artifact| crate::entry::create::load_checkpoint(core, &artifact).ok())
        .is_some_and(|checkpoint| checkpoint.memory_base.is_some())
}

/// Builds the image of the `base` lowest generations of `document`, the chain `wanted`: a chain of
/// their own, whose image every chain over them finds by their names.
fn build_base<D: Driver + 'static>(
    core: &Core<D>,
    wanted: &Wanted,
    document: &MemoryChainDocument,
    base: usize,
    root: &Path,
    stop: &dyn Fn() -> bool,
) -> Step {
    let mut lowest = document.clone();
    lowest.generations.truncate(base);
    let frozen = match lowest.freeze() {
        Ok(frozen) => frozen,
        Err(error) => {
            tracing::warn!(chain = %wanted.chain, base, %error, "the generations under a checkpoint are no chain");
            return Step::Corrupt;
        }
    };
    let chain = frozen.identity();
    let manifest = String::from_utf8_lossy(frozen.bytes()).into_owned();
    tracing::info!(over = %wanted.chain, %chain, base, "the memory that several checkpoints stand on is decoded once");
    build_image(
        core,
        wanted,
        chain,
        (manifest, frozen.document()),
        root,
        stop,
    )
}

/// Builds the image of `chain`, whose document and its text are `chained`, in the catalog's `root`,
/// for the tenant of `wanted`.
fn build_image<D: Driver + 'static>(
    core: &Core<D>,
    wanted: &Wanted,
    chain: ChainIdentity,
    (manifest, document): (String, &MemoryChainDocument),
    root: &Path,
    stop: &dyn Fn() -> bool,
) -> Step {
    let generations = GenerationNames::of_chain(document);
    let memory = document.total_pages().saturating_mul(PAGE_SIZE);
    let bytes = image_bytes(document).min(memory);
    let marks = core.settings.disk_watermarks;
    let need = Need {
        staging: 0,
        output: bytes,
        pins: chain_objects(document)
            .into_iter()
            .map(|object| (object.name.to_string(), object.size))
            .collect(),
    };
    // Held until the image is installed or its staging removed.
    let _charge = match core.ledger.background(root, &need) {
        Ok(charge) => charge,
        Err(refused) => {
            tracing::debug!(%chain, %refused, "a flat memory build waits for room");
            return Step::Waiting;
        }
    };
    let (id, staged) = match core.flat.stage_in(root) {
        Ok(staged) => staged,
        Err(error) => {
            tracing::warn!(%error, "a flat memory image was not staged");
            return Step::Failed;
        }
    };
    let job = FlattenJob {
        version: RecordVersion::CURRENT,
        key: job_key(&staged),
        manifest,
        source: "node".to_owned(),
        tenant_id: wanted.tenant,
        grants: Vec::new(),
        roots: core.chain_object_dirs(),
        chunks: core.settings.sparse_cache_dir.is_some(),
        output: staged.join(IMAGE_FILE),
        onto: None,
        keep_writable: false,
        into: None,
    };
    let failed = |step: Step, why: &str| {
        tracing::warn!(%chain, image = %id, why, "a flat memory image's build failed");
        let _ = std::fs::remove_dir_all(&staged);
        step
    };
    METRICS.flat_memory_decoding.inc();
    let flattened = flatten_watched(core, &job, root, marks, stop);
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
        Err(no_end) if no_end.is_over() => return failed(Step::Failed, &no_end.to_string()),
        Err(no_end) => {
            tracing::warn!(chain = %chain, %no_end, "a flat memory build is left to the node's next life");
            return Step::Failed;
        }
    }
    // The image is sealed: no write bit, whoever decoded it.
    if let Err(error) = seal(&job.output) {
        return failed(Step::Failed, &error.to_string());
    }
    let read_first = read_first_of(&document.prefetch, memory);
    let entry = match FlatEntry::describe(&staged, id, chain, generations, IMAGE_FILE, read_first) {
        Ok(entry) => entry,
        Err(error) => return failed(Step::Failed, &error.to_string()),
    };
    if let Err(error) = entry.write(&staged) {
        return failed(Step::Failed, &error.to_string());
    }
    match core.flat.install(&staged) {
        Ok(Installed::Offered(_)) => {
            let artifact = core.checkpoint_of(&chain);
            tracing::info!(
                artifact = artifact.map(tracing::field::display),
                %chain,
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
    let job = FlattenJob {
        version: RecordVersion::CURRENT,
        key: job_key(&staged),
        manifest,
        source: "node".to_owned(),
        tenant_id: wanted.tenant,
        grants: Vec::new(),
        roots: dirs,
        chunks: core.settings.sparse_cache_dir.is_some(),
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
        Err(no_end) if no_end.is_over() => return failed(Step::Failed, &no_end.to_string()),
        Err(no_end) => {
            tracing::warn!(chain = %wanted.chain, %no_end, "a flat memory build is left to the node's next life");
            return Step::Failed;
        }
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
    let Some(held) = core.chain_document(chain) else {
        return skipped("the chain's document is not held");
    };
    let document = &held.document;
    let generations = GenerationNames::of_chain(document);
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

/// Whether the node holds all that a decode of `document` from the generation `first` up reads: the
/// maps of every generation, and the data of those. An object is here whole in one of `dirs`, or
/// with every chunk of it in the sparse cache `chunks`, which a hot fill or a guest's own reads left.
fn held_here(
    dirs: &[PathBuf],
    chunks: Option<&Path>,
    document: &MemoryChainDocument,
    first: usize,
) -> bool {
    let data_below: Vec<_> = (document.generations.iter().take(first))
        .filter_map(|generation| match &generation.data {
            GenerationData::Empty => None,
            GenerationData::Raw { object } | GenerationData::Zfile { object, .. } => {
                Some(object.name)
            }
        })
        .collect();
    chain_objects(document)
        .into_iter()
        .filter(|object| !data_below.contains(&object.name))
        .all(|object| {
            let name = object.name.to_string();
            dirs.iter().any(|dir| {
                std::fs::symlink_metadata(dir.join(&name))
                    .is_ok_and(|meta| meta.is_file() && meta.len() == object.size)
            }) || chunks.is_some_and(|cache| {
                every_chunk_here(cache, &ObjectRef::new(object.name, object.size))
            })
        })
}

/// Whether the sparse cache at `cache` holds every chunk of `object`. It looks at the records of
/// 64 MiB at a time and no further than the first chunk that lacks: the question is asked again at
/// each pass for as long as the chain waits.
fn every_chunk_here(cache: &Path, object: &ObjectRef) -> bool {
    const LOOK: u64 = 4096;
    let chunks = object.chunks();
    (0..chunks).step_by(LOOK as usize).all(|first| {
        let look = first..(first + LOOK).min(chunks);
        present_runs(cache, object, std::slice::from_ref(&look))
            .is_ok_and(|present| present == [look])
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

/// The key of the flatten that writes to `staged`, a name in the staging of an image or of a part:
/// the next life of this node finds it by the name.
pub(crate) fn job_key(staged: &Path) -> String {
    let name = staged.file_stem().and_then(|stem| stem.to_str());
    format!("flat-memory-{}", name.unwrap_or("unnamed"))
}

/// Removes what a previous life of this node left staged, each name once the remote process says
/// that no flatten writes to it any more. Answers whether nothing is left.
fn clear_left<D: Driver + 'static>(core: &Core<D>) -> bool {
    let left = core.flat_builds.take_left();
    if left.is_empty() {
        return true;
    }
    let (mut cleared, mut stay) = (0, Vec::new());
    for path in left {
        if let Err(error) = core.remote.cancel_flatten(&job_key(&path)) {
            tracing::info!(path = %path.display(), %error, "an unfinished flat memory build is still written to");
            stay.push(path);
            continue;
        }
        let gone = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(_) => continue,
        };
        match gone {
            Ok(()) => cleared += 1,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "an unfinished flat memory build was not removed");
            }
        }
    }
    if cleared > 0 {
        tracing::info!(cleared, "unfinished flat memory builds were removed");
    }
    let is_clear = stay.is_empty();
    core.flat_builds.leave(stay);
    is_clear
}

/// Why a flatten came to no end of its own.
#[derive(Debug)]
pub(crate) enum NoEnd {
    /// Nothing of it runs any more.
    Over(String),
    /// This node stops before the remote process said so: what the flatten writes to stays, and
    /// the node's next life asks.
    Unsettled(String),
}

impl NoEnd {
    /// Whether its output may be removed, and its room given back.
    pub(crate) fn is_over(&self) -> bool {
        matches!(self, NoEnd::Over(_))
    }
}

impl std::fmt::Display for NoEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoEnd::Over(why) => f.write_str(why),
            NoEnd::Unsettled(why) => write!(f, "{why}; it may still run"),
        }
    }
}

/// Runs `job` on the remote process while the disk of `root` is looked at every second;
/// pressure, no room, or `stop` cancels it, which ends it `Cancelled`. A lost answer is no end: the
/// remote process may go on writing, so it is asked to stop until it says that nothing runs.
pub(crate) fn flatten_watched<D: Driver + 'static>(
    core: &Core<D>,
    job: &FlattenJob,
    root: &Path,
    marks: DiskWatermarks,
    stop: &dyn Fn() -> bool,
) -> Result<FlattenEnd, NoEnd> {
    let remote = &core.remote;
    let (send, receive) = mpsc::channel();
    let answer = std::thread::scope(|scope| {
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
    });
    let why = match answer {
        Ok(end) => return Ok(end),
        Err(why) => why,
    };
    let mut told = false;
    while let Err(error) = remote.cancel_flatten(&job.key) {
        if !told {
            told = true;
            tracing::warn!(%why, %error, key = %job.key, "a flatten gave no answer and may still run: its room stays taken until it is known to be over");
        }
        if stop() {
            return Err(NoEnd::Unsettled(why));
        }
        std::thread::sleep(FLATTEN_WATCH);
    }
    Err(NoEnd::Over(why))
}

#[cfg(test)]
#[path = "flat_build.test.rs"]
mod tests;
