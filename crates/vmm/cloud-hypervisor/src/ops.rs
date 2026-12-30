//! The restore, the captures, the rounds and the resize of a Cloud Hypervisor VM.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_chains::cut::{Cut, Drive, DriveUpdater, Served, Settled, served_by_process, settle};
use agentrun_chains::ensure_parent_index;
use agentrun_chains::names::sealed_name;
use agentrun_chains::root::VmDir;
use agentrun_chains::round_owned::ROUND_MEMORY_FILE;
use agentrun_cow::{DriveUpdate, RunTable};
use agentrun_error::{BoxError, Disposition};
use agentrun_vmm_driver::jail::capture_dir::{self, CAPTURE_DIR};
use agentrun_vmm_driver::jail::cgroup::owed_share;
use agentrun_vmm_driver::timeouts::RESIZE_POLL;
use agentrun_vmm_driver::{
    Capture, CaptureForm, CaptureRequest, CapturedDisk, CapturedFile, DriverError, MemoryForm,
    MemorySource, ResizeRequest, Resized, RestoreRequest, Result, RootCut, Round, RoundRequest,
    StartStep, StepLaps,
};
use agentrun_vmm_ir::{
    DriveRole, DriveSlot, GuestOs, HostPath, MemoryState, RestoreMode, VmDescription, WrittenPages,
};

use crate::advice::METRICS;
use crate::api::ApiClient;
use crate::api::endpoint;
use crate::api::model::{
    FsConfig, LocalCowUpdate, MemoryReadAdviceBody, MemoryRestoreMode, MemoryRoundBody,
    RateLimitBody, ReadAdvice, ResizeBody, RoundVerb, SavedRange, VmmPing, WrittenPagesBody,
    WrittenPagesSource,
};
use crate::capture::{self, MemoryPlan};
use crate::driver::{Inner, delta_dir_of};
use crate::error::backend_error;
use crate::manifest::{
    BACKEND, CompatibilityShape, MemoryFormText, RootfsBacking, SCHEMA_VERSION, SandboxManifest,
    ScratchDisk, WritableDisk,
};
use crate::restore::{self as staging, ConfigRewrite, MemoryRuns, RestoredNic, StagedMemory};
use crate::rounds;
use crate::spawn::{staged_pointer_socket, staged_vsock_socket};
use crate::translate;
use crate::vm::{ChVm, VmPhase};

/// How long the VMM's queues have to join a drive's update.
pub(crate) const JOIN_BOUND: Duration = Duration::from_secs(10);
/// How long a drive update of a running guest may take where its request bounds nothing: the
/// drive's drain (30 s) and the update's join.
pub const DRIVE_UPDATE_BOUND: Duration = Duration::from_secs(40);
/// How long the VMM is given to answer the request that says an earlier drive update ended.
const SERVES_BOUND: Duration = Duration::from_secs(30);

/// The step of a memory resize.
pub const MEMORY_STEP_BYTES: u64 = 128 << 20;
/// The most bytes one read of a round's copy takes.
pub const ROUND_COPY_CHUNK: usize = 1 << 20;

const MIB: u64 = 1 << 20;

/// A drive update sent over the API: `vm.local-cow-update`, seal or switch, no descriptor. The
/// node's chain steps reach the VMM through it.
#[derive(Debug)]
pub struct LocalCowUpdater<'a> {
    api: &'a ApiClient,
    id: String,
    deadline: Instant,
    /// The VMM's account (user, group), which a new writer is given to before the VMM is
    /// switched to it; `None` where the VMM runs as this process's own user.
    owner: Option<(u32, u32)>,
    /// The VMM's process, whose open files say which writer it serves.
    pid: u32,
    /// How long the VMM waits for the drive's requests before it refuses the update; its own
    /// bound where none is named.
    settle: Option<Duration>,
}

impl<'a> LocalCowUpdater<'a> {
    /// An updater of the drive `id` of the VMM behind `api`, bounded by `deadline`, whose VMM
    /// runs as `owner`.
    pub fn new(
        api: &'a ApiClient,
        id: impl Into<String>,
        deadline: Instant,
        owner: Option<(u32, u32)>,
        pid: u32,
    ) -> Self {
        LocalCowUpdater {
            api,
            id: id.into(),
            deadline,
            owner,
            pid,
            settle: None,
        }
    }

    /// Has the VMM refuse an update whose drive still has requests of the guest after `wait`.
    #[must_use]
    pub fn settling(mut self, wait: Duration) -> Self {
        self.settle = Some(wait);
        self
    }
}

impl DriveUpdater for LocalCowUpdater<'_> {
    fn serves(&mut self, file: &Path) -> Served {
        // The VMM runs a whole drive update on its own thread before it answers anything else:
        // once it answers this request, an earlier update has ended.
        let answered = self
            .api
            .get::<VmmPing>(endpoint::PING, Instant::now() + SERVES_BOUND)
            .is_ok();
        match served_by_process(self.pid, file) {
            Served::NoProcess => Served::NoProcess,
            served if answered => served,
            _ => Served::Unknown,
        }
    }

    fn update(&mut self, update: &DriveUpdate) -> std::result::Result<(), BoxError> {
        let mut body = match update {
            DriveUpdate::Seal => LocalCowUpdate::seal(&self.id),
            DriveUpdate::Switch { child } => {
                // The VMM opens its new writer to read and write it, as its own account.
                if let Some((uid, gid)) = self.owner {
                    std::os::unix::fs::chown(child, Some(uid), Some(gid)).map_err(|error| {
                        BoxError::new(DriverError::io(
                            "vm.local-cow-update",
                            Disposition::NotApplied,
                            std::io::Error::new(
                                error.kind(),
                                format!("give {}: {error}", child.display()),
                            ),
                        ))
                    })?;
                }
                LocalCowUpdate::switch(&self.id, child)
            }
            DriveUpdate::Unseal => {
                return Err(BoxError::new(DriverError::unsupported(
                    "vm.local-cow-update",
                    "the VMM unseals no writer; a held VM's drive moves to a new child",
                )));
            }
        };
        body.settle_ms =
            (self.settle).map(|wait| u64::try_from(wait.as_millis()).unwrap_or(u64::MAX));
        self.api
            .put(endpoint::LOCAL_COW_UPDATE, &body, &[], self.deadline)
            .map(drop)
            .map_err(BoxError::new)
    }
}

/// The drive index a chain's writer names (`drive-<i>.cow`, `drive-<i>.<g>.cow`).
pub fn chain_index(name: &str) -> Option<u32> {
    name.strip_prefix("drive-")?.split('.').next()?.parse().ok()
}

/// The chain drive of a writable drive: the writer its link names, in its VM directory.
pub fn chain_drive(run_dir: &Path, slot: &DriveSlot) -> std::io::Result<Drive> {
    let link = translate::drive_link(run_dir, slot);
    let target = fs::read_link(&link)?;
    let dir = target
        .parent()
        .ok_or_else(|| std::io::Error::other("a drive link names no directory"))?;
    let index = target
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(chain_index)
        .unwrap_or(u32::try_from(slot.index).unwrap_or(u32::MAX));
    Ok(Drive::new(VmDir::at(dir), index, &link))
}

pub(crate) fn chain_failed(
    operation: &'static str,
    disposition: Disposition,
) -> impl Fn(agentrun_chains::ChainError) -> DriverError {
    move |error| backend_error(operation, disposition, error)
}

/// The memory a checkpoint's manifest records: its form, the node-local writer a layer was
/// written into, and the rounds a diff stands on.
struct Memory {
    form: MemoryForm,
    node_local: Option<String>,
    rounds: u32,
}

/// One set the VMM wrote into the journal: the round's number, the saved ranges it answered,
/// and the set's runs.
struct TakenSet {
    number: u32,
    ranges: Vec<SavedRange>,
    runs: Vec<rounds::SetRun>,
}

impl TakenSet {
    /// The bytes of the image the saved ranges lay out end to end.
    fn image_bytes(&self) -> u64 {
        self.ranges
            .iter()
            .map(|range| range.length)
            .fold(0u64, u64::saturating_add)
    }
}

/// Seals the writer of `drive` where it is, its guest paused. Where the run ends with the capture
/// (`ends`), a VMM that died in its seal leaves the writer to the node: no VMM holds it, and what
/// the capture took before is written, so the capture stands.
fn seal_paused(
    vm: &ChVm,
    slot: &DriveSlot,
    drive: &Drive,
    updater: &mut dyn DriveUpdater,
    ends: bool,
) -> agentrun_chains::Result<String> {
    match drive.seal_in_place(updater) {
        Err(error)
            if ends
                && vm
                    .process
                    .exit()
                    .wait(agentrun_vmm_driver::timeouts::SEAL_EXIT_WAIT)
                    .is_some() =>
        {
            tracing::warn!(
                backend_id = %vm.backend_id,
                drive = slot.index,
                %error,
                "the VMM died in a pause's seal; the node seals the writer itself"
            );
            drive.seal_unheld()
        }
        sealed => sealed,
    }
}

/// Removes the directory of a capture that was taken back. One that stays is a leftover that the
/// node's sweep removes.
fn remove_capture(dir: &Path) {
    if let Err(error) = fs::remove_dir_all(dir)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(dir = %dir.display(), %error, "a resumed checkpoint cannot be removed");
    }
}

/// The hold a capture into `dir` seals into: the checkpoint's own name, also where `dir` is the
/// node's staging directory for it, so the node's hold finds the drives this capture cut. A
/// directory no hold name derives from is refused before anything stops: a capture sealed
/// under another name would be one no hold finds.
fn hold_name(dir: &Path, operation: &'static str) -> Result<String> {
    agentrun_chains::names::hold_of_checkpoint(dir)
        .filter(|name| !name.is_empty() && !name.starts_with('.'))
        .ok_or_else(|| {
            DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!(
                    "no hold name derives from the checkpoint directory {}",
                    dir.display()
                ),
            )
        })
}

fn list_files(dir: &Path) -> std::io::Result<Vec<CapturedFile>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            files.push(CapturedFile {
                name: entry.file_name().to_string_lossy().into_owned(),
                size_bytes: metadata.len(),
            });
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

impl Inner {
    /// Lends the filesystem `sockets` to the account of the VMM `pid` for the calls that
    /// connect to them (a vhost-user device connects by path); nothing where there are none, or
    /// where the node runs its VMMs as itself (it is not user 0).
    pub(crate) fn lend_sockets<'a>(
        &self,
        pid: u32,
        sockets: impl IntoIterator<Item = &'a Path>,
        operation: &'static str,
    ) -> Result<agentrun_vmm_driver::jail::sockets::LentSockets> {
        let sockets: Vec<&Path> = sockets.into_iter().collect();
        if sockets.is_empty() || !rustix::process::geteuid().is_root() {
            return Ok(agentrun_vmm_driver::jail::sockets::LentSockets::default());
        }
        let gid = self.config.account.account(pid)?.gid;
        agentrun_vmm_driver::jail::sockets::LentSockets::lend(sockets, Some(gid))
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))
    }

    /// The VMM's account, where this process can give it files (it runs as user 0).
    pub(crate) fn vmm_owner(&self, vm: &ChVm) -> Result<Option<(u32, u32)>> {
        if !rustix::process::geteuid().is_root() {
            return Ok(None);
        }
        let account = self.config.account.account(vm.process.pid())?;
        Ok(Some((account.uid, account.gid)))
    }

    // ---- restore

    /// Reads a checkpoint's manifest and checks that this node restores it: its format, its CPU
    /// template.
    pub(crate) fn validate_snapshot(&self, dir: &Path) -> Result<SandboxManifest> {
        let Some(manifest) = SandboxManifest::read(dir)? else {
            return Err(DriverError::unsupported(
                "validate_snapshot",
                format!("{} holds no Cloud Hypervisor checkpoint", dir.display()),
            ));
        };
        if !self.format_key.reads(&manifest.format_key) {
            return Err(DriverError::unsupported(
                "validate_snapshot",
                "this node does not read the checkpoint's restore format",
            ));
        }
        self.templates().check(&manifest.shape.cpu_template)?;
        Ok(manifest)
    }

    pub(crate) fn restore(&self, request: RestoreRequest<'_>) -> Result<ChVm> {
        let start = &request.start;
        let mut laps = StepLaps::start(start.steps);
        let asked = start.description;
        check_start(self, start)?;
        let manifest = self.validate_snapshot(request.checkpoint)?;
        // A diff holds only the pages written since its rounds' last set: it restores only over
        // their chain, never as an image or a base of its own. Refused before any VMM is taken.
        if MemoryForm::from(manifest.memory_form) == MemoryForm::Diff
            && diff_as_base(request.checkpoint, &request.memory)
        {
            return Err(DriverError::unsupported(
                "restore",
                "a memory diff restores only over the chain of its rounds: its own file \
                 would answer zeros for every page it does not hold",
            ));
        }
        let saved = &manifest.spec;
        if let Some(axis) = manifest
            .shape
            .first_difference(&CompatibilityShape::of(asked))
        {
            return Err(DriverError::unsupported(
                "restore",
                format!("the checkpoint's {axis} is not the VM's"),
            ));
        }
        if manifest.agent().map(|agent| agent.major) != Some(asked.spec().tools.agent_wire.major) {
            return Err(DriverError::unsupported(
                "restore",
                "the checkpoint's agent wire is not this VM's",
            ));
        }
        let description = asked
            .with_size(saved.spec().size)
            .map_err(|error| DriverError::unsupported("restore", error.to_string()))?;
        // A guest with a live filesystem maps its memory shared, as a vhost-user device does: it
        // restores by a copy of an image, whatever was asked, and never over layers or a device.
        let shared = crate::capture::shared_memory(&description);
        if shared
            && matches!(
                &request.memory,
                MemorySource::Device { .. } | MemorySource::Layers { .. }
            )
            && !matches!(&request.memory, MemorySource::Layers { layers, .. } if layers.is_empty())
        {
            return Err(DriverError::unsupported(
                "restore",
                "a guest with a live filesystem restores its memory by a copy of an image, never \
                 over layers or a memory device",
            ));
        }
        let mode = match request.mode {
            _ if shared => MemoryRestoreMode::Copy,
            RestoreMode::Mmap => MemoryRestoreMode::CopyOnWrite,
            RestoreMode::Copy => MemoryRestoreMode::Copy,
            RestoreMode::OnDemand => MemoryRestoreMode::OnDemand,
        };
        let private = mode == MemoryRestoreMode::CopyOnWrite;
        // What the restore lends and stages, opened before a VMM is taken.
        let (staged, local_files, memory_state, runs, chained_device) = match &request.memory {
            MemorySource::LocalImage { path, .. } => {
                let runs = if private {
                    MemoryRuns::cached(&self.data_runs, path)?
                } else {
                    None
                };
                // A copy of the checkpoint's own memory file is staged with it, shared with the
                // VMMs' group as its state is: a link keeps its owner's mode, which a jailed VMM
                // cannot open.
                let own = mode == MemoryRestoreMode::Copy
                    && *path == request.checkpoint.join(staging::MEMORY_FILE);
                (
                    if own {
                        StagedMemory::Checkpoint
                    } else {
                        StagedMemory::Linked(path)
                    },
                    true,
                    MemoryState::Booted {
                        base: HostPath::from_path(path).ok(),
                        top: None,
                    },
                    runs,
                    false,
                )
            }
            MemorySource::Device { device } => {
                let Some(path) = device.path() else {
                    return Err(DriverError::unsupported(
                        "restore",
                        "a memory device with no node",
                    ));
                };
                (
                    StagedMemory::Linked(path),
                    false,
                    MemoryState::Layered {
                        base: HostPath::from_path(path).map_err(|error| {
                            DriverError::unsupported("restore", error.to_string())
                        })?,
                        top: None,
                        devices: Vec::new(),
                    },
                    None,
                    true,
                )
            }
            MemorySource::Layers { base, layers, .. } => {
                // The base is mapped as an image is, its holes as anonymous memory, whatever lies
                // over it: a VMM that is not told its runs seeks them, each seek under the lock
                // of the one inode that every guest of the template maps.
                let runs = if private {
                    MemoryRuns::cached(&self.data_runs, base)?
                } else {
                    None
                };
                // Local files only where no block device serves the base or a layer (a part
                // device over the empty base): a memory a device serves takes no advice.
                let local_files = local_files(base, layers);
                (
                    StagedMemory::Linked(base),
                    local_files,
                    MemoryState::Layered {
                        base: HostPath::from_path(base).map_err(|error| {
                            DriverError::unsupported("restore", error.to_string())
                        })?,
                        top: layers.first().and_then(|top| HostPath::from_path(top).ok()),
                        devices: Vec::new(),
                    },
                    runs,
                    false,
                )
            }
            MemorySource::Pager { .. } => {
                return Err(DriverError::unsupported(
                    "restore",
                    "no plan takes the pager",
                ));
            }
        };
        let (run_table, layers): (Option<File>, Vec<File>) = match &request.memory {
            MemorySource::Layers { layers, runs, .. } if !layers.is_empty() => {
                let open = |path: &Path| {
                    File::open(path)
                        .map_err(|error| DriverError::io("restore", Disposition::NotApplied, error))
                };
                let Some(runs_path) = runs else {
                    return Err(DriverError::unsupported(
                        "restore",
                        "memory layers and no run table",
                    ));
                };
                let bytes = fs::read(runs_path)
                    .map_err(|error| DriverError::io("restore", Disposition::NotApplied, error))?;
                let table = RunTable::decode(&bytes)
                    .map_err(|error| backend_error("restore", Disposition::NotApplied, error))?;
                if table.layers as usize != layers.len() {
                    return Err(DriverError::unsupported(
                        "restore",
                        format!(
                            "the run table names {} layers and {} are lent",
                            table.layers,
                            layers.len()
                        ),
                    ));
                }
                let layers = layers
                    .iter()
                    .map(|path| open(path))
                    .collect::<Result<Vec<File>>>()?;
                (Some(open(runs_path)?), layers)
            }
            _ => (None, Vec::new()),
        };
        let burst = self.advice.begin(local_files);
        laps.lap(StartStep::Prepare);
        let mut taken = self.take(&description, start.process)?;
        let result = (|| -> Result<PreparedRestore> {
            let owner = self.prepare(
                &taken,
                start,
                &description,
                memory_state.clone(),
                start.deadline,
            )?;
            laps.lap(StartStep::Claim);
            // A display device maps a file that exists, of its size.
            self.make_framebuffer(&taken, &description)?;
            // Staged in the VM's delta directory, in the checkpoint's shard, so every link stays
            // on one filesystem; the run directory only where the VM has none.
            let delta_dir = self
                .vm_delta_dir(taken.backend_id, &description)
                .unwrap_or_else(|| taken.run_dir.path().to_path_buf());
            let run_dir = taken.run_dir.path().to_path_buf();
            let layout = description.layout();
            let rewrite = ConfigRewrite {
                vsock_socket: staged_vsock_socket(&taken.run_dir),
                framebuffer: self.framebuffer(&taken, &description),
                pointer_socket: (description.spec().runtime.os == GuestOs::Macos)
                    .then(|| staged_pointer_socket(&taken.run_dir)),
                cpu_profile: self.cpu_profile(&description),
                disks: layout
                    .drives()
                    .iter()
                    .map(|slot| {
                        translate::disk_config(
                            slot,
                            &run_dir,
                            description.spec().limits,
                            translate::disk_queues_for(
                                self.config.disk_queues,
                                description.spec().boot.vcpus_max(),
                            ),
                            self.config.optimal_io_bytes(),
                            translate::no_guest_flush(
                                description.spec().runtime.os,
                                self.config.guest_flush,
                            ),
                        )
                    })
                    .collect(),
                // The layout names this node's file of each pmem image: its decoded copy or the
                // device that serves it, both inside this VMM's jail.
                pmem: translate::pmem_configs(&layout),
                nics: translate::nic_configs(&description)
                    .into_iter()
                    .map(|(nic, queues)| crate::restore::NicRewrite {
                        id: nic.id,
                        limiter: translate::limiter(description.spec().limits.egress()),
                        queues,
                    })
                    .collect(),
            };
            // The VMM, in its own account, reads the checkpoint's files the node holds.
            let root = rustix::process::geteuid().is_root();
            let group = root.then_some(self.config.account.group_gid);
            // A memory device is opened through a node of its own in the staged checkpoint,
            // where the jail lets the VMM ask its size; the VM's memory is read by this VMM's
            // own group alone.
            let staged = match staged {
                StagedMemory::Linked(device) if chained_device && root => {
                    let own = self.config.account.account(taken.spawned.process.pid())?;
                    StagedMemory::Device(device, own.gid)
                }
                other => other,
            };
            let source = staging::stage(request.checkpoint, &delta_dir, staged, &rewrite)?;
            if let Err(error) = staging::share_staged(&source, staged, group) {
                staging::unstage(&source);
                return Err(DriverError::io(
                    "the staged checkpoint",
                    Disposition::NotApplied,
                    error,
                ));
            }
            let outcome = (|| -> Result<bool> {
                let pagemap: Option<OwnedFd> = if private {
                    Some(
                        self.host
                            .open_pagemap(taken.spawned.process.pid())
                            .map_err(|error| {
                                DriverError::io("the VMM's pagemap", Disposition::NotApplied, error)
                            })?,
                    )
                } else {
                    None
                };
                let queues: Vec<BorrowedFd<'_>> = match &start.network {
                    agentrun_vmm_driver::NetworkAttachment::None => Vec::new(),
                    agentrun_vmm_driver::NetworkAttachment::JailTaps { queues, .. } => {
                        queues.iter().filter_map(|q| q.fd()).collect()
                    }
                };
                let mut next = 0;
                let nics = translate::nic_configs(&description)
                    .into_iter()
                    .map(|(nic, count)| {
                        let lent = queues.get(next..next + count).unwrap_or(&[]).to_vec();
                        next += count;
                        RestoredNic {
                            id: nic.id,
                            queues: lent,
                        }
                    })
                    .collect();
                let os = description.spec().runtime.os;
                let restore = staging::RestoreRequest {
                    source: source.clone(),
                    mode,
                    runs: runs.clone(),
                    nics,
                    clock_continues: matches!(os, GuestOs::Linux | GuestOs::Android),
                    chained: private || chained_device,
                    run_table: run_table.as_ref().map(File::as_fd),
                    layers: layers.iter().map(File::as_fd).collect(),
                    pagemap: pagemap.as_ref().map(OwnedFd::as_fd),
                };
                restore.check()?;
                let mut advised = false;
                if burst.random() && !chained_device {
                    let told = taken.api.put(
                        endpoint::MEMORY_READ_ADVICE,
                        &MemoryReadAdviceBody {
                            advice: ReadAdvice::Random,
                        },
                        &[],
                        Instant::now() + self.config.timeouts.control,
                    );
                    match told {
                        Ok(_) => advised = true,
                        Err(error) => {
                            tracing::warn!(%error, "a restore in a burst reads around its faults");
                        }
                    }
                }
                let deadline =
                    Instant::now() + self.config.timeouts.snapshot(description.memory_bytes());
                laps.lap(StartStep::Stage);
                let loaded = taken.api.put(
                    endpoint::RESTORE,
                    &restore.body(),
                    &restore.descriptors(),
                    deadline,
                );
                laps.lap(StartStep::Load);
                loaded.map_err(|error| error.into_driver("vm.restore", Disposition::NotApplied))?;
                Ok(advised)
            })();
            staging::unstage(&source);
            let advised = outcome?;
            Ok(PreparedRestore { owner, advised })
        })();
        let prepared = match result {
            Ok(prepared) => prepared,
            Err(error) => return Err(self.abandon(taken, "restore", error)),
        };
        METRICS.restore_read(prepared.advised);
        let desktop = description.spec().runtime.os == GuestOs::Macos;
        if let Err(error) = self.take_sockets(&mut taken, desktop) {
            return Err(self.abandon(taken, "restore", error));
        }
        let mut owner = prepared.owner;
        if private {
            owner.written_pages = Some(WrittenPages::Pagemap);
        }
        let vm = Inner::handle(taken, owner, VmPhase::Restored, prepared.advised);
        vm.record.lock().unanswered = Some(burst);
        // The filesystems are added after the load; the staged configuration names none.
        let filesystems = description.spec().filesystems.clone();
        if let Err(error) = self.write_manifest(&vm, |manifest| manifest.attached_fs.clear()) {
            return Err(self.abandon(Inner::taken(vm), "restore", error));
        }
        for fs in &filesystems {
            let body = FsConfig {
                id: translate::fs_id(&fs.tag),
                tag: fs.tag.clone(),
                socket: fs.socket.as_path().to_path_buf(),
                num_queues: fs.num_queues,
                queue_size: fs.queue_size,
            };
            // The jailed VMM connects to the socket under its own account.
            let lent = match self.lend_sockets(vm.process.pid(), [fs.socket.as_path()], "restore") {
                Ok(lent) => lent,
                Err(error) => return Err(self.abandon(Inner::taken(vm), "restore", error)),
            };
            let added = vm.api.put(
                endpoint::ADD_FS,
                &body,
                &[],
                Instant::now() + self.config.timeouts.control,
            );
            drop(lent);
            if let Err(error) = added {
                let error = error.into_driver("vm.add-fs", Disposition::NotApplied);
                return Err(self.abandon(Inner::taken(vm), "restore", error));
            }
            let attached = fs.clone();
            if let Err(error) =
                self.write_manifest(&vm, |manifest| manifest.attached_fs.push(attached))
            {
                return Err(self.abandon(Inner::taken(vm), "restore", error));
            }
        }
        laps.lap(StartStep::Settle);
        Ok(vm)
    }

    // ---- captures

    pub(crate) fn chain_drives(
        &self,
        vm: &ChVm,
        description: &VmDescription,
        operation: &'static str,
    ) -> Result<Vec<(DriveSlot, Drive)>> {
        translate::writable_drives(description)
            .into_iter()
            .map(|slot| {
                chain_drive(vm.run_dir.path(), &slot)
                    .map(|drive| (slot, drive))
                    .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))
            })
            .collect()
    }

    /// Settles, on each writable chain of the VM, a move to a new writer that a stop of the node
    /// or a lost answer left open: before every cut and capture, and when the VM is adopted. A
    /// drive with one writer costs a listing of its directory and no request. A move that
    /// nobody can tell of refuses the operation and keeps every file.
    pub(crate) fn settle_drives(&self, vm: &ChVm, operation: &'static str) -> Result<()> {
        let description = vm.description();
        for (slot, drive) in self.chain_drives(vm, &description, operation)? {
            let updater = std::cell::RefCell::new(LocalCowUpdater::new(
                &vm.api,
                slot.drive_id(),
                Instant::now() + self.config.timeouts.control,
                None,
                vm.process.pid(),
            ));
            match settle(&drive, &|file| updater.borrow_mut().serves(file)) {
                Ok(Settled::Nothing | Settled::NoProcess) => {}
                Ok(settled) => {
                    tracing::info!(
                        drive = slot.index,
                        ?settled,
                        "an open move of a drive to a new writer is settled"
                    );
                }
                Err(error) => {
                    tracing::error!(drive = slot.index, %error, "an open move of a drive to a new writer is not settled; its files are kept");
                    return Err(chain_failed(operation, Disposition::NotApplied)(error));
                }
            }
        }
        Ok(())
    }

    /// A capture: the pause, the snapshot (into upstream's memory file, an image over a zero
    /// baseline, the guest's memory writer, or the diff of the rest of a handoff's rounds:
    /// [`crate::capture`]), each writable drive sealed (or cut where the guest runs on), the
    /// dirty log started where the VM ran on pagemap or now holds a zero baseline, the manifest,
    /// and the resume where the guest runs on. A failure after the pause resumes the guest:
    /// `still_running`, or `indeterminate` where the resume fails. A failed capture after rounds
    /// gives the rounds back: no capture stands on them.
    ///
    /// The VMM makes the snapshot's files in `capture/` of the VM's delta directory, lent to its
    /// account for the `vm.snapshot` alone; the node takes the directory back before it moves
    /// each file into the checkpoint, and keeps a file only where it is regular, has one link and
    /// is the VMM's ([`capture_dir::take`]). A VM with no delta directory, a checkpoint on
    /// another filesystem than it, or a checkpoint directory no hold name derives from, is
    /// refused before the pause.
    pub(crate) fn capture(
        &self,
        vm: &ChVm,
        request: &CaptureRequest<'_>,
        form: CaptureForm,
    ) -> Result<Capture> {
        let operation = form.operation();
        match vm.phase() {
            VmPhase::Running | VmPhase::Suspended => {}
            phase => {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    format!("the VM is {phase:?}"),
                ));
            }
        }
        let description = vm.description();
        // A held capture while rounds are held is the rest of them; the rounds it stands on are
        // those taken before it, not the set it takes itself.
        let (plan, rounds) = {
            let record = vm.record.lock();
            let held = record.rounds.held().len();
            let after_rounds = form == CaptureForm::Held && held > 0;
            let plan = capture::plan(
                request.memory,
                capture::booted_cold(&record.manifest),
                capture::shared_memory(&description),
                record.manifest.written_pages,
                after_rounds,
            );
            (plan, u32::try_from(held).unwrap_or(u32::MAX))
        };
        let plan = plan.map_err(|reason| DriverError::unsupported(operation, reason))?;
        let rounds = if plan == MemoryPlan::RestOfRounds {
            rounds
        } else {
            0
        };
        let captured = self.capture_planned(vm, request, form, description, plan, rounds);
        if plan == MemoryPlan::RestOfRounds
            && let Err(error) = &captured
            && error.disposition() != Disposition::Gone
            && let Err(given) = self.give_back_rounds(vm)
        {
            tracing::warn!(
                ?error,
                ?given,
                "a failed capture after rounds did not give them back; the next capture does"
            );
        }
        captured
    }

    /// The capture of [`Inner::capture`] once its memory is planned (`plan`), over the `rounds`
    /// a diff stands on.
    fn capture_planned(
        &self,
        vm: &ChVm,
        request: &CaptureRequest<'_>,
        form: CaptureForm,
        description: VmDescription,
        plan: MemoryPlan,
        rounds: u32,
    ) -> Result<Capture> {
        let operation = form.operation();
        let hold = hold_name(request.dir, operation)?;
        // The VMM makes the capture's files in its delta directory's `capture/`, on the
        // checkpoint's filesystem, so each moves into the checkpoint by a rename; both are
        // checked before the guest stops.
        let Some(delta_dir) = self.vm_delta_dir(vm.backend_id, &description) else {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "the VM has no delta directory for its VMM to make a capture's files in",
            ));
        };
        let staging = delta_dir.join(CAPTURE_DIR);
        let same = capture_dir::make(&staging)
            .and_then(|()| capture_dir::same_filesystem(&staging, request.dir))
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        if !same {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!(
                    "the checkpoint directory {} is not on the filesystem of the VM's delta \
                     directory {}",
                    request.dir.display(),
                    delta_dir.display()
                ),
            ));
        }
        let drives = self.chain_drives(vm, &description, operation)?;
        self.settle_drives(vm, operation)?;
        // A guest that runs on after its capture gets one file more on each chain.
        if form != CaptureForm::Ends {
            for (_, drive) in &drives {
                if form == CaptureForm::Resumes {
                    ensure_parent_index(drive)
                        .map_err(chain_failed(operation, Disposition::NotApplied))?;
                    // After the index: one that was built just now is a new file as well.
                    self.share_chain(vm, drive);
                }
                drive
                    .chain()
                    .and_then(|chain| chain.check_room_for_cut())
                    .map_err(chain_failed(operation, Disposition::NotApplied))?;
            }
        }
        if form != CaptureForm::Held && !vm.record.lock().rounds.held().is_empty() {
            self.give_back_rounds(vm)?;
        }
        // What the VMM is lent, opened before the guest stops: the layer, and the VMM's
        // pagemap where the capture installs a zero baseline.
        let target = capture::open_target(
            plan,
            request.dir,
            delta_dir_of(&description).as_deref(),
            capture::saved_memory_bytes(&description),
        )
        .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        // The staging directory is lent to the VMM's account for this request alone: it makes
        // the capture's files there (each with `create_new`), and nowhere else.
        let owner = match self.vmm_owner(vm) {
            Ok(owner) => owner,
            Err(error) => {
                if let Some(target) = target.as_ref().filter(|target| target.own) {
                    let _ = fs::remove_file(&target.path);
                }
                return Err(error);
            }
        };
        let made_by = owner.map_or_else(|| rustix::process::geteuid().as_raw(), |(uid, _)| uid);
        if let Err(error) = capture_dir::lend(&staging, owner) {
            if let Some(target) = target.as_ref().filter(|target| target.own) {
                let _ = fs::remove_file(&target.path);
            }
            let _ = capture_dir::take_back(&staging, owner);
            return Err(DriverError::io(
                "the capture's staging directory",
                Disposition::NotApplied,
                error,
            ));
        }
        let discard = |target: &Option<capture::MemoryTarget>| {
            if let Some(target) = target.as_ref().filter(|target| target.own) {
                let _ = fs::remove_file(&target.path);
            }
            let _ = capture_dir::take_back(&staging, owner);
            let _ = capture_dir::clear(&staging);
        };
        let pagemap = if target.is_some() && plan.zero_base() {
            match self.host.open_pagemap(vm.process.pid()) {
                Ok(pagemap) => Some(pagemap),
                Err(error) => {
                    discard(&target);
                    return Err(DriverError::io(
                        "the VMM's pagemap",
                        Disposition::NotApplied,
                        error,
                    ));
                }
            }
        } else {
            None
        };
        let was_suspended = vm.phase() == VmPhase::Suspended;
        if !was_suspended && let Err(error) = self.pause(vm, operation) {
            discard(&target);
            return Err(error);
        }
        // The snapshot was asked: a diff may hold pages the VMM took out of its dirty log.
        let mut asked = false;
        let stop = (|| -> Result<(Vec<CapturedDisk>, Vec<CapturedFile>)> {
            let deadline =
                Instant::now() + self.config.timeouts.snapshot(description.memory_bytes());
            // The rest of the rounds: the last set, taken with the guest stopped, into the
            // diff through the page cache, as every round's copy; the VMM's snapshot then adds
            // only what its log took after that set.
            if plan == MemoryPlan::RestOfRounds {
                let Some(diff) = target.as_ref() else {
                    return Err(DriverError::failed(
                        operation,
                        Disposition::StillRunning,
                        "the rest of the rounds has no diff to write",
                    ));
                };
                self.take_last_set(
                    vm,
                    &diff.file,
                    capture::saved_memory_bytes(&description),
                    deadline,
                    operation,
                )?;
            }
            let body = capture::snapshot_body(&staging, plan, target.as_ref());
            let mut lent: Vec<BorrowedFd<'_>> =
                target.iter().map(|target| target.file.as_fd()).collect();
            lent.extend(pagemap.as_ref().map(OwnedFd::as_fd));
            asked = true;
            let snapshot = vm.api.put(endpoint::SNAPSHOT, &body, &lent, deadline);
            // Taken back before anything moves: what the node checks of a file is what it moves.
            capture_dir::take_back(&staging, owner)
                .map_err(|error| DriverError::io(operation, Disposition::StillRunning, error))?;
            snapshot
                .map_err(|error| error.into_driver("vm.snapshot", Disposition::StillRunning))?;
            capture_dir::take(
                &staging,
                request.dir,
                &capture::made_files(target.is_some()),
                made_by,
                owner.is_some(),
            )
            .map_err(|error| DriverError::io(operation, Disposition::StillRunning, error))?;
            let mut disks = Vec::with_capacity(drives.len());
            for (slot, drive) in &drives {
                let mut updater = LocalCowUpdater::new(
                    &vm.api,
                    slot.drive_id(),
                    Instant::now() + DRIVE_UPDATE_BOUND + self.config.timeouts.control,
                    owner,
                    vm.process.pid(),
                );
                match form {
                    CaptureForm::Resumes => {
                        Cut::run(
                            drive,
                            &sealed_name(&hold, drive.index(), None),
                            true,
                            &mut updater,
                        )
                        .map_err(chain_failed(operation, Disposition::StillRunning))?;
                        self.note_taken(vm, drive);
                    }
                    CaptureForm::Ends | CaptureForm::Held => {
                        seal_paused(vm, slot, drive, &mut updater, form == CaptureForm::Ends)
                            .map_err(chain_failed(operation, Disposition::StillRunning))?;
                    }
                }
                disks.push(CapturedDisk {
                    drive: slot.index,
                    fate: form.disks(),
                });
            }
            if form == CaptureForm::Resumes {
                self.start_dirty_log(vm, plan.zero_base());
            }
            let memory = Memory {
                form: plan.form(),
                node_local: target
                    .as_ref()
                    .filter(|target| !target.own)
                    .map(|target| target.path.to_string_lossy().into_owned()),
                rounds,
            };
            self.write_sandbox_manifest(vm, &description, request, form, &drives, &memory)?;
            let files = list_files(request.dir)
                .map_err(|error| DriverError::io(operation, Disposition::StillRunning, error))?;
            Ok((disks, files))
        })();
        drop(pagemap);
        let (disks, files) = match stop {
            Ok(taken) => taken,
            Err(error) => {
                // The pages the snapshot may have taken out of the dirty log go back with the
                // rounds before the diff that holds them goes. A layer keeps its own: the next
                // capture writes into the same writer.
                if plan == MemoryPlan::RestOfRounds
                    && asked
                    && let Some(diff) = target.as_ref()
                {
                    // A snapshot whose answer was lost has ended once the VMM answers again.
                    let _ = vm
                        .api
                        .get::<VmmPing>(endpoint::PING, Instant::now() + SERVES_BOUND);
                    if let Err(held) = self.hold_diff(vm, &diff.path, 0, operation) {
                        // A guest that ran on without them would have its next capture miss them.
                        tracing::error!(
                            backend_id = %vm.backend_id,
                            error = %held,
                            "a failed capture's pages could not be kept for their give back; the guest stays paused"
                        );
                        return Err(retag(error, self.stays_paused(vm)));
                    }
                }
                discard(&target);
                // An engine takes no write after a seal: each drive that this capture sealed is
                // on a new writer before the guest runs again, or the guest stays paused.
                if let Err(moved) = self.move_drives_on(vm, request.dir, operation) {
                    tracing::error!(
                        backend_id = %vm.backend_id,
                        error = %moved,
                        "a failed capture's drives could not be moved off their seals; the guest stays paused"
                    );
                    return Err(retag(error, self.stays_paused(vm)));
                }
                if was_suspended {
                    return Err(error);
                }
                return match self.resume(vm, operation) {
                    Ok(()) => Err(retag(error, Disposition::StillRunning)),
                    Err(resume) => {
                        tracing::warn!(%resume, "a failed capture's resume failed");
                        Err(retag(error, Disposition::Indeterminate))
                    }
                };
            }
        };
        match form {
            CaptureForm::Resumes if !was_suspended => {
                if let Err(error) = self.resume(vm, operation) {
                    return Err(retag(error, Disposition::Indeterminate));
                }
            }
            CaptureForm::Resumes => {}
            CaptureForm::Ends | CaptureForm::Held => vm.set_phase(VmPhase::Held),
        }
        Ok(Capture {
            form,
            dir: request.dir.to_path_buf(),
            files,
            memory: plan.form(),
            memory_bytes: description.memory_bytes(),
            disks,
            description,
            given_back: Vec::new(),
            drops_scratch: false,
        })
    }

    /// Moves a VM that ran on pagemap, or that a capture just gave a zero baseline
    /// (`zero_base`), to the dirty log, while it is paused: the record goes to the owner
    /// manifest first, so a switch whose answer is lost loses no page; a refusal puts the
    /// record back and the next capture tries again.
    fn start_dirty_log(&self, vm: &ChVm, zero_base: bool) {
        let before = vm.record.lock().manifest.written_pages;
        let applies = match before {
            Some(WrittenPages::Pagemap) => true,
            None => zero_base,
            Some(WrittenPages::DirtyLog) => false,
        };
        if !applies {
            return;
        }
        if let Err(error) =
            self.write_manifest(vm, |m| m.written_pages = Some(WrittenPages::DirtyLog))
        {
            tracing::warn!(%error, "the dirty log's record cannot be written");
            return;
        }
        let body = WrittenPagesBody {
            source: WrittenPagesSource::DirtyLog,
        };
        let answer = vm.api.put(
            endpoint::WRITTEN_PAGES,
            &body,
            &[],
            Instant::now() + self.config.timeouts.control,
        );
        if let Err(error) = answer
            && error.changed_nothing()
        {
            tracing::warn!(%error, "the dirty log did not start; the next capture tries again");
            let _ = self.write_manifest(vm, |m| m.written_pages = before);
        }
    }

    fn write_sandbox_manifest(
        &self,
        vm: &ChVm,
        description: &VmDescription,
        request: &CaptureRequest<'_>,
        form: CaptureForm,
        drives: &[(DriveSlot, Drive)],
        memory: &Memory,
    ) -> Result<()> {
        // Derived before the capture stopped anything, so it answers here.
        let hold = hold_name(request.dir, form.operation())?;
        let owner = vm.manifest();
        let spec = description.spec();
        let mut writable_disks = Vec::new();
        let mut rootfs_backing = RootfsBacking::Image;
        let mut scratch = Vec::new();
        for (slot, drive) in drives {
            let name = if form == CaptureForm::Resumes {
                sealed_name(&hold, drive.index(), None)
            } else {
                drive.writer_name().unwrap_or_default()
            };
            match slot.role {
                DriveRole::TemplateDisk => {
                    rootfs_backing = match &spec.root {
                        agentrun_vmm_ir::Root::Block {
                            backing:
                                agentrun_vmm_ir::RootBacking::DeviceUnderWriter { size_bytes, .. },
                            ..
                        } => RootfsBacking::Device {
                            digest: None,
                            size_bytes: *size_bytes,
                            node_local: Some(name),
                        },
                        _ => RootfsBacking::Block {
                            path: name,
                            size_bytes: slot.size_bytes,
                            node_local: None,
                        },
                    };
                }
                DriveRole::DataDisk { position } => {
                    if spec
                        .data_disks
                        .get(position)
                        .is_some_and(|disk| disk.scratch)
                    {
                        scratch.push(ScratchDisk {
                            index: slot.index,
                            fate: "kept".to_string(),
                        });
                    }
                    writable_disks.push(WritableDisk {
                        index: slot.index,
                        path: name,
                        size: slot.size_bytes,
                        node_local: None,
                    });
                }
                _ => {}
            }
        }
        let manifest = SandboxManifest {
            schema_version: SCHEMA_VERSION,
            backend: BACKEND.to_string(),
            cloud_hypervisor_major: self.config.binary_version.line,
            cloud_hypervisor_build: self.config.binary_version.build.clone(),
            format_key: self.format_key.clone(),
            template: owner.template.clone(),
            agent_version: spec.tools.agent_wire.to_string(),
            snapshot_dir: hold,
            shape: CompatibilityShape::of(description),
            rootfs_backing,
            writable_disks,
            scratch,
            rounds: memory.rounds,
            memory_form: MemoryFormText::from(memory.form),
            node_local: memory.node_local.clone(),
            remote_base: false,
            network_adapter_profile_version: owner.network_adapter_profile_version,
            spec: description.clone(),
        };
        manifest.write(request.dir).map_err(|error| {
            DriverError::io(
                "the checkpoint's manifest",
                Disposition::StillRunning,
                error,
            )
        })
    }

    /// Stops the guest and has the VMM seal each writable disk where it is, for a capture of the
    /// disks alone into `dir`: a capture that ends, without its memory. A failure takes the seals
    /// back and runs the guest again.
    pub(crate) fn checkpoint_disks(&self, vm: &ChVm, dir: &Path) -> Result<()> {
        let operation = "checkpoint_disks";
        hold_name(dir, operation)?;
        let was_suspended = match vm.phase() {
            VmPhase::Running => false,
            VmPhase::Suspended => true,
            other => {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    format!("the VM is {other:?}"),
                ));
            }
        };
        let drives = self.chain_drives(vm, &vm.description(), operation)?;
        self.settle_drives(vm, operation)?;
        let owner = self.vmm_owner(vm)?;
        if !was_suspended {
            self.pause(vm, operation)?;
        }
        for (slot, drive) in &drives {
            let mut updater = LocalCowUpdater::new(
                &vm.api,
                slot.drive_id(),
                Instant::now() + DRIVE_UPDATE_BOUND + self.config.timeouts.control,
                owner,
                vm.process.pid(),
            );
            let Err(error) = seal_paused(vm, slot, drive, &mut updater, true) else {
                continue;
            };
            let error = chain_failed(operation, Disposition::StillRunning)(error);
            if let Err(moved) = self.move_drives_on(vm, dir, operation) {
                tracing::error!(
                    backend_id = %vm.backend_id,
                    error = %moved,
                    "a failed stop's drives could not be moved off their seals; the guest stays paused"
                );
                return Err(retag(error, self.stays_paused(vm)));
            }
            if was_suspended {
                return Err(error);
            }
            return match self.resume(vm, operation) {
                Ok(()) => Err(error),
                Err(resume) => {
                    tracing::warn!(%resume, "a failed stop's resume failed");
                    Err(retag(error, self.stays_paused(vm)))
                }
            };
        }
        vm.set_phase(VmPhase::Held);
        Ok(())
    }

    /// What a failed capture answers whose guest does not run again: the VM is gone, or paused
    /// for whoever ends it.
    fn stays_paused(&self, vm: &ChVm) -> Disposition {
        if self.exited(vm) {
            Disposition::Gone
        } else {
            Disposition::Indeterminate
        }
    }

    /// Runs a held VM again, with the guest stopped until all of this is done: takes its capture
    /// back ([`Inner::take_back`]), unpauses, and removes the checkpoint. A VM that cannot take
    /// its pages back answers `not_applied` and does not run: its checkpoint, which holds them
    /// all, restores it.
    pub(crate) fn resume_held(&self, vm: &ChVm, capture: &Capture) -> Result<()> {
        let operation = "resume_held";
        if vm.phase() != VmPhase::Held {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", vm.phase()),
            ));
        }
        let memory = match capture.memory {
            MemoryForm::Diff => Some((capture.dir.join(crate::restore::MEMORY_FILE), 0)),
            MemoryForm::Layered => self.layer_of(vm, operation)?,
            // A whole image takes nothing out of the dirty log that the next capture would need.
            MemoryForm::Image => None,
        };
        self.take_back(vm, &capture.dir, memory, operation)?;
        self.resume(vm, operation)?;
        vm.set_phase(VmPhase::Running);
        remove_capture(&capture.dir);
        Ok(())
    }

    /// Runs an adopted VM again that an ended control process left in the middle of a capture into
    /// `dir`: as [`Inner::resume_held`], with what the capture did read from what it left. A VM
    /// that runs already has its pages given back as well.
    pub(crate) fn resume_stopped(&self, vm: &ChVm, dir: &Path) -> Result<()> {
        let operation = "resume_stopped";
        if !matches!(vm.phase(), VmPhase::Running | VmPhase::Suspended) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", vm.phase()),
            ));
        }
        self.settle_drives(vm, operation)?;
        let own = dir.join(crate::restore::MEMORY_FILE);
        let memory = if own.exists() {
            Some((own, 0))
        } else {
            self.layer_of(vm, operation)?
        };
        if let Some(delta_dir) = self.vm_delta_dir(vm.backend_id, &vm.description()) {
            let staging = delta_dir.join(CAPTURE_DIR);
            let owner = self.vmm_owner(vm)?;
            if staging.is_dir()
                && let Err(error) = capture_dir::take_back(&staging, owner)
                    .and_then(|()| capture_dir::clear(&staging))
            {
                tracing::warn!(backend_id = %vm.backend_id, %error, "what a capture that was cut short had lent was not taken back");
            }
        }
        self.take_back(vm, dir, memory, operation)?;
        if vm.phase() != VmPhase::Running {
            self.resume(vm, operation)?;
            vm.set_phase(VmPhase::Running);
        }
        remove_capture(dir);
        Ok(())
    }

    /// The writer of the VM's next memory layer and where the memory starts in it: what a layered
    /// capture wrote. None for a guest that has none.
    fn layer_of(&self, vm: &ChVm, operation: &'static str) -> Result<Option<(PathBuf, u64)>> {
        let Some(writer) = delta_dir_of(&vm.description())
            .map(|dir| dir.join(capture::MEMORY_WRITER))
            .filter(|writer| writer.exists())
        else {
            return Ok(None);
        };
        let header = agentrun_chains::chain::header_of(&writer)
            .map_err(chain_failed(operation, Disposition::NotApplied))?;
        Ok(Some((
            writer,
            agentrun_cow::delta::payload_offset(header.size),
        )))
    }

    /// Takes the capture into `dir` back: holds the data runs of the memory it wrote (`memory`,
    /// and where the memory starts in that file) as one more set of the journal, gives every held
    /// set back to the VMM's dirty log, and moves each drive that the capture sealed to a new
    /// writer. A failure leaves the guest as it stands.
    ///
    /// Only a VM on the dirty log needs its pages back: any other finds its written pages in its
    /// page tables at each capture.
    fn take_back(
        &self,
        vm: &ChVm,
        dir: &Path,
        memory: Option<(PathBuf, u64)>,
        operation: &'static str,
    ) -> Result<()> {
        let logged = vm.record.lock().manifest.written_pages == Some(WrittenPages::DirtyLog);
        if let Some((path, offset)) = memory.filter(|_| logged) {
            self.hold_diff(vm, &path, offset, operation)?;
        }
        if !vm.record.lock().rounds.held().is_empty() {
            self.give_back_rounds(vm)
                .map_err(|error| retag(error, Disposition::NotApplied))?;
        }
        self.move_drives_on(vm, dir, operation)
    }

    /// Moves each drive of the VM that the capture into `dir` sealed to a new writer over the
    /// sealed one: the VMM unseals no writer. A drive that it did not reach stays.
    fn move_drives_on(&self, vm: &ChVm, dir: &Path, operation: &'static str) -> Result<()> {
        let hold = hold_name(dir, operation)?;
        let owner = self.vmm_owner(vm)?;
        for (slot, drive) in self.chain_drives(vm, &vm.description(), operation)? {
            let mut updater = LocalCowUpdater::new(
                &vm.api,
                slot.drive_id(),
                Instant::now() + DRIVE_UPDATE_BOUND + self.config.timeouts.control,
                owner,
                vm.process.pid(),
            );
            Cut::move_on(&drive, &hold, &mut updater)
                .map_err(chain_failed(operation, Disposition::NotApplied))?;
        }
        Ok(())
    }

    /// Cuts the root's delta while the guest runs: the drive is paused alone for the update, the
    /// vCPUs never stop.
    pub(crate) fn cut_root(&self, vm: &ChVm) -> Result<RootCut> {
        let description = vm.description();
        let Some(slot) = description
            .layout()
            .drive(DriveRole::TemplateDisk)
            .filter(|slot| translate::local_cow(slot))
            .cloned()
        else {
            return Err(DriverError::unsupported(
                "cut_root",
                "the root is not a local chain",
            ));
        };
        self.settle_drives(vm, "cut_root")?;
        let drive = chain_drive(vm.run_dir.path(), &slot)
            .map_err(|error| DriverError::io("cut_root", Disposition::NotApplied, error))?;
        ensure_parent_index(&drive).map_err(chain_failed("cut_root", Disposition::NotApplied))?;
        self.share_chain(vm, &drive);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let sealed = sealed_name(&format!("cut-{stamp}"), drive.index(), None);
        let mut updater = LocalCowUpdater::new(
            &vm.api,
            slot.drive_id(),
            Instant::now() + DRIVE_UPDATE_BOUND + self.config.timeouts.control,
            self.vmm_owner(vm)?,
            vm.process.pid(),
        );
        let cut = Cut::run(&drive, &sealed, true, &mut updater)
            .map_err(chain_failed("cut_root", Disposition::Indeterminate))?;
        self.note_taken(vm, &drive);
        let path = |name: &str| {
            HostPath::from_path(&drive.vm().file(name))
                .map_err(|error| DriverError::unsupported("cut_root", error.to_string()))
        };
        Ok(RootCut {
            drive: drive.index(),
            sealed: path(&cut.sealed)?,
            writer: path(&cut.child)?,
        })
    }

    pub(crate) fn index_disks(&self, vm: &ChVm) -> Result<()> {
        let description = vm.description();
        for (_, drive) in self.chain_drives(vm, &description, "index_disks")? {
            ensure_parent_index(&drive)
                .map_err(chain_failed("index_disks", Disposition::NotApplied))?;
        }
        Ok(())
    }

    // ---- rounds

    /// Takes one round: the VMM writes the set into the journal and answers its saved ranges;
    /// the node copies each run from the VMM's memory into the round directory's memory file at
    /// its offset.
    pub(crate) fn take_round(&self, vm: &ChVm, request: &RoundRequest<'_>) -> Result<Round> {
        let deadline = Instant::now()
            + self
                .config
                .timeouts
                .snapshot(vm.description().memory_bytes())
                .min(
                    request
                        .deadline
                        .saturating_duration_since(Instant::now())
                        .max(self.config.timeouts.control),
                );
        let set = self.take_set(vm, deadline, "take_round")?;
        // The node encodes the round from its file, the image's length (the saved ranges end
        // to end), each copied page at its offset.
        let memory = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(request.dir.join(ROUND_MEMORY_FILE))
            .and_then(|memory| memory.set_len(set.image_bytes()).map(|()| memory))
            .map_err(|error| DriverError::io("take_round", Disposition::Indeterminate, error))?;
        let owned = self.copy_set(vm, &set, &memory, "take_round")?;
        // What the copy wrote, so the encode needs no filesystem that shows holes.
        owned
            .write(request.dir)
            .map_err(|error| DriverError::io("take_round", Disposition::Indeterminate, error))?;
        Ok(Round {
            number: set.number,
            pages: rounds::pages(&set.runs),
        })
    }

    /// Takes one set: the VMM moves to the dirty log at its first round (the record commits
    /// first; a cold guest whose log does not run yet lends its pagemap for its zero baseline),
    /// writes the runs written since the last set into a new set of the journal, which the VM's
    /// rounds hold from then on, and answers its saved ranges.
    fn take_set(&self, vm: &ChVm, deadline: Instant, operation: &'static str) -> Result<TakenSet> {
        let (number, first, booted_cold, written, name) = {
            let mut record = vm.record.lock();
            let booted_cold = capture::booted_cold(&record.manifest);
            (
                record.rounds.taken() + 1,
                record.rounds.first(),
                booted_cold,
                record.manifest.written_pages,
                record.rounds.next_set_name(),
            )
        };
        // A cold guest whose log runs already holds its zero baseline and lends no pagemap.
        let cold = first && booted_cold && written != Some(WrittenPages::DirtyLog);
        if cold || written == Some(WrittenPages::Pagemap) {
            self.write_manifest(vm, |m| m.written_pages = Some(WrittenPages::DirtyLog))
                .map_err(|error| retag(error, Disposition::NotApplied))?;
        }
        let set_path = rounds::journal(vm.run_dir.path())
            .map(|journal| journal.join(&name))
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        let set = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&set_path)
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        let pagemap = if cold {
            Some(self.host.open_pagemap(vm.process.pid()).map_err(|error| {
                let _ = fs::remove_file(&set_path);
                DriverError::io("the VMM's pagemap", Disposition::NotApplied, error)
            })?)
        } else {
            None
        };
        let mut fds = vec![set.as_fd()];
        fds.extend(pagemap.as_ref().map(OwnedFd::as_fd));
        let body = MemoryRoundBody {
            verb: RoundVerb::Take,
            memory_zero_base: cold,
        };
        let ranges: Vec<SavedRange> =
            match vm
                .api
                .put_for(endpoint::MEMORY_ROUND, &body, &fds, deadline)
            {
                Ok(ranges) => ranges,
                Err(error) => {
                    if error.changed_nothing() && written != Some(WrittenPages::DirtyLog) {
                        let _ = self.write_manifest(vm, |m| m.written_pages = written);
                    }
                    let written = set.metadata().map(|m| m.len() > 0).unwrap_or(true);
                    if written && error.maybe_delivered() {
                        vm.record.lock().rounds.took(set_path);
                    } else {
                        let _ = fs::remove_file(&set_path);
                    }
                    return Err(self.failed_call(vm, operation, error));
                }
            };
        vm.record.lock().rounds.took(set_path.clone());
        let bytes = fs::read(&set_path)
            .map_err(|error| DriverError::io(operation, Disposition::Indeterminate, error))?;
        let runs = rounds::decode_set(&bytes)?;
        Ok(TakenSet {
            number,
            ranges,
            runs,
        })
    }

    /// Copies a set's runs from the VMM's memory into `into` at their offsets; answers the runs
    /// it wrote.
    fn copy_set(
        &self,
        vm: &ChVm,
        set: &TakenSet,
        into: &File,
        operation: &'static str,
    ) -> Result<agentrun_chains::round_owned::OwnedRuns> {
        let pieces = rounds::plan_copy(&set.ranges, &set.runs)?;
        let mut buf = vec![0u8; ROUND_COPY_CHUNK];
        let mut owned = agentrun_chains::round_owned::OwnedRuns::new();
        for piece in pieces {
            owned.push(piece.offset..piece.offset + piece.length);
            let mut done = 0u64;
            while done < piece.length {
                let len = usize::try_from((piece.length - done).min(ROUND_COPY_CHUNK as u64))
                    .unwrap_or(ROUND_COPY_CHUNK);
                let chunk = &mut buf[..len];
                self.host
                    .read_process_memory(vm.process.pid(), piece.host + done, chunk)
                    .and_then(|()| into.write_all_at(chunk, piece.offset + done))
                    .map_err(|error| {
                        DriverError::io(operation, Disposition::Indeterminate, error)
                    })?;
                done += len as u64;
            }
        }
        Ok(owned)
    }

    /// The last set of a handoff's rounds, taken with the guest stopped into the diff `into` of
    /// `bytes` (the saved ranges end to end), through the page cache, as every round's copy.
    fn take_last_set(
        &self,
        vm: &ChVm,
        into: &File,
        bytes: u64,
        deadline: Instant,
        operation: &'static str,
    ) -> Result<()> {
        let set = self.take_set(vm, deadline, operation)?;
        if set.image_bytes() != bytes {
            return Err(DriverError::failed(
                operation,
                Disposition::StillRunning,
                format!(
                    "the rounds' saved ranges hold {} bytes and the capture's memory {bytes}",
                    set.image_bytes()
                ),
            ));
        }
        self.copy_set(vm, &set, into, operation).map(drop)
    }

    /// Holds the data runs of the memory a capture wrote into `path`, from `offset` on, as one
    /// more set of the journal, given back with the rounds: the pages the capture took out of the
    /// dirty log, the last set's and the VMM's own.
    fn hold_diff(
        &self,
        vm: &ChVm,
        path: &Path,
        offset: u64,
        operation: &'static str,
    ) -> Result<()> {
        let file = File::open(path)
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        let image = capture::saved_memory_bytes(&vm.description());
        let runs = rounds::runs_of_file(&file, offset..offset.saturating_add(image), operation)?;
        let name = vm.record.lock().rounds.next_set_name();
        let set_path = rounds::journal(vm.run_dir.path())
            .map(|journal| journal.join(name))
            .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&set_path)
            .and_then(|mut set| set.write_all(&rounds::encode_set(&runs)))
            .map_err(|error| {
                let _ = fs::remove_file(&set_path);
                DriverError::io(operation, Disposition::NotApplied, error)
            })?;
        vm.record.lock().rounds.hold(set_path);
        Ok(())
    }

    /// Gives every held set back, oldest first; a failure keeps the sets not given back.
    pub(crate) fn give_back_rounds(&self, vm: &ChVm) -> Result<()> {
        let held: Vec<PathBuf> = vm.record.lock().rounds.held().to_vec();
        for (done, path) in held.iter().enumerate() {
            let set = File::open(path).map_err(|error| {
                vm.record.lock().rounds.given_back_first(done);
                DriverError::io("give_back_rounds", Disposition::Indeterminate, error)
            })?;
            let body = MemoryRoundBody {
                verb: RoundVerb::GiveBack,
                memory_zero_base: false,
            };
            if let Err(error) = vm.api.put(
                endpoint::MEMORY_ROUND,
                &body,
                &[set.as_fd()],
                Instant::now() + self.config.timeouts.control,
            ) {
                vm.record.lock().rounds.given_back_first(done);
                return Err(self.failed_call(vm, "give_back_rounds", error));
            }
            let _ = fs::remove_file(path);
        }
        vm.record.lock().rounds.given_back();
        Ok(())
    }

    // ---- resize

    /// Resizes a running VM: the cap, the weight and `memory.max` first for a grow, the plugged
    /// size asked and polled, a shrink waited out, the limits, and the size reached recorded.
    pub(crate) fn resize(&self, vm: &ChVm, request: ResizeRequest) -> Result<Resized> {
        let description = vm.description();
        let spec = description.spec();
        let current = spec.size;
        let target = request.target;
        let resized = description
            .with_size(target)
            .map_err(|error| DriverError::unsupported("resize", error.to_string()))?;
        let grows_vcpus = target.vcpus() > current.vcpus();
        let grows_memory = target.mem_mib() > current.mem_mib();
        let shrinks = target.vcpus() < current.vcpus() || target.mem_mib() < current.mem_mib();
        if shrinks && (grows_vcpus || grows_memory) {
            return Err(DriverError::unsupported(
                "resize",
                "a grow and a shrink in one request are sent as two",
            ));
        }
        let not_applied = |error| DriverError::io("resize", Disposition::NotApplied, error);
        let indeterminate = |error| DriverError::io("resize", Disposition::Indeterminate, error);
        let overhead = self.config.overhead;
        let mut moved = false;
        if grows_memory {
            vm.leaf
                .write_memory_max(
                    overhead
                        .memory_max_bytes(target.mem_mib(), target.vcpus().max(current.vcpus())),
                )
                .map_err(not_applied)?;
            moved = true;
        }
        if target.vcpus() != current.vcpus() {
            let written = vm.leaf.write_vcpu_max(target.vcpus());
            match written {
                Err(error) if !moved => return Err(not_applied(error)),
                Err(error) => return Err(indeterminate(error)),
                Ok(()) => moved = true,
            }
            vm.leaf
                .write_share(owed_share(spec.priority, target.vcpus()))
                .map_err(indeterminate)?;
        }
        let mut reached = target;
        if target.mem_mib() != current.mem_mib() {
            let kept =
                self.resize_memory(vm, &description, target.mem_mib(), request.deadline, moved)?;
            if kept != target.mem_mib() {
                reached = agentrun_domain::Size::new(target.vcpus(), kept)
                    .map_err(|error| DriverError::unsupported("resize", error.to_string()))?;
            }
            if target.mem_mib() < current.mem_mib() {
                let floor = vm.leaf.memory_current().unwrap_or(0);
                let max = overhead
                    .memory_max_bytes(reached.mem_mib(), reached.vcpus())
                    .max(floor);
                vm.leaf.write_memory_max(max).map_err(indeterminate)?;
            }
        }
        if let Some(limits) = request.limits {
            let deadline = Instant::now() + self.config.timeouts.control;
            let mut targets: Vec<(String, crate::api::model::RateLimiterConfig)> = description
                .layout()
                .drives()
                .iter()
                .filter(|slot| slot.rate_limited())
                .map(|slot| (slot.drive_id(), translate::limiter(limits.disk())))
                .collect();
            targets.extend(spec.nics.iter().enumerate().map(|(index, _)| {
                (
                    translate::nic_id(index),
                    translate::limiter(limits.egress()),
                )
            }));
            for (id, config) in targets {
                vm.api
                    .put(
                        endpoint::RATE_LIMIT,
                        &RateLimitBody {
                            id,
                            rate_limiter_config: config,
                        },
                        &[],
                        deadline,
                    )
                    .map_err(|error| {
                        let disposition = if !moved && error.changed_nothing() {
                            Disposition::NotApplied
                        } else {
                            Disposition::Indeterminate
                        };
                        error.into_driver("vm.rate-limit", disposition)
                    })?;
                moved = true;
            }
        }
        let mut recorded = resized
            .with_size(reached)
            .map_err(|error| DriverError::unsupported("resize", error.to_string()))?;
        if let Some(limits) = request.limits {
            let mut spec = recorded.into_spec();
            spec.limits = limits;
            recorded = VmDescription::new(spec)
                .map_err(|error| DriverError::unsupported("resize", error.to_string()))?;
        }
        self.write_manifest(vm, |manifest| manifest.spec = recorded)
            .map_err(|error| {
                retag(
                    error,
                    if moved {
                        Disposition::Indeterminate
                    } else {
                        Disposition::NotApplied
                    },
                )
            })?;
        Ok(Resized { reached })
    }

    /// Asks the VMM for `target_mib` of memory and polls `vm.info` every 5 ms. A grow not plugged
    /// by the deadline is `indeterminate`; a shrink is waited out until the guest gave the memory
    /// back, gave nothing back for the stall bound, or the deadline passed, then the VMM is asked
    /// for what the guest kept, rounded up to whole steps. Answers the memory reached, in MiB.
    fn resize_memory(
        &self,
        vm: &ChVm,
        description: &VmDescription,
        target_mib: u64,
        deadline: Instant,
        moved: bool,
    ) -> Result<u64> {
        let desired = target_mib * MIB;
        let boot = description.spec().boot.boot_mem_mib() * MIB;
        let asked_plugged = desired.saturating_sub(boot);
        let already = self
            .info(vm)
            .ok()
            .is_some_and(|info| info.requested_plugged().unwrap_or(0) == asked_plugged);
        if !already {
            let body = ResizeBody {
                desired_ram: Some(desired),
                desired_balloon: None,
            };
            vm.api
                .put(
                    endpoint::RESIZE,
                    &body,
                    &[],
                    Instant::now() + self.config.timeouts.control,
                )
                .map_err(|error| {
                    let disposition = if !moved && error.changed_nothing() {
                        Disposition::NotApplied
                    } else {
                        Disposition::Indeterminate
                    };
                    error.into_driver("vm.resize", disposition)
                })?;
        }
        let shrink = desired < description.memory_bytes();
        let mut last = None;
        let mut last_change = Instant::now();
        loop {
            let actual = self.info(vm).ok().and_then(|info| info.memory_actual_size);
            if let Some(actual) = actual {
                let done = if shrink {
                    actual <= desired
                } else {
                    actual >= desired
                };
                if done {
                    return Ok(target_mib);
                }
                if last != Some(actual) {
                    last = Some(actual);
                    last_change = Instant::now();
                }
            }
            let now = Instant::now();
            let stalled =
                shrink && now.saturating_duration_since(last_change) >= self.config.unplug_stall;
            if now >= deadline || stalled {
                if !shrink {
                    return Err(DriverError::failed(
                        "resize",
                        Disposition::Indeterminate,
                        "the guest did not plug the memory by the deadline",
                    ));
                }
                let kept = last.unwrap_or(description.memory_bytes()).max(desired);
                let kept = kept.div_ceil(MEMORY_STEP_BYTES) * MEMORY_STEP_BYTES;
                let kept = kept.min(description.memory_bytes());
                if kept != desired {
                    let body = ResizeBody {
                        desired_ram: Some(kept),
                        desired_balloon: None,
                    };
                    vm.api
                        .put(
                            endpoint::RESIZE,
                            &body,
                            &[],
                            Instant::now() + self.config.timeouts.control,
                        )
                        .map_err(|error| {
                            error.into_driver("vm.resize", Disposition::Indeterminate)
                        })?;
                }
                return Ok(kept / MIB);
            }
            std::thread::sleep(RESIZE_POLL);
        }
    }
}

/// The same failure with another disposition: what the step after it found.
pub(crate) fn retag(error: DriverError, disposition: Disposition) -> DriverError {
    if error.disposition() == disposition {
        return error;
    }
    let operation = match &error {
        DriverError::Failed { operation, .. }
        | DriverError::Io { operation, .. }
        | DriverError::TimedOut { operation, .. }
        | DriverError::Backend { operation, .. }
        | DriverError::Unsupported { operation, .. }
        | DriverError::Description { operation, .. } => operation,
        _ => &"the VMM call",
    };
    backend_error(operation, disposition, error)
}

fn check_start(inner: &Inner, start: &agentrun_vmm_driver::StartRequest<'_>) -> Result<()> {
    inner.preflight(start)
}

/// Whether a restore of the checkpoint `dir` maps its own memory file as the base of `memory`:
/// an image of it, or the base layers lie over. A device, or another file (an image of the
/// whole chain), is not.
fn diff_as_base(dir: &Path, memory: &MemorySource<'_>) -> bool {
    use std::os::unix::fs::MetadataExt;
    let base = match memory {
        MemorySource::LocalImage { path, .. } => *path,
        MemorySource::Layers { base, .. } => *base,
        MemorySource::Device { .. } | MemorySource::Pager { .. } => return false,
    };
    let identity = |path: &Path| fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()));
    match identity(&dir.join(crate::restore::MEMORY_FILE)) {
        Some(own) => identity(base) == Some(own),
        None => false,
    }
}

/// What a restore's steps before its answer leave.
#[derive(Debug)]
pub(crate) struct PreparedRestore {
    pub(crate) owner: agentrun_vmm_ir::OwnerManifest,
    pub(crate) advised: bool,
}

/// Whether a layered memory is local files alone: no block device serves its base or a layer.
fn local_files(base: &Path, layers: &[PathBuf]) -> bool {
    !std::iter::once(base)
        .chain(layers.iter().map(PathBuf::as_path))
        .any(is_block_device)
}

/// Whether `path` names a block device, following links.
fn is_block_device(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt as _;
    fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())
}

#[cfg(test)]
#[path = "ops.test.rs"]
mod tests;
