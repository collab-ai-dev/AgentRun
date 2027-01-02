//! The realization of a start: the template a boot starts from, the disks and the memory a boot
//! or a restore is laid out over, what a capture's seal retains, and what a launch gives back once
//! its VMM exited.
//!
//! The engine owns the order (resolve before admission, lay out after it, seal under the lock,
//! release after the exit); the disk and memory planes own the files.

use std::path::{Path, PathBuf};

use agentrun_artifact_format::{DiskChainDocument, ObjectName};
use agentrun_error::BoxError;
use agentrun_identity::{BackendId, ExecutionGeneration, ObjectDigest, SandboxId};
use agentrun_vmm_driver::{Capture, MemoryForm};
use agentrun_vmm_ir::{HostPath, RestoreMode, VmDescription, VmSpec};

/// The hooks a template's guest holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TemplateHooks {
    /// A capture runs `before_checkpoint` first.
    pub before_checkpoint: bool,
    /// A restore runs `after_restore` after the guest answered.
    pub after_restore: bool,
}

/// A template as the node holds it, resolved before a boot is admitted.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTemplate {
    /// The template reference the row records and the owner manifest names.
    pub reference: String,
    /// The template's content identity, frozen into the row at the create.
    pub identity: Option<serde_json::Value>,
    /// The template's VM. The engine sets its boot shape, size, CPU template, limits and
    /// priority for each start.
    pub spec: VmSpec,
    /// The template's writable disk, in MiB: what a start is charged at least.
    pub disk_mib: u64,
    /// The kernel a kernel-booted guest boots.
    pub kernel: Option<HostPath>,
    /// The node's base command line.
    pub boot_args: String,
    /// The hooks the guest holds.
    pub hooks: TemplateHooks,
    /// The agent's wire major the template's tools speak.
    pub agent_wire: u32,
    /// The guest's network profile.
    pub network_adapter_profile_version: u32,
}

/// The memory a restore maps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreMemory {
    /// The local image.
    pub image: PathBuf,
    /// The digests of its layers, newest first.
    pub lineage: Vec<ObjectDigest>,
}

/// The memory a restore maps as sealed layers over a base: the layers newest first, and the
/// run table that says which piece of the memory file maps from which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayeredMemory {
    /// The base the oldest layer stands on.
    pub base: PathBuf,
    /// The layers, newest first.
    pub layers: Vec<PathBuf>,
    /// The run table, where one was derived.
    pub runs: Option<PathBuf>,
}

fn no_chains(what: &str) -> BoxError {
    BoxError::new(crate::error::EngineError::Unsupported {
        what: format!("{what}, on a node that lays out no chain"),
        location: snafu::location!(),
    })
}

/// The disk version that a boot's data disk begins as, held for the start.
#[derive(Clone, Copy, Debug)]
pub struct BootVersion<'a> {
    /// The hold that keeps the version's chain while the start runs.
    pub hold: &'a agentrun_chains::Hold,
    /// The newest file of the chain in the hold.
    pub head: &'a str,
    /// The file that the chain stands on, where it is not the one the disk has of its own.
    pub base: Option<&'a Path>,
}

/// The versions a boot's disks begin as: each disk at most one, and at least one of them is
/// there where a start lays out from versions at all.
#[derive(Clone, Copy, Debug)]
pub struct BootVersions<'a> {
    /// The version the root begins as.
    pub root: Option<BootVersion<'a>>,
    /// The version the data disk begins as.
    pub data: Option<BootVersion<'a>>,
}

impl<'a> BootVersions<'a> {
    /// The holds of the versions, in the order the layout ties them.
    pub fn holds(&self) -> impl Iterator<Item = &'a agentrun_chains::Hold> {
        [self.root, self.data]
            .into_iter()
            .flatten()
            .map(|version| version.hold)
    }
}

/// A restore laid out over a checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct LaidOutRestore {
    /// The VM the restore starts: the checkpoint's, with its writable disks laid out anew over
    /// the checkpoint's sealed chain.
    pub spec: VmSpec,
    /// The memory it maps.
    pub memory: RestoreMemory,
    /// How the VMM maps it.
    pub mode: RestoreMode,
}

/// A disk of a published closure stored as a chain, to lay out under the closure's directory:
/// the image its lowest layers are, and one sealed delta of the layers above them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedDisk {
    /// The drive's index in the device layout.
    pub drive: u32,
    /// The chain's document.
    pub document: DiskChainDocument,
    /// Each layer's object as a local file, base first. Those that the base image stands for are
    /// not read and need not be there.
    pub layers: Vec<PathBuf>,
    /// The flat image the chain's lowest layers assemble to, and how many layers it stands for;
    /// none where the chain has no base of the disk's size (the image is then holes).
    pub base: Option<(PathBuf, usize)>,
}

/// The refusal of a node whose assembly lays out no chain.
fn lays_out_no_chain() -> BoxError {
    BoxError::new(crate::error::EngineError::Unsupported {
        what: "a published disk chain on a node that lays out no chain".to_owned(),
        location: snafu::location!(),
    })
}

/// A delta that is being made of a published disk's layers: over the image that the lowest layers
/// of the chain are, it has those above up to one of them. It is staged in the delta root that the
/// disk's closure will have its hold in, and is removed where no closure takes it.
#[derive(Debug)]
pub struct StagedDelta {
    /// Its directory, which goes with it.
    pub(crate) dir: PathBuf,
    /// The delta's file, under the name that it has in the closure's hold.
    pub(crate) head: String,
    pub(crate) drive: u32,
    /// The disk's size.
    pub(crate) size: u64,
    /// The image it stands on, and how many of the chain's layers the image is.
    pub(crate) base: (PathBuf, usize),
    /// The layers of the chain that the image and the delta are, the lowest first.
    pub(crate) names: Vec<ObjectName>,
}

impl StagedDelta {
    /// The image it stands on, and how many of the chain's layers the image is.
    pub fn base(&self) -> (PathBuf, usize) {
        self.base.clone()
    }

    /// How many of the chain's layers the image and the delta are.
    pub fn through(&self) -> usize {
        self.names.len()
    }

    /// Whether the disk of `drive` whose chain is `document` begins with what this one is.
    pub fn is_of(&self, drive: u32, document: &DiskChainDocument) -> bool {
        self.drive == drive
            && self.size == document.virtual_size
            && self.names.len() <= document.lowers.len()
            && (self.names.iter())
                .zip(&document.lowers)
                .all(|(name, layer)| *name == layer.name)
    }
}

impl Drop for StagedDelta {
    fn drop(&mut self) {
        if let Err(error) = agentrun_chains::VmDir::at(&self.dir).remove() {
            tracing::warn!(dir = %self.dir.display(), %error, "an import's staging was not removed");
        }
    }
}

/// The record a published closure keeps of what the remote process serves it from, beside its
/// files: the source its objects are found by, the copies the publication root binds, the
/// memory chain and each disk's chain. Written once at the closure's fetch, read by each
/// restore's layout, which opens a backing of each for its run.
pub const SERVED_CLOSURE: &str = "served.json";

/// What a published closure is served from.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServedClosure {
    /// The digest a holder of the closure's objects is found by: its manifest's.
    pub source: String,
    /// The checkpoint the closure is of, where known: its reads find the peers that bind it to
    /// the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<agentrun_identity::ArtifactId>,
    /// The physical copy of every object the publication root references.
    pub grants: Vec<agentrun_node_channel::records::backing::Grant>,
    /// The memory chain, served by a memory device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<ServedChain>,
    /// Each disk a root backing serves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disks: Vec<ServedDisk>,
    /// The overlay images of the template the checkpoint lies over, where a restore maps those
    /// the node does not hold decoded from the remote process's devices of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ServedImage>,
    /// The image-reads document of the checkpoint, whose records the image devices play back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_reads: Option<agentrun_node_channel::records::backing::ImageReadsRef>,
}

impl ServedClosure {
    /// The digest that a peer which holds the closure's objects is found by.
    pub(crate) fn holder_source(&self) -> Option<ObjectDigest> {
        ObjectDigest::parse(&self.source).ok()
    }
}

/// An overlay image a restore maps from the remote process's shared device of it: the canonical
/// text of the image's chain document and the copy of each layer it reads.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServedImage {
    /// The canonical text of the image's chain document.
    pub manifest: String,
    /// The physical copy of each of the chain's layers.
    pub grants: Vec<agentrun_node_channel::records::backing::Grant>,
}

/// A chain a backing serves: its document's canonical text and the document's digest.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServedChain {
    /// The frozen chain document, as its canonical text.
    pub manifest: String,
    /// The document's digest, the content identity of what the device serves.
    pub document: ObjectDigest,
}

/// A run that stands on backings of the remote process, and the closure they serve.
#[derive(Clone, Debug)]
pub struct RunningClosure {
    /// The run's sandbox.
    pub sandbox: SandboxId,
    /// The closure its backings serve.
    pub closure: std::sync::Arc<ServedClosure>,
    /// The first generation of the closure's memory chain whose data the run's memory device
    /// reads, where the run maps one: those below it are a base that the run maps from a file.
    pub memory: Option<usize>,
    /// The drives whose root devices the run stands on.
    pub drives: Vec<u32>,
}

/// An overlay image a startup build's recorder maps from a recording device of its own, which
/// reads the image's decoded file and records the blocks the restored guest reads first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingImage {
    /// The image's place among the overlay's images.
    pub index: usize,
    /// The canonical text of the image's chain document.
    pub manifest: String,
    /// The image's decoded flat file on this node.
    pub decoded: PathBuf,
}

/// A disk of a published closure a root backing serves.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServedDisk {
    /// The drive's index in the device layout.
    pub drive: u32,
    /// The disk's chain.
    pub chain: ServedChain,
}

impl ServedClosure {
    /// The record in the closure `directory`, where it has one.
    pub fn read(directory: &Path) -> Result<Option<ServedClosure>, BoxError> {
        let path = directory.join(SERVED_CLOSURE);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(BoxError::new(crate::error::EngineError::Io {
                    what: "read a closure's served record",
                    path,
                    error,
                    location: snafu::location!(),
                }));
            }
        };
        serde_json::from_slice(&bytes).map(Some).map_err(|error| {
            BoxError::new(crate::error::EngineError::Record {
                what: "a closure's served record",
                error,
                location: snafu::location!(),
            })
        })
    }

    /// The disk this record serves as drive `drive`.
    pub fn disk(&self, drive: u32) -> Option<&ServedDisk> {
        self.disks.iter().find(|disk| disk.drive == drive)
    }
}

/// What the capture of a run that ends with it writes beside the run's chains, but for the
/// guest's memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainWrites {
    /// The run's chain directory; none for a run that has no chain.
    pub dir: Option<PathBuf>,
    /// What the seals of its writable disks write: a byte for each block of a disk, which is its
    /// whole map, and the small files of each.
    pub seals: u64,
    /// The most that the folds of the checkpoint's hold write.
    pub folds: u64,
    /// The writer that takes the guest's memory as a layer, where the run has one.
    pub memory: Option<PathBuf>,
    /// The name in a checkpoint of the image that takes it otherwise.
    pub image: Option<String>,
}

/// A template that the node holds whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldTemplate {
    /// The reference that a start names it by.
    pub reference: String,
    /// The file of its record: told of ([`crate::entry::image_uses`]) before the template is
    /// looked up.
    pub record: std::path::PathBuf,
    /// When its record was written.
    pub installed: std::time::SystemTime,
    /// The files that its VM names: its root, its overlay images and the bases of its data disks.
    pub images: Vec<std::path::PathBuf>,
}

/// A served device kept for a reader until this is dropped.
pub type KeptDevice = Box<dyn std::fmt::Debug + Send + Sync>;

/// The realization of starts.
pub trait StartAssembly: Send + Sync {
    /// Resolves a template reference, from local state, before anything is admitted.
    fn resolve_template(&self, reference: &str) -> Result<ResolvedTemplate, BoxError>;

    /// Judges a data directory's room by `room` where it places a launch among several.
    fn judge_room_by(&self, _room: crate::flat::DiskRoom) {}

    /// Looks for the filled copies of the remote parts it lays out in `parts`.
    fn take_parts_from(&self, _parts: std::sync::Arc<crate::flat::PartStore>) {}

    /// The data directory a run of `sandbox` at `generation` is laid out in, where the
    /// assembly places runs among several.
    fn run_data_dir(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<std::path::PathBuf> {
        None
    }

    /// Lays out a boot of `template` for one run of `sandbox`: a writable root of its own over
    /// the template's base. `spec` is the template's VM at the run's shape; the answer is the VM
    /// the driver boots. Where the start took its VMM process first, `process` names it, and the
    /// run's files go into that process's chain directory.
    fn lay_out_boot(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        template: &ResolvedTemplate,
        spec: VmSpec,
        process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError>;

    /// Lays out a boot of a template held at its head: as [`StartAssembly::lay_out_boot`] does,
    /// over the devices that serve `closure`, the template's disk and those of its images that
    /// this node does not hold decoded. The drive that `closure` names for the disk is set here.
    fn lay_out_served_boot(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
        _closure: &ServedClosure,
        _spec: VmSpec,
        _process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        Err(no_chains("a boot over served devices"))
    }

    /// Lays out a boot whose data disk that keeps versions begins as the version `version`
    /// holds: the run lands where the hold is, has the version's files by links of its own and
    /// a writer over the newest. A version that is named is the one source of that disk: a
    /// layout that cannot read it fails, and never lays a fresh disk in its place.
    fn lay_out_boot_from(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
        _template: &ResolvedTemplate,
        _spec: VmSpec,
        _process: Option<BackendId>,
        _versions: BootVersions<'_>,
    ) -> Result<VmSpec, BoxError> {
        Err(no_chains("a disk that begins as a disk version"))
    }

    /// The delta root that a boot of the template `reference` lands in whatever else it begins
    /// with, since its root lies over an image there; none where no image ties it.
    fn boot_root(&self, _reference: &str) -> Result<Option<PathBuf>, BoxError> {
        Ok(None)
    }

    /// The image of holes of `size_bytes` in the data directory that holds `beside`.
    fn holes(&self, _size_bytes: u64, _beside: &Path) -> Result<PathBuf, BoxError> {
        Err(no_chains("an image of holes"))
    }

    /// Writes the whole content of a disk of `size_bytes` as the one sealed file `name` in the
    /// directory `dir`, over the image of holes of its data directory, with the file's index
    /// beside it. `room` is asked for the bytes of the file before the first of them is written.
    /// A failure leaves what it wrote: the caller removes the directory.
    fn import_disk(
        &self,
        _dir: &Path,
        _name: &str,
        _size_bytes: u64,
        _content: crate::subsystems::disk_import::DiskContent<'_>,
        _room: &mut crate::subsystems::disk_import::AskRoom<'_>,
    ) -> Result<(), BoxError> {
        Err(no_chains("a disk that comes from elsewhere"))
    }

    /// Lays out a restore of the checkpoint in `checkpoint` (whose VM was `saved`) for one run
    /// of `sandbox`, into the chain directory of `process` where the start took one. Where
    /// `memory` names a flat memory image, the run links it and maps it as the guest's memory in
    /// place of the checkpoint's own, or under the held chain's part; where it names a part
    /// above a template pushed here, the run maps it from its device over the template's.
    fn lay_out_restore(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        process: Option<BackendId>,
        memory: crate::flat::PlannedMemory<'_>,
    ) -> Result<LaidOutRestore, BoxError>;

    /// The flat memory image the run of the VMM `backend_id` links, where its start mapped one.
    fn mapped_image(&self, _backend_id: BackendId) -> Option<crate::flat::ImageId> {
        None
    }

    /// Lays out a cold boot of the checkpoint of the disks alone in `checkpoint` for one run of
    /// `sandbox`: `saved` is the checkpoint's VM at the boot's size, and the answer the VM the
    /// driver boots, each writable disk a new writer over its sealed chain; into the chain
    /// directory of `process` where the start took one.
    fn lay_out_cold_boot(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
        _checkpoint: &Path,
        _saved: &VmDescription,
        _process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a boot over a checkpoint's disks on a node that lays out no chain".to_owned(),
            location: snafu::location!(),
        }))
    }

    /// A kill waits for what runs under the lock of `sandbox`: its captures leave out what only
    /// saves space for a sandbox that lives on, until [`StartAssembly::hurried`] says as often
    /// that the kill is over.
    fn hurry(&self, _sandbox: SandboxId) {}

    /// The end of one [`StartAssembly::hurry`].
    fn hurried(&self, _sandbox: SandboxId) {}

    /// Retains what a capture of `sandbox` cut or sealed, under the checkpoint's hold; answers
    /// the disk chain the row records.
    fn seal(
        &self,
        sandbox: SandboxId,
        capture: &Capture,
    ) -> Result<Option<serde_json::Value>, BoxError>;

    /// The VM of the run of `sandbox` at `generation`, held since a capture that was sealed,
    /// runs again, and the VMM took back the pages the capture held: what the seal closed in
    /// the run's directory opens again for the run's next capture.
    fn ran_again(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Folds the disk chains of the running guest of `sandbox` at `generation` that are nearly as
    /// deep as an engine takes, before a move of the guest: each move that does not commit adds a
    /// file to every chain.
    fn make_room_for_a_move(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Gives back what a launch of `sandbox` laid out, once its VMM `backend_id` exited.
    fn release(&self, sandbox: SandboxId, backend_id: BackendId) -> Result<(), BoxError>;

    /// The VMM `backend_id` runs what was laid out for the run of `sandbox` at `generation`
    /// (also told again of a VMM a restart adopted).
    fn launched(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
        _backend_id: BackendId,
    ) {
    }

    /// Gives back what was laid out for the run of `sandbox` at `generation`, which no VMM
    /// ever used: the start unwound before its VM.
    fn unwind(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// The layered memory the restore laid out for the run of `sandbox` at `generation`
    /// maps, where its checkpoint holds a memory layer chain; none maps the image.
    fn memory_layers(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<LayeredMemory> {
        None
    }

    /// The memory layers the hold of the checkpoint at `checkpoint` keeps over the base the
    /// checkpoint keeps, the layers newest first; none where its memory is no layers.
    fn held_memory(&self, _checkpoint: &std::path::Path) -> Option<LayeredMemory> {
        None
    }

    /// How the next capture of the run of `sandbox` at `generation` writes the guest's memory:
    /// a layer where the run stands a memory writer on memory it maps (a restore's, or the
    /// image an earlier capture wrote), else an image of every page the guest wrote.
    fn memory_form(&self, _sandbox: SandboxId, _generation: ExecutionGeneration) -> MemoryForm {
        MemoryForm::Image
    }

    /// What a capture that stops the run of `sandbox` at `generation` for good writes beside its
    /// chains, but for the guest's memory. A run with no chain writes nothing there.
    fn chain_writes(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Result<ChainWrites, BoxError> {
        Ok(ChainWrites::default())
    }

    /// Whether a restore laid out here can lay a filled part of a chain's newer generations
    /// over a flat memory image of the generations below them, as layered memory.
    fn lays_parts(&self) -> bool {
        false
    }

    /// Whether this node serves a published closure's memory and disks from the remote
    /// process's devices ([`ServedClosure`]), so a fetch lays none of them out.
    fn serves_remote(&self) -> bool {
        false
    }

    /// Whether a pager of the remote process serves the whole memory chain of a run laid out now,
    /// in place of a device: so it may where the process presents no device at all.
    fn pages_memory(&self) -> bool {
        false
    }

    /// Whether a further start may stand on the remote process's devices now: it serves, and the
    /// host has room for its devices.
    fn offers_remote(&self) -> bool {
        self.serves_remote() && self.remote_withdrawn().is_none()
    }

    /// Why no start opens a backing of the remote process now (it is hung or down, or the host
    /// has next to no room for its devices); none while one may, or where the assembly serves
    /// nothing remote.
    fn remote_withdrawn(&self) -> Option<String> {
        None
    }

    /// Whether a restore of the checkpoint in `checkpoint`, which `saved` describes and whose
    /// plan maps `memory`, would open a backing of the remote process: a disk or an image its
    /// served record names, or memory the plan maps from a device. False where its layout
    /// stands on what the node holds alone.
    fn restore_opens_backing(
        &self,
        _checkpoint: &Path,
        _saved: &VmDescription,
        _memory: crate::flat::PlannedMemory<'_>,
    ) -> bool {
        false
    }

    /// Whether the run of `sandbox` at `generation` holds backings of the remote process that
    /// its layout opened and nothing has given back yet: a start or a restore holds them
    /// before its row runs.
    fn holds_backings(&self, _sandbox: SandboxId, _generation: ExecutionGeneration) -> bool {
        false
    }

    /// Whether a backing that the run of `sandbox` at `generation` holds has ended.
    fn backing_ended(&self, _sandbox: SandboxId, _generation: ExecutionGeneration) -> bool {
        false
    }

    /// Whether a close of a run's backing failed and is to be asked again.
    fn owes_closes(&self) -> bool {
        false
    }

    /// Asks the remote process again for each close of a run's backing that failed; answers those
    /// closed now.
    fn close_owed_backings(&self) -> Vec<(super::BackingKind, SandboxId, u64)> {
        Vec::new()
    }

    /// Keeps the device that the disks of the run of `sandbox` at `generation` stand on until the
    /// answer is dropped, also once the run's VMM is gone. None where the run stands on none.
    fn keep_device(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<KeptDevice> {
        None
    }

    /// Each run that stands on backings of the remote process, with the closure they serve.
    fn running_closures(&self) -> Vec<RunningClosure> {
        Vec::new()
    }

    /// The closure of each VM directory that stands on devices of the remote process, with the
    /// directory's name: those of the VMs that run, a restart's adopted ones included, and of
    /// starts that are being laid out. A closure two directories share is answered once.
    fn standing_closures(&self) -> Result<Vec<(String, ServedClosure)>, BoxError> {
        let runs = self.running_closures().into_iter();
        Ok(runs
            .map(|run| (run.sandbox.to_string(), ServedClosure::clone(&run.closure)))
            .collect())
    }

    /// The remote part the held memory chain of `checkpoint` lies over where the part's base is
    /// a device: the generations below it are no file here.
    fn held_part_over_device(&self, _checkpoint: &Path) -> Option<crate::flat::RemotePart> {
        None
    }

    /// The remote part the run of `sandbox` at `generation` maps from a part device, where its
    /// memory lies over one; none where it maps no part device.
    fn memory_part_device(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<crate::flat::RemotePart> {
        None
    }

    /// The memory device the restore laid out for the run of `sandbox` at `generation` maps,
    /// where its closure's memory is served; none maps the image.
    fn memory_device(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<PathBuf> {
        None
    }

    /// The pager of the memory that the restore laid out for the run of `sandbox` at `generation`
    /// runs on, where its closure's memory is served so; none maps it.
    fn memory_pager(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<Box<dyn agentrun_vmm_driver::GuestPager>> {
        None
    }

    /// Where the next capture of the run of `sandbox` at `generation` reads what its guest gave
    /// back: none where no pager serves the run, or an earlier capture took its pages.
    fn memory_discards(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Option<Box<dyn agentrun_vmm_driver::GuestDiscards>> {
        None
    }

    /// Has each restore of the recorder `sandbox` stand on `closure` in place of its checkpoint's
    /// own record, playing nothing back; none forgets it. A startup build's recorder restores the
    /// build's checkpoint over the chain the build encoded, so the device records its reads.
    fn record_over(&self, _sandbox: SandboxId, _closure: Option<ServedClosure>) {}

    /// Has each restore of the recorder `sandbox` map `images` from recording devices of one
    /// root backing of their own, each reading the image's decoded file; none forgets them. A
    /// restore that cannot open them maps the files and records none of them.
    fn record_images(&self, _sandbox: SandboxId, _images: Option<Vec<RecordingImage>>) {}

    /// The read record of the memory device the run of `sandbox` at `generation` stands on, as
    /// its backing publishes it now: the image's pages the guests read first, in order. None
    /// where the run stands on no memory device or the device keeps no record.
    fn memory_reads(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Result<Option<agentrun_node_channel::records::backing::MemoryReadRecord>, BoxError> {
        Ok(None)
    }

    /// The read records of the recording image devices the run of `sandbox` at `generation`
    /// maps, as their backing publishes them now: each image's place among the overlay's, and
    /// its record (none where its device keeps none). Empty where the run maps none.
    fn image_reads(
        &self,
        _sandbox: SandboxId,
        _generation: ExecutionGeneration,
    ) -> Result<
        Vec<(
            usize,
            Option<agentrun_node_channel::records::backing::DiskReadRecord>,
        )>,
        BoxError,
    > {
        Ok(Vec::new())
    }

    /// Releases what a seal retained for the checkpoint in `directory`, whose files go.
    fn release_checkpoint(&self, _directory: &Path) -> Result<(), BoxError> {
        Ok(())
    }

    /// Holds a template the node pulled: its VM and wire as `template` names them, its
    /// writable disk over `disk_base` (holes where none), read again after a restart. `chains` is
    /// what a boot that stands on served devices all the same reads, where the node knows it.
    fn install_pulled(
        &self,
        _template: &ResolvedTemplate,
        _disk_base: Option<&Path>,
        _chains: Option<super::local::TemplateHead>,
    ) -> Result<(), BoxError> {
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a pulled template on a node that holds no template".to_owned(),
            location: snafu::location!(),
        }))
    }

    /// Holds `template` at its head: its record kept apart from the templates held whole, beside
    /// `head`, what the head jobs of its images read and a boot over served devices stands on;
    /// read again after a restart. Holding the template whole lets the head record go.
    fn install_template_head(
        &self,
        _template: &ResolvedTemplate,
        _head: super::local::TemplateHead,
    ) -> Result<(), BoxError> {
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a template held at its head on a node that holds no template".to_owned(),
            location: snafu::location!(),
        }))
    }

    /// The templates held whole, each once. An error where a record cannot be read, which may
    /// name any image; one that does not decode is held by nobody.
    fn held_templates(&self) -> Result<Vec<HeldTemplate>, BoxError> {
        Ok(Vec::new())
    }

    /// Lets the record of the template `reference`, held whole, go: the next start that names it
    /// finds no template. Its images stay. Answers whether there was one.
    fn let_go_template(&self, _reference: &str) -> Result<bool, BoxError> {
        Ok(false)
    }

    /// The templates held at their head.
    fn template_heads(&self) -> Vec<super::local::TemplateHeadRecord> {
        Vec::new()
    }

    /// The base that a boot lays the writable root of the template `reference` over: the
    /// template's own image, or, where it has none, the base of holes of `size_bytes` in the
    /// data directory of `beside`. A root that begins as a disk version, whose store is at
    /// `beside`, stands on that same base. None where the node holds no template.
    fn root_base(
        &self,
        _reference: &str,
        _size_bytes: u64,
        _beside: &Path,
    ) -> Result<Option<std::path::PathBuf>, BoxError> {
        Ok(None)
    }

    /// The template `reference` as it is held at its head: its VM and what its images are read
    /// by; none where the node holds no head of it.
    fn template_head(
        &self,
        _reference: &str,
    ) -> Option<(ResolvedTemplate, super::local::TemplateHead)> {
        None
    }

    /// What the chains of the template `reference`, held whole, are read by; none where its record
    /// does not say it.
    fn template_chains(&self, _reference: &str) -> Option<super::local::TemplateHead> {
        None
    }

    /// Whether the template `reference` is held at its head.
    fn holds_template_head(&self, _reference: &str) -> bool {
        false
    }

    /// Lets go of the head record of the template `reference`; answers whether there was one.
    fn let_go_template_head(&self, _reference: &str) -> Result<bool, BoxError> {
        Ok(false)
    }

    /// Lays out `disk` of the published closure in `checkpoint`, where it is not laid out yet:
    /// the closure's `drive-<i>.img` names the image, and the layers above it become one sealed
    /// delta under the closure's hold, which a restore lays out as a capture's chain. The delta is
    /// `staged` where that has a part of the layers already, and is `disk`'s.
    fn lay_out_published(
        &self,
        _checkpoint: &Path,
        _disk: &PublishedDisk,
        _staged: Option<StagedDelta>,
    ) -> Result<(), BoxError> {
        Err(lays_out_no_chain())
    }

    /// Adds the layers of `disk` that `staged` does not have to it, or makes a delta of them where
    /// it is none or of another disk: for the published closure that `checkpoint` will be the
    /// directory of. An error removes it.
    fn stage_published(
        &self,
        _checkpoint: &Path,
        _disk: &PublishedDisk,
        _staged: Option<StagedDelta>,
    ) -> Result<StagedDelta, BoxError> {
        Err(lays_out_no_chain())
    }

    /// Takes back what [`StartAssembly::lay_out_published`] laid out of drive `drive` of the
    /// closure in `checkpoint`: the delta and its index leave the closure's hold. A run that
    /// laid the chain out keeps its own links to them. Answers the bytes freed now: those of
    /// files no run links.
    fn unlay_published(&self, _checkpoint: &Path, _drive: u32) -> Result<u64, BoxError> {
        Ok(0)
    }
}
