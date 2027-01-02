//! A cut of a running VM's disks: each writer sealed under its name, the drive on a new writer.
//!
//! The VMM pauses one drive alone for its switch, so one disk needs no stop of the guest. Two
//! disks are cut under one stop of the vCPUs, so that both are as they were at one instant. The
//! drives end their requests before that stop: one that hangs in the host's disk refuses the cut,
//! and the guest never stands still for it.

use std::fs;
use std::time::Instant;

use agentrun_chains::cut::{Cut, Drive, not_taken};
use agentrun_chains::ensure_parent_index;
use agentrun_error::Disposition;
use agentrun_vmm_driver::jail::account::share_file;
use agentrun_vmm_driver::{
    CutBase, DiskCut, DiskCutRequest, DriverError, Result, resume_after_stop,
};
use agentrun_vmm_ir::{DriveSlot, HostPath};

use crate::driver::Inner;
use crate::ops::{JOIN_BOUND, LocalCowUpdater, chain_failed};
use crate::vm::{ChVm, VmPhase};

impl Inner {
    /// Cuts the disks `cuts` of `vm`, in order. Everything that can refuse is checked for every
    /// disk before the first is cut.
    pub(crate) fn cut_disks(&self, vm: &ChVm, cuts: &[DiskCutRequest]) -> Result<Vec<DiskCut>> {
        const OPERATION: &str = "cut_disks";
        let not_applied = |reason: String| {
            Err(DriverError::failed(
                OPERATION,
                Disposition::NotApplied,
                reason,
            ))
        };
        if !matches!(vm.phase(), VmPhase::Running | VmPhase::Suspended) {
            return not_applied(format!("the VM is {:?}", vm.phase()));
        }
        self.settle_drives(vm, OPERATION)?;
        let description = vm.description();
        let drives = self.chain_drives(vm, &description, OPERATION)?;
        let mut chosen = Vec::with_capacity(cuts.len());
        for (place, cut) in cuts.iter().enumerate() {
            let Some((slot, drive)) = drives.iter().find(|(slot, _)| slot.index == cut.drive)
            else {
                return Err(DriverError::unsupported(
                    OPERATION,
                    format!("drive {} is not a local delta", cut.drive),
                ));
            };
            let taken = cuts[..place]
                .iter()
                .any(|earlier| earlier.drive == cut.drive || earlier.sealed == cut.sealed);
            if taken || fs::symlink_metadata(drive.vm().file(&cut.sealed)).is_ok() {
                return not_applied(format!("the sealed name {} was used before", cut.sealed));
            }
            if let Err(error) = ensure_parent_index(drive) {
                tracing::warn!(
                    backend_id = %vm.backend_id,
                    drive = cut.drive,
                    %error,
                    "a drive's parent index was not built; its cut adds a layer to the engine's chain"
                );
            }
            // After the index: one that was built just now is a new file, which the VMM's group
            // has to read as well.
            self.share_chain(vm, drive);
            drive
                .chain()
                .and_then(|chain| chain.check_room_for_cut())
                .map_err(chain_failed(OPERATION, Disposition::NotApplied))?;
            chosen.push((slot, drive));
        }
        // One disk needs no stop: the VMM pauses its drive alone.
        if chosen.len() < 2 || vm.phase() == VmPhase::Suspended {
            return self.cut_chosen(vm, &chosen, cuts);
        }
        let stopped_at = Instant::now();
        let stopped = self.pause_settled(vm, OPERATION, self.config.settle_wait);
        let done = match &stopped {
            Ok(()) => self.cut_chosen(vm, &chosen, cuts),
            // The guest runs and no disk was cut: there is nothing to take back.
            Err(error) if error.disposition() == Disposition::NotApplied => {
                return stopped.map(|()| Vec::new());
            }
            Err(_) => Ok(Vec::new()),
        };
        let resumed = resume_after_stop(|| self.resume(vm, OPERATION));
        let stop = stopped_at.elapsed();
        match resumed {
            Ok(tries) => tracing::debug!(
                backend_id = %vm.backend_id,
                disks = cuts.len(),
                stop_us = u64::try_from(stop.as_micros()).unwrap_or(u64::MAX),
                tries,
                "the vCPUs were stopped for a cut of several disks"
            ),
            Err(error) => {
                // The guest stays stopped; the phase says so, and a resume of the VM starts it.
                vm.set_phase(VmPhase::Suspended);
                tracing::error!(
                    backend_id = %vm.backend_id,
                    %error,
                    "the vCPUs were not resumed after a cut of several disks"
                );
                return Err(DriverError::failed(
                    OPERATION,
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
        vm: &ChVm,
        chosen: &[(&DriveSlot, &Drive)],
        cuts: &[DiskCutRequest],
    ) -> Result<Vec<DiskCut>> {
        const OPERATION: &str = "cut_disks";
        let owner = self.vmm_owner(vm)?;
        let mut done = Vec::with_capacity(cuts.len());
        for (place, ((slot, drive), request)) in chosen.iter().zip(cuts).enumerate() {
            let deadline = Instant::now()
                + self.config.settle_wait
                + JOIN_BOUND
                + self.config.timeouts.control;
            let mut updater =
                LocalCowUpdater::new(&vm.api, slot.drive_id(), deadline, owner, vm.process.pid())
                    .settling(self.config.settle_wait);
            let cut = Cut::run(drive, &request.sealed, true, &mut updater).map_err(|error| {
                // An update that the VMM refused was taken back, and the drive serves its writer:
                // where no disk was cut before it, nothing happened at all.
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
                chain_failed(OPERATION, disposition)(error)
            })?;
            self.note_taken(vm, drive);
            let path = |name: &str| {
                HostPath::from_path(&drive.vm().file(name))
                    .map_err(|error| DriverError::unsupported(OPERATION, error.to_string()))
            };
            let chain = drive
                .chain()
                .map_err(chain_failed(OPERATION, Disposition::Indeterminate))?;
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
                takes_folds: true,
            });
        }
        Ok(done)
    }

    /// Logs the files of `drive`'s chain that the VMM's engine did not take at a cut.
    pub(crate) fn note_taken(&self, vm: &ChVm, drive: &Drive) {
        if let Ok(Some(missing)) = not_taken(drive, vm.process.pid())
            && !missing.is_empty()
        {
            tracing::warn!(
                backend_id = %vm.backend_id,
                drive = drive.index(),
                ?missing,
                "the VMM's engine did not take the files that the chain names after a cut; it reads its old list"
            );
        }
    }

    /// Gives the VMMs' group the files of `drive`'s chain that the node made (a fold, an
    /// index), before the engine opens them at a cut: an engine that cannot open them goes on
    /// with its old list, and is full after 31 cuts.
    pub(crate) fn share_chain(&self, vm: &ChVm, drive: &Drive) {
        if !rustix::process::geteuid().is_root() {
            return;
        }
        let group = self.config.account.group_gid;
        let writer = fs::canonicalize(drive.link()).ok();
        let Ok(entries) = fs::read_dir(drive.vm().path()) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let regular = entry.file_type().is_ok_and(|kind| kind.is_file());
            if !regular || writer.as_ref() == Some(&path) {
                continue;
            }
            if let Err(error) = share_file(&path, Some(group), |path, group| {
                std::os::unix::fs::chown(path, None, Some(group))
            }) {
                tracing::warn!(
                    backend_id = %vm.backend_id,
                    path = %path.display(),
                    %error,
                    "a file of a drive's chain was not shared with the VMM; its cut adds a layer to the engine's chain"
                );
            }
        }
    }
}
