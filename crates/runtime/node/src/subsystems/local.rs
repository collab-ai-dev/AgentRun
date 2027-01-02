//! The node's own realization of starts, over local disk chains and memory layers.
//!
//! - **Templates** are held as records ([`TemplateRecord`]) in the template directory, one file
//!   each, read once and kept in memory: the template's VM, its writable disk's base image
//!   (holes of the disk's size where it names none), its kernel, hooks and wire. A template held
//!   at its head keeps its record ([`TemplateHeadRecord`]) apart, in `template-heads/` beside the
//!   template directory, with what its head jobs read; no start resolves it, and holding the
//!   template whole lets it go.
//! - **A boot** lays out one chain directory for the run, `vms/<sandbox>.g<generation>/` of the
//!   delta root: each writable disk gets a writer `drive-<i>.cow` over the disk's base, named
//!   `drive-<i>.base` by a symlink, and the drive's symlink `d<i>` names the writer. The VM the
//!   driver starts names the writers.
//! - **A capture's seal** retains what the capture cut or sealed under one hold for the
//!   checkpoint, named for its directory: a sealed writer (or a cut's sealed delta) linked with
//!   each sealed delta below it, the chain folded within its tiers and indexed; the base linked
//!   into the checkpoint directory as `drive-<i>.img`. A layered memory's sealed layer joins the
//!   hold with its run table. A seal a crash interrupted is finished by the next.
//! - **A restore** lays out a fresh chain directory over the hold: each sealed delta and its
//!   index linked, the base named, and a new writer over the head; a held memory chain is linked
//!   with its run table and lent to the VMM as layers. A flat closure fetched from the origin
//!   (each disk one image, no hold) is linked once into the run, and a writer laid over it.
//! - **A published disk** stored as a chain is laid out once under its closure's directory: the
//!   image its lowest layers are (a flat image the publication names, or holes) linked as the
//!   closure's `drive-<i>.img`, and the layers above it read through the chain reader and written
//!   into one new delta over the image, sealed, indexed and linked into the closure's hold, so a
//!   restore lays it out as it lays out a capture's chain.
//! - **A start that took its VMM process first** lays out in the process's own chain directory,
//!   `vms/<backend id>` (its spawn made it, and its ruleset grants it), and names it
//!   `vms/<sandbox>.g<generation>` by a link. The release after the VMM's exit (and after a
//!   restart) removes both names.
//! - **A startup build's recorder** maps each overlay image it records through
//!   `image-<i>.device` in its run's directory: an alias of a recording device of one root
//!   backing of the images alone, which reads the image's decoded file.
//! - **A launch's VMM** whose start took no process is named `vms/<backend id>`, a symlink to its
//!   run's chain directory, so the release finds what to remove. A start unwound before any VM
//!   removes its directory at once; a checkpoint's removal releases its hold.
//!
//! Nothing here decides when to cut or fold, or reads the node store.

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use agentrun_artifact_format::MemoryChainDocument;
use agentrun_chains::capture::link_base_into;
use agentrun_chains::cut::{BaseSource, Drive, DriveUpdater, Served, served_by_seal};
use agentrun_chains::index::{build_owners, index_fits, write_index};
use agentrun_chains::names::{
    image_name, index_name, memory_fold_name, newest_writer_name, sealed_name, temporary_name,
};
use agentrun_chains::writer::{is_sealed, seal, stand_again, unseal};
use agentrun_chains::{
    ChainError, DataDirectory, DeltaRoot, DiskChain, FoldPolicy, FoldWindow, Folding, Hold, Shards,
    Taking, Tie, Unplaced, VmDir, WriterOptions, fold::fold_window, fold_apart, lay_out, take_into,
};
use agentrun_cow::DriveUpdate;
use agentrun_cow::delta::{MAX_LAYERS, ParentKind, PartKind};
use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_error::BoxError;
use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_layer_codec::{ChainReader, PassBlocks};
use agentrun_publication::store::FileSource;
use agentrun_vmm_driver::{Capture, CaptureForm, DiskFate, MemoryForm};
use agentrun_vmm_ir::{DriveRole, HostPath, RestoreMode, Root, RootBacking, VmDescription, VmSpec};
use ahash::AHashMap;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::entry::image_uses::uses;
use crate::error::EngineError;
use crate::metrics::{METRICS, RestoredDisk};
use crate::subsystems::assembly::{
    BootVersions, ChainWrites, HeldTemplate, LaidOutRestore, LayeredMemory, PublishedDisk,
    RecordingImage, ResolvedTemplate, RestoreMemory, SERVED_CLOSURE, ServedChain, ServedClosure,
    StagedDelta, StartAssembly, TemplateHooks,
};
use crate::subsystems::backings::ServedBackings;
use crate::subsystems::disk_import::{AskRoom, DiskContent, write_disk};
use crate::subsystems::lookups::{RunNames, StoreImages};
use crate::subsystems::run_tables::{DerivedTable, LayerPlace, RunTables};
use crate::subsystems::runs;
use crate::subsystems::served::{MemoryOpen, MemoryPlay, ServedRuns};

/// The name of a layered guest's memory writer in its chain directory.
pub const MEMORY_WRITER: &str = "memory.cow";
/// The name of a layered guest's memory base in its chain directory and in a checkpoint.
pub const MEMORY_BASE: &str = "memory.base";

/// A guest's disk with more sealed files than this is folded before a move of the guest: a move
/// that does not commit adds a file, and an engine takes 31 below its writer.
const DEEP_FOR_A_MOVE: usize = 24;

/// What a seal of a disk writes besides its map: the header, the checksums and the index of the
/// hold.
const SEAL_BYTES: u64 = 1 << 20;

/// What the local assembly is built with.
#[derive(Clone, Debug)]
pub struct LocalSettings {
    /// The first data directory: the tools, decoded, parts and flat image stores, and the
    /// first shard.
    pub data_dir: PathBuf,
    /// Every data directory of the node, `data_dir` among them: one shard each, whose delta root
    /// holds the chain directories and holds of what is placed there. Empty: `data_dir` alone.
    pub data_dirs: Vec<PathBuf>,
    /// The directory of the template records.
    pub templates_dir: PathBuf,
    /// The name of the memory file a checkpoint of the node's backend holds.
    pub memory_file: String,
    /// The options of every new writer.
    pub writer: WriterOptions,
    /// The tiers a capture keeps its hold within.
    pub fold: FoldPolicy,
    /// How a restore opens memory that the remote process serves.
    pub served_memory: MemoryOpen,
    /// The backend captures memory as layers: a restore stands a memory writer on the image it
    /// maps, and a guest that runs on after a capture stands one on what the capture held, so
    /// each later capture is a layer over that memory.
    pub layered_memory: bool,
    /// The VMM maps a served device as pmem: a restore maps a pmem image the node does not
    /// hold decoded from the remote process's device of it. Off, such a restore is refused
    /// until the decode lands; drive images need no such proof.
    pub served_pmem_images: bool,
    /// The file system of each shard's delta root is tried when the assembly opens, and one that
    /// cannot hold deltas refuses it. Off where no VMM opens a disk.
    pub probe_file_systems: bool,
}

impl LocalSettings {
    /// The defaults over `data_dir`, with templates in `templates_dir`, for a backend whose
    /// checkpoints hold their memory in `memory_file`.
    pub fn new(
        data_dir: impl Into<PathBuf>,
        templates_dir: impl Into<PathBuf>,
        memory_file: impl Into<String>,
    ) -> Self {
        LocalSettings {
            data_dir: data_dir.into(),
            data_dirs: Vec::new(),
            templates_dir: templates_dir.into(),
            memory_file: memory_file.into(),
            writer: WriterOptions::default(),
            fold: FoldPolicy::default(),
            served_memory: MemoryOpen::default(),
            layered_memory: false,
            served_pmem_images: false,
            probe_file_systems: false,
        }
    }

    /// The shards' data directories: `data_dir` first, then each other in order, once each.
    pub fn shard_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.data_dir.clone()];
        for dir in &self.data_dirs {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        dirs
    }
}

/// A template as the node holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateRecord {
    /// The reference the row records.
    pub reference: String,
    /// The template's content identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<serde_json::Value>,
    /// The template's VM: its root names the writable disk's size; a scratch data disk names
    /// its base image.
    pub spec: VmSpec,
    /// The writable disk, in MiB.
    pub disk_mib: u64,
    /// The writable disk's base image; none for a disk of holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_base: Option<PathBuf>,
    /// The kernel a kernel-booted guest boots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<HostPath>,
    /// The node's base command line.
    #[serde(default)]
    pub boot_args: String,
    /// The guest runs `before_checkpoint`.
    #[serde(default)]
    pub before_checkpoint: bool,
    /// The guest runs `after_restore`.
    #[serde(default)]
    pub after_restore: bool,
    /// The agent's wire major.
    pub agent_wire: u32,
    /// The guest's network profile.
    pub network_adapter_profile_version: u32,
    /// What its chains are read by, for a boot that stands on the devices that serve them though
    /// the node holds the files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chains: Option<TemplateHead>,
}

impl TemplateRecord {
    /// The files of the node's stores that the template's root and its overlay stand on.
    fn images(&self) -> impl Iterator<Item = &Path> {
        crate::entry::register::images_of(&self.spec)
            .map(HostPath::as_path)
            .chain(self.disk_base.as_deref())
    }

    fn resolved(&self) -> ResolvedTemplate {
        ResolvedTemplate {
            reference: self.reference.clone(),
            identity: self.identity.clone(),
            spec: self.spec.clone(),
            disk_mib: self.disk_mib,
            kernel: self.kernel.clone(),
            boot_args: self.boot_args.clone(),
            hooks: TemplateHooks {
                before_checkpoint: self.before_checkpoint,
                after_restore: self.after_restore,
            },
            agent_wire: self.agent_wire,
            network_adapter_profile_version: self.network_adapter_profile_version,
        }
    }

    /// The record a pull of `template` installs, its writable disk over `disk_base` (holes
    /// where none).
    fn pulled(template: &ResolvedTemplate, disk_base: Option<&Path>) -> Self {
        TemplateRecord {
            reference: template.reference.clone(),
            identity: template.identity.clone(),
            spec: template.spec.clone(),
            disk_mib: template.disk_mib,
            disk_base: disk_base.map(Path::to_path_buf),
            kernel: template.kernel.clone(),
            boot_args: template.boot_args.clone(),
            before_checkpoint: template.hooks.before_checkpoint,
            after_restore: template.hooks.after_restore,
            agent_wire: template.agent_wire,
            network_adapter_profile_version: template.network_adapter_profile_version,
            chains: None,
        }
    }
}

/// The directory a node holds the templates it holds at their head in: beside its template
/// records' `templates_dir`.
pub fn template_heads_dir(templates_dir: &Path) -> PathBuf {
    templates_dir.with_file_name("template-heads")
}

/// What the head jobs of a template held at its head read: its images, under the template's
/// manifest digest, by the copies its push names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateHead {
    /// The template's manifest digest: what its head jobs read under.
    pub source: String,
    /// What its writable disk stands on.
    pub disk: HeadDisk,
    /// Each image's assembly (`sha256:` and 64 hex digits), in root order: the disk's chain, where
    /// it has one, leads them.
    pub images: Vec<String>,
    /// The copy at the origin of each object, by object name.
    pub copies: std::collections::BTreeMap<String, String>,
    /// Its objects lie whole on this node, where the remote process reads them: none has a copy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub here: bool,
}

/// What the writable disk of a template held at its head stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadDisk {
    /// Nothing: the disk is holes.
    Holes,
    /// The chain that leads the template's images.
    Chain,
    /// A flat image, which no device serves: a boot waits for the pull.
    Image,
}

/// A template held at its head: the record a whole pull would install (with no disk base), and
/// what its head jobs read. A boot stands on the devices that serve it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateHeadRecord {
    /// The template.
    pub template: TemplateRecord,
    /// What its head jobs read.
    pub head: TemplateHead,
}

/// What a seal retained of one drive, as the row records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldDrive {
    /// The drive's index in the device layout.
    pub drive: u32,
    /// The newest sealed delta of its chain, in the hold.
    pub head: String,
    /// The sealed deltas the hold keeps of it.
    pub layers: usize,
    /// The assembly digest of the chain its base is the realization of, where the run stood on a
    /// decoded image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// A scratch disk, which the captured memory has mounted: its checkpoint restores on this
    /// node alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scratch: bool,
}

/// What a seal retained: the hold and each drive's chain, and the memory chain's head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldChains {
    /// The hold's name: the checkpoint directory's.
    pub hold: String,
    /// Each drive's chain.
    pub drives: Vec<HeldDrive>,
    /// The memory chain's head, for a layered memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

impl HeldChains {
    /// What a checkpoint's record `value` says a seal retained; none where it does not read.
    pub(crate) fn of(value: &serde_json::Value) -> Option<HeldChains> {
        HeldChains::deserialize(value).ok()
    }

    /// Whether the checkpoint keeps a scratch disk of its guest.
    pub(crate) fn keeps_scratch(&self) -> bool {
        self.drives.iter().any(|drive| drive.scratch)
    }
}

/// The name, in a checkpoint's hold, of the first reads the memory device of the run it was
/// captured from recorded: the published memory chain's prefetch list.
pub const MEMORY_READS: &str = "memory.reads.json";

/// The name, in a checkpoint's hold, of the first reads the root device of the run it was
/// captured from recorded of its served drive `drive`: the cut's prefetch list.
pub fn drive_reads_name(drive: u32) -> String {
    format!("drive-{drive}.reads.json")
}

/// The node's realization of starts over local disk chains.
#[derive(Debug)]
pub struct LocalAssembly {
    settings: LocalSettings,
    data: DataDirectory,
    shards: Shards,
    /// The judge of a shard's room, where the node measures its disks.
    room: std::sync::RwLock<Option<crate::flat::DiskRoom>>,
    /// The node's filled memory parts, from the engine's start on.
    parts: std::sync::OnceLock<Arc<crate::flat::PartStore>>,
    templates: RwLock<AHashMap<String, Arc<TemplateRecord>>>,
    layered: Mutex<AHashMap<(SandboxId, u64), LayeredMemory>>,
    folds: MemoryFolds,
    served: Option<Arc<ServedRuns>>,
    base_data: BaseDataCache,
    run_tables: RunTables,
    /// The closures recorders restore over, by recorder.
    recording: Mutex<AHashMap<SandboxId, ServedClosure>>,
    /// The kills that wait for a sandbox's lock, by sandbox.
    hurries: Mutex<AHashMap<SandboxId, usize>>,
    /// The images recorders map from recording devices, by recorder.
    recording_images: Mutex<AHashMap<SandboxId, Vec<RecordingImage>>>,
    /// The templates held at their head, by reference: read from their directory at first use.
    heads: Mutex<Option<std::collections::BTreeMap<String, TemplateHeadRecord>>>,
    /// The files of the image stores, by device and inode.
    store_images: StoreImages,
    /// The names of the runs in a VMM process's own chain directory.
    run_names: RunNames,
    /// The chain documents of served disks that this process recorded.
    recorded: super::chain_documents::Recorded,
}

/// What a base's data were sought for: its length, its modification time (seconds and nanoseconds)
/// and the memory's size. The change time is none of it: each start links the base into its VM's
/// directory and each end unlinks it, and both set that time on a file nobody wrote.
type BaseStamp = (u64, i64, i64, u64);

/// The memory bases' data cached at most: one per base a node's restores stand on.
const BASE_DATA_CACHED: usize = 1_024;

/// The data runs of one base cached at most: a base in more pieces is sought at each use, so that
/// the cache has a bound.
const BASE_RUNS_CACHED: usize = 65_536;

/// The data blocks of one base, as they were sought last. Its lock is held over the seeks, so the
/// pauses of one moment seek a base once and those of other bases wait for none of it.
#[derive(Debug, Default)]
struct BaseData(Mutex<Option<SoughtData>>);

/// The data blocks of a file and what they were sought for.
type SoughtData = (BaseStamp, Arc<Vec<std::ops::Range<u64>>>);

/// The data blocks of memory bases, by the base file's device and inode: a base is never written
/// once placed, so a seal seeks its data once, not at every seal of every guest over it.
#[derive(Debug, Default)]
struct BaseDataCache {
    known: Mutex<AHashMap<(u64, u64), Arc<BaseData>>>,
    /// The seeks made: a cache that missed.
    sought: std::sync::atomic::AtomicU64,
}

impl BaseDataCache {
    /// The data blocks of the base file `base` (whose metadata is `meta`) over a memory of
    /// `size` bytes, sought where not known.
    fn data(
        &self,
        base: &Path,
        meta: &fs::Metadata,
        size: u64,
    ) -> agentrun_chains::Result<Arc<Vec<std::ops::Range<u64>>>> {
        use std::os::unix::fs::MetadataExt;
        let key = (meta.dev(), meta.ino());
        let stamp = (meta.len(), meta.mtime(), meta.mtime_nsec(), size);
        let of_file = {
            let mut known = self.known.lock();
            if !known.contains_key(&key) && known.len() >= BASE_DATA_CACHED {
                known.clear();
            }
            Arc::clone(known.entry(key).or_default())
        };
        let mut found = of_file.0.lock();
        if let Some((of, data)) = found.as_ref()
            && *of == stamp
        {
            return Ok(Arc::clone(data));
        }
        self.sought
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let data = Arc::new(agentrun_chains::data_blocks(base, size)?);
        *found = (data.len() <= BASE_RUNS_CACHED).then(|| (stamp, Arc::clone(&data)));
        Ok(data)
    }
}

/// A restore's memory chain holding this many local layers or more is folded while its guest
/// runs.
pub const FOLD_AT: usize = 8;

/// The memory folds of running guests: one worker, started at the first fold, folds each
/// restore's local layers apart in its chain directory, in the order the restores came.
#[derive(Debug, Default)]
struct MemoryFolds {
    queue: Mutex<Option<std::sync::mpsc::Sender<FoldJob>>>,
    pending: Arc<(Mutex<usize>, parking_lot::Condvar)>,
}

/// One fold of a running guest's memory chain.
#[derive(Debug)]
struct FoldJob {
    merging: PathBuf,
    dir: PathBuf,
    head: String,
}

impl MemoryFolds {
    /// Queues `job` for the worker, started where none runs.
    fn submit(&self, job: FoldJob) {
        let mut queue = self.queue.lock();
        if queue.is_none() {
            let (sender, receiver) = std::sync::mpsc::channel::<FoldJob>();
            let pending = Arc::clone(&self.pending);
            let started = std::thread::Builder::new()
                .name("memory-fold".to_owned())
                .spawn(move || {
                    for job in receiver {
                        fold_running(&job);
                        let (count, done) = &*pending;
                        let mut count = count.lock();
                        *count = count.saturating_sub(1);
                        done.notify_all();
                    }
                });
            match started {
                Ok(_) => *queue = Some(sender),
                Err(error) => {
                    tracing::warn!(%error, "no memory fold worker: the chain is folded at its limit only");
                    return;
                }
            }
        }
        let Some(sender) = queue.as_ref() else {
            return;
        };
        *self.pending.0.lock() += 1;
        if sender.send(job).is_err() {
            *self.pending.0.lock() -= 1;
        }
    }

    /// Waits until every queued fold ran.
    fn settle(&self) {
        let (count, done) = &*self.pending;
        let mut count = count.lock();
        while *count > 0 {
            done.wait(&mut count);
        }
    }
}

/// What a laid-out memory chain stands on.
enum MemoryBase<'a> {
    /// The base the checkpoint in this directory keeps.
    Checkpoint(&'a Path),
    /// The served memory device at `node`, which serves `chain`.
    Device {
        node: &'a Path,
        chain: &'a ServedChain,
    },
}

/// What a remote part a run maps lies over.
#[derive(Clone, Copy, Debug)]
enum UnderPart<'a> {
    /// A file the run maps: an image of the generations below the part, or the checkpoint's
    /// own base.
    File(&'a Path),
    /// The device of the generations below the part, which the part's device presents, and
    /// the document of the chain whose generations it serves.
    Device(&'a Path, [u8; 32]),
}

/// The remote part a held memory chain holds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeldPart {
    /// The descriptor's name in the hold.
    name: String,
    /// The part.
    part: crate::flat::RemotePart,
    /// The part lies over a device's base, of which the checkpoint keeps no file.
    over_device: bool,
}

/// The remote part of the memory chain `head` heads in `hold`, where it holds one.
fn held_part(hold: &Hold, head: &str) -> Option<HeldPart> {
    remote_part_of(&hold.chain(head).ok()?)
}

/// A restore's run: its sandbox, its generation and what its memory reads ahead.
type RestoreRun<'a> = (SandboxId, ExecutionGeneration, &'a MemoryPlay);

/// The page runs of the memory read record kept at `path`, at most the prefetch list's bound;
/// none where no record is kept, or it does not read.
pub(crate) fn kept_memory_reads(path: &Path) -> Vec<[u64; 2]> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    match serde_json::from_slice::<agentrun_node_channel::records::backing::MemoryReadRecord>(
        &bytes,
    ) {
        Ok(mut record) => {
            record
                .runs
                .truncate(agentrun_artifact_format::MAX_MEMORY_PREFETCH);
            record.runs
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "a kept memory read record does not read");
            Vec::new()
        }
    }
}

/// The part device a restore opened before its disks, with what it asked: the layout after
/// them takes it where it opens that part.
type EarlyMemory = Option<(
    crate::subsystems::served::PartOpen,
    crate::subsystems::served::MemoryNodes,
)>;

/// A held memory chain over a remote part, as a restore lays it out.
struct HeldOver<'a> {
    /// The hold.
    hold: &'a Hold,
    /// The chain's head in the hold.
    head: &'a str,
    /// The part the chain lies over.
    held: &'a HeldPart,
    /// The image of the generations below the part, where the part's base was a device and
    /// the restore planned one.
    under: Option<&'a crate::flat::MappedImage>,
}

/// The remote part `chain` lies over, where it lies over one.
fn remote_part_of(chain: &DiskChain) -> Option<HeldPart> {
    let sealed = chain
        .sealed()
        .iter()
        .find(|sealed| sealed.header.part_kind == PartKind::RemoteDescriptor)?;
    let remote = sealed.header.remote.as_ref()?;
    Some(HeldPart {
        name: sealed.name.clone(),
        part: crate::flat::RemotePart {
            chain: agentrun_identity::ChainIdentity::from_bytes(remote.digest),
            first: remote.first,
            last: remote.last,
        },
        over_device: sealed.header.parent_kind == ParentKind::DeviceDescriptor,
    })
}

/// Writes the remote part's descriptor `from` as `to`, over the memory base of `to`'s directory
/// as a base of `parent_kind`, in place of a file there: the part's map and its name, refused
/// where `from` is no descriptor of `part`.
fn restamp_descriptor(
    from: &Path,
    to: &Path,
    parent_kind: ParentKind,
    part: &crate::flat::RemotePart,
) -> Result<(), BoxError> {
    let bytes = fs::read(from).map_err(io_error("read a part's descriptor", from))?;
    let sealed = agentrun_cow::SealedDelta::decode(&bytes)
        .map_err(|error| invalid(format!("a part's descriptor: {error}")))?;
    let header = sealed.header();
    let names = header.remote.as_ref().is_some_and(|remote| {
        remote.digest == *part.chain.as_bytes()
            && (remote.first, remote.last) == (part.first, part.last)
    });
    if header.part_kind != PartKind::RemoteDescriptor || !names {
        return Err(invalid(format!(
            "{} is no descriptor of the part {}-{} of {}",
            from.display(),
            part.first,
            part.last,
            part.chain
        )));
    }
    let mut header = header.clone();
    header.parent_kind = parent_kind;
    header.parent_name = MEMORY_BASE.to_owned();
    match fs::remove_file(to) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("remove a stale descriptor", to)(error)),
    }
    agentrun_cow::file::write_descriptor(to, &header, sealed.map())
        .map(drop)
        .map_err(|error| invalid(format!("write a part's descriptor: {error}")))
}

/// Names the part device's node `node` in `dir` as the device of the chain's newest part, in
/// place of a name there.
fn link_part_device(node: &Path, dir: &Path) -> Result<PathBuf, BoxError> {
    let link = dir.join(agentrun_cow::part_device_name(0));
    match fs::remove_file(&link) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("remove a stale part device", &link)(error)),
    }
    symlink(node, &link).map_err(io_error("name a part's device", &link))?;
    Ok(link)
}

/// Writes the record of the closure `closure` into `dir`, in place of one there.
fn write_served(closure: &ServedClosure, dir: &Path) -> Result<(), BoxError> {
    let path = dir.join(SERVED_CLOSURE);
    let bytes = serde_json::to_vec(closure).map_err(|error| {
        boxed(EngineError::Record {
            what: "a closure's served record",
            error,
            location: snafu::location!(),
        })
    })?;
    let staged = dir.join(format!(".{SERVED_CLOSURE}.tmp"));
    fs::write(&staged, bytes)
        .and_then(|()| fs::rename(&staged, &path))
        .map_err(io_error("write a closure's served record", &path))
}

/// Carries the record of the closure the run of `capture` stands on, which its VM directory
/// keeps, into the checkpoint: the checkpoint's layers lie over the devices that closure
/// serves, and a restore of it opens them again.
fn carry_served(capture: &Capture) -> Result<(), BoxError> {
    let Some(dir) = delta_slots(&capture.description)?
        .first()
        .and_then(|slot| slot.path.parent().map(Path::to_path_buf))
    else {
        return Ok(());
    };
    if fs::symlink_metadata(capture.dir.join(SERVED_CLOSURE)).is_ok() {
        return Ok(());
    }
    match ServedClosure::read(&dir)? {
        Some(closure) => write_served(&closure, &capture.dir),
        None => Ok(()),
    }
}

/// Writes `record` as JSON at `path`: staged beside it, then renamed over it.
fn write_record<T: serde::Serialize>(
    path: &Path,
    record: &T,
    what: &'static str,
) -> Result<(), BoxError> {
    let bytes = serde_json::to_vec(record).map_err(|error| {
        boxed(EngineError::Record {
            what,
            error,
            location: snafu::location!(),
        })
    })?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let staged = path.with_file_name(format!(".{name}.tmp"));
    fs::write(&staged, bytes).map_err(io_error("write a record", &staged))?;
    fs::rename(&staged, path).map_err(io_error("place a record", path))
}

/// Whether the memory chain in the VM directory `dir` stands on a served memory device.
fn memory_on_device(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(agentrun_chains::MEMORY_DEVICE_ALIAS)).is_ok()
}

/// The local layers of `chain` (newest first): those above its newest remote or filled part.
fn local_layers(chain: &DiskChain) -> usize {
    chain
        .sealed()
        .iter()
        .position(|s| s.header.part_kind != PartKind::Payload || s.header.remote.is_some())
        .unwrap_or(chain.sealed().len())
}

/// Folds the local layers of the memory chain `job.head` heads in its VM's directory into
/// `memory.fold.<head>`, apart: no name the VMM was given changes. A directory that went with
/// its VM, or a chain folded already, is left as it is.
fn fold_running(job: &FoldJob) {
    let folded = DiskChain::from_head(&job.dir, &job.head).and_then(|chain| {
        let local = local_layers(&chain);
        if local < FOLD_AT {
            return Ok(None);
        }
        let kept = job.dir.join(memory_fold_name(&job.head));
        fold_apart(
            &job.merging,
            &job.dir,
            &chain,
            FoldWindow {
                newest: 0,
                oldest: local - 1,
            },
            &kept,
        )
        .map(Some)
    });
    match folded {
        Ok(Some(fold)) => tracing::debug!(
            dir = %job.dir.display(),
            layers = fold.folded.len(),
            copied = fold.copied_blocks,
            "a running guest's memory chain folded"
        ),
        Ok(None) => {}
        Err(error) => {
            tracing::debug!(dir = %job.dir.display(), %error, "a running guest's memory chain was not folded");
        }
    }
}

/// The copy of a plan's blocks at once: 1 MiB.
const PLAN_COPY_BLOCKS: u64 = 256;
/// The owned zeros a plan marks at once: the most one request takes.
const PLAN_ZERO_BLOCKS: u64 = (128 << 20) / agentrun_cow::delta::BLOCK;

/// Opens an engine over the writer at `path`, which no engine serves any more. Its lock may stay
/// a moment behind the engine that had it: a ring drops its files after its last completion, and
/// a child that this process forks holds them until it executes. It is asked for again meanwhile.
fn open_unheld(path: &Path) -> Result<CowEngine, agentrun_cow::EngineError> {
    let options = EngineOptions {
        lock_wait: agentrun_chains::writer::LOCK_WAIT,
        ..EngineOptions::default()
    };
    CowEngine::open(path, options)
}

fn boxed(error: EngineError) -> BoxError {
    BoxError::new(error)
}

fn chain_error(what: &str) -> impl FnOnce(ChainError) -> BoxError + '_ {
    move |source| {
        boxed(EngineError::Chain {
            what: what.to_owned(),
            source,
            location: snafu::location!(),
        })
    }
}

fn io_error<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(io::Error) -> BoxError + 'a {
    move |error| {
        boxed(EngineError::Io {
            what,
            path: path.to_path_buf(),
            error,
            location: snafu::location!(),
        })
    }
}

fn invalid(what: impl Into<String>) -> BoxError {
    boxed(EngineError::invalid(what))
}

fn import_error(what: &'static str) -> impl FnOnce(BoxError) -> BoxError {
    move |error| {
        boxed(EngineError::Subsystem {
            subsystem: "disk import",
            what,
            error,
            location: snafu::location!(),
        })
    }
}

fn host_path(path: &Path) -> Result<HostPath, BoxError> {
    HostPath::from_path(path).map_err(|error| invalid(error.to_string()))
}

/// The file name of a template record: the reference with every byte that is not a letter, a
/// digit, `-` or `_` written as `%xx`.
fn record_name(reference: &str) -> String {
    let mut name = String::with_capacity(reference.len() + 5);
    for byte in reference.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' {
            name.push(char::from(byte));
        } else {
            name.push_str(&format!("%{byte:02x}"));
        }
    }
    name.push_str(".json");
    name
}

/// The head records under `dir`, by reference: a file that does not read, or whose record names
/// another reference than its name, is left out with a warning.
fn read_heads(dir: &Path) -> std::collections::BTreeMap<String, TemplateHeadRecord> {
    let mut heads = std::collections::BTreeMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return heads;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        match fs::read(entry.path())
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<TemplateHeadRecord>(&bytes)
                    .map_err(|error| error.to_string())
            }) {
            Ok(head) if record_name(&head.template.reference) == name => {
                heads.insert(head.template.reference.clone(), head);
            }
            Ok(_) => {
                tracing::warn!(record = %name, "a template's head record names another reference");
            }
            Err(error) => {
                tracing::warn!(record = %name, %error, "a template's head record does not read: it is removed");
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    heads
}

/// A delta drive of a VM: the slot's index, the writer it names, and whether the root is it.
struct DeltaSlot {
    index: u32,
    path: PathBuf,
    root: bool,
    data_disk: Option<usize>,
}

/// The writable delta drives of `description`: the template disk and each writable data disk. A
/// drive whose writer is gone or does not read refuses the capture: one that leaves it out would
/// stand as a whole checkpoint, and a restore of it would find the disk empty.
fn delta_slots(description: &VmDescription) -> Result<Vec<DeltaSlot>, BoxError> {
    let layout = description.layout();
    let mut slots = Vec::new();
    for slot in layout.drives().iter().filter(|slot| !slot.read_only) {
        let (root, data_disk) = match slot.role {
            DriveRole::TemplateDisk => (true, None),
            DriveRole::DataDisk { position } => (false, Some(position)),
            _ => continue,
        };
        let path = slot.path.as_path().to_path_buf();
        if let Err(error) = is_sealed(&path) {
            return Err(boxed(EngineError::ArtifactUnavailable {
                what: format!(
                    "the writer {} of drive {} does not read: {error}",
                    path.display(),
                    slot.index
                ),
                location: snafu::location!(),
            }));
        }
        slots.push(DeltaSlot {
            index: u32::try_from(slot.index)
                .map_err(|_| invalid(format!("drive {} is no drive's number", slot.index)))?,
            path,
            root,
            data_disk,
        });
    }
    Ok(slots)
}

/// Puts `writer` in `spec` where `slot` names its drive.
fn name_writer(spec: &mut VmSpec, slot: &DeltaSlot, writer: &Path) -> Result<(), BoxError> {
    let writer = host_path(writer)?;
    if slot.root {
        if let Root::Block { backing, .. } = &mut spec.root {
            let size_bytes = backing.size_bytes();
            *backing = match backing {
                RootBacking::DeviceUnderWriter { device, .. } => RootBacking::DeviceUnderWriter {
                    device: device.clone(),
                    writer,
                    size_bytes,
                },
                _ => RootBacking::LocalChain { writer, size_bytes },
            };
        }
    } else if let Some(disk) = slot.data_disk.and_then(|at| spec.data_disks.get_mut(at)) {
        disk.path = writer;
    }
    Ok(())
}

/// The drives of the run whose chain directory is `vm`, by the names its VMM opens them by; none
/// where there is no such directory.
fn attached_drives(vm: &VmDir) -> Result<Vec<Drive>, BoxError> {
    let entries = match fs::read_dir(vm.path()) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_error("list a run's chain directory", vm.path())(error)),
    };
    let index = |entry: fs::DirEntry| -> Option<u32> {
        let name = entry.file_name();
        name.to_str()?.strip_prefix('d')?.parse().ok()
    };
    let drives = entries.flatten().filter_map(index);
    Ok(drives.map(|index| drive_of(vm, index)).collect())
}

/// The drive `index` of `vm`, attached by the symlink `d<i>` in the chain directory.
fn drive_of(vm: &VmDir, index: u32) -> Drive {
    Drive::new(vm.clone(), index, &vm.file(&format!("d{index}")))
}

/// The drive updates the node applies to a writer no engine holds: a seal of a paused disk and
/// the switch of a cut seal the writer in place; a VMM that applied the update already left it
/// sealed.
struct NodeUpdater {
    writer: PathBuf,
}

impl DriveUpdater for NodeUpdater {
    fn update(&mut self, update: &DriveUpdate) -> Result<(), BoxError> {
        let sealed = is_sealed(&self.writer).map_err(chain_error("read a writer"))?;
        match update {
            DriveUpdate::Seal | DriveUpdate::Switch { .. } if !sealed => {
                seal(&self.writer).map_err(chain_error("seal a writer"))?;
            }
            DriveUpdate::Unseal if sealed => {
                unseal(&self.writer).map_err(chain_error("unseal a writer"))?;
            }
            _ => {}
        }
        Ok(())
    }

    fn serves(&mut self, file: &Path) -> Served {
        served_by_seal(&self.writer, file)
    }
}

/// The steps of one restore's layout, each the time since the one before, for its perf line.
struct LayoutLaps {
    at: std::time::Instant,
    steps: Vec<(&'static str, u128)>,
}

impl LayoutLaps {
    fn new() -> Self {
        LayoutLaps {
            at: std::time::Instant::now(),
            steps: Vec::new(),
        }
    }

    /// The time since the last step, as `step`'s.
    fn lap(&mut self, step: &'static str) {
        let now = std::time::Instant::now();
        self.steps
            .push((step, now.saturating_duration_since(self.at).as_micros()));
        self.at = now;
    }
}

impl std::fmt::Display for LayoutLaps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (n, (step, us)) in self.steps.iter().enumerate() {
            if n > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{step}={us}us")?;
        }
        Ok(())
    }
}

/// The name of a run's chain directory.
pub(crate) fn run_dir_name(sandbox: SandboxId, generation: ExecutionGeneration) -> String {
    format!("{sandbox}.g{}", generation.0)
}

/// Removes what an earlier start left at a run's name `path`: a link to a process's chain
/// directory, or a chain directory of its own.
fn remove_stale_run(path: &Path) -> Result<(), BoxError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::remove_file(path).map_err(io_error("remove a stale run name", path))
        }
        Ok(_) => VmDir::at(path)
            .remove()
            .map_err(chain_error("remove a stale chain directory")),
        Err(_) => Ok(()),
    }
}

/// How many names a base of holes is given before a new file takes its place: ext4 allows a file
/// 65,000, and each run and each kept checkpoint over it takes one.
const HOLES_LINKS_MOST: u64 = 60_000;

/// Where the base of holes of `size` bytes is in the data directory `data_dir`.
fn holes_path(data_dir: &Path, size: u64) -> PathBuf {
    data_dir.join("decoded").join(format!("holes-{size}.img"))
}

/// A base of holes of `size` bytes in the decoded store of the data directory `data_dir`: the
/// shard of what lays out over it. Every disk of that size laid out in the shard shares it.
/// Each attempt stages a file of its own and links it into place, so starts that race to make
/// it never write one file, and the first one placed is kept: a base a VM already uses is never
/// replaced. A file of another size at the name is refused, not used.
fn holes(data_dir: &Path, size: u64) -> Result<PathBuf, BoxError> {
    holes_linked(data_dir, size, HOLES_LINKS_MOST)
}

/// [`holes`], where a file of `most` names gives its name to a new one: what links the old one
/// keeps it, and it goes with the last of them.
fn holes_linked(data_dir: &Path, size: u64, most: u64) -> Result<PathBuf, BoxError> {
    use std::os::unix::fs::MetadataExt as _;
    let dir = data_dir.join("decoded");
    fs::create_dir_all(&dir).map_err(io_error("create the decoded store", &dir))?;
    let path = holes_path(data_dir, size);
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() == size
    {
        if meta.nlink() >= most {
            tracing::info!(path = %path.display(), links = meta.nlink(), "a base of holes with as many names as it may have is made anew");
            stand_hole(&path, size)?;
        }
        return Ok(path);
    }
    let staged = dir.join(temporary_name(&format!("holes-{size}"), "base"));
    let made = fs::File::create_new(&staged)
        .and_then(|file| file.set_len(size))
        .and_then(|()| fs::hard_link(&staged, &path));
    let _ = fs::remove_file(&staged);
    match made {
        Ok(()) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            match fs::metadata(&path) {
                Ok(meta) if meta.len() == size => Ok(path),
                Ok(meta) => Err(io_error("make a base of holes", &path)(
                    std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        format!(
                            "a file of {} bytes, not {size}, stands at its name",
                            meta.len()
                        ),
                    ),
                )),
                Err(error) => Err(io_error("make a base of holes", &path)(error)),
            }
        }
        Err(error) => Err(io_error("make a base of holes", &path)(error)),
    }
}

/// Whether `named`, the name of a published disk in its closure, is the disk's image and not the
/// file of holes that stands in its place while the disk is served: a base image or a copy of one,
/// which has blocks, or a link of the base of holes in the data directory `shard`. The name comes
/// last, so the delta that is held then is of that image, whatever base this node has for the disk
/// now; and a delta beside the file of holes is of a base that nothing here names.
fn laid_image(named: &Path, disk: &PublishedDisk, shard: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let Ok(meta) = fs::metadata(named) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let is_link_of = |image: &Path| {
        fs::metadata(image)
            .is_ok_and(|image| (image.dev(), image.ino()) == (meta.dev(), meta.ino()))
    };
    meta.blocks() > 0
        || (disk.base.as_ref()).is_some_and(|(image, _)| is_link_of(image))
        || is_link_of(&holes_path(shard, disk.document.virtual_size))
}

/// Refuses the disk `drive` of a fetched closure that its served record names by now: the disk
/// guard took its lay-out back after this start had read the record, and what stands under the
/// disk's name is a file of holes. The guard writes the record before it removes the delta, so
/// whoever finds no delta and reads the record then sees the disk named. The next start opens the
/// device. A checkpoint captured here over a served disk has such a record for ever, beside its
/// own chain, and is not asked.
fn not_taken_back(checkpoint: &Path, drive: u32) -> Result<(), BoxError> {
    if !crate::entry::remote::is_fetched_closure(checkpoint) {
        return Ok(());
    }
    match ServedClosure::read(checkpoint)? {
        Some(closure) if closure.disk(drive).is_some() => {
            Err(boxed(EngineError::ArtifactUnavailable {
                what: format!("disk {drive} was taken back for its room: it is served again"),
                location: snafu::location!(),
            }))
        }
        _ => Ok(()),
    }
}

/// Stands a file of holes of `size` bytes of its own at `named`, by one rename.
fn stand_hole(named: &Path, size: u64) -> Result<(), BoxError> {
    let staged = named.with_file_name(temporary_name("disk", "hole"));
    fs::File::create_new(&staged)
        .and_then(|file| file.set_len(size))
        .and_then(|()| fs::rename(&staged, named))
        .map_err(|error| {
            let _ = fs::remove_file(&staged);
            io_error("stand a hole for a published disk", named)(error)
        })
}

/// The name of a checkpoint directory: the hold's.
fn hold_name(checkpoint: &Path) -> Result<String, BoxError> {
    checkpoint
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| invalid("a checkpoint directory has no name"))
}

impl LocalAssembly {
    /// The assembly over `settings`: its data directory's delta root and its template directory
    /// are created where absent. A delta root whose file system cannot hold deltas refuses it,
    /// where the settings ask for the probe: a guest would read wrong bytes from such a disk.
    pub fn open(settings: LocalSettings) -> Result<Self, BoxError> {
        let data = DataDirectory::open(&settings.data_dir)
            .map_err(chain_error("open the data directory"))?;
        let shards = Shards::open(&settings.shard_dirs())
            .map_err(chain_error("open the data directories' delta roots"))?;
        if settings.probe_file_systems {
            for root in shards.roots() {
                agentrun_cow::probe(root.path(), settings.writer.allocate_ahead > 0)
                    .map_err(BoxError::new)?;
            }
        }
        fs::create_dir_all(&settings.templates_dir).map_err(io_error(
            "create the template directory",
            &settings.templates_dir,
        ))?;
        Ok(LocalAssembly {
            settings,
            data,
            shards,
            room: std::sync::RwLock::new(None),
            parts: std::sync::OnceLock::new(),
            templates: RwLock::new(AHashMap::new()),
            layered: Mutex::new(AHashMap::new()),
            folds: MemoryFolds::default(),
            served: None,
            base_data: BaseDataCache::default(),
            run_tables: RunTables::default(),
            hurries: Mutex::default(),
            recording: Mutex::new(AHashMap::new()),
            recording_images: Mutex::new(AHashMap::new()),
            heads: Mutex::new(None),
            store_images: StoreImages::default(),
            run_names: RunNames::default(),
            recorded: super::chain_documents::Recorded::default(),
        })
    }

    /// The same assembly serving published closures it does not hold whole from `backings`.
    pub fn with_backings(mut self, backings: Arc<dyn ServedBackings>) -> Self {
        let runs = ServedRuns::new(backings, self.settings.served_memory)
            .over_images_in(self.settings.shard_dirs());
        self.served = Some(Arc::new(runs));
        self
    }

    /// The first data directory's delta root.
    pub fn delta_root(&self) -> &DeltaRoot {
        self.shards.first()
    }

    /// The shards.
    pub fn shards(&self) -> &Shards {
        &self.shards
    }

    /// The root holding the chain directory `vms/<id>`, else the first.
    fn root_of_vm(&self, id: &str) -> &DeltaRoot {
        self.shards.of_vm(id).unwrap_or_else(|| self.shards.first())
    }

    /// The root holding the hold `name`, else the first.
    fn root_of_hold(&self, name: &str) -> &DeltaRoot {
        self.shards
            .of_hold(name)
            .unwrap_or_else(|| self.shards.first())
    }

    /// The root of the data directory holding `path`, else the first.
    fn root_of_path(&self, path: &Path) -> &DeltaRoot {
        self.shards
            .of_path(path)
            .unwrap_or_else(|| self.shards.first())
    }

    /// The hold `name`, in the root that holds it.
    fn open_hold(&self, name: &str) -> agentrun_chains::Result<Hold> {
        Hold::open(self.root_of_hold(name), name)
    }

    /// The chain directory of a run of `sandbox` at `generation`, in the root that holds it.
    pub fn run_dir(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> PathBuf {
        let name = run_dir_name(sandbox, generation);
        self.root_of_vm(&name).vms().join(name)
    }

    /// The root a launch of `what` lays out in: the shard its `ties` stand in, else the one its
    /// key (its VMM process, else its run's name) ranks first with room. A tied shard with no
    /// room refuses it `root_full`, ties in two shards `split_roots`, before anything is laid out.
    fn place(
        &self,
        what: &'static str,
        ties: &[Tie<'_>],
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        process: Option<BackendId>,
    ) -> Result<&DeltaRoot, BoxError> {
        let key = process.map_or_else(
            || run_dir_name(sandbox, generation),
            |process| process.to_string(),
        );
        let room = self.room.read().map_or(None, |room| room.clone());
        let has_room = |dir: &Path| room.as_ref().is_none_or(|room| room.has_room(dir));
        match self.shards.for_launch(ties, key.as_bytes(), has_room) {
            Ok(root) => Ok(root),
            Err(Unplaced::Full(dir)) => {
                match room.as_ref().and_then(|room| room.refusal(what, &dir)) {
                    Some(refusal) => Err(boxed(refusal)),
                    // Room again since the reading: the tied shard takes it.
                    None => Ok(self
                        .shards
                        .dirs()
                        .find(|(of, _)| *of == dir)
                        .map_or_else(|| self.shards.first(), |(_, root)| root)),
                }
            }
            Err(Unplaced::Split(dirs)) => Err(boxed(EngineError::SplitRoots {
                what,
                shards: dirs
                    .iter()
                    .map(|dir| dir.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
                location: snafu::location!(),
            })),
        }
    }

    /// The served runs; a node with no backings serves no closure.
    fn served_runs(&self) -> Result<&Arc<ServedRuns>, BoxError> {
        self.served.as_ref().ok_or_else(|| {
            boxed(EngineError::Unsupported {
                what: "a closure the remote process serves, on a node that opens no backing"
                    .to_owned(),
                location: snafu::location!(),
            })
        })
    }

    /// Holds a template: writes its record (whole, by rename) and keeps it.
    pub fn install_template(&self, record: TemplateRecord) -> Result<(), BoxError> {
        VmDescription::new(record.spec.clone()).map_err(|error| invalid(error.to_string()))?;
        let path = self
            .settings
            .templates_dir
            .join(record_name(&record.reference));
        let staged = self
            .settings
            .templates_dir
            .join(temporary_name(&record_name(&record.reference), "record"));
        let bytes = serde_json::to_vec_pretty(&record).map_err(|error| {
            boxed(EngineError::Record {
                what: "a template record",
                error,
                location: snafu::location!(),
            })
        })?;
        fs::write(&staged, bytes).map_err(io_error("write a template record", &staged))?;
        fs::rename(&staged, &path).map_err(io_error("place a template record", &path))?;
        // Held whole, a template is no longer held at its head.
        self.forget_head(&record.reference)?;
        if let Ok(mut templates) = self.templates.write() {
            templates.insert(record.reference.clone(), Arc::new(record));
        }
        Ok(())
    }

    /// The directory of the templates held at their head.
    fn heads_dir(&self) -> PathBuf {
        template_heads_dir(&self.settings.templates_dir)
    }

    /// Runs `with` over the templates held at their head, read from their directory at first
    /// use; a record that does not read is left out with a warning.
    fn with_heads<T>(
        &self,
        with: impl FnOnce(&mut std::collections::BTreeMap<String, TemplateHeadRecord>) -> T,
    ) -> T {
        let mut heads = self.heads.lock();
        let heads = heads.get_or_insert_with(|| read_heads(&self.heads_dir()));
        with(heads)
    }

    /// Lets the head record of `reference` go, where the node holds one.
    fn forget_head(&self, reference: &str) -> Result<bool, BoxError> {
        let path = self.heads_dir().join(record_name(reference));
        let removed = match fs::remove_file(&path) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(io_error("remove a template's head record", &path)(error)),
        };
        let kept = self.with_heads(|heads| heads.remove(reference).is_some());
        Ok(removed || kept)
    }

    /// The template `reference` holds: kept, else read from its record.
    pub fn template(&self, reference: &str) -> Result<Arc<TemplateRecord>, BoxError> {
        let path = self.settings.templates_dir.join(record_name(reference));
        // The record first: while it stands, no image that it names goes.
        uses(&path);
        let record = self.read_template(reference, &path)?;
        for image in record.images() {
            uses(image);
        }
        Ok(record)
    }

    /// The template `reference`, whose record is the file `path`.
    fn read_template(&self, reference: &str, path: &Path) -> Result<Arc<TemplateRecord>, BoxError> {
        if let Ok(templates) = self.templates.read()
            && let Some(record) = templates.get(reference)
        {
            return Ok(Arc::clone(record));
        }
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(boxed(EngineError::ArtifactUnavailable {
                    what: format!("template {reference} is not held here"),
                    location: snafu::location!(),
                }));
            }
            Err(error) => return Err(io_error("read a template record", path)(error)),
        };
        let not_held = || {
            boxed(EngineError::ArtifactUnavailable {
                what: format!("template {reference} is not held here"),
                location: snafu::location!(),
            })
        };
        // A record is not synced: one that a reset of the host cut short is not held, and the
        // next registration or pull writes it again.
        let record: TemplateRecord = match serde_json::from_slice(&bytes) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(template = %reference, %error, "a template's record does not read: it is removed");
                fs::remove_file(path).map_err(io_error("remove a template record", path))?;
                return Err(not_held());
            }
        };
        if record.reference != reference {
            return Err(invalid("a template record names another reference"));
        }
        // The record outlives the decoded stores, which each boot of the host fills anew.
        if let Some(gone) = self.gone_image(&record) {
            tracing::info!(template = %reference, image = %gone.display(), "a template's image is not held any more: the template is made again");
            return Err(not_held());
        }
        let record = Arc::new(record);
        if let Ok(mut templates) = self.templates.write() {
            templates.insert(reference.to_owned(), Arc::clone(&record));
        }
        Ok(record)
    }

    /// The first image of `record` that is named in a decoded store of the node and is not there.
    fn gone_image<'a>(&self, record: &'a TemplateRecord) -> Option<&'a Path> {
        record.images().find(|path| {
            self.shards
                .dirs()
                .any(|(dir, _)| path.starts_with(dir.join("decoded")))
                && fs::metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        })
    }

    /// The base a run's drive `index` stands on for a checkpoint's image `image`: the store's
    /// file the image is a link of (a regular file at the top of the tools and decoded stores,
    /// matched by device and inode), which every VMM may read; else the image hard-linked once
    /// into the run's chain directory. An image with one name is no store's, and no store is
    /// looked through for it.
    fn base_of(&self, vm: &VmDir, image: &Path, index: u32) -> Result<PathBuf, BoxError> {
        use std::os::unix::fs::MetadataExt as _;
        let meta = fs::metadata(image).map_err(io_error("read a checkpoint's image", image))?;
        let stores = || {
            std::iter::once(self.data.path().join("tools"))
                .chain(self.shards.dirs().map(|(dir, _)| dir.join("decoded")))
                .collect()
        };
        if meta.nlink() > 1
            && let Some(path) = self.store_images.find((meta.dev(), meta.ino()), stores)
        {
            return Ok(path);
        }
        let linked = vm.file(&format!("drive-{index}.image"));
        link_file(image, &linked)?;
        Ok(linked)
    }

    /// The data directory of the shard holding `path`, else the first.
    fn data_dir_holding(&self, path: &Path) -> &Path {
        self.shards
            .of_path(path)
            .and_then(|root| self.shards.data_dir_of(root))
            .unwrap_or_else(|| self.data.path())
    }

    /// The chain directory a run lays out in: the chain directory of `process`, the VMM process
    /// its start took (made by its spawn), named `vms/<sandbox>.g<generation>` by a link; else a
    /// directory of that name. A stale name of an earlier attempt goes first: a directory with
    /// what it held, a link alone.
    fn fresh_run(
        &self,
        root: &DeltaRoot,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        process: Option<BackendId>,
    ) -> Result<VmDir, BoxError> {
        let name = run_dir_name(sandbox, generation);
        let path = root.vms().join(&name);
        for stale_root in self.shards.roots() {
            let stale = stale_root.vms().join(&name);
            // The placed root's name is made by a link below, which finds a stale one itself: a
            // look first would pass once more through the directory every start of a burst
            // names its run in.
            if process.is_some() && stale == path {
                continue;
            }
            remove_stale_run(&stale)?;
        }
        let Some(process) = process else {
            return root
                .vm(&name)
                .map_err(chain_error("create a chain directory"));
        };
        let own = process.to_string();
        // The VMM's spawn made its directory in every root: the run takes the placed one's.
        let vm = root
            .vm(&own)
            .map_err(chain_error("open a VMM process's chain directory"))?;
        match symlink(&own, &path) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                remove_stale_run(&path)?;
                symlink(&own, &path).map_err(io_error("name a run's chain directory", &path))?;
            }
            linked => linked.map_err(io_error("name a run's chain directory", &path))?,
        }
        self.run_names.named(&own, path);
        Ok(vm)
    }

    /// Removes what a start laid out, which no VMM uses: its chain directory, and the run's name
    /// where it is a link to a process's directory.
    fn discard_run(&self, sandbox: SandboxId, generation: ExecutionGeneration, vm: &VmDir) {
        let name = self.run_dir(sandbox, generation);
        if fs::symlink_metadata(&name).is_ok_and(|meta| meta.file_type().is_symlink()) {
            let _ = fs::remove_file(&name);
            if let Some(own) = vm.path().file_name() {
                self.run_names.forget(&own.to_string_lossy());
            }
        }
        if let Err(error) = VmDir::at(vm.path()).remove() {
            tracing::warn!(dir = %vm.path().display(), %error, "a chain directory was not removed");
        }
    }

    /// Lays out the boot of a template held at its head: its writable disk over the device that
    /// serves the disk's chain, where it has one, and each image that this node does not hold
    /// decoded over the device that serves it. The closure is recorded in `vm`, as a restore's is:
    /// a capture of the run references its layers, and the run claims their copies.
    fn lay_out_served_boot_in(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        mut spec: VmSpec,
    ) -> Result<VmSpec, BoxError> {
        let dirs = self.settings.shard_dirs();
        // An image that another template brought here may lie in any data directory.
        crate::entry::registered::localize_overlay(spec.overlay.as_mut(), &dirs);
        let images = super::served::images_to_serve(
            closure,
            spec.overlay.as_ref(),
            &dirs,
            self.settings.served_pmem_images,
        )?;
        let description =
            VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        let root = (description.layout().drives().iter())
            .find(|slot| !slot.read_only && slot.role == DriveRole::TemplateDisk)
            .and_then(|slot| u32::try_from(slot.index).ok());
        // The chain is named for the drive that the template's disk is in this VM.
        let mut closure = closure.clone();
        for disk in &mut closure.disks {
            disk.drive = root.ok_or_else(|| invalid("a template's disk and no drive of it"))?;
        }
        let mut nodes = None;
        let base = match closure.disks.first() {
            None => None,
            Some(disk) => {
                self.recorded.record_or_warn(self.data.path(), &disk.chain);
                let (base, images) = self.served_runs()?.open_disk(
                    vm,
                    sandbox,
                    generation,
                    &closure,
                    disk,
                    images.as_ref(),
                )?;
                nodes = Some(images);
                Some(base)
            }
        };
        let none = BootVersions {
            root: None,
            data: None,
        };
        let root = match &base {
            Some(base) => BootRoot::Device(base),
            None => BootRoot::Holes,
        };
        let mut spec = self.lay_out_boot_in(vm, root, spec, none)?;
        write_served(&closure, vm.path())?;
        if let Some(images) = &images {
            let nodes = match nodes {
                Some(nodes) => nodes,
                None => self
                    .served_runs()?
                    .open_lowers(sandbox, generation, &closure, images)?,
            };
            self.map_served_images(vm, images, &nodes, &mut spec)?;
        }
        tracing::info!(
            %sandbox,
            disk = base.is_some(),
            images = images.as_ref().map_or(0, |images| images.places.len()),
            "a boot stands on the devices that serve its template"
        );
        VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        Ok(spec)
    }

    fn lay_out_boot_in(
        &self,
        vm: &VmDir,
        root: BootRoot<'_>,
        mut spec: VmSpec,
        versions: BootVersions<'_>,
    ) -> Result<VmSpec, BoxError> {
        let description =
            VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        let layout = description.layout();
        let mut began_as_version = 0usize;
        for slot in layout.drives().iter().filter(|slot| !slot.read_only) {
            let index = u32::try_from(slot.index).map_err(|_| invalid("a drive index"))?;
            let (base, delta) = match slot.role {
                DriveRole::TemplateDisk => {
                    let base = match root {
                        BootRoot::File(base) => base.to_path_buf(),
                        BootRoot::Holes => {
                            holes(self.data_dir_holding(vm.path()), slot.size_bytes)?
                        }
                        BootRoot::Device(base) => {
                            let writer = drive_of(vm, index)
                                .create(
                                    BaseSource::Device(base),
                                    slot.size_bytes,
                                    self.settings.writer,
                                )
                                .map_err(chain_error("create a writer over a served disk"))?;
                            let own = DeltaSlot {
                                index,
                                path: PathBuf::new(),
                                root: true,
                                data_disk: None,
                            };
                            name_writer(&mut spec, &own, &writer.path)?;
                            continue;
                        }
                    };
                    (
                        base,
                        DeltaSlot {
                            index,
                            path: PathBuf::new(),
                            root: true,
                            data_disk: None,
                        },
                    )
                }
                DriveRole::DataDisk { position }
                    if spec
                        .data_disks
                        .get(position)
                        .is_some_and(|disk| disk.scratch) =>
                {
                    (
                        slot.path.as_path().to_path_buf(),
                        DeltaSlot {
                            index,
                            path: PathBuf::new(),
                            root: false,
                            data_disk: Some(position),
                        },
                    )
                }
                _ => continue,
            };
            let drive = drive_of(vm, index);
            // A disk that keeps versions stands on the base name that such a disk has in every
            // VM: a version of it is laid out under another sandbox's VM as it is.
            let versioned = if delta.root {
                spec.root_keeps_versions
            } else {
                delta
                    .data_disk
                    .and_then(|position| spec.data_disks.get(position))
                    .is_some_and(|disk| disk.keeps_versions)
            };
            let begins_as = if delta.root {
                versions.root
            } else {
                versions.data
            };
            let writer = if let Some(version) = begins_as {
                began_as_version += 1;
                let base = version.base.unwrap_or(&base);
                agentrun_chains::hold::lay_out(
                    version.hold,
                    version.head,
                    &drive,
                    BaseSource::File(base),
                    self.settings.writer,
                )
            } else if versioned && delta.root {
                drive.create_versioned_root(&base, slot.size_bytes, self.settings.writer)
            } else if versioned {
                drive.create_versioned(&base, slot.size_bytes, self.settings.writer)
            } else {
                drive.create(
                    BaseSource::File(&base),
                    slot.size_bytes,
                    self.settings.writer,
                )
            }
            .map_err(chain_error("create a drive's writer"))?;
            name_writer(&mut spec, &delta, &writer.path)?;
        }
        let asked = usize::from(versions.root.is_some()) + usize::from(versions.data.is_some());
        if asked != began_as_version {
            return Err(invalid(
                "a disk version to begin as, and no such disk in the VM's description",
            ));
        }
        VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        Ok(spec)
    }

    /// The memory device a restore's run opens, decided before its disks are laid out exactly
    /// as the layout after them opens it: the whole chain's (`Some(None)`), a part's over the
    /// base the run maps (`Some(Some(..))`), or none.
    #[allow(clippy::too_many_arguments)]
    fn memory_open(
        &self,
        vm: &VmDir,
        closure: &ServedClosure,
        memory: Option<&crate::flat::MappedImage>,
        part: Option<&crate::flat::RemotePart>,
        hold: Option<&Hold>,
        name: &str,
        held: &Option<HeldPart>,
        under: Option<&crate::flat::MappedImage>,
    ) -> Option<Option<crate::subsystems::served::PartOpen>> {
        let part_open = |part: &crate::flat::RemotePart, base: Option<PathBuf>| {
            let serves = closure
                .memory
                .as_ref()
                .is_some_and(|memory| memory.document.as_bytes() == part.chain.as_bytes());
            (serves && self.settings.layered_memory).then_some(Some(
                crate::subsystems::served::PartOpen {
                    first: part.first,
                    last: part.last,
                    base,
                },
            ))
        };
        if let Some(mapped) = memory {
            // A filled part lies over the image with no device; a remote one is mapped from its
            // device over the image the run links.
            if mapped.part.is_some() {
                return None;
            }
            let remote = mapped.remote.as_ref()?;
            return part_open(remote, Some(vm.file(&mapped.link_name())));
        }
        if let Some(part) = part {
            return part_open(part, None);
        }
        let Some(held) = held else {
            return Some(None);
        };
        // A held part's device opens where the hold keeps the head and no filled copy stands
        // in the part's place: over the base file where the run maps one, else over the device
        // of the generations below it.
        let hold = hold?;
        fs::symlink_metadata(hold.dir().join(memory_head(name))).ok()?;
        let filled = match (held.over_device, under) {
            (false, _) => self.filled_copy(&held.part, vm.path()).is_some(),
            (true, Some(mapped)) => mapped.part.is_some(),
            (true, None) => false,
        };
        if filled {
            return None;
        }
        let file = !held.over_device || under.is_some();
        part_open(&held.part, file.then(|| vm.file(MEMORY_BASE)))
    }

    /// Lays out a restore's disks: each writable disk over its chain or the device that serves
    /// it, the served record, and the overlay images from the devices that serve them or the
    /// recorder's devices.
    #[allow(clippy::too_many_arguments)]
    fn lay_out_served_disks(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        served: Option<&ServedClosure>,
        images: Option<&super::served::ImagesToServe>,
        laps: &mut LayoutLaps,
    ) -> Result<VmSpec, BoxError> {
        let (mut spec, mut image_nodes) = self.lay_out_disks(
            vm,
            checkpoint,
            saved,
            served.map(|closure| (closure, sandbox, generation)),
            images,
            laps,
        )?;
        laps.lap("disks");
        if let Some(closure) = served {
            write_served(closure, vm.path())?;
        }
        laps.lap("write_served");
        // The images this node does not hold decoded: the devices that serve them, beside the
        // served disk's where the run stands on one, else of a backing of their own.
        if let (Some(images), Some(closure)) = (images, served) {
            let nodes = match image_nodes.take() {
                Some(nodes) => nodes,
                None => self
                    .served_runs()?
                    .open_lowers(sandbox, generation, closure, images)?,
            };
            self.map_served_images(vm, images, &nodes, &mut spec)?;
            tracing::info!(
                %sandbox,
                images = spec.overlay.as_ref().map_or(0, |overlay| overlay.images.len()),
                served = images.places.len(),
                record = images.image_reads.is_some(),
                "a restore maps the images this node has not decoded from the devices that serve them"
            );
        }
        // A recorder maps the images it records from recording devices.
        let recording = self.recording_images.lock().get(&sandbox).cloned();
        if let (Some(recording), Some(closure)) = (recording, served) {
            self.map_recording_images(vm, sandbox, generation, closure, &recording, &mut spec);
        }
        laps.lap("images");
        Ok(spec)
    }

    /// Lays out a cold boot's disks as a restore's: the guest that was paused to its disks alone
    /// may have run over devices of a closure from elsewhere (a move, a published checkpoint), and
    /// its layers lie over them. Its memory is new: the run's record names no memory of that
    /// closure, which its next capture would else stand on.
    fn lay_out_cold_boot_in(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
    ) -> Result<VmSpec, BoxError> {
        let mut served = ServedClosure::read(checkpoint)?;
        if let Some(closure) = served.as_mut() {
            closure.memory = None;
        }
        let images = match &served {
            Some(closure) => super::served::images_to_serve(
                closure,
                saved.spec().overlay.as_ref(),
                &self.settings.shard_dirs(),
                self.settings.served_pmem_images,
            )?,
            None => None,
        };
        let spec = self.lay_out_served_disks(
            vm,
            sandbox,
            generation,
            checkpoint,
            saved,
            served.as_ref(),
            images.as_ref(),
            &mut LayoutLaps::new(),
        )?;
        VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        Ok(spec)
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out_restore_in(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        planned: crate::flat::PlannedMemory<'_>,
        laps: &mut LayoutLaps,
    ) -> Result<LaidOutRestore, BoxError> {
        let crate::flat::PlannedMemory {
            image: memory,
            part,
            paged: whole,
        } = planned;
        // A recorder restores over the closure it was given, with no playback: it would record
        // its own playback.
        let recording = self.recording.lock().get(&sandbox).cloned();
        let playback = match recording {
            Some(_) => agentrun_node_channel::records::backing::Playback::Off,
            None => self.settings.served_memory.playback,
        };
        let records = recording.is_some();
        let mut served = match recording {
            Some(closure) => Some(closure),
            None => ServedClosure::read(checkpoint)?,
        };
        // The run stands on the chain that has the checkpoint's own layers in it, and its next
        // capture lies over that one.
        if let (Some(closure), Some(chain)) = (&mut served, whole) {
            closure.memory = Some(chain.clone());
        }
        // A recorder maps its images as the build did; any other restore maps each image it does
        // not hold decoded from the device that serves it.
        let images = match &served {
            Some(closure) if !records => super::served::images_to_serve(
                closure,
                saved.spec().overlay.as_ref(),
                &self.settings.shard_dirs(),
                self.settings.served_pmem_images,
            )?,
            _ => None,
        };
        laps.lap("closure");
        let name = hold_name(checkpoint)?;
        let hold = self.open_hold(&name).ok();
        // The remote part the held memory chain holds, where it holds one: the run maps it from
        // its filled copy or its own device, never from the whole chain's.
        let held = (hold.as_ref().filter(|_| whole.is_none()))
            .and_then(|hold| held_part(hold, &memory_head(&name)));
        // What the captured run read first is what the next one reads first. The chain's own order
        // is that of whoever its publication recorded.
        let play = MemoryPlay {
            playback,
            first_reads: match (&hold, &served) {
                (Some(hold), Some(closure)) if !records && closure.memory.is_some() => {
                    kept_memory_reads(&hold.dir().join(MEMORY_READS))
                }
                _ => Vec::new(),
            },
        };
        laps.lap("hold");
        // An image of the generations below the held chain's part lies under the held chain;
        // any other is the run's whole memory.
        let (memory, under) = match memory {
            Some(mapped) if mapped.under_hold => (None, held.as_ref().map(|_| mapped)),
            memory => (memory, None),
        };
        // The run's memory device is opened before its disks are laid out, on this thread: the
        // open is sent now, the remote process opens the device while the disks are laid out,
        // and its answer is read after them. A flat image of the chain is the run's memory: no
        // memory device serves it.
        let sent = match served.as_ref().and_then(|closure| {
            let open = self.memory_open(
                vm,
                closure,
                memory,
                part,
                hold.as_ref(),
                &name,
                &held,
                under,
            )?;
            Some((closure, open))
        }) {
            Some((closure, open)) => self.served_runs()?.send_memory(
                sandbox,
                generation,
                closure,
                &play,
                open.as_ref(),
            )?,
            None => None,
        };
        laps.lap("memory_device");
        let disks = self.lay_out_served_disks(
            vm,
            sandbox,
            generation,
            checkpoint,
            saved,
            served.as_ref(),
            images.as_ref(),
            laps,
        );
        // The answer is read whatever the disks answered: a failed layout closes its run, and
        // the backing the remote process opened with it.
        let opened = sent.map(|sent| {
            let open = sent.part().cloned();
            (open, sent.wait())
        });
        laps.lap("part");
        let spec = disks?;
        let mut early: EarlyMemory = None;
        let (mut device, mut paged) = (None, None);
        if let Some((open, nodes)) = opened {
            let nodes = nodes?;
            match open {
                Some(open) => early = Some((open, nodes)),
                None => {
                    let chain = (served.as_ref()).and_then(|closure| closure.memory.as_ref());
                    if nodes.paged {
                        paged = chain;
                    } else {
                        device = chain.map(|chain| (nodes.node, chain));
                    }
                }
            }
        }
        let run = (sandbox, generation, &play);
        // A guest with a live filesystem maps its memory shared, as a vhost-user device does:
        // it restores an image by a copy, with no layer over it.
        let shared = !saved.spec().filesystems.is_empty();
        let image_mode = if shared {
            RestoreMode::Copy
        } else {
            RestoreMode::Mmap
        };
        // A flat memory image of the checkpoint's whole chain is its memory: the run links it,
        // so the image's inode stays while the VMM maps it, and stands on it as on an image.
        if let Some(mapped) = memory {
            let image = vm.file(&mapped.link_name());
            link_file(&mapped.image, &image)?;
            // An image of a prefix of the chain: the filled part of the newer generations lies
            // over it, and the run maps the two as layered memory.
            if let Some(part) = &mapped.part {
                let layered = self.stand_on_part(vm, &image, part)?;
                self.layered.lock().insert((sandbox, generation.0), layered);
                return Ok(LaidOutRestore {
                    spec,
                    memory: RestoreMemory {
                        image,
                        lineage: Vec::new(),
                    },
                    mode: RestoreMode::Mmap,
                });
            }
            // An image of a prefix of the chain whose newer generations no filled copy holds:
            // their part's device serves them over the image.
            if let Some(remote) = &mapped.remote {
                let layered = self.stand_on_part_device(
                    vm,
                    (run, &mut early),
                    served.as_ref(),
                    UnderPart::File(&image),
                    remote,
                )?;
                self.layered.lock().insert((sandbox, generation.0), layered);
                return Ok(LaidOutRestore {
                    spec,
                    memory: RestoreMemory {
                        image,
                        lineage: Vec::new(),
                    },
                    mode: RestoreMode::Mmap,
                });
            }
            let layered = if self.settings.layered_memory && !shared {
                Some(self.stand_on_image(vm.path(), &image)?)
            } else {
                None
            };
            if let Some(layered) = layered {
                self.layered.lock().insert((sandbox, generation.0), layered);
            }
            return Ok(LaidOutRestore {
                spec,
                memory: RestoreMemory {
                    image,
                    lineage: Vec::new(),
                },
                mode: image_mode,
            });
        }
        let own = checkpoint.join(&self.settings.memory_file);
        // A closure fetched with its memory holds it whole in the file its chain stands for, which
        // is the base's where the checkpoint was taken as layers. The base of any other checkpoint
        // is not its memory without the layers its hold keeps. A served record may name the disks
        // or the images of a template alone.
        let is_whole = !records && (served.as_ref()).is_none_or(|closure| closure.memory.is_none());
        let base = checkpoint.join(MEMORY_BASE);
        let image = if is_whole
            && crate::entry::remote::is_fetched_closure(checkpoint)
            && !own.is_file()
            && base.is_file()
        {
            base
        } else {
            own
        };
        // A chain over a template pushed here: the part's device presents the template's
        // generations as the device below it.
        if let Some(part) = part {
            let layered = self.stand_on_part_device(
                vm,
                (run, &mut early),
                served.as_ref(),
                UnderPart::Device(Path::new(""), *part.chain.as_bytes()),
                part,
            )?;
            self.layered.lock().insert((sandbox, generation.0), layered);
            return Ok(LaidOutRestore {
                spec,
                memory: RestoreMemory {
                    image,
                    lineage: Vec::new(),
                },
                mode: RestoreMode::Mmap,
            });
        }
        // The pager gives a guest its chain's pages alone: layers that a hold keeps over the chain
        // are to be a generation of the chain before its restore is laid out.
        if let Some(chain) = paged {
            if (hold.as_ref().filter(|_| whole.is_none())).is_some_and(|hold| {
                fs::symlink_metadata(hold.dir().join(memory_head(&name))).is_ok()
            }) {
                return Err(invalid(format!(
                    "the checkpoint {name} keeps layers over a chain that a pager serves"
                )));
            }
            let layered = self.stand_on_pages(vm, chain)?;
            self.layered.lock().insert((sandbox, generation.0), layered);
            return Ok(LaidOutRestore {
                spec,
                memory: RestoreMemory {
                    image,
                    lineage: Vec::new(),
                },
                mode: RestoreMode::Mmap,
            });
        }
        let mut layered = None;
        if let Some(hold) = &hold {
            let head = memory_head(&name);
            if fs::symlink_metadata(hold.dir().join(&head)).is_ok() {
                layered = Some(match &held {
                    Some(held) => self.lay_out_over_part(
                        vm,
                        (run, &mut early),
                        served.as_ref(),
                        HeldOver {
                            hold,
                            head: &head,
                            held,
                            under,
                        },
                        checkpoint,
                    )?,
                    None => {
                        let base = match &device {
                            Some((node, chain)) => MemoryBase::Device { node, chain },
                            None => MemoryBase::Checkpoint(checkpoint),
                        };
                        self.lay_out_memory(vm, hold, &head, base)?
                    }
                });
            }
        }
        if layered.is_none()
            && self.settings.layered_memory
            && let Some((node, chain)) = &device
        {
            // A guest the memory device serves is layered over it: its next capture writes the
            // pages it wrote into a layer of its own.
            layered = Some(self.stand_on_device(vm, node, chain)?);
        }
        if layered.is_none()
            && is_whole
            && self.settings.layered_memory
            && !shared
            && fs::metadata(&image).is_ok_and(|meta| meta.is_file())
        {
            layered = Some(self.stand_on_image(vm.path(), &image)?);
        }
        let mode = if layered.is_none() {
            image_mode
        } else {
            RestoreMode::Mmap
        };
        if let Some(layered) = layered {
            self.layered.lock().insert((sandbox, generation.0), layered);
        }
        Ok(LaidOutRestore {
            spec,
            memory: RestoreMemory {
                image,
                lineage: Vec::new(),
            },
            mode,
        })
    }

    /// Lays out each writable disk of a checkpoint's VM `saved` in `vm`: a new writer over the
    /// disk's sealed chain in the checkpoint's hold, or over a flat closure's image. A disk the
    /// `served` closure names stands on a device of its chain, with the hold above the device
    /// where the hold keeps a chain over it; the first such disk's backing serves the overlay
    /// images `images` names beside it. Answers the VM naming the new writers, and the device
    /// node of each image `images` names where a disk's backing serves them.
    fn lay_out_disks(
        &self,
        vm: &VmDir,
        checkpoint: &Path,
        saved: &VmDescription,
        served: Option<(&ServedClosure, SandboxId, ExecutionGeneration)>,
        images: Option<&super::served::ImagesToServe>,
        laps: &mut LayoutLaps,
    ) -> Result<(VmSpec, Option<Vec<PathBuf>>), BoxError> {
        let name = hold_name(checkpoint)?;
        let slots = saved_slots(saved);
        let hold = self.open_hold(&name).ok();
        let mut spec = saved.spec().clone();
        let laid_as = |form| METRICS.restore_disks_total.with(form).inc();
        // One root backing serves an execution: the first served disk's carries the images.
        let mut images = images;
        let mut image_nodes = None;
        for slot in &slots {
            let size = saved
                .layout()
                .drives()
                .iter()
                .find(|drive| u32::try_from(drive.index).ok() == Some(slot.index))
                .map_or(0, |drive| drive.size_bytes);
            // A disk a backing serves: a writer of its own over the served device.
            if let Some((closure, sandbox, generation)) = served
                && let Some(disk) = closure.disk(slot.index)
            {
                // The node is told the chain the device serves: a capture over the device
                // references its layers.
                self.recorded.record_or_warn(self.data.path(), &disk.chain);
                laps.lap("disk_record");
                let (base, nodes) = self.served_runs()?.open_disk(
                    vm,
                    sandbox,
                    generation,
                    closure,
                    disk,
                    images.take(),
                )?;
                laps.lap("disk_open");
                if image_nodes.is_none() && !nodes.is_empty() {
                    image_nodes = Some(nodes);
                }
                // A checkpoint of a run over the device holds the layers the run wrote above it.
                let head = sealed_name(&name, slot.index, None);
                // Only a chain a capture held over the device is laid out over it: one a settle laid
                // out of the disk's layers stands on its image, and a start that read the served
                // record before the settle rewrote it opens the device bare.
                let held = hold.as_ref().filter(|hold| {
                    hold.chain(&head)
                        .is_ok_and(|chain| chain.base().0 == ParentKind::DeviceDescriptor)
                });
                laid_as(match held {
                    Some(_) => RestoredDisk::LayersDevice,
                    None => RestoredDisk::Device,
                });
                let writer = match held {
                    Some(hold) => lay_out(
                        hold,
                        &head,
                        &drive_of(vm, slot.index),
                        BaseSource::Device(&base),
                        self.settings.writer,
                    )
                    .map_err(chain_error("lay out a held chain over a served disk"))?,
                    None => drive_of(vm, slot.index)
                        .create(BaseSource::Device(&base), size, self.settings.writer)
                        .map_err(chain_error("create a writer over a served disk"))?,
                };
                name_writer(&mut spec, slot, &writer.path)?;
                laps.lap("disk_writer");
                continue;
            }
            let image = checkpoint.join(image_name(slot.index));
            let held = hold.as_ref().filter(|hold| {
                fs::symlink_metadata(hold.dir().join(sealed_name(&name, slot.index, None))).is_ok()
            });
            if held.is_none() && fs::metadata(&image).is_ok_and(|meta| meta.is_file()) {
                // A flat closure: the disk is one image, which the run lays a writer over.
                not_taken_back(checkpoint, slot.index)?;
                laid_as(RestoredDisk::Image);
                let base = self.base_of(vm, &image, slot.index)?;
                let writer = drive_of(vm, slot.index)
                    .create(BaseSource::File(&base), size, self.settings.writer)
                    .map_err(chain_error("create a writer over a flat closure"))?;
                name_writer(&mut spec, slot, &writer.path)?;
                continue;
            }
            let hold = hold.as_ref().ok_or_else(|| {
                boxed(EngineError::ArtifactUnavailable {
                    what: format!("the disks of checkpoint {name} are not held here"),
                    location: snafu::location!(),
                })
            })?;
            let head = sealed_name(&name, slot.index, None);
            if fs::symlink_metadata(hold.dir().join(&head)).is_err() {
                return Err(boxed(EngineError::ArtifactUnavailable {
                    what: format!("the hold of {name} keeps no chain of drive {}", slot.index),
                    location: snafu::location!(),
                }));
            }
            laid_as(RestoredDisk::Layers);
            let laid = self
                .base_of(vm, &checkpoint.join(image_name(slot.index)), slot.index)
                .and_then(|base| {
                    let (drive, base) = (drive_of(vm, slot.index), BaseSource::File(&base));
                    lay_out(hold, &head, &drive, base, self.settings.writer)
                        .map_err(chain_error("lay out a held chain"))
                });
            let writer = match laid {
                Ok(writer) => writer,
                // A chain that went under the lay-out is told as what took it.
                Err(error) => {
                    not_taken_back(checkpoint, slot.index)?;
                    return Err(error);
                }
            };
            name_writer(&mut spec, slot, &writer.path)?;
        }
        Ok((spec, image_nodes))
    }

    /// Has the run of `vm` open each image `images` places in `spec` through an alias in `vm` of
    /// the device node that serves it, in the order of `nodes`; the VMM's driver makes each alias
    /// a node of its device. The image keeps its name in the decoded store, by which a run of the
    /// next checkpoint finds it once this run and its devices are gone.
    fn map_served_images(
        &self,
        vm: &VmDir,
        images: &super::served::ImagesToServe,
        nodes: &[PathBuf],
        spec: &mut VmSpec,
    ) -> Result<(), BoxError> {
        let Some(overlay) = spec.overlay.as_mut() else {
            return Ok(());
        };
        for (index, node) in images.places.iter().zip(nodes) {
            let path = alias_image(vm, *index, node).map_err(|reason| {
                boxed(EngineError::ArtifactUnavailable {
                    what: format!("image {index} is not mapped from its served device: {reason}"),
                    location: snafu::location!(),
                })
            })?;
            overlay.served.insert(*index, path);
        }
        Ok(())
    }

    /// Has the recorder run of `sandbox` at `generation` map `images` from recording devices of
    /// one root backing of their own, each through an alias in `vm` of its device's node, which
    /// the VMM's driver makes a node of the device. A backing that does not
    /// open leaves every image on its file, and the recording records none of them.
    fn map_recording_images(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        images: &[RecordingImage],
        spec: &mut VmSpec,
    ) {
        let Some(overlay) = spec.overlay.as_mut() else {
            return;
        };
        let nodes = match self
            .served_runs()
            .and_then(|runs| runs.open_images(sandbox, generation, closure, images))
        {
            Ok(nodes) => nodes,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a recorder's images are not served: it maps their files and records none of them");
                return;
            }
        };
        for (image, node) in images.iter().zip(&nodes) {
            if image.index >= overlay.images.len() {
                continue;
            }
            match alias_image(vm, image.index, node) {
                Ok(path) => {
                    overlay.served.insert(image.index, path);
                }
                Err(reason) => {
                    tracing::warn!(%sandbox, image = image.index, %reason, "a recorder maps an image's file: its reads are not recorded");
                }
            }
        }
    }

    /// Stands a memory writer on the served memory device at `node`, which serves `chain`, in
    /// `vm`: the device bound as the base the writer stands on. Answers the memory a restore
    /// maps: the device alone.
    fn stand_on_device(
        &self,
        vm: &VmDir,
        node: &Path,
        chain: &ServedChain,
    ) -> Result<LayeredMemory, BoxError> {
        let size =
            agentrun_chains::bind_memory_device(vm, MEMORY_BASE, node, *chain.document.as_bytes())
                .map_err(chain_error("bind a served memory device"))?;
        agentrun_chains::Writer::create(
            vm.path(),
            MEMORY_WRITER,
            ParentKind::DeviceDescriptor,
            MEMORY_BASE,
            size,
            self.settings.writer,
        )
        .map_err(chain_error("create a memory writer over a served device"))?;
        Ok(LayeredMemory {
            base: vm.file(agentrun_chains::MEMORY_DEVICE_ALIAS),
            layers: Vec::new(),
            runs: None,
        })
    }

    /// Names `chain`, which a pager serves, as the memory base of `vm`, with a writer over it for
    /// the next capture. Nothing is mapped: no layer, and a base that leads nowhere.
    fn stand_on_pages(&self, vm: &VmDir, chain: &ServedChain) -> Result<LayeredMemory, BoxError> {
        let document = MemoryChainDocument::decode(chain.manifest.as_bytes())
            .map_err(|error| invalid(format!("a memory chain does not decode: {error}")))?;
        let size = document
            .total_pages()
            .saturating_mul(agentrun_artifact_format::PAGE_SIZE);
        let content = *chain.document.as_bytes();
        agentrun_chains::bind_paged_memory(vm, MEMORY_BASE, size, content)
            .map_err(chain_error("name a paged memory chain"))?;
        agentrun_chains::Writer::create(
            vm.path(),
            MEMORY_WRITER,
            ParentKind::DeviceDescriptor,
            MEMORY_BASE,
            size,
            self.settings.writer,
        )
        .map_err(chain_error("create a memory writer over a paged chain"))?;
        Ok(LayeredMemory {
            base: vm.file(agentrun_chains::MEMORY_DEVICE_ALIAS),
            layers: Vec::new(),
            runs: None,
        })
    }

    /// Links a held memory chain into `vm`: each layer, the run table, the base, and a new
    /// writer over the head for the next capture. A chain over a served memory device stands on
    /// the device the restore opened, bound again as the chain's base.
    fn lay_out_memory(
        &self,
        vm: &VmDir,
        hold: &Hold,
        head: &str,
        base: MemoryBase<'_>,
    ) -> Result<LayeredMemory, BoxError> {
        let chain = hold
            .chain(head)
            .map_err(chain_error("read a memory chain"))?;
        let mut layers = Vec::with_capacity(chain.sealed().len());
        for sealed in chain.sealed() {
            let to = vm.file(&sealed.name);
            link_file(&hold.dir().join(&sealed.name), &to)?;
            layers.push(to);
        }
        let runs_name = runs_name(head);
        let runs = vm.file(&runs_name);
        let held_runs = hold.dir().join(&runs_name);
        let runs = if fs::symlink_metadata(&held_runs).is_ok() {
            link_file(&held_runs, &runs)?;
            Some(runs)
        } else {
            None
        };
        let base = match base {
            MemoryBase::Checkpoint(checkpoint) => {
                let base = vm.file(MEMORY_BASE);
                link_base(&checkpoint.join(MEMORY_BASE), &base)?;
                base
            }
            MemoryBase::Device {
                node,
                chain: served,
            } => {
                agentrun_chains::bind_memory_device(
                    vm,
                    MEMORY_BASE,
                    node,
                    *served.document.as_bytes(),
                )
                .map_err(chain_error("bind a served memory device"))?;
                vm.file(agentrun_chains::MEMORY_DEVICE_ALIAS)
            }
        };
        agentrun_chains::Writer::create(
            vm.path(),
            MEMORY_WRITER,
            ParentKind::SealedDelta,
            head,
            chain.size(),
            self.settings.writer,
        )
        .map_err(chain_error("create a memory writer"))?;
        if local_layers(&chain) >= FOLD_AT {
            self.folds.submit(FoldJob {
                merging: self.root_of_path(vm.path()).merging(),
                dir: vm.path().to_path_buf(),
                head: head.to_owned(),
            });
        }
        Ok(LayeredMemory { base, layers, runs })
    }

    /// Waits until every memory fold of a running guest queued so far ran.
    pub fn settle_memory_folds(&self) {
        self.folds.settle();
    }

    fn seal_in(
        &self,
        sandbox: SandboxId,
        capture: &Capture,
    ) -> Result<Option<HeldChains>, BoxError> {
        let name = hold_name(&capture.dir)?;
        let slots = delta_slots(&capture.description)?;
        let memory_writer = slots
            .first()
            .and_then(|slot| slot.path.parent())
            .map(|dir| dir.join(MEMORY_WRITER))
            .filter(|path| capture.memory == MemoryForm::Layered && is_sealed(path).is_ok());
        if slots.is_empty() && memory_writer.is_none() {
            return Ok(None);
        }
        // The hold goes to the shard of the run's chains: its links are of their files.
        let root = self.shards.of_hold(&name).unwrap_or_else(|| {
            self.root_of_path(
                slots
                    .first()
                    .and_then(|slot| slot.path.parent())
                    .unwrap_or(&capture.dir),
            )
        });
        let hold = match Hold::open(root, &name) {
            Ok(hold) => hold,
            Err(_) => Hold::create(root, &name, &capture.dir)
                .map_err(chain_error("create a checkpoint's hold"))?,
        };
        let result = {
            let left = || self.hurries.lock().contains_key(&sandbox);
            let folding = Folding {
                // The stop of a move: its guest stands until the target runs it, and its rounds
                // sent the deltas as they are.
                policy: match capture.form {
                    CaptureForm::Held => FoldPolicy::STOP,
                    CaptureForm::Resumes | CaptureForm::Ends => self.settings.fold,
                },
                left: &left,
            };
            let writer = memory_writer.as_deref();
            self.seal_into(&hold, capture, &slots, writer, folding)
        };
        if result.is_err() {
            let _ = Hold::open(root, &name).map(Hold::release);
        }
        let held = result?;
        if capture.form.guest_runs_after()
            && self.settings.layered_memory
            && let Some(dir) = slots.first().and_then(|slot| slot.path.parent())
            && let Err(error) = self.stand_next_writer(dir, capture, &held)
        {
            // The capture stands; the guest's next capture finds no writer and is refused.
            tracing::warn!(dir = %dir.display(), %error, "no memory writer stands for the next capture");
        }
        Ok(Some(held))
    }

    /// Keeps, in the hold of `held`, the first reads the root device of `sandbox`'s served run
    /// recorded of the one served drive the capture holds a chain of: its cut's prefetch list. A
    /// run over no served drive, or over more than one, keeps none. A flush that fails is
    /// logged, and the capture seals without a record: its cut keeps its parent's hint.
    fn keep_disk_reads(&self, sandbox: SandboxId, capture: &Capture, held: &HeldChains) {
        let Some(served) = &self.served else {
            return;
        };
        let Some(generation) = served.root_run(sandbox) else {
            return;
        };
        let Ok(Some(closure)) = ServedClosure::read(&capture.dir) else {
            return;
        };
        let mut drives = held
            .drives
            .iter()
            .filter(|drive| closure.disk(drive.drive).is_some());
        let (Some(drive), None) = (drives.next(), drives.next()) else {
            return;
        };
        let record = match served.disk_reads(sandbox, generation) {
            Ok(Some(record)) if !record.runs.is_empty() => record,
            Ok(_) => return,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a capture over a served disk keeps no read record");
                return;
            }
        };
        let kept = self
            .open_hold(&held.hold)
            .map_err(chain_error("open a checkpoint's hold"))
            .and_then(|hold| {
                write_record(
                    &hold.dir().join(drive_reads_name(drive.drive)),
                    &record,
                    "a served disk's read record",
                )
            });
        if let Err(error) = kept {
            tracing::warn!(%sandbox, %error, "a capture over a served disk keeps no read record");
        }
    }

    /// Keeps, in the hold of `held`, the first reads the memory device of `sandbox`'s one
    /// memory-backed run recorded: the prefetch list of the memory chain a publication encodes.
    /// A run over no memory device, a sandbox with several, or an empty record keeps none; a
    /// flush that fails is logged, and the capture seals without a record.
    fn keep_memory_reads(&self, sandbox: SandboxId, held: &HeldChains) {
        let Some(served) = &self.served else {
            return;
        };
        let Some(generation) = served.memory_run(sandbox) else {
            return;
        };
        let record = match served.memory_reads(sandbox, generation) {
            Ok(Some(record)) if !record.runs.is_empty() => record,
            Ok(_) => return,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a capture over a memory device keeps no read record");
                return;
            }
        };
        let kept = self
            .open_hold(&held.hold)
            .map_err(chain_error("open a checkpoint's hold"))
            .and_then(|hold| {
                write_record(
                    &hold.dir().join(MEMORY_READS),
                    &record,
                    "a memory device's read record",
                )
            });
        match kept {
            Ok(()) => tracing::info!(
                %sandbox,
                runs = record.runs.len(),
                "a capture over a memory device keeps its read record"
            ),
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a capture over a memory device keeps no read record");
            }
        }
    }

    /// Stands the memory writer of the next capture of a guest that runs on after `capture`, in
    /// its chain directory `dir`: over the image a booted guest's first capture wrote, or over
    /// the layer a layered capture sealed, laid out as its hold keeps the chain. A writer that
    /// stands already is kept.
    fn stand_next_writer(
        &self,
        dir: &Path,
        capture: &Capture,
        held: &HeldChains,
    ) -> Result<(), BoxError> {
        let writer = dir.join(MEMORY_WRITER);
        let standing = fs::symlink_metadata(&writer).is_ok()
            && !is_sealed(&writer).map_err(chain_error("read a memory writer"))?;
        if standing {
            return Ok(());
        }
        match (capture.memory, &held.memory) {
            (MemoryForm::Layered, Some(head)) => {
                let hold = self
                    .open_hold(&held.hold)
                    .map_err(chain_error("open a hold"))?;
                let chain = hold
                    .chain(head)
                    .map_err(chain_error("read a memory chain"))?;
                for sealed in chain.sealed() {
                    replace_link(&hold.dir().join(&sealed.name), &dir.join(&sealed.name))?;
                }
                match fs::remove_file(&writer) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(io_error("remove a sealed memory writer", &writer)(error));
                    }
                }
                agentrun_chains::Writer::create(
                    dir,
                    MEMORY_WRITER,
                    ParentKind::SealedDelta,
                    head,
                    chain.size(),
                    self.settings.writer,
                )
                .map_err(chain_error("create a memory writer"))?;
                Ok(())
            }
            (MemoryForm::Image, _) => {
                let image = capture.dir.join(&self.settings.memory_file);
                if fs::metadata(&image).is_ok_and(|meta| meta.is_file()) {
                    self.stand_on_image(dir, &image)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Lays the filled part `part` over the flat memory image `image` in `vm`: the image linked
    /// as the base, the part linked under its part name, the run table of the two, and a writer
    /// over the part for the next capture. Answers the memory a restore maps.
    fn stand_on_part(
        &self,
        vm: &VmDir,
        image: &Path,
        part: &crate::flat::FilledPart,
    ) -> Result<LayeredMemory, BoxError> {
        if !self.settings.layered_memory {
            return Err(boxed(EngineError::invalid(
                "a filled part needs layered memory",
            )));
        }
        let base = vm.file(MEMORY_BASE);
        link_base(image, &base)?;
        let head = part.link_name();
        let layer = vm.file(&head);
        link_part(&part.path, &layer)?;
        let place = place_of(&layer)?;
        let (runs, size) = self.write_run_table(vm, &head, vec![place])?;
        if fs::symlink_metadata(vm.file(MEMORY_WRITER)).is_err() {
            agentrun_chains::Writer::create(
                vm.path(),
                MEMORY_WRITER,
                ParentKind::SealedDelta,
                &head,
                size,
                self.settings.writer,
            )
            .map_err(chain_error("create a memory writer over a filled part"))?;
        }
        Ok(LayeredMemory {
            base,
            layers: vec![layer],
            runs: Some(runs),
        })
    }

    /// Writes the run table of the chain that `head` heads in `vm`, whose layers keep their pages
    /// at `places`, newest first: derived where no restore over the same layers did so before.
    /// Answers its path and the size of the memory.
    fn write_run_table(
        &self,
        vm: &VmDir,
        head: &str,
        places: Vec<LayerPlace>,
    ) -> Result<(PathBuf, u64), BoxError> {
        let table = self.run_tables.table(places, || {
            let (table, _, chain) =
                runs::of_chain(vm.path(), head, None).map_err(chain_error("derive a run table"))?;
            let encoded = table.encode().map_err(|error| invalid(error.to_string()))?;
            let size = chain.size();
            Ok(DerivedTable { encoded, size })
        })?;
        let runs = vm.file(&runs_name(head));
        fs::write(&runs, &table.encoded).map_err(io_error("write a run table", &runs))?;
        Ok((runs, table.size))
    }

    /// Opens the device of `part` of `served`'s memory chain for the run `run`: over `base`
    /// where the run maps a base file, else over the device of the generations below the part,
    /// which the part's device presents.
    fn open_part_device(
        &self,
        (run, early): (RestoreRun<'_>, &mut EarlyMemory),
        served: Option<&ServedClosure>,
        part: &crate::flat::RemotePart,
        base: Option<PathBuf>,
    ) -> Result<crate::subsystems::served::MemoryNodes, BoxError> {
        let unavailable = |what: String| {
            boxed(EngineError::ArtifactUnavailable {
                what,
                location: snafu::location!(),
            })
        };
        let closure = served
            .filter(|closure| {
                closure
                    .memory
                    .as_ref()
                    .is_some_and(|memory| memory.document.as_bytes() == part.chain.as_bytes())
            })
            .ok_or_else(|| {
                unavailable(format!(
                    "the part {}-{} of {} lies in no closure the remote process serves here",
                    part.first, part.last, part.chain
                ))
            })?;
        let (sandbox, generation, play) = run;
        let open = crate::subsystems::served::PartOpen {
            first: part.first,
            last: part.last,
            base,
        };
        // The device opened beside the disks, where it is of this part over this base.
        let opened = match early.take() {
            Some((asked, nodes)) if asked == open => Some(nodes),
            Some((asked, _)) => {
                tracing::warn!(
                    %sandbox,
                    asked_first = asked.first,
                    asked_last = asked.last,
                    "a part opened beside the disks is not the one the layout maps: it opens \
                     again, and the early device closes"
                );
                None
            }
            None => None,
        };
        let opened = match opened {
            Some(nodes) => Some(nodes),
            None => {
                self.served_runs()?
                    .open_memory(sandbox, generation, closure, play, Some(&open))?
            }
        };
        opened
            .filter(|nodes| nodes.descriptor.is_some())
            .ok_or_else(|| {
                unavailable(format!(
                    "the remote process presents no device of the part {}-{} of {}",
                    part.first, part.last, part.chain
                ))
            })
    }

    /// Names the base a part lies over as `memory.base` in `vm`: a file by a link, a device by
    /// its descriptor. Answers the base the VMM maps and the part's parent kind.
    fn stand_part_base(
        &self,
        vm: &VmDir,
        base: UnderPart<'_>,
    ) -> Result<(PathBuf, ParentKind), BoxError> {
        match base {
            UnderPart::File(file) => {
                let base = vm.file(MEMORY_BASE);
                link_base(file, &base)?;
                Ok((base, ParentKind::RawFile))
            }
            UnderPart::Device(node, content) => {
                agentrun_chains::bind_memory_device(vm, MEMORY_BASE, node, content)
                    .map_err(chain_error("bind a part's base device"))?;
                Ok((
                    vm.file(agentrun_chains::MEMORY_DEVICE_ALIAS),
                    ParentKind::DeviceDescriptor,
                ))
            }
        }
    }

    /// Maps the remote part `part` of `served`'s memory chain from its device over `base` in
    /// `vm`: the base named, the part's descriptor written under its part name over it, the
    /// device named beside it, the run table of the two, and a writer over the part for the next
    /// capture. A base `UnderPart::Device` is the device the part's device presents. Answers the
    /// memory a restore maps.
    fn stand_on_part_device(
        &self,
        vm: &VmDir,
        run: (RestoreRun<'_>, &mut EarlyMemory),
        served: Option<&ServedClosure>,
        base: UnderPart<'_>,
        part: &crate::flat::RemotePart,
    ) -> Result<LayeredMemory, BoxError> {
        if !self.settings.layered_memory {
            return Err(boxed(EngineError::invalid(
                "a remote part needs layered memory",
            )));
        }
        let mapped = match base {
            UnderPart::File(file) => Some(file.to_path_buf()),
            UnderPart::Device(..) => None,
        };
        let nodes = self.open_part_device(run, served, part, mapped)?;
        let base = match base {
            UnderPart::File(_) => base,
            UnderPart::Device(_, content) => UnderPart::Device(
                nodes.base.as_deref().ok_or_else(|| {
                    invalid("a part's device over no base file presents no base device")
                })?,
                content,
            ),
        };
        let (base, parent_kind) = self.stand_part_base(vm, base)?;
        let head = part.link_name();
        let descriptor = nodes
            .descriptor
            .as_deref()
            .ok_or_else(|| invalid("a part's device presents no descriptor"))?;
        restamp_descriptor(descriptor, &vm.file(&head), parent_kind, part)?;
        let device = link_part_device(&nodes.node, vm.path())?;
        let place = LayerPlace::of_device(part);
        let (runs, size) = self.write_run_table(vm, &head, vec![place])?;
        if fs::symlink_metadata(vm.file(MEMORY_WRITER)).is_err() {
            agentrun_chains::Writer::create(
                vm.path(),
                MEMORY_WRITER,
                ParentKind::SealedDelta,
                &head,
                size,
                self.settings.writer,
            )
            .map_err(chain_error("create a memory writer over a remote part"))?;
        }
        Ok(LayeredMemory {
            base,
            layers: vec![device],
            runs: Some(runs),
        })
    }

    /// The filled copy of `part` the part store holds, where it holds one that the run in `vm` can
    /// link. One on another filesystem is copied to the run's data directory first; where that
    /// finds no room, or fails, the run maps the part from its device.
    fn filled_copy(&self, part: &crate::flat::RemotePart, vm: &Path) -> Option<PathBuf> {
        let parts = self.parts.get()?;
        let held = parts.find(part.chain, part.first, part.last, Some(vm))?;
        let root = parts.root_for(vm);
        if !parts.is_apart(&held, root) {
            return Some(held.path);
        }
        let admit = |_| {
            let room = self.room.read().ok()?;
            let dir = root.parent().unwrap_or(root);
            let has_room = room.as_ref().is_none_or(|room| room.has_room(dir));
            has_room.then_some(())
        };
        match parts.bring(&held, root, admit) {
            Ok(copy) => copy.map(|copy| copy.path),
            Err(error) => {
                tracing::warn!(part = %held.path.display(), %error, "a filled part was not copied to the run's data directory");
                None
            }
        }
    }

    /// Links a held memory chain that holds the remote part `held` into `vm`, as
    /// [`LocalAssembly::lay_out_memory`] does: over the checkpoint's own base, the part's
    /// filled copy in the descriptor's place where the part store holds one, else the part from
    /// its device; over a base of which the checkpoint keeps no file, the part's device and the
    /// device of the generations below it, which the part's device presents.
    #[allow(clippy::too_many_arguments)]
    fn lay_out_over_part(
        &self,
        vm: &VmDir,
        (run, early): (RestoreRun<'_>, &mut EarlyMemory),
        served: Option<&ServedClosure>,
        over: HeldOver<'_>,
        checkpoint: &Path,
    ) -> Result<LayeredMemory, BoxError> {
        let HeldOver {
            hold,
            head,
            held,
            under,
        } = over;
        if !self.settings.layered_memory {
            return Err(boxed(EngineError::invalid(
                "a remote part needs layered memory",
            )));
        }
        let chain = hold
            .chain(head)
            .map_err(chain_error("read a memory chain"))?;
        // The file the part lies over: the checkpoint's own base, or the image of the
        // generations below a part whose base was a device, linked so its inode stays while the
        // VMM maps it. A part over a device with no such image stays over the device.
        let file = match (held.over_device, under) {
            (false, _) => Some(checkpoint.join(MEMORY_BASE)),
            (true, Some(mapped)) => {
                let image = vm.file(&mapped.link_name());
                link_file(&mapped.image, &image)?;
                Some(image)
            }
            (true, None) => None,
        };
        let filled = match (held.over_device, under) {
            (false, _) => self.filled_copy(&held.part, vm.path()),
            (true, Some(mapped)) => mapped.part.as_ref().map(|part| part.path.clone()),
            (true, None) => None,
        };
        let nodes = match (&filled, &file) {
            (Some(_), _) => None,
            (None, Some(_)) => Some(self.open_part_device(
                (run, &mut *early),
                served,
                &held.part,
                Some(vm.file(MEMORY_BASE)),
            )?),
            (None, None) => {
                Some(self.open_part_device((run, &mut *early), served, &held.part, None)?)
            }
        };
        let (base, parent_kind) = match (&file, &nodes) {
            (Some(file), _) => self.stand_part_base(vm, UnderPart::File(file))?,
            (None, Some(nodes)) => {
                let node = nodes.base.as_deref().ok_or_else(|| {
                    invalid("a part's device over no base file presents no base device")
                })?;
                self.stand_part_base(vm, UnderPart::Device(node, *held.part.chain.as_bytes()))?
            }
            (None, None) => return Err(invalid("a held part stands on nothing")),
        };
        let mut layers = Vec::with_capacity(chain.sealed().len());
        let mut places = Vec::with_capacity(chain.sealed().len());
        for sealed in chain.sealed() {
            let to = vm.file(&sealed.name);
            let from = hold.dir().join(&sealed.name);
            if sealed.name != held.name {
                link_file(&from, &to)?;
                places.push(place_of(&to)?);
                layers.push(to);
                continue;
            }
            match (&filled, &nodes) {
                // A filled copy is a part over a file: the base the run stands it on.
                (Some(copy), _) => {
                    link_part(copy, &to)?;
                    places.push(place_of(&to)?);
                    layers.push(to);
                }
                (None, Some(nodes)) => {
                    restamp_descriptor(&from, &to, parent_kind, &held.part)?;
                    places.push(LayerPlace::of_device(&held.part));
                    layers.push(link_part_device(&nodes.node, vm.path())?);
                }
                (None, None) => return Err(invalid("a held part maps from nowhere")),
            }
        }
        // The hold's run table maps the part from its device; a filled copy's place in the
        // chain is its payload, and the run directory derives its table again.
        let held_runs = hold.dir().join(runs_name(head));
        let runs = if filled.is_none() && fs::symlink_metadata(&held_runs).is_ok() {
            let runs = vm.file(&runs_name(head));
            link_file(&held_runs, &runs)?;
            runs
        } else {
            self.write_run_table(vm, head, places)?.0
        };
        agentrun_chains::Writer::create(
            vm.path(),
            MEMORY_WRITER,
            ParentKind::SealedDelta,
            head,
            chain.size(),
            self.settings.writer,
        )
        .map_err(chain_error("create a memory writer"))?;
        if local_layers(&chain) >= FOLD_AT {
            self.folds.submit(FoldJob {
                merging: self.root_of_path(vm.path()).merging(),
                dir: vm.path().to_path_buf(),
                head: head.to_owned(),
            });
        }
        Ok(LayeredMemory {
            base,
            layers,
            runs: Some(runs),
        })
    }

    /// Stands a memory writer on the memory image `image` in the chain directory `dir`: the
    /// image linked there as the base, which the VMM maps, and a writer of its size over it.
    /// Answers the memory a restore maps.
    fn stand_on_image(&self, dir: &Path, image: &Path) -> Result<LayeredMemory, BoxError> {
        let base = dir.join(MEMORY_BASE);
        link_base(image, &base)?;
        let size = fs::metadata(&base)
            .map_err(io_error("read a memory base", &base))?
            .len();
        if fs::symlink_metadata(dir.join(MEMORY_WRITER)).is_err() {
            agentrun_chains::Writer::create(
                dir,
                MEMORY_WRITER,
                ParentKind::RawFile,
                MEMORY_BASE,
                size,
                self.settings.writer,
            )
            .map_err(chain_error("create a memory writer"))?;
        }
        Ok(LayeredMemory {
            base,
            layers: Vec::new(),
            runs: None,
        })
    }

    fn seal_into(
        &self,
        hold: &Hold,
        capture: &Capture,
        slots: &[DeltaSlot],
        memory_writer: Option<&Path>,
        folding: Folding<'_>,
    ) -> Result<HeldChains, BoxError> {
        let name = hold.name();
        let mut drives = Vec::with_capacity(slots.len());
        let spec = capture.description.spec();
        for slot in slots {
            let dir = slot
                .path
                .parent()
                .ok_or_else(|| invalid("a drive's writer has no directory"))?;
            let vm = VmDir::at(dir);
            let drive = drive_of(&vm, slot.index);
            let head = sealed_name(name, slot.index, None);
            // A served device's descriptor stays with the closure the checkpoint names.
            let served_base =
                fs::symlink_metadata(vm.file(&agentrun_chains::device_alias(slot.index))).is_ok();
            // A scratch disk the checkpoint drops keeps no data of its own: the checkpoint
            // names its shared base alone, over which every restore lays a fresh writer.
            let scratch = slot
                .data_disk
                .and_then(|at| spec.data_disks.get(at))
                .is_some_and(|disk| disk.scratch);
            if capture.drops_scratch && scratch {
                let base = agentrun_chains::base_link(&vm, slot.index);
                if !served_base
                    && fs::symlink_metadata(&base).is_ok()
                    && fs::symlink_metadata(capture.dir.join(image_name(slot.index))).is_err()
                {
                    link_base_into(&vm, slot.index, &capture.dir)
                        .map_err(chain_error("link a base into its checkpoint"))?;
                }
                continue;
            }
            let chain = self.seal_drive(&drive, hold, &head, capture, &slot.path, folding)?;
            let base = agentrun_chains::base_link(&vm, slot.index);
            if !served_base
                && fs::symlink_metadata(&base).is_ok()
                && fs::symlink_metadata(capture.dir.join(image_name(slot.index))).is_err()
            {
                link_base_into(&vm, slot.index, &capture.dir)
                    .map_err(chain_error("link a base into its checkpoint"))?;
            }
            drives.push(HeldDrive {
                drive: slot.index,
                head,
                layers: chain.sealed().len(),
                base: fs::canonicalize(&base)
                    .ok()
                    .as_deref()
                    .and_then(super::chain_documents::decoded_assembly)
                    .map(|assembly| super::chain_documents::assembly_text(&assembly)),
                scratch,
            });
        }
        let memory = match memory_writer {
            Some(writer) => Some(self.seal_memory(hold, name, capture, writer)?),
            None => None,
        };
        Ok(HeldChains {
            hold: name.to_owned(),
            drives,
            memory,
        })
    }

    /// Stands, in the checkpoint of a run over a served closure, a hole of its size for each
    /// file a chain stands for once the checkpoint is published as extensions of the closure's
    /// chains: `memory.base` where the hold keeps memory layers over the memory device, and the
    /// image of each drive whose held chain lies over a served disk. A file there stays.
    fn stand_served_holes(&self, capture: &Capture, held: &HeldChains) -> Result<(), BoxError> {
        let Some(closure) = ServedClosure::read(&capture.dir)? else {
            return Ok(());
        };
        let hold = self
            .open_hold(&held.hold)
            .map_err(chain_error("open a hold"))?;
        let mut holes = Vec::new();
        if closure.memory.is_some()
            && let Some(head) = &held.memory
        {
            let chain = hold
                .chain(head)
                .map_err(chain_error("read a held memory chain"))?;
            holes.push((MEMORY_BASE.to_owned(), chain.size()));
        }
        for drive in &held.drives {
            if closure.disk(drive.drive).is_none() {
                continue;
            }
            let chain = hold
                .chain(&drive.head)
                .map_err(chain_error("read a held chain"))?;
            holes.push((image_name(drive.drive), chain.size()));
        }
        for (name, size) in holes {
            let path = capture.dir.join(&name);
            if fs::symlink_metadata(&path).is_ok() {
                continue;
            }
            fs::File::create_new(&path)
                .and_then(|file| file.set_len(size))
                .map_err(io_error("stand a served chain's file as a hole", &path))?;
        }
        Ok(())
    }

    /// Takes the chain of `drive`, which `named` was the writer of at the launch, into `hold` as
    /// `head`. A seal that a stop interrupted goes on.
    fn seal_drive(
        &self,
        drive: &Drive,
        hold: &Hold,
        head: &str,
        capture: &Capture,
        named: &Path,
        folding: Folding<'_>,
    ) -> Result<DiskChain, BoxError> {
        let vm = drive.vm();
        let mut writer = newest_writer_name(vm.path(), drive.index());
        if fs::symlink_metadata(vm.file(&writer)).is_err() {
            writer = named
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        // A drive that the hold has may have no directory any more.
        if fs::symlink_metadata(hold.dir().join(head)).is_err() {
            drive
                .point_at(&writer)
                .map_err(chain_error("name a drive's writer"))?;
        }
        let taking = match capture.form.disks() {
            DiskFate::SealedInPlace => Taking::Sealed,
            DiskFate::Cut => Taking::Cut,
        };
        let mut updater = NodeUpdater {
            writer: vm.file(&writer),
        };
        let root = self.root_of_path(hold.dir());
        take_into(root, hold, head, drive, taking, &mut updater, folding)
            .map_err(chain_error("hold a captured disk"))
    }

    /// Seals a layered guest's memory writer into the hold as `<hold>.m.cow`, with its run
    /// table beside it and the base linked into the checkpoint.
    fn seal_memory(
        &self,
        hold: &Hold,
        name: &str,
        capture: &Capture,
        writer: &Path,
    ) -> Result<String, BoxError> {
        let head = memory_head(name);
        let dir = writer
            .parent()
            .ok_or_else(|| invalid("a memory writer has no directory"))?;
        let base_data = self.memory_base_data(dir, writer)?;
        let held = capture.form == CaptureForm::Held;
        let sealed_now = fs::symlink_metadata(hold.dir().join(&head)).is_err();
        let mut planned = None;
        if sealed_now {
            if !is_sealed(writer).map_err(chain_error("read a memory writer"))? {
                // A fold made while the guest ran takes the place of the layers it folds, then
                // the plan keeps the chain's runs within the cap.
                self.place_memory_fold(dir)?;
                // Below the cap a join of a layer over a device would wait for the pages between
                // two runs, which may be nowhere on this node.
                let is_quick = !held && !memory_on_device(dir);
                let join = if is_quick { runs::JOIN_PAGES } else { 0 };
                // The pages the guest gave back are marked owned zero, or go back to the
                // base where the chain is above its cap.
                let block = agentrun_cow::delta::BLOCK;
                let given_back: Vec<std::ops::Range<u64>> = capture
                    .given_back
                    .iter()
                    .map(|range| range.start.div_ceil(block)..range.end / block)
                    .filter(|range| !range.is_empty())
                    .collect();
                planned = self.plan_memory(dir, writer, &base_data, join, &given_back)?;
            }
            let mut updater = NodeUpdater {
                writer: writer.to_path_buf(),
            };
            updater
                .update(&DriveUpdate::Seal)
                .map_err(|error| invalid(format!("the memory writer did not seal: {error}")))?;
            hold.link_paused(dir, MEMORY_WRITER, &head)
                .map_err(chain_error("hold a memory chain"))?;
        }
        let folds = self
            .fold_memory_at_the_limit(hold, &head)
            .map_err(chain_error("fold a memory chain"))?;
        if held && sealed_now {
            // What the guest's stop has left to send.
            let layer = hold.dir().join(&head);
            let sealed_bytes = fs::metadata(&layer).map_or(0, |meta| {
                std::os::unix::fs::MetadataExt::blocks(&meta) * 512
            });
            let generations = hold.chain(&head).map_or(0, |chain| chain.sealed().len());
            tracing::info!(
                artifact = %name,
                sealed_bytes,
                join_pages = planned.as_ref().map_or(0, runs::RunPlan::joined_pages),
                runs = planned.as_ref().map(|plan| plan.runs),
                // Above the cap the seal copies pages to come down to it, whatever the join.
                runs_unmerged = planned.as_ref().map(|plan| plan.merged_from),
                generations,
                folds,
                "a handoff's memory is sealed"
            );
        }
        let (table, _, _) = runs::of_chain(hold.dir(), &head, Some(base_data.as_slice()))
            .map_err(chain_error("derive a run table"))?;
        let bytes = table.encode().map_err(|error| invalid(error.to_string()))?;
        let runs = hold.dir().join(runs_name(&head));
        fs::write(&runs, bytes).map_err(io_error("write a run table", &runs))?;
        let base = dir.join(MEMORY_BASE);
        let kept = capture.dir.join(MEMORY_BASE);
        // A base the memory device serves stays with the closure the checkpoint names.
        if !memory_on_device(dir)
            && fs::symlink_metadata(&base).is_ok()
            && fs::symlink_metadata(&kept).is_err()
        {
            let source =
                fs::canonicalize(&base).map_err(io_error("resolve a memory base", &base))?;
            link_base(&source, &kept)?;
        }
        Ok(head)
    }

    /// Folds a hold's memory chain once it is `MAX_LAYERS` deep, so the next restore's writer
    /// stands on it: the local layers above the newest remote part (or filled part), folded by
    /// the hold's tiers. Nothing a VMM maps changes: the folds replace names in the hold only.
    /// No restore stands without them, so a kill that waits does not end them. Answers how many
    /// folds it made.
    fn fold_memory_at_the_limit(&self, hold: &Hold, head: &str) -> agentrun_chains::Result<usize> {
        let mut chain = hold.chain(head)?;
        if chain.sealed().len() < MAX_LAYERS {
            return Ok(0);
        }
        let mut folds = 0;
        let local = local_layers(&chain);
        let levels: Vec<u8> = chain.sealed()[..local].iter().map(|s| s.level()).collect();
        for window in self.settings.fold.plan(&levels) {
            fold_window(
                &self.root_of_path(hold.dir()).merging(),
                hold.dir(),
                &chain,
                window,
                &|| false,
            )?;
            folds += 1;
            chain = hold.chain(head)?;
        }
        Ok(folds)
    }

    /// The data blocks of the memory base a writer in `dir` stands on; a device base is all
    /// data. A base file's are sought once and kept.
    fn memory_base_data(
        &self,
        dir: &Path,
        writer: &Path,
    ) -> Result<Arc<Vec<std::ops::Range<u64>>>, BoxError> {
        let mut header = vec![0u8; 4096];
        fs::File::open(writer)
            .and_then(|file| std::os::unix::fs::FileExt::read_exact_at(&file, &mut header, 0))
            .map_err(io_error("read a memory writer", writer))?;
        let size = agentrun_cow::DeltaHeader::decode(&header)
            .map_err(|error| invalid(format!("a memory writer's header: {error}")))?
            .size;
        let blocks = size.div_ceil(agentrun_cow::delta::BLOCK);
        if memory_on_device(dir) {
            return Ok(Arc::new(std::iter::once(0..blocks).collect()));
        }
        let base = dir.join(MEMORY_BASE);
        let Ok(meta) = fs::metadata(&base) else {
            // No base in the directory: every page counts as data, the costliest reading.
            return Ok(Arc::new(std::iter::once(0..blocks).collect()));
        };
        if std::os::unix::fs::FileTypeExt::is_block_device(&meta.file_type()) {
            return Ok(Arc::new(std::iter::once(0..blocks).collect()));
        }
        self.base_data
            .data(&base, &meta, size)
            .map_err(chain_error("find a base's data"))
    }

    /// Puts the fold a worker made of the memory chain below the writer in `dir` in place of
    /// the layers it folds.
    fn place_memory_fold(&self, dir: &Path) -> Result<(), BoxError> {
        let chain = DiskChain::from_writer(dir, MEMORY_WRITER)
            .map_err(chain_error("read a memory chain"))?;
        let Some(parent) = chain.head() else {
            return Ok(());
        };
        let kept = dir.join(memory_fold_name(&parent.name));
        agentrun_chains::place_kept_fold(dir, &parent.name, &kept)
            .map_err(chain_error("put a memory fold in place"))?;
        Ok(())
    }

    /// Plans the runs of the memory writer in `dir` over the chain below it and writes the
    /// plan into it: the pages its merges cover copied from the layer, the part's device or the
    /// base, a file or a device, that holds them, the rest marked owned zero. A chain whose device
    /// is gone is sealed as the VMM wrote it: a seal that a restart of the node repeats finds none,
    /// and the guest's next capture plans the chain. A page that a device does not give fails
    /// the capture; the guest it stopped for runs on.
    fn plan_memory(
        &self,
        dir: &Path,
        writer: &Path,
        base: &[std::ops::Range<u64>],
        join: u64,
        given_back: &[std::ops::Range<u64>],
    ) -> Result<Option<runs::RunPlan>, BoxError> {
        let is_over_device = memory_on_device(dir);
        if agentrun_chains::paged_memory(&VmDir::at(dir), MEMORY_BASE).is_some() {
            // The pages below are the pager's alone. What the guest gave back is zero in the layer,
            // or the next restore would find in it what the chain holds of the page.
            agentrun_chains::mark_zero(writer, given_back)
                .map_err(chain_error("mark the pages that a guest gave back"))?;
            return Ok(None);
        }
        if is_over_device
            && !agentrun_chains::device_stands(&VmDir::at(dir), MEMORY_BASE)
                .map_err(chain_error("look for a memory chain's device"))?
        {
            tracing::info!(dir = %dir.display(), "a memory chain is sealed unplanned: its device is gone");
            return Ok(None);
        }
        let chain = DiskChain::from_writer(dir, MEMORY_WRITER)
            .map_err(chain_error("read a memory chain"))?;
        // A remote part's pages are read from its device, linked beside the chain: a merge
        // copies them from there.
        let parts = chain
            .sealed()
            .iter()
            .filter(|sealed| sealed.header.part_kind == PartKind::RemoteDescriptor)
            .count();
        for part in 0..parts {
            let device = dir.join(agentrun_cow::part_device_name(part));
            if agentrun_chains::open_present(&device)
                .map_err(chain_error("look for a part's device"))?
                .is_none()
            {
                tracing::info!(dir = %dir.display(), "a memory chain is sealed unplanned: its part's device is gone");
                return Ok(None);
            }
        }
        let below =
            agentrun_chains::index::maps(&chain).map_err(chain_error("read a chain's maps"))?;
        // The engine reads the chain below through its index, which the VMM does not need.
        if let Some(parent) = chain.head() {
            let parent = DiskChain::from_head(dir, &parent.name)
                .map_err(chain_error("read a memory chain"))?;
            agentrun_chains::index::ensure_index(&parent)
                .map_err(chain_error("index a memory chain"))?;
        }
        let engine_error = |what: &'static str| {
            move |error: agentrun_cow::EngineError| import_error(what)(BoxError::new(error))
        };
        let mut engine = open_unheld(writer).map_err(engine_error("open a memory writer"))?;
        let size = engine.size();
        let blocks = size.div_ceil(agentrun_cow::delta::BLOCK);
        let map = engine
            .ownership_map()
            .map_err(engine_error("read a memory writer's map"))?;
        let planned = runs::plan_with(
            &map,
            &below,
            base,
            blocks,
            agentrun_vmm_driver::mappings::run_cap(size),
            join,
            given_back,
        );
        let block = agentrun_cow::delta::BLOCK;
        let mut buffer = vec![0u8; usize::try_from(PLAN_COPY_BLOCKS * block).unwrap_or(1 << 20)];
        for range in &planned.copy {
            let mut at = range.start;
            while at < range.end {
                let step = (range.end - at).min(PLAN_COPY_BLOCKS);
                let piece = buffer
                    .get_mut(..usize::try_from(step * block).unwrap_or(0))
                    .unwrap_or_default();
                engine
                    .read(at * block, piece)
                    .map_err(engine_error("read a planned page"))?;
                engine
                    .write(at * block, piece)
                    .map_err(engine_error("copy a planned page"))?;
                at += step;
            }
        }
        for range in &planned.zero {
            let mut at = range.start;
            while at < range.end {
                let step = (range.end - at).min(PLAN_ZERO_BLOCKS);
                engine
                    .discard(at * block, step * block)
                    .map_err(engine_error("mark a planned zero"))?;
                at += step;
            }
        }
        engine
            .flush()
            .map_err(engine_error("flush a memory writer"))?;
        tracing::debug!(
            dir = %dir.display(),
            runs = planned.runs,
            merged_from = planned.merged_from,
            copied = planned.joined_pages(),
            is_over_device,
            "a memory layer's runs planned"
        );
        Ok(Some(planned))
    }

    /// Lays out a published disk under its closure's directory: the image, one sealed delta of
    /// the layers above it, which is `staged` where that is a part of it already, the hold and the
    /// name. A disk laid out already is left as it is: its
    /// hold has the delta and an index that names it, and the name is the image, not the file of
    /// holes that stands in its place while the disk is served. What an attempt that stopped
    /// short left is no proof of anything, and the next one lays the disk out anew over it.
    fn lay_out_published_in(
        &self,
        checkpoint: &Path,
        disk: &PublishedDisk,
        staged: Option<StagedDelta>,
    ) -> Result<(), BoxError> {
        let name = hold_name(checkpoint)?;
        let drive = disk.drive;
        let head = sealed_name(&name, drive, None);
        let named = checkpoint.join(image_name(drive));
        let (root, shard) = self.import_root(checkpoint, &name);
        if let Ok(hold) = self.open_hold(&name)
            && let Ok(chain) = hold.chain(&head)
            && index_fits(&chain)
            && laid_image(&named, disk, shard)
        {
            return Ok(());
        }
        let size = disk.document.virtual_size;
        // 1. and 2. The image, and the delta of the layers above it.
        let staged = self.stage_published_in(checkpoint, disk, staged)?;
        seal_import(&staged)?;
        let (staging, image) = (&staged.dir, &staged.base.0);
        // 3. The index, built from the delta's own map.
        let chain = DiskChain::from_head(staging, &head).map_err(chain_error("read an import"))?;
        let owners = build_owners(&chain, staging).map_err(chain_error("index an import"))?;
        // 4. The hold, owned by the closure's directory.
        let hold = match Hold::open(root, &name) {
            Ok(hold) => hold,
            Err(_) => Hold::create(root, &name, checkpoint)
                .map_err(chain_error("create a closure's hold"))?,
        };
        // A name that a finished lay-out left, whose delta has gone, would vouch for the delta
        // that comes now before its own image is named.
        if laid_image(&named, disk, shard) {
            stand_hole(&named, size)?;
        }
        // The delta and index an earlier attempt left would stand in the way of this one's.
        for left in [head.clone(), index_name(&head)] {
            let path = hold.dir().join(left);
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(io_error("take back an import's delta", &path)(error));
                }
            }
        }
        let chain = hold
            .link_chain(staging, &head)
            .map_err(chain_error("hold an import"))?;
        write_index(hold.dir(), &head, chain.size(), &chain.inodes(), &owners)
            .map_err(chain_error("write an import's index"))?;
        // 5. The name, last, by one rename over what stands for it: never no name at all.
        let link = checkpoint.join(temporary_name(&image_name(drive), "image"));
        agentrun_chains::link_or_copy(image, &link)
            .map_err(chain_error("name a published disk's image"))?;
        fs::rename(&link, &named).map_err(|error| {
            let _ = fs::remove_file(&link);
            io_error("name a published disk's image", &named)(error)
        })
    }

    /// The delta root that the hold `name` of the closure in `checkpoint` is in or comes in, and
    /// that root's data directory: an import is staged beside its hold.
    fn import_root(&self, checkpoint: &Path, name: &str) -> (&DeltaRoot, &Path) {
        let root = (self.shards.of_hold(name)).unwrap_or_else(|| self.root_of_path(checkpoint));
        let shard = self.shards.data_dir_of(root);
        (root, shard.unwrap_or_else(|| self.data.path()))
    }

    /// The delta of the layers of `disk` above its image, not sealed yet: `staged` with those that
    /// it lacks, where it is this disk's and stands beside the hold of the closure in
    /// `checkpoint`; else a new one, in the delta root's `merging/`.
    fn stage_published_in(
        &self,
        checkpoint: &Path,
        disk: &PublishedDisk,
        staged: Option<StagedDelta>,
    ) -> Result<StagedDelta, BoxError> {
        let document = &disk.document;
        if disk.layers.len() != document.lowers.len() {
            return Err(invalid(format!(
                "{} layer files for a chain of {} layers",
                disk.layers.len(),
                document.lowers.len()
            )));
        }
        let size = document.virtual_size;
        let name = hold_name(checkpoint)?;
        let head = sealed_name(&name, disk.drive, None);
        let (root, shard) = self.import_root(checkpoint, &name);
        // The flat image of the lowest layers where it is of the disk's size, otherwise holes of
        // the disk's size under every layer, in the import's shard.
        let base = match &disk.base {
            Some((image, layers)) if *layers <= document.lowers.len() => {
                let image_len = fs::metadata(image)
                    .map_err(io_error("read a published disk's image", image))?
                    .len();
                if image_len == size {
                    (image.clone(), *layers)
                } else {
                    tracing::info!(
                        image = %image.display(),
                        image_len,
                        size,
                        "a base image of another size than its disk: every layer is imported"
                    );
                    (holes(shard, size)?, 0)
                }
            }
            Some(_) => return Err(invalid("a base of more layers than the chain holds")),
            None => (holes(shard, size)?, 0),
        };
        let merging = root.merging();
        let fits = |staged: &StagedDelta| {
            staged.is_of(disk.drive, document)
                && staged.base == base
                && staged.head == head
                && staged.dir.parent() == Some(merging.as_path())
        };
        let mut staged = match staged.filter(fits) {
            Some(staged) => staged,
            None => self.begin_import(&merging, head, disk, base)?,
        };
        add_layers(&mut staged, disk)?;
        Ok(staged)
    }

    /// An empty delta `head` for `disk` over the image of `base`, in a directory of its own in
    /// `merging`.
    fn begin_import(
        &self,
        merging: &Path,
        head: String,
        disk: &PublishedDisk,
        base: (PathBuf, usize),
    ) -> Result<StagedDelta, BoxError> {
        let dir = merging.join(temporary_name("import", "delta"));
        fs::create_dir_all(&dir).map_err(io_error("stage an import", &dir))?;
        let lowest = disk.document.lowers.get(..base.1).unwrap_or_default();
        let staged = StagedDelta {
            head,
            drive: disk.drive,
            size: disk.document.virtual_size,
            names: lowest.iter().map(|layer| layer.name).collect(),
            base,
            dir,
        };
        let below = agentrun_chains::names::base_name(staged.drive);
        let link = staged.dir.join(&below);
        symlink(&staged.base.0, &link).map_err(io_error("name an import's base", &link))?;
        agentrun_chains::Writer::create(
            &staged.dir,
            &staged.head,
            ParentKind::RawFile,
            &below,
            staged.size,
            self.settings.writer,
        )
        .map_err(chain_error("create an import's delta"))?;
        Ok(staged)
    }

    /// Removes the chain directory `vms/<backend id>` names, and the name; a process's own
    /// directory goes with each run name that links it.
    fn release_backend(&self, backend_id: BackendId) -> Result<(), BoxError> {
        let own = backend_id.to_string();
        let vms = self.shards.first().vms();
        let names = self.run_names.of(&own, self.shards.roots());
        for path in names.map_err(io_error("list the names of the runs", &vms))? {
            // A name an attempt of the same run made again leads to another process's directory.
            if fs::read_link(&path).is_ok_and(|target| target == Path::new(&own)) {
                fs::remove_file(&path).map_err(io_error("remove a run's name", &path))?;
            }
        }
        for root in self.shards.roots() {
            release_in(root, &own)?;
        }
        self.run_names.forget(&own);
        Ok(())
    }
}

/// Writes the layers of `disk` that `staged` does not have into it, read through the chain
/// reader: a data run is written, a zeroed run is an owned zero, and a run past the disk's end is
/// no byte of it.
fn add_layers(staged: &mut StagedDelta, disk: &PublishedDisk) -> Result<(), BoxError> {
    let from = staged.through();
    let mut above = disk.document.clone();
    above.lowers = above.lowers.split_off(from.min(above.lowers.len()));
    if above.lowers.is_empty() {
        return Ok(());
    }
    let sources = (disk.layers.get(from..).unwrap_or_default().iter())
        .map(|path| FileSource::open(path).map_err(BoxError::new))
        .collect::<Result<Vec<_>, BoxError>>()
        .map_err(import_error("open a layer"))?;
    let blocks = PassBlocks::for_a_pass_of(crate::subsystems::shared_work::THREADS);
    let reader = ChainReader::open_kept(&above, sources, blocks)
        .map_err(|error| import_error("open a chain")(BoxError::new(error)))?;
    let mut engine = open_import(staged)?;
    crate::subsystems::disk_import::copy_layers(&reader, &mut engine, staged.size)?;
    (engine.flush()).map_err(|error| import_error("flush an import")(BoxError::new(error)))?;
    staged
        .names
        .extend(above.lowers.iter().map(|layer| layer.name));
    Ok(())
}

/// The engine of the delta `staged`, which each step of an import opens anew.
fn open_import(staged: &StagedDelta) -> Result<CowEngine, BoxError> {
    open_unheld(&staged.dir.join(&staged.head))
        .map_err(|error| import_error("open an import's delta")(BoxError::new(error)))
}

/// Seals the delta `staged`: no layer is added to it any more.
fn seal_import(staged: &StagedDelta) -> Result<(), BoxError> {
    let path = staged.dir.join(&staged.head);
    if staged.through() == staged.base.1 {
        return seal(&path)
            .map(|_| ())
            .map_err(chain_error("seal an empty import"));
    }
    (open_import(staged)?.seal())
        .map_err(|error| import_error("seal an import")(BoxError::new(error)))?;
    let mut permissions = fs::metadata(&path)
        .map_err(io_error("read an import's mode", &path))?
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o440);
    fs::set_permissions(&path, permissions).map_err(io_error("set an import's mode", &path))
}

/// Removes, in `root`, the chain directory `vms/<own>` names and the name.
fn release_in(root: &DeltaRoot, own: &str) -> Result<(), BoxError> {
    let named = root.vms().join(own);
    let meta = match fs::symlink_metadata(&named) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error("read a VM's name", &named)(error)),
    };
    if meta.file_type().is_symlink() {
        if let Ok(target) = fs::read_link(&named) {
            let target = root.vms().join(target);
            VmDir::at(&target)
                .remove()
                .map_err(chain_error("remove a run's chain directory"))?;
        }
        fs::remove_file(&named).map_err(io_error("remove a VM's name", &named))?;
    } else {
        VmDir::at(&named)
            .remove()
            .map_err(chain_error("remove a VM's chain directory"))?;
    }
    Ok(())
}

/// The drives of a checkpoint's VM a restore lays out: the writable template disk and scratch
/// disks, whatever their files are now.
fn saved_slots(saved: &VmDescription) -> Vec<DeltaSlot> {
    let spec = saved.spec();
    saved
        .layout()
        .drives()
        .iter()
        .filter(|slot| !slot.read_only)
        .filter_map(|slot| {
            let (root, data_disk) = match slot.role {
                DriveRole::TemplateDisk => match &spec.root {
                    Root::Block { backing, .. } if backing.writable() => (true, None),
                    _ => return None,
                },
                DriveRole::DataDisk { position }
                    if spec
                        .data_disks
                        .get(position)
                        .is_some_and(|disk| disk.scratch) =>
                {
                    (false, Some(position))
                }
                _ => return None,
            };
            Some(DeltaSlot {
                index: u32::try_from(slot.index).ok()?,
                path: slot.path.as_path().to_path_buf(),
                root,
                data_disk,
            })
        })
        .collect()
}

/// The sealed memory layer of a hold.
fn memory_head(hold: &str) -> String {
    format!("{hold}.m.cow")
}

/// The run table of a memory chain's head.
fn runs_name(head: &str) -> String {
    format!("{head}.runs")
}

/// Names the memory base `from` as `to` in a run's chain directory: a file by a hard link (a
/// copy across filesystems), which the VMM reaches where it may read; a device by a symlink to
/// its node.
fn link_base(from: &Path, to: &Path) -> Result<(), BoxError> {
    let meta = fs::metadata(from).map_err(io_error("read a memory base", from))?;
    if !meta.is_file() {
        return match symlink(from, to) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                Err(io_error("name a memory base", to)(error))
            }
            _ => Ok(()),
        };
    }
    if fs::symlink_metadata(to).is_ok() {
        return Ok(());
    }
    link_base_with(from, to, &meta, agentrun_chains::link_within)
}

/// Links the base file `from`, of `meta`, as `to` by `link`. Where the file has as many names as
/// its filesystem allows, or `to` is on another one, a base of holes gives `to` a file of holes of
/// its own, which reads alike and takes no block. A base that holds data is refused: a copy would
/// be a file of this run alone, no page of which in memory another run shares.
fn link_base_with(
    from: &Path,
    to: &Path,
    meta: &fs::Metadata,
    link: impl FnOnce(&Path, &Path) -> Result<bool, agentrun_chains::ChainError>,
) -> Result<(), BoxError> {
    use std::os::unix::fs::MetadataExt as _;
    let refused = match link(from, to) {
        Ok(true) => return Ok(()),
        Ok(false) => boxed(EngineError::ArtifactUnavailable {
            what: format!(
                "the memory base {} on the filesystem of {}",
                from.display(),
                to.display()
            ),
            location: snafu::location!(),
        }),
        Err(error @ agentrun_chains::ChainError::LinkLimit { .. }) => {
            chain_error("link a memory base")(error)
        }
        Err(error) => return Err(chain_error("link a memory base")(error)),
    };
    if meta.blocks() > 0 {
        return Err(refused);
    }
    tracing::debug!(from = %from.display(), to = %to.display(), "a base of holes gives a run a file of its own");
    stand_hole(to, meta.len())?;
    fs::set_permissions(to, meta.permissions()).map_err(io_error("seal a base of holes", to))
}

/// Hard-links `from` as `to`, in place of another file of that name.
fn replace_link(from: &Path, to: &Path) -> Result<(), BoxError> {
    use std::os::unix::fs::MetadataExt;
    let source = fs::metadata(from).map_err(io_error("read a held file", from))?;
    if let Ok(found) = fs::symlink_metadata(to) {
        if (found.dev(), found.ino()) == (source.dev(), source.ino()) {
            return Ok(());
        }
        fs::remove_file(to).map_err(io_error("remove a stale name", to))?;
    }
    link_file(from, to)
}

/// Where the sealed layer at `path` keeps its pages.
fn place_of(path: &Path) -> Result<LayerPlace, BoxError> {
    LayerPlace::of_file(path).map_err(io_error("look at a sealed memory layer", path))
}

/// Hard-links the filled memory part `from` as `to`. A part of another filesystem was copied to
/// the run's data directory before.
fn link_part(from: &Path, to: &Path) -> Result<(), BoxError> {
    if fs::symlink_metadata(to).is_ok()
        || agentrun_chains::link_within(from, to).map_err(chain_error("link a filled part"))?
    {
        return Ok(());
    }
    Err(boxed(EngineError::ArtifactUnavailable {
        what: format!(
            "the filled part {} on the filesystem of {}",
            from.display(),
            to.display()
        ),
        location: snafu::location!(),
    }))
}

/// What the writable disk of a boot stands on.
#[derive(Clone, Copy, Debug)]
enum BootRoot<'a> {
    /// The template's decoded image.
    File(&'a Path),
    /// Nothing: the disk is holes.
    Holes,
    /// The device of the run, by its name in the VM's directory.
    Device(&'a str),
}

impl<'a> BootRoot<'a> {
    fn of(record: &'a TemplateRecord) -> Self {
        (record.disk_base.as_deref()).map_or(BootRoot::Holes, BootRoot::File)
    }
}

/// The file a boot of `record` over `spec` stands on, which ties it to its shard: the
/// template's disk base, else the first data directory's base of holes; none for a boot with
/// no writable template disk.
fn boot_tie(record: &TemplateRecord, spec: &VmSpec) -> Option<PathBuf> {
    let description = VmDescription::new(spec.clone()).ok()?;
    let writable = description
        .layout()
        .drives()
        .iter()
        .any(|slot| !slot.read_only && slot.role == DriveRole::TemplateDisk);
    // A boot over a base of holes ties nothing: its holes are made in the shard it is placed in.
    if writable {
        record.disk_base.clone()
    } else {
        None
    }
}

/// Hard-links `from` as `to` unless `to` is that file already.
fn link_file(from: &Path, to: &Path) -> Result<(), BoxError> {
    match fs::hard_link(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(io_error("link a held file", to)(error)),
    }
}

/// Makes `image-<index>.device` in `vm` an alias of the device node `node` and answers it: a run
/// maps an image a device serves through it, which the VMM's driver makes a node of the device.
fn alias_image(vm: &VmDir, index: usize, node: &Path) -> Result<HostPath, String> {
    let alias = vm.file(&format!("image-{index}.device"));
    match fs::remove_file(&alias) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
    .and_then(|()| symlink(node, &alias).map_err(|error| error.to_string()))
    .and_then(|()| HostPath::from_path(&alias).map_err(|error| error.to_string()))
}

impl StartAssembly for LocalAssembly {
    fn resolve_template(&self, reference: &str) -> Result<ResolvedTemplate, BoxError> {
        Ok(self.template(reference)?.resolved())
    }

    fn judge_room_by(&self, room: crate::flat::DiskRoom) {
        if let Ok(mut judge) = self.room.write() {
            *judge = Some(room);
        }
    }

    fn take_parts_from(&self, parts: Arc<crate::flat::PartStore>) {
        let _ = self.parts.set(parts);
    }

    fn run_data_dir(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> Option<PathBuf> {
        let root = self.shards.of_vm(&run_dir_name(sandbox, generation))?;
        self.shards.data_dir_of(root).map(Path::to_path_buf)
    }

    fn lay_out_boot(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        template: &ResolvedTemplate,
        spec: VmSpec,
        process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        let record = self.template(&template.reference)?;
        let tie = boot_tie(&record, &spec);
        let ties: Vec<Tie<'_>> = tie.iter().map(|base| Tie::File(base)).collect();
        let root = self.place("a boot", &ties, sandbox, generation, process)?;
        let vm = self.fresh_run(root, sandbox, generation, process)?;
        let laid = self.lay_out_boot_in(
            &vm,
            BootRoot::of(&record),
            spec,
            BootVersions {
                root: None,
                data: None,
            },
        );
        if laid.is_err() {
            self.discard_run(sandbox, generation, &vm);
        }
        laid
    }

    fn lay_out_served_boot(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        spec: VmSpec,
        process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        let root = self.place(
            "a boot over served devices",
            &[],
            sandbox,
            generation,
            process,
        )?;
        let vm = self.fresh_run(root, sandbox, generation, process)?;
        let laid = self.lay_out_served_boot_in(&vm, sandbox, generation, closure, spec);
        if laid.is_err() {
            if let Some(served) = &self.served {
                served.close_run(sandbox, generation.0);
            }
            self.discard_run(sandbox, generation, &vm);
        }
        laid
    }

    fn lay_out_boot_from(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        template: &ResolvedTemplate,
        spec: VmSpec,
        process: Option<BackendId>,
        versions: BootVersions<'_>,
    ) -> Result<VmSpec, BoxError> {
        let record = self.template(&template.reference)?;
        let tie = boot_tie(&record, &spec);
        // The run has the versions' files by hard links: it lands where their holds are.
        let mut ties: Vec<Tie<'_>> = versions
            .holds()
            .map(|hold| Tie::Hold(hold.name()))
            .collect();
        ties.extend(tie.iter().map(|base| Tie::File(base)));
        let root = self.place(
            "a boot from a disk version",
            &ties,
            sandbox,
            generation,
            process,
        )?;
        let vm = self.fresh_run(root, sandbox, generation, process)?;
        let laid = self.lay_out_boot_in(&vm, BootRoot::of(&record), spec, versions);
        if laid.is_err() {
            self.discard_run(sandbox, generation, &vm);
        }
        laid
    }

    fn lay_out_restore(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        process: Option<BackendId>,
        memory: crate::flat::PlannedMemory<'_>,
    ) -> Result<LaidOutRestore, BoxError> {
        let name = hold_name(checkpoint)?;
        let mut ties = vec![Tie::Hold(&name), Tie::File(checkpoint)];
        if let Some(image) = memory.image {
            ties.push(Tie::File(&image.image));
        }
        let mut laps = LayoutLaps::new();
        let root = self.place("a restore", &ties, sandbox, generation, process)?;
        laps.lap("place");
        let vm = self.fresh_run(root, sandbox, generation, process)?;
        laps.lap("fresh_run");
        let laid = self.lay_out_restore_in(
            &vm, sandbox, generation, checkpoint, saved, memory, &mut laps,
        );
        laps.lap("rest");
        tracing::debug!(target: "perf", %sandbox, ok = laid.is_ok(), steps = %laps, "a restore's layout");
        if laid.is_err() {
            self.layered.lock().remove(&(sandbox, generation.0));
            if let Some(served) = &self.served {
                served.close_run(sandbox, generation.0);
            }
            self.discard_run(sandbox, generation, &vm);
        }
        laid
    }

    fn lay_out_cold_boot(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        let name = hold_name(checkpoint)?;
        let ties = [Tie::Hold(&name), Tie::File(checkpoint)];
        let root = self.place("a cold boot", &ties, sandbox, generation, process)?;
        let vm = self.fresh_run(root, sandbox, generation, process)?;
        let laid = self.lay_out_cold_boot_in(&vm, sandbox, generation, checkpoint, saved);
        if laid.is_err() {
            if let Some(served) = &self.served {
                served.close_run(sandbox, generation.0);
            }
            self.discard_run(sandbox, generation, &vm);
        }
        laid
    }

    fn hurry(&self, sandbox: SandboxId) {
        *self.hurries.lock().entry(sandbox).or_default() += 1;
    }

    fn hurried(&self, sandbox: SandboxId) {
        let mut hurries = self.hurries.lock();
        if let Some(waiting) = hurries.get_mut(&sandbox) {
            *waiting -= 1;
            if *waiting == 0 {
                hurries.remove(&sandbox);
            }
        }
    }

    fn seal(
        &self,
        sandbox: SandboxId,
        capture: &Capture,
    ) -> Result<Option<serde_json::Value>, BoxError> {
        carry_served(capture)?;
        let Some(held) = self.seal_in(sandbox, capture)? else {
            return Ok(None);
        };
        self.stand_served_holes(capture, &held)?;
        self.keep_disk_reads(sandbox, capture, &held);
        self.keep_memory_reads(sandbox, &held);
        serde_json::to_value(&held).map(Some).map_err(|error| {
            boxed(EngineError::Record {
                what: "a hold's chains",
                error,
                location: snafu::location!(),
            })
        })
    }

    fn ran_again(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<(), BoxError> {
        // The guest's written pages are its next capture's again, so that capture's layer lies
        // where the sealed one lay: over the memory the guest maps, never over the capture that
        // was given back.
        let dir = self.run_dir(sandbox, generation);
        if fs::symlink_metadata(dir.join(MEMORY_WRITER)).is_err() {
            return Ok(());
        }
        stand_again(&dir, MEMORY_WRITER)
            .map_err(chain_error("stand a memory writer again"))
            .map(|_| ())
    }

    fn make_room_for_a_move(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<(), BoxError> {
        let run = run_dir_name(sandbox, generation);
        let root = self.root_of_vm(&run);
        let vm = VmDir::at(&root.vms().join(&run));
        for drive in attached_drives(&vm)? {
            // A disk that is attached with no chain is a device, or it is read alone.
            let Ok(chain) = drive.chain() else {
                continue;
            };
            if chain.sealed().len() <= DEEP_FOR_A_MOVE {
                continue;
            }
            let folds = agentrun_chains::capture::fold_running(
                root,
                &drive,
                &format!("room-{run}-d{}", drive.index()),
                Folding {
                    policy: self.settings.fold,
                    left: &|| self.hurries.lock().contains_key(&sandbox),
                },
            )
            .map_err(chain_error("fold a running guest's disk before its move"))?;
            tracing::info!(%sandbox, drive = drive.index(), sealed = chain.sealed().len(), folds, "a guest's disk chain is folded before its move");
        }
        Ok(())
    }

    fn release(&self, _sandbox: SandboxId, backend_id: BackendId) -> Result<(), BoxError> {
        if let Some(served) = &self.served {
            served.release(backend_id);
        }
        self.release_backend(backend_id)
    }

    fn mapped_image(&self, backend_id: BackendId) -> Option<crate::flat::ImageId> {
        let own = backend_id.to_string();
        self.shards.roots().find_map(|root| {
            fs::read_dir(root.vms().join(&own)).ok()?.find_map(|item| {
                let name = item.ok()?.file_name();
                crate::flat::MappedImage::linked(name.to_str()?)
            })
        })
    }

    fn launched(&self, sandbox: SandboxId, generation: ExecutionGeneration, backend_id: BackendId) {
        if let Some(served) = &self.served {
            served.launched(sandbox, generation, backend_id);
        }
        let target = run_dir_name(sandbox, generation);
        let Some(root) = self.shards.of_vm(&target) else {
            return;
        };
        let named = root.vms().join(backend_id.to_string());
        if fs::symlink_metadata(&named).is_ok() {
            return;
        }
        if let Err(error) = symlink(&target, &named) {
            tracing::warn!(%sandbox, %backend_id, %error, "a VM's chain directory was not named");
        }
    }

    fn unwind(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> Result<(), BoxError> {
        self.layered.lock().remove(&(sandbox, generation.0));
        if let Some(served) = &self.served {
            served.close_run(sandbox, generation.0);
        }
        let name = run_dir_name(sandbox, generation);
        let root = self.root_of_vm(&name);
        let path = root.vms().join(&name);
        // A run laid out in its process's directory: the link goes, and what it names.
        if let Ok(target) = fs::read_link(&path) {
            fs::remove_file(&path).map_err(io_error("remove an unwound run's name", &path))?;
            self.run_names.forget(&target.to_string_lossy());
            return VmDir::at(&root.vms().join(target))
                .remove()
                .map_err(chain_error("remove an unwound start's chain directory"));
        }
        VmDir::at(&path)
            .remove()
            .map_err(chain_error("remove an unwound start's chain directory"))
    }

    fn memory_layers(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<LayeredMemory> {
        self.layered.lock().remove(&(sandbox, generation.0))
    }

    fn lays_parts(&self) -> bool {
        self.settings.layered_memory
    }

    fn held_memory(&self, checkpoint: &Path) -> Option<LayeredMemory> {
        let name = hold_name(checkpoint).ok()?;
        let hold = self.open_hold(&name).ok()?;
        let head = memory_head(&name);
        let chain = hold.chain(&head).ok()?;
        let base = checkpoint.join(MEMORY_BASE);
        fs::symlink_metadata(&base).ok()?;
        let runs = hold.dir().join(runs_name(&head));
        Some(LayeredMemory {
            base,
            layers: chain
                .sealed()
                .iter()
                .map(|sealed| hold.dir().join(&sealed.name))
                .collect(),
            runs: fs::symlink_metadata(&runs).is_ok().then_some(runs),
        })
    }

    fn memory_form(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> MemoryForm {
        if fs::symlink_metadata(self.run_dir(sandbox, generation).join(MEMORY_WRITER)).is_ok() {
            MemoryForm::Layered
        } else {
            MemoryForm::Image
        }
    }

    fn chain_writes(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<ChainWrites, BoxError> {
        let dir = self.run_dir(sandbox, generation);
        let memory = dir.join(MEMORY_WRITER);
        let mut writes = ChainWrites {
            memory: fs::symlink_metadata(&memory).is_ok().then_some(memory),
            image: Some(self.settings.memory_file.clone()),
            ..ChainWrites::default()
        };
        let vm = VmDir::at(&dir);
        for drive in attached_drives(&vm)? {
            // A disk that is attached with no chain is a device, or it is read alone.
            let Ok(writer) = drive.writer_name() else {
                continue;
            };
            let chain = match DiskChain::from_writer(&dir, &writer) {
                Ok(chain) => chain,
                // Sealed by a capture that a restart left: the disk keeps no writer to seal.
                Err(_) if is_sealed(&dir.join(&writer)).unwrap_or(false) => continue,
                Err(error) => return Err(chain_error("read a run's chain")(error)),
            };
            let bytes = |name: &str| {
                fs::metadata(dir.join(name)).map_or(0, |meta| {
                    std::os::unix::fs::MetadataExt::blocks(&meta) * 512
                })
            };
            let sealed = chain.sealed().iter();
            let deltas: Vec<(u8, u64)> = std::iter::once((0, bytes(&writer)))
                .chain(sealed.map(|delta| (delta.level(), bytes(&delta.name))))
                .collect();
            let map = chain.size().div_ceil(agentrun_cow::delta::BLOCK);
            writes.seals = writes.seals.saturating_add(map + SEAL_BYTES);
            writes.folds = writes
                .folds
                .saturating_add(self.settings.fold.bound(&deltas));
        }
        if writes.seals > 0 || writes.memory.is_some() {
            writes.dir = Some(dir);
        }
        Ok(writes)
    }

    fn serves_remote(&self) -> bool {
        self.served.as_ref().is_some_and(|served| served.serves())
    }

    fn pages_memory(&self) -> bool {
        self.settings.layered_memory && self.served.as_ref().is_some_and(|served| served.pages())
    }

    fn remote_withdrawn(&self) -> Option<String> {
        self.served.as_ref()?.withdrawn()
    }

    fn restore_opens_backing(
        &self,
        checkpoint: &Path,
        saved: &VmDescription,
        planned: crate::flat::PlannedMemory<'_>,
    ) -> bool {
        // A record that does not read is the layout's to refuse.
        let Ok(Some(closure)) = ServedClosure::read(checkpoint) else {
            return false;
        };
        // A disk the record still names is one no settle laid out: a root backing serves it.
        if !closure.disks.is_empty() {
            return true;
        }
        let images = super::served::images_to_serve(
            &closure,
            saved.spec().overlay.as_ref(),
            &self.settings.shard_dirs(),
            self.settings.served_pmem_images,
        );
        if matches!(images, Ok(Some(_))) {
            return true;
        }
        if closure.memory.is_none() {
            return false;
        }
        let Ok(name) = hold_name(checkpoint) else {
            return false;
        };
        let hold = self.open_hold(&name).ok();
        let held = hold
            .as_ref()
            .and_then(|hold| held_part(hold, &memory_head(&name)));
        let (memory, under) = match planned.image {
            Some(mapped) if mapped.under_hold => (None, held.as_ref().map(|_| mapped)),
            memory => (memory, None),
        };
        // Decided as the layout decides it. The directory only names the paths an open would
        // carry, and none is opened here.
        self.memory_open(
            &VmDir::at(checkpoint),
            &closure,
            memory,
            planned.part,
            hold.as_ref(),
            &name,
            &held,
            under,
        )
        .is_some()
    }

    fn held_part_over_device(&self, checkpoint: &Path) -> Option<crate::flat::RemotePart> {
        let name = hold_name(checkpoint).ok()?;
        let hold = self.open_hold(&name).ok()?;
        held_part(&hold, &memory_head(&name))
            .filter(|held| held.over_device)
            .map(|held| held.part)
    }

    fn memory_part_device(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<crate::flat::RemotePart> {
        let dir = self.run_dir(sandbox, generation);
        fs::symlink_metadata(dir.join(agentrun_cow::part_device_name(0))).ok()?;
        let chain = DiskChain::from_writer(&dir, MEMORY_WRITER).ok()?;
        remote_part_of(&chain).map(|held| held.part)
    }

    fn memory_device(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<PathBuf> {
        self.served
            .as_ref()
            .and_then(|served| served.memory_node(sandbox, generation))
    }

    fn memory_pager(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<Box<dyn agentrun_vmm_driver::GuestPager>> {
        let pager = self.served.as_ref()?.memory_pager(sandbox, generation)?;
        Some(Box::new(pager))
    }

    fn memory_discards(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<Box<dyn agentrun_vmm_driver::GuestDiscards>> {
        let served = self.served.as_ref()?;
        let dir = self.run_dir(sandbox, generation);
        let size = agentrun_chains::paged_memory(&VmDir::at(&dir), MEMORY_BASE)?;
        // A layer below the writer is an earlier capture's: a page that the guest gave back and
        // wrote before it is in that layer.
        let chain = DiskChain::from_writer(&dir, MEMORY_WRITER).ok()?;
        (chain.sealed().is_empty())
            .then(|| Box::new(served.discards(sandbox, generation, size)) as _)
    }

    fn running_closures(&self) -> Vec<crate::subsystems::RunningClosure> {
        self.served
            .as_ref()
            .map(|served| served.running_closures())
            .unwrap_or_default()
    }

    fn standing_closures(&self) -> Result<Vec<(String, ServedClosure)>, BoxError> {
        let mut seen = std::collections::HashSet::new();
        let mut closures = Vec::new();
        for root in self.shards.roots() {
            let vms = root.vms();
            let entries = match fs::read_dir(&vms) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(io_error("read the VM directories", &vms)(error)),
            };
            for entry in entries {
                let entry = entry.map_err(io_error("read the VM directories", &vms))?;
                // A run's name is a link to the directory of the process it took.
                if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                    continue;
                }
                let path = entry.path().join(SERVED_CLOSURE);
                let bytes = match fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(io_error("read a VM's served record", &path)(error)),
                };
                // The runs of one checkpoint stand on one closure.
                if !seen.insert(agentrun_identity::ObjectDigest::of_bytes(&bytes)) {
                    continue;
                }
                let closure = serde_json::from_slice(&bytes).map_err(|error| {
                    boxed(EngineError::HolderUnreadable {
                        who: format!("the served record {}", path.display()),
                        reason: error.to_string(),
                        location: snafu::location!(),
                    })
                })?;
                closures.push((entry.file_name().to_string_lossy().into_owned(), closure));
            }
        }
        Ok(closures)
    }

    fn record_over(&self, sandbox: SandboxId, closure: Option<ServedClosure>) {
        let mut recording = self.recording.lock();
        match closure {
            Some(closure) => {
                recording.insert(sandbox, closure);
            }
            None => {
                recording.remove(&sandbox);
            }
        }
    }

    fn record_images(&self, sandbox: SandboxId, images: Option<Vec<RecordingImage>>) {
        let mut recording = self.recording_images.lock();
        match images {
            Some(images) => {
                recording.insert(sandbox, images);
            }
            None => {
                recording.remove(&sandbox);
            }
        }
    }

    fn memory_reads(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Option<agentrun_node_channel::records::backing::MemoryReadRecord>, BoxError> {
        match &self.served {
            Some(served) => served.memory_reads(sandbox, generation),
            None => Ok(None),
        }
    }

    fn image_reads(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<
        Vec<(
            usize,
            Option<agentrun_node_channel::records::backing::DiskReadRecord>,
        )>,
        BoxError,
    > {
        match &self.served {
            Some(served) => served.image_reads(sandbox, generation),
            None => Ok(Vec::new()),
        }
    }

    fn holds_backings(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.served
            .as_ref()
            .is_some_and(|served| served.holds(sandbox, generation))
    }

    fn backing_ended(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.served
            .as_ref()
            .is_some_and(|served| served.ended(sandbox, generation))
    }

    fn owes_closes(&self) -> bool {
        self.served.as_ref().is_some_and(|served| served.owes())
    }

    fn close_owed_backings(&self) -> Vec<(crate::subsystems::BackingKind, SandboxId, u64)> {
        (self.served.as_ref()).map_or_else(Vec::new, |served| served.close_owed())
    }

    fn keep_device(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<crate::subsystems::KeptDevice> {
        (self.served.as_ref()).and_then(|served| served.keep(sandbox, generation))
    }

    fn release_checkpoint(&self, directory: &Path) -> Result<(), BoxError> {
        let name = hold_name(directory)?;
        match self.open_hold(&name) {
            Ok(hold) => hold.release().map_err(chain_error("release a hold")),
            Err(_) => Ok(()),
        }
    }

    fn lay_out_published(
        &self,
        checkpoint: &Path,
        disk: &PublishedDisk,
        staged: Option<StagedDelta>,
    ) -> Result<(), BoxError> {
        self.lay_out_published_in(checkpoint, disk, staged)
    }

    fn stage_published(
        &self,
        checkpoint: &Path,
        disk: &PublishedDisk,
        staged: Option<StagedDelta>,
    ) -> Result<StagedDelta, BoxError> {
        self.stage_published_in(checkpoint, disk, staged)
    }

    fn unlay_published(&self, checkpoint: &Path, drive: u32) -> Result<u64, BoxError> {
        use std::os::unix::fs::MetadataExt as _;
        let name = hold_name(checkpoint)?;
        let head = sealed_name(&name, drive, None);
        let Ok(hold) = self.open_hold(&name) else {
            return Ok(0);
        };
        let Ok(chain) = hold.chain(&head) else {
            return Ok(0);
        };
        let mut files: Vec<PathBuf> = chain
            .sealed()
            .iter()
            .map(|sealed| hold.dir().join(&sealed.name))
            .collect();
        files.push(hold.dir().join(agentrun_chains::names::index_name(&head)));
        let mut freed = 0u64;
        for file in files {
            let Ok(meta) = fs::symlink_metadata(&file) else {
                continue;
            };
            match fs::remove_file(&file) {
                Ok(()) => {
                    if meta.nlink() == 1 {
                        freed = freed.saturating_add(meta.blocks().saturating_mul(512));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(io_error("take back a laid-out disk", &file)(error));
                }
            }
        }
        Ok(freed)
    }

    fn install_pulled(
        &self,
        template: &ResolvedTemplate,
        disk_base: Option<&Path>,
        chains: Option<TemplateHead>,
    ) -> Result<(), BoxError> {
        self.install_template(TemplateRecord {
            chains,
            ..TemplateRecord::pulled(template, disk_base)
        })
    }

    fn install_template_head(
        &self,
        template: &ResolvedTemplate,
        head: TemplateHead,
    ) -> Result<(), BoxError> {
        let record = TemplateHeadRecord {
            template: TemplateRecord::pulled(template, None),
            head,
        };
        VmDescription::new(record.template.spec.clone())
            .map_err(|error| invalid(error.to_string()))?;
        let dir = self.heads_dir();
        fs::create_dir_all(&dir).map_err(io_error("create the template heads directory", &dir))?;
        let name = record_name(&template.reference);
        let path = dir.join(&name);
        let staged = dir.join(temporary_name(&name, "head"));
        let bytes = serde_json::to_vec_pretty(&record).map_err(|error| {
            boxed(EngineError::Record {
                what: "a template's head record",
                error,
                location: snafu::location!(),
            })
        })?;
        fs::write(&staged, bytes).map_err(io_error("write a template's head record", &staged))?;
        fs::rename(&staged, &path).map_err(io_error("place a template's head record", &path))?;
        self.with_heads(|heads| heads.insert(template.reference.clone(), record));
        Ok(())
    }

    fn root_base(
        &self,
        reference: &str,
        size_bytes: u64,
        beside: &Path,
    ) -> Result<Option<PathBuf>, BoxError> {
        match &self.template(reference)?.disk_base {
            Some(base) => Ok(Some(base.clone())),
            None => holes(self.data_dir_holding(beside), size_bytes).map(Some),
        }
    }

    fn boot_root(&self, reference: &str) -> Result<Option<PathBuf>, BoxError> {
        let record = self.template(reference)?;
        let tie = boot_tie(&record, &record.spec);
        let root = tie.and_then(|base| self.shards.of_path(&base));
        Ok(root.map(|root| root.path().to_path_buf()))
    }

    fn holes(&self, size_bytes: u64, beside: &Path) -> Result<PathBuf, BoxError> {
        holes(self.data_dir_holding(beside), size_bytes)
    }

    fn import_disk(
        &self,
        dir: &Path,
        name: &str,
        size_bytes: u64,
        content: DiskContent<'_>,
        room: &mut AskRoom<'_>,
    ) -> Result<(), BoxError> {
        let holes = holes(self.data_dir_holding(dir), size_bytes)?;
        write_disk(dir, name, &holes, content, self.settings.writer, room)
    }

    fn held_templates(&self) -> Result<Vec<HeldTemplate>, BoxError> {
        let dir = &self.settings.templates_dir;
        let entries = fs::read_dir(dir).map_err(io_error("list the template records", dir))?;
        let mut held = Vec::new();
        for entry in entries {
            let entry = entry.map_err(io_error("list the template records", dir))?;
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let (bytes, written) = match fs::read(&path)
                .and_then(|bytes| Ok((bytes, fs::metadata(&path)?.modified()?)))
            {
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(io_error("read a template record", &path)(error)),
            };
            // One that does not decode is no template: its next start removes it.
            let Ok(record) = serde_json::from_slice::<TemplateRecord>(&bytes) else {
                continue;
            };
            let bases = record
                .spec
                .data_disks
                .iter()
                .map(|disk| disk.path.as_path());
            let images = record.images().chain(bases);
            held.push(HeldTemplate {
                images: images.map(Path::to_path_buf).collect(),
                installed: written,
                reference: record.reference,
                record: path,
            });
        }
        Ok(held)
    }

    fn let_go_template(&self, reference: &str) -> Result<bool, BoxError> {
        let path = self.settings.templates_dir.join(record_name(reference));
        // The file first: a look between the two finds the template whole.
        let removed = match fs::remove_file(&path) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(io_error("let a template go", &path)(error)),
        };
        let kept = self
            .templates
            .write()
            .is_ok_and(|mut templates| templates.remove(reference).is_some());
        Ok(removed || kept)
    }

    fn template_heads(&self) -> Vec<TemplateHeadRecord> {
        self.with_heads(|heads| heads.values().cloned().collect())
    }

    fn template_head(&self, reference: &str) -> Option<(ResolvedTemplate, TemplateHead)> {
        self.with_heads(|heads| {
            let held = heads.get(reference)?;
            Some((held.template.resolved(), held.head.clone()))
        })
    }

    fn template_chains(&self, reference: &str) -> Option<TemplateHead> {
        self.template(reference).ok()?.chains.clone()
    }

    fn holds_template_head(&self, reference: &str) -> bool {
        self.with_heads(|heads| heads.contains_key(reference))
    }

    fn let_go_template_head(&self, reference: &str) -> Result<bool, BoxError> {
        self.forget_head(reference)
    }
}

#[cfg(test)]
#[path = "local.test.rs"]
mod tests;
