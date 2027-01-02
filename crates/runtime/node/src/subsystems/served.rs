//! The served runs of the local assembly: a restore of a published closure the node does not
//! hold whole stands on backings of the remote process, its memory on a memory device and each
//! served disk on a read-only device with a writer of its own above it. Each run's backings
//! are opened at its layout and closed when its VMM exits or its start unwinds; the run holds
//! them from the moment each open is asked.
//!
//! One root backing serves an execution. A restore maps each overlay image the node does not
//! hold decoded, whose chain its closure names, from the remote process's shared device of it:
//! beside the first served disk's device where the run stands on one, else from a root backing
//! of the images alone. A startup build's recorder maps each image it records from a recording
//! device of such a backing, which reads the image's decoded file.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{DiskChainDocument, PAGE_SIZE};
use agentrun_chains::{ExpectedDevice, VmDir, bind_device};
use agentrun_error::BoxError;
use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::backing::{
    DevicePart, HeldBase, ImageReadsRef, LowerSpec, MemoryBackingSpec, MemoryDeviceSpec, Playback,
    RootfsBackingSpec,
};
use agentrun_vmm_driver::{GuestDiscards, GuestPager, PagedVmm};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::subsystems::assembly::{RunningClosure, ServedClosure, ServedDisk};
use crate::subsystems::backings::{BackingHold, BackingKind, ExpectedVmm, ServedBackings};
use crate::subsystems::chain_documents;

/// How a restore opens its memory. Its device's shape is the one that the remote process keeps
/// started ahead, from the same settings: a restore that asked for another would start its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryOpen {
    /// The device's queues (`remote_memory.device_queues`).
    pub queues: u16,
    /// The depth of each (`remote_block.device.queue_depth`).
    pub queue_depth: u16,
    /// The largest request (`remote_block.device.max_io_bytes`).
    pub max_io_bytes: u32,
    /// How long a guest's fault waits for its page (`remote_read.guest_read_deadline_secs`).
    pub fault_deadline_ms: u64,
    /// What is read ahead of the guest (`remote_memory.playback`).
    pub playback: Playback,
    /// The pages of it at most (`remote_memory.playback_budget_mib`).
    pub playback_budget_pages: u64,
    /// Whether playback installs what it reads; None follows the source
    /// (`remote_memory.playback_install`).
    pub playback_install: Option<bool>,
    /// A pager's span of one fault, in pages; 0 is the pager's own (`remote_memory.prefetch_pages`).
    pub prefetch_pages: u32,
    /// Whether a pager serves a run's whole chain where the remote process offers one and presents
    /// no device (`remote_memory.userfaultfd`, on a node whose VMM takes one).
    pub pager: bool,
}

impl Default for MemoryOpen {
    fn default() -> Self {
        MemoryOpen {
            queues: 4,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
            fault_deadline_ms: 30_000,
            playback: Playback::RecordedOrNewest,
            playback_budget_pages: (1 << 30) / 4096,
            playback_install: None,
            prefetch_pages: 0,
            pager: false,
        }
    }
}

/// What a run's memory device reads ahead of its guest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MemoryPlay {
    /// Which of the chain's pages.
    pub playback: Playback,
    /// The first reads of the run that the checkpoint was captured from, where its hold keeps
    /// them: they stand in for the order of the chain under it, which an older run recorded.
    pub first_reads: Vec<[u64; 2]>,
}

/// A part a run's memory device presents: generations `first` to `last` of the closure's memory
/// chain, over `base` where the run maps a base of its own, else over the device of the
/// generations below the part that the part's device presents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PartOpen {
    /// The chain's first generation the part holds.
    pub first: u32,
    /// Its last: the chain's newest.
    pub last: u32,
    /// The base the run maps under the part.
    pub base: Option<PathBuf>,
}

impl PartOpen {
    /// The first generation whose data the part's devices read: with no base to map, the device
    /// under the part reads those below it.
    fn reads_from(&self) -> usize {
        match self.base {
            Some(_) => usize::try_from(self.first).unwrap_or(0),
            None => 0,
        }
    }
}

/// A run's memory backing's open sent, its answer not yet read. A start waits for every open
/// it sent, whatever else failed: the answer read records the backing in its run, which the
/// failed start's close then closes, and no device the remote process opened outlives it.
#[derive(Debug)]
pub(crate) struct SentMemoryOpen<'a> {
    runs: &'a ServedRuns,
    sandbox: SandboxId,
    generation: ExecutionGeneration,
    closure: &'a ServedClosure,
    part: Option<PartOpen>,
    pending: Box<dyn crate::subsystems::PendingMemory + 'a>,
    sent: std::time::Instant,
}

impl SentMemoryOpen<'_> {
    /// The part this open asked for; none for the whole chain's device.
    pub(crate) fn part(&self) -> Option<&PartOpen> {
        self.part.as_ref()
    }

    /// Reads the open's answer and records the backing in its run. Answers the device's nodes.
    pub(crate) fn wait(self) -> Result<MemoryNodes, BoxError> {
        let waited = std::time::Instant::now();
        let answered = self.pending.wait();
        let waited_us = u64::try_from(waited.elapsed().as_micros()).unwrap_or(u64::MAX);
        let open_us = u64::try_from(self.sent.elapsed().as_micros()).unwrap_or(u64::MAX);
        tracing::debug!(
            sandbox = %self.sandbox,
            generation = self.generation.0,
            part = self.part.is_some(),
            waited_us,
            open_us,
            ok = answered.is_ok(),
            "a run's memory open answered"
        );
        let served = answered?;
        let nodes = MemoryNodes {
            node: served.node.clone(),
            paged: served.paged,
            descriptor: served.descriptor,
            base: served.base,
        };
        let backing = served.backing;
        let replaced = {
            let mut runs = self.runs.runs.lock();
            let run = runs.entry((self.sandbox, self.generation.0)).or_default();
            run.closure
                .get_or_insert_with(|| Arc::new(self.closure.clone()));
            run.memory_from = self.part.as_ref().map_or(0, PartOpen::reads_from);
            run.paged = served.paged;
            run.memory.replace((backing, served.node, served.hold))
        };
        // A device opened beside the disks that the layout does not map: the run maps this
        // one, and nothing else would close the other before the run ends. Its hold goes
        // first, as at a run's close.
        if let Some((early, _, hold)) = replaced
            && early != backing
        {
            drop(hold);
            crate::metrics::METRICS.memory_open_reopened_total.inc();
            tracing::debug!(
                sandbox = %self.sandbox,
                generation = self.generation.0,
                early,
                backing,
                "a run's early memory device is closed for the one its layout maps"
            );
            self.runs
                .close(BackingKind::Memory, self.sandbox, self.generation.0, early);
        }
        Ok(nodes)
    }
}

/// The nodes of a run's memory devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemoryNodes {
    /// The device: the whole chain's, or a part's. Where a pager serves the whole chain, the
    /// socket it takes the run's VMM at.
    pub node: PathBuf,
    /// Whether a pager serves it, and no device.
    pub paged: bool,
    /// A part's descriptor as the remote process wrote it.
    pub descriptor: Option<PathBuf>,
    /// The device of the generations below a part, where its device presents them.
    pub base: Option<PathBuf>,
}

/// The overlay images a run maps from devices a root backing serves: each image's place among
/// the overlay's, the lower each device serves (in the same order), and the image-reads document
/// whose records the devices play back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImagesToServe {
    /// Each image's place among the overlay's images.
    pub places: Vec<usize>,
    /// The lower each image's device serves, in the order of `places`.
    pub lowers: Vec<LowerSpec>,
    /// The image-reads document the closure names, where it names one.
    pub image_reads: Option<ImageReadsRef>,
}

/// The images of `overlay` a restore of `closure` maps from served devices: each that the decoded
/// store under `data_dir` does not hold, whose chain the closure names. A pmem image maps a
/// device only where `served_pmem` (the VMM maps a served device as pmem); a pmem checkpoint whose
/// image the node does not hold decoded is refused until the decode lands. None where the node
/// holds every image the closure names decoded.
pub(crate) fn images_to_serve(
    closure: &ServedClosure,
    overlay: Option<&agentrun_vmm_ir::OverlayStack>,
    data_dirs: &[std::path::PathBuf],
    served_pmem: bool,
) -> Result<Option<ImagesToServe>, BoxError> {
    let Some(overlay) = overlay else {
        return Ok(None);
    };
    if closure.images.is_empty() {
        return Ok(None);
    }
    let mut missing = Vec::new();
    for (index, image) in overlay.images.iter().enumerate() {
        let Some(name) = image.path.as_path().file_name() else {
            continue;
        };
        let is_held = data_dirs.iter().any(|dir| {
            let held = dir.join("decoded").join(name);
            crate::entry::image_uses::uses(&held);
            held.is_file()
        });
        if !is_held {
            missing.push((index, name));
        }
    }
    // Once the template is decoded here, no restore of it reads the images' documents.
    if missing.is_empty() {
        return Ok(None);
    }
    // Each served image by the name the decoded store holds it under.
    let named: Vec<(
        std::ffi::OsString,
        &crate::subsystems::assembly::ServedImage,
    )> = closure
        .images
        .iter()
        .filter_map(|image| {
            let document = DiskChainDocument::decode(image.manifest.as_bytes()).ok()?;
            let name = crate::subsystems::chain_documents::decoded_name(
                document.assembly_digest().as_bytes(),
            );
            Some((name.into(), image))
        })
        .collect();
    let mut places = Vec::new();
    let mut lowers = Vec::new();
    for (index, name) in missing {
        let Some((_, served)) = named.iter().find(|(held, _)| held.as_os_str() == name) else {
            continue;
        };
        places.push(index);
        lowers.push(LowerSpec {
            manifest: served.manifest.clone(),
            grants: served.grants.clone(),
            recording: false,
            decoded: None,
        });
    }
    if places.is_empty() {
        return Ok(None);
    }
    if overlay.transport == agentrun_vmm_ir::OverlayTransport::Pmem && !served_pmem {
        return Err(BoxError::new(
            crate::error::EngineError::ArtifactUnavailable {
                what: "this checkpoint maps its images as pmem devices, which needs them decoded \
                       on this node, and they are not yet"
                    .to_owned(),
                location: snafu::location!(),
            },
        ));
    }
    Ok(Some(ImagesToServe {
        places,
        lowers,
        image_reads: closure.image_reads.clone(),
    }))
}

/// What one run stands on.
#[derive(Debug, Default)]
struct ServedRun {
    memory: Option<(u64, PathBuf, Box<dyn BackingHold>)>,
    /// A pager serves the memory: its path is the socket that the pager takes the VMM at.
    paged: bool,
    /// The first generation of the chain whose data the memory device reads.
    memory_from: usize,
    roots: Vec<(u32, u64, Box<dyn BackingHold>)>,
    /// The root backing of the run's images alone, where it stands on no root device: the
    /// backing, each image's place among the overlay's, and the hold.
    images: Option<(u64, Vec<usize>, Box<dyn BackingHold>)>,
    /// The closure its backings serve.
    closure: Option<Arc<ServedClosure>>,
    /// Who reads its disks' device beside its VMM ([`ServedRuns::keep`]).
    readers: u32,
    /// Its VMM is gone: the run closes with the last of its readers.
    left: bool,
}

/// A run's root backing kept for a reader that outlives its VMM, until this is dropped.
#[derive(Debug)]
struct KeptRoot {
    runs: Arc<ServedRuns>,
    sandbox: SandboxId,
    execution: u64,
}

impl Drop for KeptRoot {
    fn drop(&mut self) {
        let closes = {
            let mut runs = self.runs.runs.lock();
            let Some(run) = runs.get_mut(&(self.sandbox, self.execution)) else {
                return;
            };
            run.readers = run.readers.saturating_sub(1);
            run.readers == 0 && run.left
        };
        if closes {
            self.runs.close_run(self.sandbox, self.execution);
        }
    }
}

/// How often a start looks whether the pager of its guest went on. Each look costs the start at most
/// this much.
const PAGER_LOOK: Duration = Duration::from_micros(200);

/// The pager that serves the memory of one run.
#[derive(Debug)]
pub(crate) struct RunPager {
    runs: Arc<ServedRuns>,
    sandbox: SandboxId,
    generation: ExecutionGeneration,
    /// Where it takes its VMM.
    socket: PathBuf,
}

impl RunPager {
    /// Looks at the backing until `reached` answers; refuses where it ended, or at `deadline`.
    fn wait<T>(
        &self,
        what: &str,
        deadline: Instant,
        reached: impl Fn(&dyn BackingHold) -> Result<Option<T>, BoxError>,
    ) -> Result<T, BoxError> {
        let refused = |why: &str| {
            BoxError::new(crate::error::EngineError::RemoteRefused {
                what: what.to_owned(),
                reason: why.to_owned(),
                retryable: true,
                location: snafu::location!(),
            })
        };
        loop {
            {
                let runs = self.runs.runs.lock();
                let run = runs.get(&(self.sandbox, self.generation.0));
                let Some((_, _, hold)) = run.and_then(|run| run.memory.as_ref()) else {
                    return Err(refused("its run is released"));
                };
                if let Some(found) = reached(hold.as_ref())? {
                    return Ok(found);
                }
                if hold.ended() {
                    return Err(refused("its backing ended"));
                }
            }
            if Instant::now() >= deadline {
                return Err(refused("the start's time is over"));
            }
            std::thread::sleep(PAGER_LOOK);
        }
    }
}

impl GuestPager for RunPager {
    fn arrive(&self, vmm: PagedVmm, deadline: Instant) -> Result<PathBuf, BoxError> {
        let pid = i32::try_from(vmm.pid).map_err(|_| {
            BoxError::new(crate::error::EngineError::invalid(format!(
                "a VMM's process id {}",
                vmm.pid
            )))
        })?;
        let vmm = ExpectedVmm {
            pid,
            start_time: vmm.start_ticks,
            uid: vmm.uid,
        };
        let told = std::cell::Cell::new(false);
        self.wait("a pager's socket", deadline, |hold| {
            if !told.replace(true) {
                hold.expect_vmm(vmm)?;
            }
            // Renamed into its place once it listens.
            let listens = std::fs::symlink_metadata(&self.socket).is_ok();
            Ok(listens.then(|| self.socket.clone()))
        })
    }

    fn armed(&self, deadline: Instant) -> Result<(), BoxError> {
        self.wait("a pager's receipt", deadline, |hold| {
            Ok(hold.armed_for()?.map(|_| ()))
        })
    }
}

/// What the paged guest of one run gave back. It outlives this process's memory of the run: the
/// pager keeps its records on disk, and a restart finds them.
#[derive(Debug)]
pub(crate) struct RunDiscards {
    runs: Arc<ServedRuns>,
    sandbox: SandboxId,
    generation: ExecutionGeneration,
    /// The bytes of the guest's memory.
    size: u64,
}

impl GuestDiscards for RunDiscards {
    fn given_back(&self) -> Result<Vec<std::ops::Range<u64>>, BoxError> {
        let pages = self.size.div_ceil(PAGE_SIZE);
        let backings = &self.runs.backings;
        let given = backings.given_back(self.sandbox, self.generation.0, pages)?;
        let mut ranges: Vec<std::ops::Range<u64>> = Vec::new();
        for page in given.iter_ones() {
            let at = page * PAGE_SIZE;
            match ranges.last_mut() {
                Some(last) if last.end == at => last.end += PAGE_SIZE,
                _ => ranges.push(at..at + PAGE_SIZE),
            }
        }
        Ok(ranges)
    }
}

/// The runs that stand on backings, by sandbox and generation, and the VMM each one runs in.
#[derive(Debug)]
pub(crate) struct ServedRuns {
    backings: Arc<dyn ServedBackings>,
    memory: MemoryOpen,
    /// The data directories whose decoded stores may hold the image under a disk.
    decoded_in: Vec<PathBuf>,
    runs: Mutex<AHashMap<(SandboxId, u64), ServedRun>>,
    by_backend: Mutex<AHashMap<BackendId, (SandboxId, u64)>>,
    /// The closes that failed, each by the backing's number: asked again until one is answered.
    owed: Mutex<AHashMap<(BackingKind, SandboxId, u64), u64>>,
}

impl ServedRuns {
    pub(crate) fn new(backings: Arc<dyn ServedBackings>, memory: MemoryOpen) -> Self {
        ServedRuns {
            backings,
            memory,
            decoded_in: Vec::new(),
            runs: Mutex::new(AHashMap::new()),
            by_backend: Mutex::new(AHashMap::new()),
            owed: Mutex::new(AHashMap::new()),
        }
    }

    /// The same runs, each disk read over the image of its lowest layers that the decoded store of
    /// one of `dirs` holds.
    pub(crate) fn over_images_in(mut self, dirs: Vec<PathBuf>) -> Self {
        self.decoded_in = dirs;
        self
    }

    /// Whether backings serve now.
    pub(crate) fn serves(&self) -> bool {
        self.backings.serves()
    }

    /// Whether a pager serves the whole chain of a run that opens its memory now: only where the
    /// process presents no device, whose pages every guest of a chain shares.
    pub(crate) fn pages(&self) -> bool {
        self.memory.pager && !self.backings.serves() && self.backings.pages()
    }

    /// Why backings are withdrawn now; none while they are not.
    pub(crate) fn withdrawn(&self) -> Option<String> {
        self.backings.withdrawn()
    }

    /// The read record of the memory device the run of `sandbox` at `generation` stands on, as
    /// its backing publishes it now; none where the run stands on no memory device or the
    /// device keeps no record.
    pub(crate) fn memory_reads(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Option<agentrun_node_channel::records::backing::MemoryReadRecord>, BoxError> {
        let stands = self
            .runs
            .lock()
            .get(&(sandbox, generation.0))
            .is_some_and(|run| run.memory.is_some());
        if !stands {
            return Ok(None);
        }
        self.backings.memory_reads(sandbox, generation.0)
    }

    /// The read record of the root device the run of `sandbox` at `generation` stands on, as
    /// its backing publishes it now; none where the run stands on no root device or the device
    /// keeps no record.
    pub(crate) fn disk_reads(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Option<agentrun_node_channel::records::backing::DiskReadRecord>, BoxError> {
        let stands = self
            .runs
            .lock()
            .get(&(sandbox, generation.0))
            .is_some_and(|run| !run.roots.is_empty());
        if !stands {
            return Ok(None);
        }
        self.backings.disk_reads(sandbox, generation.0)
    }

    /// The read records of the recording image devices the run of `sandbox` at `generation`
    /// maps, as their backing publishes them now: each image's place among the overlay's, and
    /// its record. Empty where the run maps none.
    pub(crate) fn image_reads(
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
        let places = self
            .runs
            .lock()
            .get(&(sandbox, generation.0))
            .and_then(|run| run.images.as_ref().map(|(_, places, _)| places.clone()));
        let Some(places) = places else {
            return Ok(Vec::new());
        };
        let records = self
            .backings
            .lower_reads(sandbox, generation.0, places.len())?;
        Ok(places.into_iter().zip(records).collect())
    }

    /// Opens one root backing of `images` alone for the recorder run of `sandbox` at
    /// `generation`, each image a recording device that reads its decoded file; answers each
    /// device's node, in the order of `images`. A run that stands on a root device already
    /// opens none: one root backing serves an execution.
    pub(crate) fn open_images(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        images: &[crate::subsystems::assembly::RecordingImage],
    ) -> Result<Vec<PathBuf>, BoxError> {
        self.open_lowers(
            sandbox,
            generation,
            closure,
            &ImagesToServe {
                places: images.iter().map(|image| image.index).collect(),
                lowers: images
                    .iter()
                    .map(|image| LowerSpec {
                        manifest: image.manifest.clone(),
                        grants: Vec::new(),
                        recording: true,
                        decoded: Some(image.decoded.clone()),
                    })
                    .collect(),
                image_reads: None,
            },
        )
    }

    /// Opens one root backing of the images `images` names alone for the run of `sandbox` at
    /// `generation`, which stands on no served disk; answers each device's node, in the order of
    /// `images`. A run that stands on a root device already opens none: one root backing serves
    /// an execution.
    pub(crate) fn open_lowers(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        images: &ImagesToServe,
    ) -> Result<Vec<PathBuf>, BoxError> {
        let stands = self
            .runs
            .lock()
            .get(&(sandbox, generation.0))
            .is_some_and(|run| !run.roots.is_empty() || run.images.is_some());
        if stands || images.lowers.is_empty() {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "a run's images are served only by a root backing of their own",
            )));
        }
        self.hold_from_open(sandbox, generation);
        let served = self.backings.open_root(RootfsBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox,
            execution: generation.0,
            incarnation: String::new(),
            // No disk of its own: a backing of the images alone.
            manifest: String::new(),
            source: closure.source.clone(),
            tenant_id: sandbox.tenant(),
            artifact: closure.artifact,
            grants: closure.grants.clone(),
            owner_path: PathBuf::new(),
            lowers: images.lowers.clone(),
            image_reads: images.image_reads.clone(),
            held_base: None,
            device_root: None,
        })?;
        let nodes = served.lowers.clone();
        let backing = served.backing;
        {
            let mut runs = self.runs.lock();
            let run = runs.entry((sandbox, generation.0)).or_default();
            run.images = Some((backing, images.places.clone(), served.hold));
            run.closure.get_or_insert_with(|| Arc::new(closure.clone()));
        }
        if nodes.len() != images.lowers.len() {
            return Err(BoxError::new(crate::error::EngineError::invalid(format!(
                "a backing of {} images presents {} devices",
                images.lowers.len(),
                nodes.len()
            ))));
        }
        Ok(nodes)
    }

    /// The generation of the one run of `sandbox` that stands on a memory device; none where
    /// none or several do.
    pub(crate) fn memory_run(&self, sandbox: SandboxId) -> Option<ExecutionGeneration> {
        let runs = self.runs.lock();
        let mut standing = runs
            .iter()
            .filter(|((of, _), run)| *of == sandbox && run.memory.is_some())
            .map(|((_, generation), _)| ExecutionGeneration(*generation));
        let one = standing.next()?;
        standing.next().is_none().then_some(one)
    }

    /// The generation of the one run of `sandbox` that stands on a root device, where one does.
    pub(crate) fn root_run(&self, sandbox: SandboxId) -> Option<ExecutionGeneration> {
        let runs = self.runs.lock();
        let mut standing = runs
            .iter()
            .filter(|((of, _), run)| *of == sandbox && !run.roots.is_empty())
            .map(|((_, generation), _)| ExecutionGeneration(*generation));
        let one = standing.next()?;
        standing.next().is_none().then_some(one)
    }

    /// Opens the memory backing of `closure` for the run of `sandbox` at `generation`; answers
    /// the memory device's node.
    pub(crate) fn open_memory(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        play: &MemoryPlay,
        part: Option<&PartOpen>,
    ) -> Result<Option<MemoryNodes>, BoxError> {
        match self.send_memory(sandbox, generation, closure, play, part)? {
            Some(sent) => sent.wait().map(Some),
            None => Ok(None),
        }
    }

    /// Sends the open of the memory backing of `closure`'s chain for the run of `sandbox` at
    /// `generation`, as [`ServedRuns::open_memory`] opens it, reading no answer: the remote
    /// process opens the device while the start lays its disks out, on the same thread, and
    /// [`SentMemoryOpen::wait`] reads the answer after them. None where the closure serves no
    /// memory.
    pub(crate) fn send_memory<'a>(
        &'a self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &'a ServedClosure,
        play: &MemoryPlay,
        part: Option<&PartOpen>,
    ) -> Result<Option<SentMemoryOpen<'a>>, BoxError> {
        let Some(chain) = &closure.memory else {
            return Ok(None);
        };
        self.hold_from_open(sandbox, generation);
        let pending = self.backings.send_memory(MemoryBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox,
            execution: generation.0,
            incarnation: String::new(),
            manifest: chain.manifest.clone(),
            source: closure.source.clone(),
            tenant_id: sandbox.tenant(),
            artifact: closure.artifact,
            grants: closure.grants.clone(),
            listener_path: PathBuf::new(),
            state_dir: PathBuf::new(),
            prefetch_pages: self.memory.prefetch_pages,
            fault_deadline_ms: self.memory.fault_deadline_ms,
            take_over: None,
            // A part lies over a base that the run maps: a device alone presents it.
            device: (part.is_some() || !self.pages()).then(|| MemoryDeviceSpec {
                queues: self.memory.queues,
                queue_depth: self.memory.queue_depth,
                max_io_bytes: self.memory.max_io_bytes,
                part: part.map(|part| DevicePart {
                    chain: chain.document.to_string(),
                    first: part.first,
                    last: part.last,
                }),
                base: part.and_then(|part| part.base.clone()),
            }),
            playback: play.playback,
            playback_install: self.memory.playback_install,
            playback_budget_pages: self.memory.playback_budget_pages,
            first_reads: play.first_reads.clone(),
        })?;
        Ok(Some(SentMemoryOpen {
            runs: self,
            sandbox,
            generation,
            closure,
            part: part.cloned(),
            pending,
            sent: std::time::Instant::now(),
        }))
    }

    /// Each run that stands on backings, with the closure they serve, what its memory device
    /// reads of it, and the drives of its root devices.
    pub(crate) fn running_closures(&self) -> Vec<RunningClosure> {
        self.runs
            .lock()
            .iter()
            .filter_map(|((sandbox, _), run)| {
                run.closure.as_ref().map(|closure| RunningClosure {
                    sandbox: *sandbox,
                    closure: Arc::clone(closure),
                    memory: run.memory.as_ref().map(|_| run.memory_from),
                    drives: run.roots.iter().map(|(drive, _, _)| *drive).collect(),
                })
            })
            .collect()
    }

    /// The decoded image on this node of the most of the lowest layers of `document`.
    fn held_base(&self, document: &DiskChainDocument) -> Option<HeldBase> {
        let (image, layers) = chain_documents::template_base(&self.decoded_in, document)?;
        let layers = u32::try_from(layers).ok()?;
        Some(HeldBase { image, layers })
    }

    /// Opens the root backing of `disk` for the run of `sandbox` at `generation`, beside the
    /// devices of the overlay images `images` names, binds its device into `vm` as the drive's
    /// base and answers the base for the drive's writer, with each image's device node in the
    /// order of `images`. The descriptor names the assembly of the chain the device serves; a
    /// manifest that does not decode as a disk chain names its own digest. Where the node holds the
    /// image of the chain's lowest layers decoded, as it does for a template it runs, the device
    /// reads that file and nothing of those layers.
    pub(crate) fn open_disk(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        disk: &ServedDisk,
        images: Option<&ImagesToServe>,
    ) -> Result<(String, Vec<PathBuf>), BoxError> {
        self.hold_from_open(sandbox, generation);
        let document = DiskChainDocument::decode(disk.chain.manifest.as_bytes()).ok();
        let held_base = document
            .as_deref()
            .and_then(|document| self.held_base(document));
        let held_layers = held_base.as_ref().map_or(0, |held| held.layers);
        let asked = std::time::Instant::now();
        let served = self.backings.open_root(RootfsBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox,
            execution: generation.0,
            incarnation: String::new(),
            manifest: disk.chain.manifest.clone(),
            source: closure.source.clone(),
            tenant_id: sandbox.tenant(),
            artifact: closure.artifact,
            grants: closure.grants.clone(),
            owner_path: PathBuf::new(),
            lowers: images
                .map(|images| images.lowers.clone())
                .unwrap_or_default(),
            image_reads: images.and_then(|images| images.image_reads.clone()),
            held_base,
            device_root: None,
        })?;
        let opened = asked.elapsed();
        let nodes = served.lowers.clone();
        let content = (document.as_ref()).map_or(*disk.chain.document.as_bytes(), |document| {
            *document.assembly_digest().as_bytes()
        });
        let bound = bind_device(
            vm,
            disk.drive,
            &served.node,
            ExpectedDevice {
                device_number: served.device.device_number,
                size: served.device.size,
                disk_sequence: served.device.disk_sequence,
            },
            content,
        );
        tracing::debug!(
            target: "perf",
            %sandbox,
            manifest_bytes = disk.chain.manifest.len(),
            held_layers,
            open_us = u64::try_from(opened.as_micros()).unwrap_or(u64::MAX),
            bind_us = u64::try_from(asked.elapsed().saturating_sub(opened).as_micros())
                .unwrap_or(u64::MAX),
            "a root backing opened"
        );
        let backing = served.backing;
        {
            let mut runs = self.runs.lock();
            let run = runs.entry((sandbox, generation.0)).or_default();
            run.roots.push((disk.drive, backing, served.hold));
            run.closure.get_or_insert_with(|| Arc::new(closure.clone()));
        }
        let base = bound.map_err(BoxError::new)?;
        if let Some(images) = images
            && nodes.len() != images.lowers.len()
        {
            return Err(BoxError::new(crate::error::EngineError::invalid(format!(
                "a root backing of {} images presents {} devices",
                images.lowers.len(),
                nodes.len()
            ))));
        }
        Ok((base, nodes))
    }

    /// The memory device the run of `sandbox` at `generation` maps.
    pub(crate) fn memory_node(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<PathBuf> {
        self.runs
            .lock()
            .get(&(sandbox, generation.0))
            .filter(|run| !run.paged)
            .and_then(|run| run.memory.as_ref().map(|(_, node, _)| node.clone()))
    }

    /// What the guest of the run of `sandbox` at `generation` gave back, whose memory of `size`
    /// bytes a pager serves.
    pub(crate) fn discards(
        self: &Arc<Self>,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        size: u64,
    ) -> RunDiscards {
        RunDiscards {
            runs: Arc::clone(self),
            sandbox,
            generation,
            size,
        }
    }

    /// The pager of the memory of the run of `sandbox` at `generation`, where one serves it.
    pub(crate) fn memory_pager(
        self: &Arc<Self>,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<RunPager> {
        let runs = self.runs.lock();
        let run = (runs.get(&(sandbox, generation.0))).filter(|run| run.paged)?;
        let (_, socket, _) = run.memory.as_ref()?;
        Some(RunPager {
            runs: Arc::clone(self),
            sandbox,
            generation,
            socket: socket.clone(),
        })
    }

    /// The VMM `backend_id` runs the run of `sandbox` at `generation`. A run this process
    /// opened no backing for is held too: a restart adopts VMMs whose backings an earlier
    /// process opened, and such a guest needs them as long as its VMM lives, also while its
    /// row is paused (a handoff holds the VM and may run it again).
    pub(crate) fn launched(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        backend_id: BackendId,
    ) {
        self.hold_from_open(sandbox, generation);
        self.by_backend
            .lock()
            .insert(backend_id, (sandbox, generation.0));
    }

    /// Keeps the root backing of the run of `sandbox` at `generation` until the answer is dropped,
    /// also once its VMM is gone: a publication reads the device a cut's chain stands on for as long
    /// as its encode runs. None where the run holds no backing.
    pub(crate) fn keep(
        self: &Arc<Self>,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<crate::subsystems::KeptDevice> {
        let mut runs = self.runs.lock();
        let run = runs.get_mut(&(sandbox, generation.0))?;
        run.readers += 1;
        Some(Box::new(KeptRoot {
            runs: Arc::clone(self),
            sandbox,
            execution: generation.0,
        }))
    }

    /// Closes every backing of the run of `sandbox` at `execution`; one whose disks are still read
    /// ([`Self::keep`]) closes its memory now and the rest with its last reader. The run's holds
    /// go first: the remote process deletes a device only once every open of it is closed, and a
    /// root backing's hold is the node's own open of its device.
    pub(crate) fn close_run(&self, sandbox: SandboxId, execution: u64) {
        let (memory, run) = {
            let mut runs = self.runs.lock();
            let Some(run) = runs.get_mut(&(sandbox, execution)) else {
                return;
            };
            let memory = run.memory.take();
            if run.readers > 0 {
                run.left = true;
                tracing::info!(%sandbox, execution, "a run's root backing stays for its readers");
                (memory, ServedRun::default())
            } else {
                (
                    memory,
                    runs.remove(&(sandbox, execution)).unwrap_or_default(),
                )
            }
        };
        let memory = memory.map(|(backing, _, _)| backing);
        // One root backing serves an execution: its disks share its device, and a recorder's
        // images have one of their own where it stands on no root device.
        let root = run
            .roots
            .first()
            .map(|(_, backing, _)| *backing)
            .or_else(|| run.images.as_ref().map(|(backing, _, _)| *backing));
        drop(run.roots);
        drop(run.images);
        if let Some(backing) = memory {
            self.close(BackingKind::Memory, sandbox, execution, backing);
        }
        if let Some(backing) = root {
            self.close(BackingKind::Rootfs, sandbox, execution, backing);
        }
    }

    fn close(&self, kind: BackingKind, sandbox: SandboxId, execution: u64, backing: u64) {
        if let Err(error) = self.backings.close(kind, sandbox, execution, Some(backing)) {
            tracing::warn!(%sandbox, execution, ?kind, %error, "a backing was not closed: the next keeper pass asks again");
            (self.owed.lock()).insert((kind, sandbox, execution), backing);
        }
    }

    /// Whether a close failed and is to be asked again.
    pub(crate) fn owes(&self) -> bool {
        !self.owed.lock().is_empty()
    }

    /// Asks again for each close that failed; answers those closed now. A close names its backing's
    /// number, so a later one of the same run is not touched.
    pub(crate) fn close_owed(&self) -> Vec<(BackingKind, SandboxId, u64)> {
        let owed: Vec<_> = (self.owed.lock().iter())
            .map(|(key, backing)| (*key, *backing))
            .collect();
        let mut closed = Vec::new();
        for (key @ (kind, sandbox, execution), backing) in owed {
            match self.backings.close(kind, sandbox, execution, Some(backing)) {
                Ok(()) => {
                    let mut owed = self.owed.lock();
                    if owed.get(&key) == Some(&backing) {
                        owed.remove(&key);
                    }
                    closed.push(key);
                }
                Err(error) => {
                    tracing::debug!(%sandbox, execution, ?kind, %error, "a backing is still not closed");
                }
            }
        }
        closed
    }

    /// The VMM `backend_id` exited: its run's backings close.
    pub(crate) fn release(&self, backend_id: BackendId) {
        if let Some((sandbox, execution)) = self.by_backend.lock().remove(&backend_id) {
            self.close_run(sandbox, execution);
        }
    }

    /// Holds the run of `sandbox` at `generation` from the open of its first backing on: the
    /// remote process lists a backing while its open runs, and the keeper closes each listed
    /// backing no run holds. A lay-out that fails closes the run, and the hold goes with it.
    fn hold_from_open(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        self.runs.lock().entry((sandbox, generation.0)).or_default();
    }

    /// Whether the run of `sandbox` at `generation` holds its backings: from its layout, or
    /// from the adoption of its VMM at a restart, until its VMM exits or its start unwinds,
    /// whatever its row's state.
    pub(crate) fn holds(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.runs.lock().contains_key(&(sandbox, generation.0))
    }

    /// Whether a backing that the run of `sandbox` at `generation` holds has ended, as its records
    /// say: a run adopted at a restart has no connection to its backings, and a connection also
    /// ends with a remote process whose devices the next one takes back.
    pub(crate) fn ended(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        // The images' backing of a run with no root device is of the root's kind too.
        self.holds(sandbox, generation)
            && [BackingKind::Memory, BackingKind::Rootfs]
                .into_iter()
                .any(|kind| self.backings.has_ended(kind, sandbox, generation.0))
    }
}

#[cfg(test)]
#[path = "served.test.rs"]
mod tests;
