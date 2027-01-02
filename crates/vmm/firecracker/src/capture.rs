//! Captures, rounds, resizes and the disk steps the driver runs inside a pause.
//!
//! A capture, in order: settle a harvest left unsettled; give back the rounds where the capture is
//! not held; raise `memory.max` by the guest's memory for buffered writes; pause; take the last
//! round's set into the memory file where a held capture follows rounds; `PUT /snapshot/create`
//! as a Diff (a full dump is refused); read the ranges a guest mapped from files gave back; seal
//! each writable delta, then name its child where the guest runs on; start the dirty log while
//! still paused where the VM took its written pages from pagemap; resume (a held capture stays
//! paused); give `memory.max` back.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_chains::names::{hold_of_checkpoint, sealed_name};
use agentrun_chains::{
    Cut, Drive, DriveUpdater, Served, Settled, VmDir, ensure_parent_index, not_taken,
    served_by_process, settle,
};
use agentrun_cow::{DirtySet, DirtySlot, DriveUpdate};
use agentrun_error::{BoxError, Disposition};
use agentrun_identity::OperationId;
use agentrun_vmm_driver::jail::capture_dir::{self, CAPTURE_DIR};
use agentrun_vmm_driver::jail::cgroup::owed_weight;
use agentrun_vmm_driver::timeouts::{RESIZE_POLL, UNPLUG_STALL};
use agentrun_vmm_driver::{
    Capture, CaptureForm, CaptureRequest, CapturedDisk, CapturedFile, CutBase, DiskCut,
    DiskCutRequest, DriverError, GuestDiscards, MemoryForm, ResizeRequest, Resized, Result,
    RootCut, Round, RoundRequest,
};
use agentrun_vmm_ir::{DriveRole, DriveSlot, HostPath, MemoryState, VmDescription, WrittenPages};

use crate::api::model::{
    DirtyBitmap, DriveUpdate as DrivePatch, HotplugMemoryStatus, HotplugMemoryUpdate,
    SnapshotCreate, SnapshotType, WrittenPagesSource,
};
use crate::api::{ApiCall, ApiClient};
use crate::config::CaptureWrites;
use crate::driver::{FirecrackerDriver, backend, delete_checkpoint, host_error};
use crate::error::FirecrackerError;
use crate::manifest::{
    BACKEND, CheckpointManifest, MEMORY_FILE, MemoryForm as ManifestForm, SCHEMA_VERSION,
    SNAPSHOT_FORMAT, SNAPSHOT_MODE, STATE_FILE, Scratch, ScratchFate, WritableDisk, WritableRootfs,
};
use crate::memory_layout::MemoryLayout;
use crate::plan;
use crate::process::VmmHost;
use crate::rounds::{
    self, LentSet, ProcessMemory, ROUND_MEMORY_FILE, ROUND_SET_FILE, copy_runs, page_runs,
    set_of_extents,
};
use crate::vm::{HeldCapture, Phase, VmInner, VmState};
use agentrun_vmm_driver::jail::account::VmmAccount;

/// The name of the writer of a layered guest's next layer, beside its base.
pub const MEMORY_WRITER: &str = "memory.cow";
/// The step a memory resize plugs or unplugs.
pub const MEMORY_STEP_MIB: u64 = 128;

/// How long the node waits for the answer to a drive update of a running guest. The VMM waits
/// 150 ms at most for the drive's own requests and then for its queues to join; this is more
/// than both, so a slow answer still comes as an answer.
pub const DRIVE_UPDATE_BOUND: Duration = Duration::from_secs(15);

/// How long the node waits for the VMM to say that an earlier drive update ended, after a wait
/// for its answer ran out: until then nobody can say which file the drive serves.
pub const DRIVE_SERVED_BOUND: Duration = Duration::from_secs(30);

/// A drive update the VMM applies: `PATCH /drives/{id}` naming the writer itself (a seal) or a
/// child made over it (a switch).
struct ApiDriveUpdater {
    api: ApiClient,
    drive_id: String,
    own_path: String,
    bound: Duration,
    /// The host that gives a new writer to the VMM's account.
    host: Arc<dyn VmmHost>,
    account: Option<VmmAccount>,
    /// The VMM's process, whose open files say which writer it serves.
    pid: u32,
}

impl DriveUpdater for ApiDriveUpdater {
    fn serves(&mut self, file: &Path) -> Served {
        // The VMM works on one request at a time: once it answers this one, an earlier update
        // of the drive has ended, and its open files say where that left it.
        let answered = self
            .api
            .call(
                &ApiCall::GetInstanceInfo,
                &[],
                self.bound.max(DRIVE_SERVED_BOUND),
            )
            .is_ok();
        match served_by_process(self.pid, file) {
            Served::NoProcess => Served::NoProcess,
            served if answered => served,
            _ => Served::Unknown,
        }
    }

    fn update(&mut self, update: &DriveUpdate) -> std::result::Result<(), BoxError> {
        let path = match update {
            DriveUpdate::Seal => self.own_path.clone(),
            DriveUpdate::Switch { child } => {
                // The VMM opens its new writer to read and write it.
                self.host
                    .give(child, self.account.as_ref())
                    .map_err(|error| {
                        BoxError::new(FirecrackerError::host(
                            format!("give {}", child.display()),
                            error,
                        ))
                    })?;
                child.to_string_lossy().into_owned()
            }
            DriveUpdate::Unseal => {
                return Err(BoxError::new(FirecrackerError::refused(
                    "the VMM is never asked to unseal a writer",
                )));
            }
        };
        let call = ApiCall::PatchDrive(DrivePatch {
            drive_id: self.drive_id.clone(),
            path_on_host: Some(path),
            rate_limiter: None,
        });
        self.api
            .call(&call, &[], self.bound.max(DRIVE_UPDATE_BOUND))
            .map(drop)
            .map_err(BoxError::new)
    }
}

/// A writable delta drive of the VM: its slot and its chain.
struct DeltaDrive {
    slot: DriveSlot,
    drive: Drive,
}

impl DeltaDrive {
    fn updater(
        &self,
        api: ApiClient,
        bound: Duration,
        host: &Arc<dyn VmmHost>,
        account: Option<VmmAccount>,
        pid: u32,
    ) -> ApiDriveUpdater {
        ApiDriveUpdater {
            api,
            drive_id: self.slot.drive_id(),
            own_path: plan::drive_link(self.slot.index),
            bound,
            host: Arc::clone(host),
            account,
            pid,
        }
    }

    fn chain_dir(&self) -> PathBuf {
        self.drive.vm().path().to_path_buf()
    }
}

/// The writable drives of `description` that stand on deltas. One whose file cannot be read is
/// an error of `operation`, which has changed nothing yet: a capture without that disk would say
/// that the VM has none.
fn delta_drives(
    inner: &VmInner,
    description: &VmDescription,
    operation: &'static str,
) -> Result<Vec<DeltaDrive>> {
    let mut drives = Vec::new();
    for slot in description.layout().drives() {
        let path = slot.path.as_path();
        if slot.read_only
            || !is_delta(path)
                .map_err(|error| backend(operation, Disposition::NotApplied, error))?
        {
            continue;
        }
        if let (Some(dir), Ok(index)) = (path.parent(), u32::try_from(slot.index)) {
            drives.push(DeltaDrive {
                slot: slot.clone(),
                drive: Drive::new(
                    VmDir::at(dir),
                    index,
                    &inner.run_dir.path().join(plan::drive_link(slot.index)),
                ),
            });
        }
    }
    Ok(drives)
}

/// Shares with the VMM's group every file of `drive`'s chain directory that is not a writer: at
/// a cut the engine stands again on the files that the chain's names give, and the folds and the
/// index that the node placed there while the guest ran are its own, which no VMM may read.
/// A file that cannot be shared is logged; the cut then adds a layer and goes on.
fn share_chain_files(host: &Arc<dyn VmmHost>, inner: &VmInner, drive: &DeltaDrive) {
    let dir = drive.chain_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let writer = fs::canonicalize(drive.drive.link()).ok();
    for entry in entries.flatten() {
        let path = entry.path();
        let regular = entry.file_type().is_ok_and(|kind| kind.is_file());
        if regular
            && Some(&path) != writer.as_ref()
            && let Err(error) = host.share(&path)
        {
            tracing::warn!(
                backend_id = %inner.backend_id,
                path = %path.display(),
                %error,
                "a file of a drive's chain was not shared with the VMM; its cut adds a layer to the engine's chain"
            );
        }
    }
}

/// Logs the files of `drive`'s chain that the VMM's engine did not take at a cut.
fn note_taken(inner: &VmInner, drive: &DeltaDrive) {
    if let Ok(Some(missing)) = not_taken(&drive.drive, inner.process.pid())
        && !missing.is_empty()
    {
        tracing::warn!(
            backend_id = %inner.backend_id,
            drive = drive.slot.index,
            ?missing,
            "the VMM's engine did not take the files that the chain names after a cut; it reads its old list"
        );
    }
}

/// Whether the file of a writable drive is a delta. A file that does not open or read, and a
/// damaged delta, are errors: its guest would write over the delta as over a raw disk.
pub(crate) fn is_delta(path: &Path) -> std::result::Result<bool, FirecrackerError> {
    let what = || format!("tell what drive {} is", path.display());
    let file = File::open(path).map_err(|error| FirecrackerError::host(what(), error))?;
    agentrun_cow::file::delta_header(&file)
        .map(|header| header.is_some())
        .map_err(|error| FirecrackerError::host(what(), io::Error::other(error)))
}

/// Seals the writer of `drive` where it is, its guest paused. Where the run ends with the capture
/// (`ends`), a VMM that died in its seal leaves the writer to the node: no VMM holds it, and what
/// the capture took before is written, so the capture stands.
fn seal_paused(
    inner: &VmInner,
    drive: &DeltaDrive,
    updater: &mut dyn DriveUpdater,
    ends: bool,
) -> agentrun_chains::Result<String> {
    match drive.drive.seal_in_place(updater) {
        Err(error)
            if ends
                && inner
                    .process
                    .exit()
                    .wait(agentrun_vmm_driver::timeouts::SEAL_EXIT_WAIT)
                    .is_some() =>
        {
            tracing::warn!(
                backend_id = %inner.backend_id,
                drive = drive.slot.index,
                %error,
                "the VMM died in a pause's seal; the node seals the writer itself"
            );
            drive.drive.seal_unheld()
        }
        sealed => sealed,
    }
}

/// Where a capture into `dir` of the VM `description` that a stop of the node cut short wrote the
/// guest's memory, and where in that file: its own file, or the writer of the layer it was to
/// write. None where neither is there: no capture began to write.
fn stopped_memory(
    description: &VmDescription,
    dir: &Path,
) -> agentrun_chains::Result<(Option<PathBuf>, u64)> {
    let own = dir.join(MEMORY_FILE);
    if own.exists() {
        return Ok((Some(own), 0));
    }
    let layer = crate::driver::chain_dir(description).map(|chain| chain.join(MEMORY_WRITER));
    match layer.filter(|layer| layer.exists()) {
        Some(layer) => {
            let size = agentrun_chains::chain::header_of(&layer)?.size;
            Ok((Some(layer), agentrun_cow::delta::payload_offset(size)))
        }
        None => Ok((None, 0)),
    }
}

/// Whether `file` is one of the capture into `dir`: in `dir`, or in the directory that `dir` was
/// while the capture was staged (`.<name>.tmp` beside `<name>`), and the other way round.
fn is_of_capture(file: &Path, dir: &Path) -> bool {
    let Some(of) = file.parent() else {
        return false;
    };
    let final_name = |dir: &Path| -> Option<PathBuf> {
        let name = dir.file_name()?.to_str()?;
        let staged = name
            .strip_prefix('.')
            .and_then(|name| name.strip_suffix(".tmp"));
        Some(dir.with_file_name(staged.unwrap_or(name)))
    };
    final_name(of) == final_name(dir)
}

/// The memory file's size: the memory layout's image, else the memory ceiling.
pub fn image_bytes(description: &VmDescription) -> u64 {
    MemoryLayout::of(description).map_or_else(
        || {
            let boot = description.spec().boot;
            boot.mem_max_mib()
                .unwrap_or(boot.boot_mem_mib())
                .saturating_mul(1 << 20)
        },
        |layout| layout.image_bytes,
    )
}

/// Where a capture writes the guest's memory.
#[derive(Debug)]
struct MemoryTarget {
    /// The file, and the path the VMM opens it by.
    file: PathBuf,
    vmm_path: String,
    offset: Option<u64>,
    direct: bool,
    /// Whether the checkpoint directory holds the file.
    own: bool,
    form: ManifestForm,
}

fn chain_error(
    operation: &'static str,
    disposition: Disposition,
    what: &str,
    error: agentrun_chains::ChainError,
) -> DriverError {
    backend(
        operation,
        disposition,
        snafu::IntoError::into_error(
            crate::error::ChainSnafu {
                what: what.to_string(),
            },
            error,
        ),
    )
}

/// The directory a capture into `checkpoint` lends the VMM its outputs in: `capture/` of the
/// VM's delta directory `delta_dir`, made where it is not, on the checkpoint's filesystem so
/// each output links in. Refused (`not_applied`) where the VM has no delta directory or the
/// checkpoint is on another filesystem: the VMM's ruleset reaches no other directory.
pub(crate) fn staging_dir(
    delta_dir: Option<&Path>,
    checkpoint: &Path,
    operation: &'static str,
) -> Result<PathBuf> {
    let Some(delta_dir) = delta_dir else {
        return Err(DriverError::failed(
            operation,
            Disposition::NotApplied,
            "the VM has no delta directory to lend a capture's files in",
        ));
    };
    let staging = delta_dir.join(CAPTURE_DIR);
    let same = capture_dir::make(&staging)
        .and_then(|()| capture_dir::same_filesystem(&staging, checkpoint))
        .map_err(|error| DriverError::io(operation, Disposition::NotApplied, error))?;
    if !same {
        return Err(DriverError::failed(
            operation,
            Disposition::NotApplied,
            format!(
                "the checkpoint directory {} is not on the filesystem of the VM's delta directory {}",
                checkpoint.display(),
                delta_dir.display()
            ),
        ));
    }
    Ok(staging)
}

fn create_empty(path: &Path, size: u64) -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    if size > 0 {
        file.set_len(size)?;
    }
    Ok(file)
}

impl FirecrackerDriver {
    /// Decides where a capture writes the memory of `memory`'s form, before anything changes.
    fn memory_target(
        &self,
        state: &VmState,
        request: &CaptureRequest<'_>,
        memory: MemoryForm,
        staging: &Path,
        image: u64,
        operation: &'static str,
    ) -> Result<MemoryTarget> {
        let own = |form| MemoryTarget {
            file: request.dir.join(MEMORY_FILE),
            vmm_path: staging.join(MEMORY_FILE).to_string_lossy().into_owned(),
            offset: None,
            direct: self.config.capture_writes == CaptureWrites::Direct,
            own: true,
            form,
        };
        match memory {
            MemoryForm::Image => {
                let fresh_boot = matches!(
                    state.manifest.memory,
                    MemoryState::Booted {
                        base: None,
                        top: None
                    }
                );
                if !fresh_boot || state.captured {
                    return Err(DriverError::unsupported(
                        operation,
                        "an image holds every page only at a booted guest's first capture; a full dump is refused",
                    ));
                }
                Ok(own(ManifestForm::Image))
            }
            MemoryForm::Diff => Ok(own(ManifestForm::Diff)),
            MemoryForm::Layered => {
                // A restored guest stands on its base; a booted guest that runs on after its
                // first capture stands on the image that capture wrote. The writer of its next
                // layer is in the VM's chain directory.
                let base = match &state.manifest.memory {
                    MemoryState::Layered { base, .. }
                    | MemoryState::Booted {
                        base: Some(base), ..
                    } => base,
                    _ => {
                        return Err(DriverError::unsupported(
                            operation,
                            "the guest's memory stands on no base a layer can lie over",
                        ));
                    }
                };
                let writer = crate::driver::chain_dir(&state.manifest.spec)
                    .or_else(|| base.as_path().parent().map(Path::to_path_buf))
                    .map(|dir| dir.join(MEMORY_WRITER))
                    .ok_or_else(|| {
                        DriverError::unsupported(operation, "the base has no directory")
                    })?;
                let mut header = vec![0u8; agentrun_cow::delta::HEADER as usize];
                let read = File::open(&writer).and_then(|mut file| {
                    use std::io::Read;
                    file.read_exact(&mut header)
                });
                if let Err(error) = read {
                    return Err(DriverError::io(operation, Disposition::NotApplied, error));
                }
                let header = agentrun_cow::DeltaHeader::decode(&header).map_err(|error| {
                    DriverError::unsupported(operation, format!("the memory writer: {error}"))
                })?;
                if header.sealed || header.size < image {
                    return Err(DriverError::unsupported(
                        operation,
                        "the memory writer is sealed or smaller than the guest's memory",
                    ));
                }
                if self.config.capture_writes == CaptureWrites::Buffered
                    && let (Some(dir), Some(name)) = (writer.parent(), writer.file_name())
                {
                    agentrun_chains::make_uncached(dir, &name.to_string_lossy()).map_err(
                        |error| {
                            chain_error(
                                operation,
                                Disposition::NotApplied,
                                "make the memory writer anew",
                                error,
                            )
                        },
                    )?;
                }
                Ok(MemoryTarget {
                    vmm_path: writer.to_string_lossy().into_owned(),
                    file: writer,
                    offset: Some(agentrun_cow::delta::payload_offset(header.size)),
                    direct: self.config.capture_writes == CaptureWrites::Direct,
                    own: false,
                    form: ManifestForm::Layered,
                })
            }
        }
    }

    /// Resumes a VM after a capture failed past its pause: `still_running` where it runs again,
    /// `indeterminate` where it does not.
    fn after_failed_capture(
        &self,
        inner: &VmInner,
        was_running: bool,
        operation: &'static str,
        error: FirecrackerError,
        disposition: Disposition,
    ) -> DriverError {
        if was_running && self.resume(inner, operation).is_err() {
            return backend(operation, Disposition::Indeterminate, error);
        }
        backend(operation, disposition, error)
    }

    /// Ends a capture that failed after the VMM had taken the guest's pages: gives them back,
    /// moves each sealed drive on, runs the guest again (where it ran and does not run yet), and
    /// removes the checkpoint's files. A guest that cannot have these back stays paused with its
    /// files: `indeterminate`.
    fn undo_failed(
        &self,
        inner: &VmInner,
        state: &mut VmState,
        taken: &HeldCapture,
        resume: bool,
        operation: &'static str,
        error: FirecrackerError,
    ) -> DriverError {
        if let Err(undo) = self.undo_capture(inner, state, taken, operation) {
            if inner.process.exit().status().is_some() {
                return backend(operation, Disposition::Gone, error);
            }
            tracing::error!(
                backend_id = %inner.backend_id,
                dir = %taken.dir.display(),
                error = %undo,
                "a failed capture could not be taken back; the guest stays paused and its files stay"
            );
            return backend(operation, Disposition::Indeterminate, error);
        }
        let _ = delete_checkpoint(&taken.dir);
        self.after_failed_capture(inner, resume, operation, error, Disposition::NotApplied)
    }

    /// One capture of any form.
    pub(crate) fn capture(
        &self,
        op: OperationId,
        inner: &Arc<VmInner>,
        request: &CaptureRequest<'_>,
        form: CaptureForm,
    ) -> Result<Capture> {
        let captured = self.capture_as(op, inner, &mut inner.state.lock(), request, form);
        // A guest that stays stopped waits for no write-back: its limit comes down once it runs
        // again, or goes with its VMM.
        if form == CaptureForm::Resumes || captured.is_err() {
            self.give_back_limit(inner);
        }
        captured
    }

    /// Gives the VMM's memory limit back after a capture that wrote through the page cache. The
    /// file goes to the disk first: the kernel takes no dirty page back, and a limit that comes
    /// down over them ends the VMM. One that cannot be written back leaves the limit where it is,
    /// for the end of the next capture. The disk is waited for with the VM's lock let go.
    fn give_back_limit(&self, inner: &VmInner) {
        let Some(files) = inner.state.lock().raised_for.clone() else {
            return;
        };
        let written = files.iter().try_for_each(|file| self.host.write_back(file));
        let mut state = inner.state.lock();
        // Each capture that raises the limit adds its file: one that came since gives it back.
        let raised_again = |now: &Vec<Arc<File>>| now.len() != files.len();
        if state.raised_for.as_ref().is_none_or(raised_again) {
            return;
        }
        let lowered = written.and_then(|()| {
            self.host.set_memory_max(
                &inner.leaf,
                inner.memory_max.as_ref(),
                state.memory_max_bytes,
            )
        });
        match lowered {
            Ok(()) => state.raised_for = None,
            Err(error) => {
                tracing::warn!(backend_id = %inner.backend_id, %error, "memory.max was not given back after a capture");
            }
        }
    }

    fn capture_as(
        &self,
        op: OperationId,
        inner: &Arc<VmInner>,
        state: &mut VmState,
        request: &CaptureRequest<'_>,
        form: CaptureForm,
    ) -> Result<Capture> {
        let operation = form.operation();
        if inner.process.exit().status().is_some() {
            return Err(DriverError::failed(
                operation,
                Disposition::Gone,
                "the VMM exited",
            ));
        }
        let was_running = match state.phase {
            Phase::Running => true,
            Phase::Suspended => false,
            other => {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    format!("the VM is {other:?}"),
                ));
            }
        };
        // Where the VMM reaches the files it writes, refused before anything changes where the
        // checkpoint is on another filesystem.
        let staging = staging_dir(inner.delta_dir.as_deref(), request.dir, operation)?;
        self.settle_drives(inner, &state.manifest.spec, operation)?;
        if state.rounds.unsettled {
            self.settle_rounds(inner, state, operation)?;
        }
        let description = state.manifest.spec.clone();
        self.ready_chains(inner, &description, form, operation)?;
        let drives = delta_drives(inner, &description, operation)?;
        let image = image_bytes(&description);
        let name = op.to_string();
        // A held capture taken after rounds is the rest of them: a diff in its own file of the
        // pages written since the last round, whatever form the node asked, whole only over the
        // rounds' chain.
        let memory = if form == CaptureForm::Held && state.rounds.taken > 0 {
            MemoryForm::Diff
        } else {
            request.memory
        };
        let target = self.memory_target(state, request, memory, &staging, image, operation)?;
        // The rounds the capture stands on: the stop's own harvest is not one of them.
        let rounds_taken = state.rounds.taken;
        // The files the VMM writes: made empty in the checkpoint for its account, and linked
        // into `capture/` of the VM's delta directory, lent to that account for the request.
        let owner = inner
            .account
            .as_ref()
            .map(|account| (account.uid, account.gid));
        let state_file = request.dir.join(STATE_FILE);
        let prepared = (|| -> std::result::Result<(), FirecrackerError> {
            create_empty(&state_file, 0)
                .map_err(|e| FirecrackerError::host("make the state file", e))?;
            self.host
                .give(&state_file, inner.account.as_ref())
                .map_err(|e| FirecrackerError::host("give the state file", e))?;
            if target.own {
                create_empty(&target.file, image)
                    .map_err(|e| FirecrackerError::host("make the memory file", e))?;
            }
            // The VMM opens the memory file to write it: its own file, or the writer of the
            // layer, each given to the VMM's account for the request.
            self.host
                .give(&target.file, inner.account.as_ref())
                .map_err(|e| FirecrackerError::host("give the memory file", e))?;
            capture_dir::lend(&staging, owner)
                .map_err(|e| FirecrackerError::host("lend the capture directory", e))?;
            link(&state_file, &staging.join(STATE_FILE))?;
            if target.own {
                link(&target.file, &staging.join(MEMORY_FILE))?;
            }
            Ok(())
        })();
        // Once the request answered: `capture/` is user 0's again, then its links go; the
        // checkpoint keeps the files.
        let cleanup = || {
            let taken =
                capture_dir::take_back(&staging, owner).and_then(|()| capture_dir::clear(&staging));
            if let Err(error) = taken {
                tracing::warn!(backend_id = %inner.backend_id, dir = %staging.display(), %error, "the capture directory was not taken back");
            }
            if !target.own {
                let _ = self.host.give(&target.file, None);
            }
        };
        if let Err(error) = prepared {
            cleanup();
            let _ = delete_checkpoint(request.dir);
            return Err(backend(operation, Disposition::NotApplied, error));
        }
        let fail_before_pause = |error: DriverError| {
            cleanup();
            let _ = delete_checkpoint(request.dir);
            error
        };
        if form != CaptureForm::Held && !state.rounds.journal.is_empty() {
            self.give_back_journal(inner, state, operation)
                .map_err(fail_before_pause)?;
        }
        let buffered = self.config.capture_writes == CaptureWrites::Buffered;
        if buffered {
            // Kept open: the node may move a held capture before its guest runs again.
            let written = File::open(&target.file).map_err(|error| {
                fail_before_pause(host_error(
                    operation,
                    Disposition::NotApplied,
                    "open the memory file",
                    error,
                ))
            })?;
            let raised = state
                .memory_max_bytes
                .saturating_add(description.memory_bytes());
            self.host
                .set_memory_max(&inner.leaf, inner.memory_max.as_ref(), raised)
                .map_err(|error| {
                    fail_before_pause(host_error(
                        operation,
                        Disposition::NotApplied,
                        "raise memory.max",
                        error,
                    ))
                })?;
            let raised_for = state.raised_for.get_or_insert_default();
            raised_for.push(Arc::new(written));
        }
        if was_running && let Err(error) = self.pause(inner, operation) {
            cleanup();
            let _ = delete_checkpoint(request.dir);
            return Err(error);
        }
        // Past the pause: every failure resumes the guest where it ran.
        if form == CaptureForm::Held
            && state.rounds.taken > 0
            && let Err(error) = self.harvest_into(inner, state, &target)
        {
            cleanup();
            let _ = delete_checkpoint(request.dir);
            return Err(self.after_failed_capture(
                inner,
                was_running,
                operation,
                error,
                Disposition::StillRunning,
            ));
        }
        // A page given back and written before an earlier capture or round is theirs, and no more in
        // what this one writes: only a run's first capture tells the two apart.
        let is_first = !state.captured && state.rounds.taken == 0;
        // Read before anything is written: the guest stands still, and a capture that could not
        // name them would bring what lies below such a page back.
        let to_pager = match request
            .discards
            .filter(|_| is_first)
            .map(GuestDiscards::given_back)
        {
            None => Vec::new(),
            Some(Ok(given)) => given,
            Some(Err(error)) => {
                cleanup();
                let _ = delete_checkpoint(request.dir);
                let error = FirecrackerError::refused(format!(
                    "the pages that the paged guest gave back were not read: {error}"
                ));
                return Err(self.after_failed_capture(
                    inner,
                    was_running,
                    operation,
                    error,
                    Disposition::StillRunning,
                ));
            }
        };
        // What a failure from here on gives back: the VMM takes the guest's written pages into the
        // memory file, and keeps no other record of them.
        let taken = HeldCapture {
            dir: request.dir.to_path_buf(),
            memory: Some(target.file.clone()),
            memory_offset: target.offset.unwrap_or(0),
            stood_on: state.manifest.memory.clone(),
            captured_before: state.captured,
        };
        let create = ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: staging.join(STATE_FILE).to_string_lossy().into_owned(),
            mem_file_path: target.vmm_path.clone(),
            sync_snapshot_files: false,
            mem_file_offset: target.offset,
            mem_file_direct: target.direct,
            // An image is a new file of holes: a page the guest gave back, or zeroed, stays one.
            // A diff's or a layer's hole means the page beneath, so they write every page.
            mem_file_skip_zero: target.form == ManifestForm::Image,
        });
        if let Err(error) = inner
            .api()
            .call(&create, &[], self.config.timeouts.snapshot(image))
        {
            // A VMM that refused the snapshot has its record of the written pages still. One whose
            // answer was lost may have taken them: once it answers again, the snapshot has ended.
            let lost = !error.answered();
            let ended = lost
                && inner
                    .api()
                    .call(&ApiCall::GetInstanceInfo, &[], DRIVE_SERVED_BOUND)
                    .is_ok();
            cleanup();
            if ended {
                return Err(self.undo_failed(inner, state, &taken, was_running, operation, error));
            }
            if lost {
                let disposition = if inner.process.exit().status().is_some() {
                    Disposition::Gone
                } else {
                    Disposition::Indeterminate
                };
                return Err(backend(operation, disposition, error));
            }
            let _ = delete_checkpoint(request.dir);
            return Err(self.after_failed_capture(
                inner,
                was_running,
                operation,
                error,
                Disposition::StillRunning,
            ));
        }
        cleanup();
        let _ = self.host.give(&state_file, None);
        let _ = self.host.give(&target.file, None);
        let discarded = match request.discards {
            Some(_) => self.given_to_the_pager(inner, &to_pager, &target, image),
            None => self.given_back(inner, state, &target, image),
        };
        // The disks, inside the same pause.
        let mut disks = Vec::new();
        let mut rootfs = None;
        let mut writable = Vec::new();
        for drive in &drives {
            let mut updater = drive.updater(
                inner.api(),
                self.config.timeouts.control,
                &self.host,
                inner.account,
                inner.process.pid(),
            );
            let result = match form {
                CaptureForm::Resumes => {
                    // The engine stands on the files that the chain's names give only where the
                    // parent's index names them: it is built again where the capture before this
                    // one left folds in the VM's directory.
                    if let Err(error) = ensure_parent_index(&drive.drive) {
                        tracing::warn!(
                            backend_id = %inner.backend_id,
                            drive = drive.slot.index,
                            %error,
                            "a drive's parent index was not built; its cut adds a layer to the engine's chain"
                        );
                    }
                    // After the index: one that was built just now is a new file, which the
                    // VMM's group has to read as well.
                    share_chain_files(&self.host, inner, drive);
                    // A sealed delta is named for its hold: the checkpoint directory's name.
                    let hold = hold_of_checkpoint(request.dir).unwrap_or_else(|| name.clone());
                    let name = sealed_name(&hold, drive.drive.index(), None);
                    // The next writer has the engine look the chain up again by its names: an
                    // engine that only adds to its own list is full after 31 cuts.
                    Cut::run(&drive.drive, &name, true, &mut updater)
                        .inspect(|_| note_taken(inner, drive))
                        .map(|cut| cut.sealed)
                }
                CaptureForm::Ends | CaptureForm::Held => {
                    seal_paused(inner, drive, &mut updater, form == CaptureForm::Ends)
                }
            };
            let sealed_name = match result {
                Ok(name) => name,
                Err(error) => {
                    let error = snafu::IntoError::into_error(
                        crate::error::ChainSnafu {
                            what: format!("seal drive {}", drive.slot.index),
                        },
                        error,
                    );
                    return Err(self.undo_failed(
                        inner,
                        state,
                        &taken,
                        was_running,
                        operation,
                        error,
                    ));
                }
            };
            let path = drive.chain_dir().join(&sealed_name);
            if drive.slot.role == DriveRole::TemplateDisk {
                rootfs = Some(
                    if matches!(
                        description.spec().root,
                        agentrun_vmm_ir::Root::Block {
                            backing: agentrun_vmm_ir::RootBacking::DeviceUnderWriter { .. },
                            ..
                        }
                    ) {
                        WritableRootfs::Device {
                            size: drive.slot.size_bytes,
                            node_local: Some(path.to_string_lossy().into_owned()),
                        }
                    } else {
                        WritableRootfs::File {
                            path: path.to_string_lossy().into_owned(),
                            size: drive.slot.size_bytes,
                            node_local: None,
                        }
                    },
                );
            } else {
                writable.push(WritableDisk {
                    index: drive.slot.index,
                    path: path.to_string_lossy().into_owned(),
                    size: drive.slot.size_bytes,
                    node_local: None,
                });
            }
            disks.push(CapturedDisk {
                drive: drive.slot.index,
                fate: form.disks(),
            });
        }
        // The next boundary: a VM that took its written pages from pagemap moves to the dirty
        // log while still paused; the record commits first.
        if form == CaptureForm::Resumes
            && state.manifest.written_pages == Some(WrittenPages::Pagemap)
            && self
                .update_manifest(inner, state, |m| {
                    m.written_pages = Some(WrittenPages::DirtyLog)
                })
                .is_ok()
        {
            let switch = ApiCall::WrittenPages(crate::api::model::WrittenPages {
                source: WrittenPagesSource::DirtyLog,
            });
            if let Err(error) = inner.api().call(&switch, &[], self.config.timeouts.control) {
                tracing::warn!(backend_id = %inner.backend_id, %error, "the dirty log did not start; the VM stays on pagemap");
                if error.answered() {
                    let _ = self.update_manifest(inner, state, |m| {
                        m.written_pages = Some(WrittenPages::Pagemap)
                    });
                }
            }
        }
        if form == CaptureForm::Resumes && was_running {
            self.resume(inner, operation).map_err(|error| {
                DriverError::failed(
                    operation,
                    Disposition::Indeterminate,
                    format!("the capture stood and the resume failed: {error}"),
                )
            })?;
        }
        let scratch = description
            .layout()
            .drives()
            .iter()
            .filter(|slot| matches!(slot.role, DriveRole::DataDisk { position } if description.spec().data_disks.get(position).is_some_and(|disk| disk.scratch)))
            .map(|slot| Scratch { index: slot.index, fate: ScratchFate::Kept })
            .collect();
        let state_size = fs::metadata(&state_file).map(|m| m.len()).unwrap_or(0);
        let saved_spec = match CheckpointManifest::spec_of(&description) {
            Ok(spec) => spec,
            Err(error) => {
                return Err(self.undo_failed(
                    inner,
                    state,
                    &taken,
                    was_running && !form.guest_runs_after(),
                    operation,
                    error,
                ));
            }
        };
        let manifest = CheckpointManifest {
            schema_version: SCHEMA_VERSION,
            backend: BACKEND.into(),
            format_key: self.restore_format_key_of(),
            snapshot_format: SNAPSHOT_FORMAT.into(),
            snapshot_mode: SNAPSHOT_MODE.into(),
            architecture: description.spec().runtime.architecture,
            page_size: 4096,
            template: state.manifest.template.clone(),
            agent_version: description.spec().tools.agent_wire.to_string(),
            network_adapter_profile_version: state.manifest.network_adapter_profile_version,
            io_engine: self.config.features.io_engine,
            track_dirty_pages: state.manifest.track_dirty_pages.unwrap_or(false),
            state_path: STATE_FILE.into(),
            state_size,
            memory_path: if target.own {
                MEMORY_FILE.into()
            } else {
                target.file.to_string_lossy().into_owned()
            },
            memory_size: image,
            memory_form: target.form,
            node_local: (!target.own).then(|| target.file.to_string_lossy().into_owned()),
            remote_base: false,
            discarded: discarded.clone(),
            rounds: if form == CaptureForm::Held {
                rounds_taken
            } else {
                0
            },
            writable_rootfs: rootfs,
            writable_disks: writable,
            scratch,
            spec: saved_spec,
        };
        // Without its manifest the checkpoint is none, and the guest goes on.
        if let Err(error) = manifest.write(request.dir) {
            return Err(self.undo_failed(
                inner,
                state,
                &taken,
                was_running && !form.guest_runs_after(),
                operation,
                error,
            ));
        }
        state.captured = true;
        if form != CaptureForm::Held {
            state.rounds = rounds::Rounds {
                slots: state.rounds.slots.take(),
                ..rounds::Rounds::default()
            };
        }
        if target.form == ManifestForm::Image {
            let base = HostPath::from_path(&target.file).ok();
            let _ = self.update_manifest(inner, state, |m| {
                m.memory = MemoryState::Booted { base, top: None }
            });
        }
        match form {
            CaptureForm::Resumes => {}
            CaptureForm::Ends | CaptureForm::Held => {
                state.phase = Phase::Held;
                state.held = Some(taken);
            }
        }
        let mut files = vec![CapturedFile {
            name: STATE_FILE.into(),
            size_bytes: state_size,
        }];
        if target.own {
            files.push(CapturedFile {
                name: MEMORY_FILE.into(),
                size_bytes: image,
            });
        }
        files.push(CapturedFile {
            name: crate::manifest::MANIFEST_FILE.into(),
            size_bytes: fs::metadata(request.dir.join(crate::manifest::MANIFEST_FILE))
                .map(|m| m.len())
                .unwrap_or(0),
        });
        Ok(Capture {
            form,
            dir: request.dir.to_path_buf(),
            files,
            memory,
            memory_bytes: image,
            disks,
            description,
            given_back: discarded.iter().map(|[start, end]| *start..*end).collect(),
            drops_scratch: false,
        })
    }

    fn restore_format_key_of(&self) -> agentrun_vmm_ir::RestoreFormatKey {
        agentrun_vmm_driver::Driver::restore_format_key(self)
    }

    /// The image ranges a guest mapped from files gave back, read from the paused VMM's maps;
    /// only where the VM took its written pages from pagemap. What the VMM maps from the base and
    /// from every layer its restore lent is mapped; a VM whose lent layers the driver does not
    /// know gives none, as does a read that fails.
    fn given_back(
        &self,
        inner: &VmInner,
        state: &VmState,
        target: &MemoryTarget,
        image: u64,
    ) -> Vec<[u64; 2]> {
        if state.manifest.written_pages != Some(WrittenPages::Pagemap) {
            return Vec::new();
        }
        let MemoryState::Layered { base, .. } = &state.manifest.memory else {
            return Vec::new();
        };
        let read = (|| -> std::result::Result<Vec<std::ops::Range<u64>>, FirecrackerError> {
            let identity = agentrun_vmm_driver::FileIdentity::of_path(base.as_path())
                .map_err(|error| FirecrackerError::host("stat the base", error))?;
            let Some(sources) =
                crate::written::mapped_sources(identity, state.mapped_layers.as_deref())
            else {
                return Ok(Vec::new());
            };
            let maps = fs::read_to_string(format!("/proc/{}/maps", inner.process.pid()))
                .map_err(|error| FirecrackerError::host("read the VMM's maps", error))?;
            let lines = crate::written::parse_maps(&maps)?;
            let written = written_ranges(target, image)
                .map_err(|error| FirecrackerError::host("read what the capture wrote", error))?;
            crate::written::given_back(&lines, &sources, image, &written)
        })();
        match read {
            Ok(ranges) => ranges
                .into_iter()
                .map(|range| [range.start, range.end])
                .collect(),
            Err(error) => {
                tracing::warn!(backend_id = %inner.backend_id, %error, "the given-back ranges were not read");
                Vec::new()
            }
        }
    }

    /// The image ranges of `given`, which a paged guest gave back, that it did not write since. None
    /// where what the capture wrote is not told from its file's holes: the seal would mark a
    /// written page zero.
    fn given_to_the_pager(
        &self,
        inner: &VmInner,
        given: &[std::ops::Range<u64>],
        target: &MemoryTarget,
        image: u64,
    ) -> Vec<[u64; 2]> {
        if given.is_empty() {
            return Vec::new();
        }
        match written_ranges(target, image) {
            Ok(written) => crate::written::subtract(given, &written)
                .iter()
                .map(|range| [range.start, range.end])
                .collect(),
            Err(error) => {
                tracing::warn!(backend_id = %inner.backend_id, %error, "what a paged guest wrote was not told from what it gave back");
                Vec::new()
            }
        }
    }

    /// Harvests the last round's set with the guest stopped and copies its pages into the
    /// memory file, where the VMM merges its own diff.
    fn harvest_into(
        &self,
        inner: &VmInner,
        state: &mut VmState,
        target: &MemoryTarget,
    ) -> std::result::Result<DirtySet, FirecrackerError> {
        let set = self.harvest(inner, state).map_err(|(error, _)| error)?;
        let layout = MemoryLayout::of(&state.manifest.spec)
            .ok_or_else(|| FirecrackerError::refused("the guest's memory has no layout"))?;
        let mut runs = page_runs(&set, &layout)?;
        let offset = target.offset.unwrap_or(0);
        for run in &mut runs {
            run.file_offset = run.file_offset.saturating_add(offset);
        }
        let file = OpenOptions::new()
            .write(true)
            .open(&target.file)
            .map_err(|error| FirecrackerError::host("open the memory file", error))?;
        copy_runs(
            &ProcessMemory {
                pid: inner.process.pid(),
            },
            &runs,
            set.page_size,
            &file,
        )?;
        Ok(set)
    }

    /// One harvest: lends `round-set/`, asks the VMM within the control bound (a harvest is
    /// one bit a page, whatever the memory), and moves the set into the journal. A harvest
    /// whose answer never came stays unsettled.
    fn harvest(
        &self,
        inner: &VmInner,
        state: &mut VmState,
    ) -> std::result::Result<DirtySet, (FirecrackerError, Disposition)> {
        let owner = inner.account.map(|account| (account.uid, account.gid));
        let lent = LentSet::prepare(inner.run_dir.path(), owner, &[]).map_err(|error| {
            (
                FirecrackerError::host("lend round-set/", error),
                Disposition::NotApplied,
            )
        })?;
        let call = ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: rounds::bitmap_path(),
        });
        if let Err(error) = inner.api().call(&call, &[], self.config.timeouts.control) {
            if error.answered() {
                let _ = lent.remove();
                return Err((error, Disposition::NotApplied));
            }
            state.rounds.unsettled = true;
            state.rounds.failed = true;
            return Err((error, Disposition::Indeterminate));
        }
        let set = match lent.read() {
            Ok(set) => set,
            Err(error) => {
                let _ = lent.remove();
                state.rounds.failed = true;
                return Err((error, Disposition::Indeterminate));
            }
        };
        let number = rounds::next_number(&state.rounds);
        match lent.journal(inner.run_dir.path(), number) {
            Ok(path) => state.rounds.journal.push(path),
            Err(error) => {
                let _ = lent.remove();
                state.rounds.failed = true;
                return Err((
                    FirecrackerError::host("journal a set", error),
                    Disposition::Indeterminate,
                ));
            }
        }
        let _ = lent.remove();
        state.rounds.taken = state.rounds.taken.saturating_add(1);
        state.rounds.slots = Some((set.page_size, set.slots.clone()));
        Ok(set)
    }

    /// A round: a harvest while the guest runs, its pages copied into `round.memory` at their
    /// image offsets, and its set copied as `round.set`.
    pub(crate) fn harvest_round(
        &self,
        op: OperationId,
        inner: &VmInner,
        request: &RoundRequest<'_>,
    ) -> Result<Round> {
        let _ = op;
        let operation = "take_round";
        let mut state = inner.state.lock();
        if state.phase != Phase::Running {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        self.settle_rounds(inner, &mut state, operation)?;
        if state.manifest.written_pages == Some(WrittenPages::Pagemap) {
            // The VMM moves to the dirty log at its first harvest; the record commits first.
            self.update_manifest(inner, &mut state, |m| {
                m.written_pages = Some(WrittenPages::DirtyLog)
            })?;
        }
        let description = state.manifest.spec.clone();
        let image = image_bytes(&description);
        let set = self
            .harvest(inner, &mut state)
            .map_err(|(error, disposition)| backend(operation, disposition, error))?;
        let number = state.rounds.taken;
        let copied = (|| -> std::result::Result<u64, FirecrackerError> {
            let layout = MemoryLayout::of(&description)
                .ok_or_else(|| FirecrackerError::refused("the guest's memory has no layout"))?;
            let runs = page_runs(&set, &layout)?;
            let out = create_empty(&request.dir.join(ROUND_MEMORY_FILE), image)
                .map_err(|error| FirecrackerError::host("make the round's file", error))?;
            let report = copy_runs(
                &ProcessMemory {
                    pid: inner.process.pid(),
                },
                &runs,
                set.page_size,
                &out,
            )?;
            if let Some(journaled) = state.rounds.journal.last() {
                fs::copy(journaled, request.dir.join(ROUND_SET_FILE))
                    .map_err(|error| FirecrackerError::host("copy the round's set", error))?;
            }
            // What the copy wrote, so the encode needs no filesystem that shows holes.
            report
                .owned
                .write(request.dir)
                .map_err(|error| FirecrackerError::host("write the round's owned runs", error))?;
            Ok(report.pages)
        })();
        match copied {
            Ok(pages) => Ok(Round { number, pages }),
            Err(error) => {
                // The set stays in the journal; the stop captures every page.
                state.rounds.failed = true;
                Err(backend(operation, Disposition::NotApplied, error))
            }
        }
    }

    /// Stops the guest and has the VMM seal each writable disk where it is, for a capture of the
    /// disks alone into `dir`: a capture that ends, without its memory. A failure takes the seals
    /// back and runs the guest again.
    pub(crate) fn stop_disks(&self, inner: &VmInner, dir: &Path) -> Result<()> {
        let operation = "checkpoint_disks";
        let mut state = inner.state.lock();
        if inner.process.exit().status().is_some() {
            return Err(DriverError::failed(
                operation,
                Disposition::Gone,
                "the VMM exited",
            ));
        }
        let was_running = match state.phase {
            Phase::Running => true,
            Phase::Suspended => false,
            other => {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    format!("the VM is {other:?}"),
                ));
            }
        };
        let description = state.manifest.spec.clone();
        self.settle_drives(inner, &description, operation)?;
        if state.rounds.unsettled {
            self.settle_rounds(inner, &mut state, operation)?;
        }
        let drives = delta_drives(inner, &description, operation)?;
        if was_running {
            self.pause(inner, operation)?;
        }
        let taken = HeldCapture {
            dir: dir.to_path_buf(),
            memory: None,
            memory_offset: 0,
            stood_on: state.manifest.memory.clone(),
            captured_before: state.captured,
        };
        for drive in drives {
            let mut updater = drive.updater(
                inner.api(),
                self.config.timeouts.control,
                &self.host,
                inner.account,
                inner.process.pid(),
            );
            if let Err(error) = seal_paused(inner, &drive, &mut updater, true) {
                let error = snafu::IntoError::into_error(
                    crate::error::ChainSnafu {
                        what: format!("seal drive {}", drive.slot.index),
                    },
                    error,
                );
                return Err(self.undo_failed(
                    inner,
                    &mut state,
                    &taken,
                    was_running,
                    operation,
                    error,
                ));
            }
        }
        state.phase = Phase::Held;
        state.held = Some(taken);
        Ok(())
    }

    /// Runs a held VM again: with the guest still stopped, gives back the rounds and the
    /// capture's pages and moves each sealed drive onto a new writer; then unpauses and removes
    /// the checkpoint's files. A VM that cannot take its pages back answers `not_applied` and
    /// does not run.
    pub(crate) fn run_held_again(
        &self,
        op: OperationId,
        inner: &VmInner,
        capture: &Capture,
    ) -> Result<()> {
        let _ = op;
        let operation = "resume_held";
        let mut state = inner.state.lock();
        if state.phase != Phase::Held {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        let Some(held) = state.held.clone() else {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                "no capture holds the VM",
            ));
        };
        // The node places a staged capture under its final name before it runs the VM again.
        let Some(held) = held.placed_at(&capture.dir) else {
            return Err(DriverError::unsupported(
                operation,
                "the capture is not the one that holds the VM",
            ));
        };
        self.undo_capture(inner, &mut state, &held, operation)?;
        self.resume(inner, operation)?;
        state.phase = Phase::Running;
        state.held = None;
        drop(state);
        self.give_back_limit(inner);
        if let Err(error) = delete_checkpoint(&held.dir) {
            tracing::warn!(dir = %held.dir.display(), %error, "a held capture's files were not removed");
        }
        Ok(())
    }

    /// Runs an adopted VM again that an ended control process left in the middle of a capture into
    /// `dir`. What the capture did is read from what it left: the pages it took are the data of
    /// its memory file, and a drive it sealed names a sealed writer.
    pub(crate) fn run_stopped_again(&self, inner: &VmInner, dir: &Path) -> Result<()> {
        let operation = "resume_stopped";
        let mut state = inner.state.lock();
        if !matches!(state.phase, Phase::Running | Phase::Suspended) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        let description = state.manifest.spec.clone();
        self.settle_drives(inner, &description, operation)?;
        let (memory, memory_offset) = stopped_memory(&description, dir).map_err(|error| {
            chain_error(
                operation,
                Disposition::NotApplied,
                "read the memory writer",
                error,
            )
        })?;
        self.take_back_lent(inner, memory.as_deref());
        // The capture may have raised the limit for its buffered writes.
        let written = memory.as_deref().and_then(|file| File::open(file).ok());
        state.raised_for = Some(written.into_iter().map(Arc::new).collect());
        // A first capture records its image as what the guest's memory stands on.
        let stood_on = match &state.manifest.memory {
            MemoryState::Booted {
                base: Some(base), ..
            } if is_of_capture(base.as_path(), dir) => MemoryState::BOOTED,
            memory => memory.clone(),
        };
        let taken = HeldCapture {
            dir: dir.to_path_buf(),
            memory,
            memory_offset,
            stood_on,
            captured_before: false,
        };
        self.undo_capture(inner, &mut state, &taken, operation)?;
        if state.phase != Phase::Running {
            self.resume(inner, operation)?;
            state.phase = Phase::Running;
        }
        drop(state);
        self.give_back_limit(inner);
        if let Err(error) = delete_checkpoint(dir) {
            tracing::warn!(dir = %dir.display(), %error, "the files of a capture that was cut short were not removed");
        }
        Ok(())
    }

    /// Takes back what a capture that a stop of the node cut short had lent to the VMM's account:
    /// its directory in the chain directory, emptied, and the writer of the layer.
    fn take_back_lent(&self, inner: &VmInner, memory: Option<&Path>) {
        let owner = inner
            .account
            .as_ref()
            .map(|account| (account.uid, account.gid));
        let staging = inner.delta_dir.as_ref().map(|dir| dir.join(CAPTURE_DIR));
        let taken = staging
            .filter(|staging| staging.is_dir())
            .map_or(Ok(()), |staging| {
                capture_dir::take_back(&staging, owner).and_then(|()| capture_dir::clear(&staging))
            })
            .and_then(|()| memory.map_or(Ok(()), |memory| self.host.give(memory, None)));
        if let Err(error) = taken {
            tracing::warn!(backend_id = %inner.backend_id, %error, "what a capture that was cut short had lent was not taken back");
        }
    }

    /// Takes a capture back: gives back the rounds and the pages it took, and moves each drive it
    /// sealed onto a new writer. A failure leaves the guest as it stands.
    fn undo_capture(
        &self,
        inner: &VmInner,
        state: &mut VmState,
        held: &HeldCapture,
        operation: &'static str,
    ) -> Result<()> {
        self.give_back_journal(inner, state, operation)?;
        self.give_back_taken(inner, state, held, operation)?;
        self.move_drives_on(inner, &state.manifest.spec, &held.dir, operation)?;
        // Every page the capture took is the guest's written page again and the capture's files
        // go: the memory stands where it stood, so a booted guest's next capture is its first
        // once more. Recorded before the guest runs.
        if state.manifest.memory != held.stood_on {
            let stood_on = held.stood_on.clone();
            self.update_manifest(inner, state, |m| m.memory = stood_on)?;
        }
        state.captured = held.captured_before;
        Ok(())
    }

    /// Gives the pages of a capture's memory file back to the VMM's record of written pages. A
    /// VM that keeps no such record finds them at its next capture itself.
    fn give_back_taken(
        &self,
        inner: &VmInner,
        state: &VmState,
        held: &HeldCapture,
        operation: &'static str,
    ) -> Result<()> {
        let Some(memory) = held
            .memory
            .as_ref()
            .filter(|_| state.manifest.track_dirty_pages == Some(true))
        else {
            return Ok(());
        };
        let description = state.manifest.spec.clone();
        let image = image_bytes(&description);
        // Without a layout the capture's pages cannot be named to the VMM, and a guest run
        // again without them would have its next capture miss them.
        let Some(layout) = MemoryLayout::of(&description) else {
            return Err(DriverError::unsupported(
                operation,
                "the guest's memory has no layout to give the capture's pages back by",
            ));
        };
        let (page_size, slots) = state
            .rounds
            .slots
            .clone()
            .unwrap_or_else(|| (4096, layout_slots(&layout)));
        let extents = file_extents(memory, held.memory_offset, image).map_err(|error| {
            host_error(
                operation,
                Disposition::NotApplied,
                "read the capture's extents",
                error,
            )
        })?;
        let set = set_of_extents(page_size, &slots, &layout, &extents)
            .map_err(|error| backend(operation, Disposition::NotApplied, error))?;
        let bytes = set.encode().map_err(|error| {
            backend(
                operation,
                Disposition::NotApplied,
                FirecrackerError::refused(error.to_string()),
            )
        })?;
        self.give_back_set(
            inner,
            &bytes,
            self.config.timeouts.snapshot(image),
            operation,
        )
    }

    /// What a capture of `form` needs of the drives' chains, while the guest still runs: the
    /// index that a cut stands on, and room for the file that a cut, or a guest that runs on
    /// after a held capture, adds. A chain without room refuses the capture before the stop.
    fn ready_chains(
        &self,
        inner: &VmInner,
        description: &VmDescription,
        form: CaptureForm,
        operation: &'static str,
    ) -> Result<()> {
        if form == CaptureForm::Ends {
            return Ok(());
        }
        for drive in delta_drives(inner, description, operation)? {
            if form == CaptureForm::Resumes {
                // One that is not built costs the engine a layer, and the stop tries once more.
                match ensure_parent_index(&drive.drive) {
                    Ok(_) => share_chain_files(&self.host, inner, &drive),
                    Err(error) => tracing::debug!(
                        backend_id = %inner.backend_id,
                        drive = drive.slot.index,
                        %error,
                        "a drive's parent index was not built ahead of its capture"
                    ),
                }
            }
            drive
                .drive
                .chain()
                .and_then(|chain| chain.check_room_for_cut())
                .map_err(|error| {
                    chain_error(
                        operation,
                        Disposition::NotApplied,
                        "check a drive's chain",
                        error,
                    )
                })?;
        }
        Ok(())
    }

    /// Moves each drive of `description` that the capture into `dir` sealed onto a new writer over
    /// the sealed one, so that the guest never writes a sealed delta. A drive it did not reach
    /// stays.
    fn move_drives_on(
        &self,
        inner: &VmInner,
        description: &VmDescription,
        dir: &Path,
        operation: &'static str,
    ) -> Result<()> {
        let hold = hold_of_checkpoint(dir).unwrap_or_else(|| inner.backend_id.to_string());
        for drive in delta_drives(inner, description, operation)? {
            let mut updater = drive.updater(
                inner.api(),
                self.config.timeouts.control,
                &self.host,
                inner.account,
                inner.process.pid(),
            );
            Cut::move_on(&drive.drive, &hold, &mut updater).map_err(|error| {
                chain_error(
                    operation,
                    Disposition::NotApplied,
                    "move a drive off its sealed writer",
                    error,
                )
            })?;
        }
        Ok(())
    }

    /// Settles, on each writable chain of the VM, a move to a new writer that a stop of the node
    /// or a lost answer left open: before every cut and capture, and when the VM is adopted. A
    /// drive with one writer costs a listing of its directory and no request. A move that
    /// nobody can tell of refuses the operation and keeps every file.
    pub(crate) fn settle_drives(
        &self,
        inner: &VmInner,
        description: &VmDescription,
        operation: &'static str,
    ) -> Result<()> {
        for drive in delta_drives(inner, description, operation)? {
            let updater = std::cell::RefCell::new(drive.updater(
                inner.api(),
                self.config.timeouts.control,
                &self.host,
                inner.account,
                inner.process.pid(),
            ));
            match settle(&drive.drive, &|file| updater.borrow_mut().serves(file)) {
                Ok(Settled::Nothing | Settled::NoProcess) => {}
                Ok(settled) => {
                    tracing::info!(
                        backend_id = %inner.backend_id,
                        drive = drive.slot.index,
                        ?settled,
                        "an open move of a drive to a new writer is settled"
                    );
                }
                Err(error) => {
                    tracing::error!(
                        backend_id = %inner.backend_id,
                        drive = drive.slot.index,
                        %error,
                        "an open move of a drive to a new writer is not settled; its files are kept"
                    );
                    return Err(chain_error(
                        operation,
                        Disposition::NotApplied,
                        "settle a drive's move",
                        error,
                    ));
                }
            }
        }
        Ok(())
    }

    /// Cuts the root's delta while the guest runs.
    pub(crate) fn cut_root_drive(&self, op: OperationId, inner: &VmInner) -> Result<RootCut> {
        let operation = "cut_root";
        let description = inner.description();
        let Some(root) = delta_drives(inner, &description, operation)?
            .into_iter()
            .find(|drive| drive.slot.role == DriveRole::TemplateDisk)
        else {
            return Err(DriverError::unsupported(
                operation,
                "the root is not a local delta",
            ));
        };
        let request = DiskCutRequest {
            drive: root.slot.index,
            sealed: sealed_name(&format!("cut-{op}"), root.drive.index(), None),
        };
        let cut = self
            .cut_drives(operation, inner, std::slice::from_ref(&request))?
            .pop()
            .ok_or_else(|| {
                DriverError::failed(operation, Disposition::Indeterminate, "no disk was cut")
            })?;
        Ok(RootCut {
            drive: root.drive.index(),
            sealed: cut.sealed,
            writer: cut.writer,
        })
    }

    /// Cuts the disks `cuts` of a running VM, in order. Every disk is checked first: it is a
    /// local delta, its name is free, and its chain has room for one more file.
    ///
    /// Two disks or more are cut under one stop of the vCPUs, so that they are of one moment:
    /// between two cuts a guest could sync a write to the disk that is cut already and then
    /// write to the other, and the cuts would have the later write without the earlier. The
    /// vCPUs run again whatever the cuts answered, and also where the stop itself answered an
    /// error, since it may have stopped them all the same.
    pub(crate) fn cut_drives(
        &self,
        operation: &'static str,
        inner: &VmInner,
        cuts: &[DiskCutRequest],
    ) -> Result<Vec<DiskCut>> {
        // The VM's state is held for the whole cut: no other operation of the VM runs beside it.
        let mut state = inner.state.lock();
        if !matches!(state.phase, Phase::Running | Phase::Suspended) {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        let description = state.manifest.spec.clone();
        self.settle_drives(inner, &description, operation)?;
        let drives = delta_drives(inner, &description, operation)?;
        let mut chosen = Vec::with_capacity(cuts.len());
        for (place, cut) in cuts.iter().enumerate() {
            let Some(drive) = drives.iter().find(|drive| drive.slot.index == cut.drive) else {
                return Err(DriverError::unsupported(
                    operation,
                    format!("drive {} is not a local delta", cut.drive),
                ));
            };
            let taken = cuts[..place]
                .iter()
                .any(|earlier| earlier.drive == cut.drive || earlier.sealed == cut.sealed);
            if taken || fs::symlink_metadata(drive.chain_dir().join(&cut.sealed)).is_ok() {
                return Err(DriverError::failed(
                    operation,
                    Disposition::NotApplied,
                    format!("the sealed name {} was used before", cut.sealed),
                ));
            }
            if let Err(error) = ensure_parent_index(&drive.drive) {
                tracing::warn!(
                    backend_id = %inner.backend_id,
                    drive = cut.drive,
                    %error,
                    "a drive's parent index was not built; its cut adds a layer to the engine's chain"
                );
            }
            // After the index: one that was built just now is a new file, which the VMM's
            // group has to read as well.
            share_chain_files(&self.host, inner, drive);
            drive
                .drive
                .chain()
                .and_then(|chain| chain.check_room_for_cut())
                .map_err(|error| {
                    chain_error(
                        operation,
                        Disposition::NotApplied,
                        "check a drive's chain",
                        error,
                    )
                })?;
            chosen.push(drive);
        }
        // One disk needs no stop: the VMM seals it between two requests of the guest.
        let stops = chosen.len() > 1 && state.phase == Phase::Running;
        if !stops {
            return self.cut_chosen(operation, inner, chosen, cuts);
        }
        let stopped_at = std::time::Instant::now();
        let stopped = self.pause(inner, operation);
        let done = match &stopped {
            Ok(()) => self.cut_chosen(operation, inner, chosen, cuts),
            Err(_) => Ok(Vec::new()),
        };
        let resumed = agentrun_vmm_driver::resume_after_stop(|| self.resume(inner, operation));
        let stop = stopped_at.elapsed();
        match resumed {
            Ok(tries) => tracing::debug!(
                backend_id = %inner.backend_id,
                disks = cuts.len(),
                stop_us = u64::try_from(stop.as_micros()).unwrap_or(u64::MAX),
                tries,
                "the vCPUs were stopped for a cut of several disks"
            ),
            Err(error) => {
                // The guest stays stopped; the phase says so, and a resume of the VM starts it.
                state.phase = Phase::Suspended;
                tracing::error!(
                    backend_id = %inner.backend_id,
                    %error,
                    "the vCPUs were not resumed after a cut of several disks"
                );
                return Err(DriverError::failed(
                    operation,
                    Disposition::Indeterminate,
                    format!("the vCPUs were not resumed after the cut: {error}"),
                ));
            }
        }
        stopped?;
        done
    }

    /// Cuts each of `chosen`, which were checked, in order.
    fn cut_chosen(
        &self,
        operation: &'static str,
        inner: &VmInner,
        chosen: Vec<&DeltaDrive>,
        cuts: &[DiskCutRequest],
    ) -> Result<Vec<DiskCut>> {
        let mut done = Vec::with_capacity(cuts.len());
        for (place, (drive, request)) in chosen.into_iter().zip(cuts).enumerate() {
            let mut updater = drive.updater(
                inner.api(),
                self.config.timeouts.control,
                &self.host,
                inner.account,
                inner.process.pid(),
            );
            let cut =
                Cut::run(&drive.drive, &request.sealed, true, &mut updater).map_err(|error| {
                    // An update that the VMM refused was taken back, and the drive serves its
                    // writer: where no disk was cut before it, nothing happened at all.
                    let taken_back = matches!(
                        error,
                        agentrun_chains::ChainError::Update { .. }
                            | agentrun_chains::ChainError::NotSealed { .. }
                    );
                    let disposition = if place == 0 && taken_back {
                        Disposition::NotApplied
                    } else {
                        Disposition::Indeterminate
                    };
                    chain_error(operation, disposition, "cut a drive", error)
                })?;
            note_taken(inner, drive);
            let path = |name: &str| {
                HostPath::from_path(&drive.chain_dir().join(name))
                    .map_err(|error| DriverError::unsupported(operation, error.to_string()))
            };
            let chain = drive.drive.chain().map_err(|error| {
                chain_error(
                    operation,
                    Disposition::Indeterminate,
                    "read a cut drive's chain",
                    error,
                )
            })?;
            let base = match chain.base() {
                (agentrun_cow::delta::ParentKind::RawFile, name) => CutBase::File(path(name)?),
                (_, name) => CutBase::Device(name.to_owned()),
            };
            done.push(DiskCut {
                drive: request.drive,
                sealed: path(&cut.sealed)?,
                writer: path(&cut.child)?,
                size_bytes: chain.size(),
                base,
                // The driver shares the node's files with the VMM and builds the parent's index
                // before each cut, so the engine stands on a fold at the cut after it.
                takes_folds: true,
            });
        }
        Ok(done)
    }

    /// Builds each writer's parent index again where it no longer names the files its names
    /// give; the guest runs on.
    pub(crate) fn index_writable(&self, inner: &VmInner) -> Result<()> {
        let description = inner.description();
        for drive in delta_drives(inner, &description, "index_disks")? {
            ensure_parent_index(&drive.drive).map_err(|error| {
                chain_error(
                    "index_disks",
                    Disposition::NotApplied,
                    "index a drive's chain",
                    error,
                )
            })?;
        }
        Ok(())
    }

    /// A resize within the boot shape: the leaf's limit raised before a grow, the vCPU cap and
    /// weight, the plugged memory asked and waited for, a shrink's limit lowered to what the guest
    /// kept, the limiters, and the size reached recorded.
    pub(crate) fn resize_vm(
        &self,
        op: OperationId,
        inner: &VmInner,
        request: ResizeRequest,
    ) -> Result<Resized> {
        let _ = op;
        let operation = "resize";
        let mut state = inner.state.lock();
        if state.phase != Phase::Running {
            return Err(DriverError::failed(
                operation,
                Disposition::NotApplied,
                format!("the VM is {:?}", state.phase),
            ));
        }
        let description = state.manifest.spec.clone();
        let spec = description.spec();
        let boot = spec.boot;
        let from = spec.size;
        let to = request.target;
        description
            .with_size(to)
            .map_err(|error| DriverError::unsupported(operation, error.to_string()))?;
        let vcpus_change = to.vcpus() != from.vcpus();
        let memory_change = to.mem_mib() != from.mem_mib();
        if vcpus_change && !boot.resizable() {
            return Err(DriverError::unsupported(
                operation,
                "the VM's vCPUs are fixed",
            ));
        }
        if memory_change && boot.mem_max_mib().is_none() {
            return Err(DriverError::unsupported(
                operation,
                "the VM's memory does not grow",
            ));
        }
        if to.mem_mib() < from.mem_mib() && !boot.mem_movable() {
            return Err(DriverError::unsupported(
                operation,
                "the VM's memory does not shrink",
            ));
        }
        let grows = to.vcpus() > from.vcpus() || to.mem_mib() > from.mem_mib();
        let shrinks = to.vcpus() < from.vcpus() || to.mem_mib() < from.mem_mib();
        if grows && shrinks {
            return Err(DriverError::unsupported(
                operation,
                "a grow and a shrink are asked as two resizes",
            ));
        }
        let overhead = self.config.overhead;
        // 1. A memory grow raises the leaf's limit first.
        if to.mem_mib() > from.mem_mib() {
            let raised = overhead.memory_max_bytes(to.mem_mib(), to.vcpus().max(from.vcpus()));
            self.host
                .set_memory_max(&inner.leaf, inner.memory_max.as_ref(), raised)
                .map_err(|error| {
                    host_error(
                        operation,
                        Disposition::NotApplied,
                        "raise memory.max",
                        error,
                    )
                })?;
            state.memory_max_bytes = raised;
        }
        let moved = to.mem_mib() > from.mem_mib();
        let after_move = |moved: bool| {
            if moved {
                Disposition::Indeterminate
            } else {
                Disposition::NotApplied
            }
        };
        // 2. The vCPU cap, then the weight.
        if vcpus_change {
            self.host
                .set_vcpu_cap(&inner.leaf, to.vcpus())
                .map_err(|error| {
                    host_error(operation, after_move(moved), "write the vCPU cap", error)
                })?;
            let share = agentrun_vmm_driver::jail::cgroup::owed_share(spec.priority, to.vcpus());
            if let Err(error) = self.host.write_share(&inner.leaf, share) {
                tracing::warn!(backend_id = %inner.backend_id, %error, weight = owed_weight(to.vcpus()), "a resize's CPU share was not written");
            }
        }
        // 3. The plugged memory.
        let mut reached = to;
        if memory_change {
            let requested = to.mem_mib().saturating_sub(boot.boot_mem_mib());
            self.plug(inner, requested)
                .map_err(|error| backend(operation, Disposition::Indeterminate, error))?;
            let kept = self
                .wait_plugged(
                    inner,
                    requested,
                    to.mem_mib() < from.mem_mib(),
                    request.deadline,
                )
                .map_err(|error| backend(operation, Disposition::Indeterminate, error))?;
            if to.mem_mib() > from.mem_mib() && kept < requested {
                return Err(DriverError::failed(
                    operation,
                    Disposition::Indeterminate,
                    "the guest did not plug the grow's memory by the deadline",
                ));
            }
            if to.mem_mib() < from.mem_mib() {
                // 4. A shrink asks for what the guest kept, rounded up to the step, and lowers
                // the limit to that size's, never below memory.current.
                let kept = kept.div_ceil(MEMORY_STEP_MIB) * MEMORY_STEP_MIB;
                if kept != requested {
                    self.plug(inner, kept)
                        .map_err(|error| backend(operation, Disposition::Indeterminate, error))?;
                }
                let mem = boot.boot_mem_mib().saturating_add(kept);
                reached = agentrun_domain::Size::new(to.vcpus(), mem).map_err(|error| {
                    DriverError::failed(operation, Disposition::Indeterminate, error.to_string())
                })?;
                let lowered = overhead.memory_max_bytes(mem, to.vcpus());
                let current = self.host.memory_current(&inner.leaf).unwrap_or(0);
                let lowered = lowered.max(current);
                if self
                    .host
                    .set_memory_max(&inner.leaf, inner.memory_max.as_ref(), lowered)
                    .is_ok()
                {
                    state.memory_max_bytes = lowered;
                }
            }
        }
        // 5. The limiters, where the request names limits.
        if let Some(limits) = request.limits {
            for call in plan::limiter_calls(&description, &spec.limits, &limits) {
                inner
                    .api()
                    .call(&call, &[], self.config.timeouts.control)
                    .map_err(|error| backend(operation, Disposition::Indeterminate, error))?;
            }
        }
        // 6. The size reached, recorded.
        let resized = description.with_size(reached).map_err(|error| {
            DriverError::failed(operation, Disposition::Indeterminate, error.to_string())
        })?;
        let resized = match request.limits {
            Some(limits) => {
                let mut spec = resized.into_spec();
                spec.limits = limits;
                VmDescription::new(spec).map_err(|error| {
                    DriverError::failed(operation, Disposition::Indeterminate, error.to_string())
                })?
            }
            None => resized,
        };
        self.update_manifest(inner, &mut state, |m| m.spec = resized)
            .map_err(|error| {
                DriverError::failed(operation, Disposition::Applied, error.to_string())
            })?;
        Ok(Resized { reached })
    }

    fn plug(
        &self,
        inner: &VmInner,
        requested_size_mib: u64,
    ) -> std::result::Result<(), FirecrackerError> {
        let call = ApiCall::PatchHotplugMemory(HotplugMemoryUpdate { requested_size_mib });
        inner
            .api()
            .call(&call, &[], self.config.timeouts.control)
            .map(drop)
    }

    /// Polls the plugged size every 5 ms until it reaches `requested`, the deadline passes, or a
    /// shrink unplugged nothing for [`UNPLUG_STALL`]; answers the plugged size.
    fn wait_plugged(
        &self,
        inner: &VmInner,
        requested: u64,
        shrink: bool,
        deadline: Instant,
    ) -> std::result::Result<u64, FirecrackerError> {
        let mut last: Option<(u64, Instant)> = None;
        loop {
            let status: HotplugMemoryStatus = inner
                .api()
                .get(&ApiCall::GetHotplugMemory, self.config.timeouts.control)?;
            let plugged = status.plugged_size_mib;
            let now = Instant::now();
            if plugged == requested || now >= deadline {
                return Ok(plugged);
            }
            match last {
                Some((before, since)) if before == plugged => {
                    if shrink && now.duration_since(since) >= UNPLUG_STALL {
                        return Ok(plugged);
                    }
                }
                _ => last = Some((plugged, now)),
            }
            std::thread::sleep(RESIZE_POLL.min(deadline.saturating_duration_since(now)));
        }
    }
}

fn link(from: &Path, to: &Path) -> std::result::Result<(), FirecrackerError> {
    fs::hard_link(from, to).map_err(|error| {
        if error.raw_os_error() == Some(18) {
            FirecrackerError::refused(format!(
                "{} is not on the filesystem of the VM's delta directory",
                from.display()
            ))
        } else {
            FirecrackerError::host(
                format!("link {} as {}", from.display(), to.display()),
                error,
            )
        }
    })
}

/// The data ranges of the image in a memory file whose image starts at `offset`, as image
/// offsets.
fn file_extents(path: &Path, offset: u64, image: u64) -> io::Result<Vec<std::ops::Range<u64>>> {
    let file = File::open(path)?;
    let extents =
        agentrun_block_sys::DataExtents::collect(&file, offset..offset.saturating_add(image))
            .map_err(|error| io::Error::other(error.to_string()))?;
    Ok(extents
        .into_iter()
        .map(|range| range.start.saturating_sub(offset)..range.end.saturating_sub(offset))
        .collect())
}

/// The ranges of image a capture wrote: the data extents of its memory file.
fn written_ranges(target: &MemoryTarget, image: u64) -> io::Result<Vec<std::ops::Range<u64>>> {
    file_extents(&target.file, target.offset.unwrap_or(0), image)
}

/// The slots of a layout, numbered in file order, where no harvest named the VMM's own.
fn layout_slots(layout: &MemoryLayout) -> Vec<DirtySlot> {
    layout
        .regions
        .iter()
        .enumerate()
        .filter_map(|(index, region)| {
            DirtySlot::new(
                u32::try_from(index).ok()?,
                region.guest_address,
                region.size,
                0,
                4096,
            )
            .ok()
        })
        .collect()
}

#[cfg(test)]
#[path = "capture.test.rs"]
mod tests;
