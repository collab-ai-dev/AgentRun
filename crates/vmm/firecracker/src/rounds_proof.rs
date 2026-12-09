//! The rounds proofs: one harvest of written pages on a probe VM through the request a running
//! migration's rounds use, right after the VM starts; and the same on a VM restored from a file
//! that takes its written pages from pagemap, whose harvest scans pagemap and moves the VM to the
//! dirty log, with a paused VM's start of the dirty log.
//!
//! Each harvest lends `round-set/set` in the proof's directory, which is the VMM's working
//! directory, exactly as a round lends it in a run directory. The set must decode whole, cover the
//! guest's memory and name a written page. Right after a start it holds the pages the start wrote,
//! so the proof does not wait on its guest's boot. A restored guest writes pages as it runs: a
//! harvest of one that names none is taken again after another window, within about 2 s.
//!
//! A proof shows that the binary takes a set from a running VM. It does not show that a set holds
//! every page the guest wrote: a harvest also takes the record of the pages the VMM's devices
//! wrote, so a set names pages even where KVM's log records none. That every page reaches a set is
//! a property of the binary and the kernel, which a test proves by moving a guest by rounds and
//! comparing each of its pages.

use std::fs;
use std::os::fd::AsFd;
use std::path::Path;
use std::time::Duration;

use agentrun_cow::{DirtySet, DirtySlot};
use tokio::runtime::Handle;

use crate::api::ApiCall;
use crate::api::model::{
    DirtyBitmap, HugePages, MemBackend, MemBackendType, SnapshotCreate, SnapshotLoad, SnapshotType,
    VmRunState, Vsock, VsockOverride, WrittenPages, WrittenPagesSource,
};
use crate::proofs::{
    DEVICE_PROOF_CID, DEVICE_PROOF_MEM_MIB, DEVICE_PROOF_RUN, ProofVmm, REQUEST_BOUND,
    boot_probe_guest, probe_guest_calls,
};
use crate::rounds::{LentSet, bitmap_path};

/// How long a restored guest runs before its harvest, and before each harvest taken again.
pub const ROUND_RUN: Duration = Duration::from_millis(100);
/// The windows of [`ROUND_RUN`] a proof's guest runs at most after its first harvest, for its
/// writes to show: about 2 s.
pub const WRITE_WINDOWS: u32 = 20;
/// The files a proof leaves in its directory, removed before and after it.
const PROOF_FILES: [&str; 5] = [
    "proof.vmstate",
    "proof.memory",
    "proof-a.vsock",
    "proof-b.vsock",
    "proof-c.vsock",
];

/// The verdict of a proof's harvest over a guest of `memory_bytes`: its set covers the guest's
/// memory and names a written page.
pub fn harvest_verdict(set: &DirtySet, memory_bytes: u64) -> Result<String, String> {
    let covered: u64 = set.slots.iter().map(|slot| slot.size).sum();
    if covered < memory_bytes {
        return Err(format!(
            "the harvest covers {covered} bytes of the guest's {memory_bytes}"
        ));
    }
    let pages = written(set);
    if pages == 0 {
        return Err("the harvest holds no written page".to_owned());
    }
    Ok(format!(
        "a harvest of a {} MiB guest read back over {} slots: {pages} pages written",
        memory_bytes >> 20,
        set.slots.len()
    ))
}

/// The pages a set holds written.
fn written(set: &DirtySet) -> u64 {
    set.slots.iter().map(DirtySlot::written_count).sum()
}

/// Whether a proof takes its harvest again: `set` holds no written page and its guest has run
/// fewer than [`WRITE_WINDOWS`] windows since its first.
fn harvest_again(set: &DirtySet, windows: u32) -> bool {
    written(set) == 0 && windows < WRITE_WINDOWS
}

/// The steps of a proof's harvest on its VM.
trait HarvestedVm {
    /// Lets the guest run for `time`.
    fn run(&mut self, time: Duration);
    /// One harvest, read back.
    fn harvest(&mut self) -> Result<DirtySet, String>;
}

/// A proof's VMM, whose working directory is `dir`.
struct ProofVm<'a> {
    vmm: &'a ProofVmm,
    dir: &'a Path,
}

impl ProofVm<'_> {
    fn pause(&self) -> Result<(), String> {
        self.vmm
            .client
            .call(&ApiCall::PatchVm(VmRunState::Paused), &[], REQUEST_BOUND)
            .map(drop)
            .map_err(|error| format!("pause: {error}"))
    }
}

impl HarvestedVm for ProofVm<'_> {
    fn run(&mut self, time: Duration) {
        std::thread::sleep(time);
    }

    /// Lends `round-set/set` in the directory, asks the VMM, and reads the set back.
    fn harvest(&mut self) -> Result<DirtySet, String> {
        let lent = LentSet::prepare(self.dir, None, &[])
            .map_err(|error| format!("lend round-set/ for the harvest: {error}"))?;
        let call = ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: bitmap_path(),
        });
        let set = self
            .vmm
            .client
            .call(&call, &[], REQUEST_BOUND)
            .map_err(|error| format!("the harvest: {error}"))
            .and_then(|_| {
                lent.read()
                    .map_err(|error| format!("the harvest's set: {error}"))
            });
        let _ = lent.remove();
        set
    }
}

/// One harvest on the running VM of `vm`, whose guest has `memory_bytes`, after `run`. A harvest
/// that names no written page is taken again after another window of [`ROUND_RUN`], up to
/// [`WRITE_WINDOWS`] windows, and the verdict judges the last.
fn one_harvest_of(
    vm: &mut impl HarvestedVm,
    run: Duration,
    memory_bytes: u64,
) -> Result<String, String> {
    vm.run(run);
    let mut set = vm.harvest()?;
    let mut windows = 0;
    while harvest_again(&set, windows) {
        vm.run(ROUND_RUN);
        windows += 1;
        set = vm.harvest()?;
    }
    let found = harvest_verdict(&set, memory_bytes)?;
    Ok(if windows > 0 {
        format!(
            "{found}, after {windows} more windows of {} ms",
            ROUND_RUN.as_millis()
        )
    } else {
        found
    })
}

/// [`one_harvest_of`] the probe guest of `vmm`, whose working directory is `dir`.
fn one_harvest(vmm: &ProofVmm, dir: &Path, run: Duration) -> Result<String, String> {
    one_harvest_of(&mut ProofVm { vmm, dir }, run, DEVICE_PROOF_MEM_MIB << 20)
}

fn clear(dir: &Path) {
    for name in PROOF_FILES {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir_all(dir.join(crate::rounds::ROUND_SET_DIR));
}

/// The rounds proof (optional): a guest of one vCPU and 128 MiB booted on `kernel` (with the tools
/// drive `tools` as its root where the node names one) with dirty page tracking on, and one
/// harvest of it right after its start, read back. Answers what it found, or why it fails. The VMM
/// and the proof's files are gone before it answers.
pub fn rounds(
    binary: &Path,
    kernel: &Path,
    tools: Option<&Path>,
    dir: &Path,
    runtime: &Handle,
) -> Result<String, String> {
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    clear(dir);
    let answer = (|| {
        let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)
            .map_err(|error| format!("the proof's VMM did not start: {error}"))?;
        boot_probe_guest(&vmm, &probe_guest_calls(kernel, tools, true, Vec::new()))?;
        one_harvest(&vmm, dir, Duration::ZERO)
    })();
    clear(dir);
    answer
}

/// The load of the pagemap proof's snapshot from its file, its vsock at `vsock`.
fn load(dir: &Path, vsock: &str, resume_vm: bool) -> ApiCall {
    ApiCall::SnapshotLoad(SnapshotLoad {
        snapshot_path: dir.join("proof.vmstate").display().to_string(),
        mem_backend: MemBackend {
            backend_type: MemBackendType::File,
            backend_path: dir.join("proof.memory").display().to_string(),
        },
        track_dirty_pages: true,
        resume_vm,
        huge_pages: HugePages::None,
        vsock_override: VsockOverride {
            uds_path: dir.join(vsock).display().to_string(),
        },
        network_overrides: Vec::new(),
        mem_runs: None,
    })
}

/// Starts a VMM that takes its written pages from pagemap (its own `/proc/<pid>/pagemap`, opened
/// as a restore opens it) and loads the proof's snapshot.
fn restored_on_pagemap(
    binary: &Path,
    dir: &Path,
    runtime: &Handle,
    vsock: &str,
    resume_vm: bool,
) -> Result<ProofVmm, String> {
    let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)
        .map_err(|error| format!("a restoring VMM did not start: {error}"))?;
    let pagemap = crate::written::open_pagemap(vmm.pid())
        .map_err(|error| format!("open the VMM's pagemap: {error}"))?;
    let source = ApiCall::WrittenPages(WrittenPages {
        source: WrittenPagesSource::Pagemap,
    });
    vmm.client
        .call(&source, &[pagemap.as_fd()], REQUEST_BOUND)
        .map_err(|error| format!("written pages from pagemap: {error}"))?;
    drop(pagemap);
    vmm.client
        .call(&load(dir, vsock, resume_vm), &[], REQUEST_BOUND * 4)
        .map_err(|error| format!("a load on pagemap: {error}"))?;
    Ok(vmm)
}

/// The pagemap proof (optional): the rounds proof on a VM restored from a file that takes its
/// written pages from pagemap, and a paused VM's start of the dirty log. A probe guest booted on
/// `kernel` with tracking on is paused and snapshotted into `dir`; a second VMM, lent its pagemap,
/// loads it with tracking on and runs it, and its harvest (which scans pagemap and moves the VM to
/// the dirty log) reads back; a third loads it paused on pagemap and moves it to the dirty log.
/// Answers what it found, or why it fails. Every VMM and the proof's files are gone before it
/// answers.
pub fn pagemap(
    binary: &Path,
    kernel: &Path,
    tools: Option<&Path>,
    dir: &Path,
    runtime: &Handle,
) -> Result<String, String> {
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    clear(dir);
    let answer = (|| {
        {
            let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)
                .map_err(|error| format!("the proof's VMM did not start: {error}"))?;
            let vsock = ApiCall::Vsock(Vsock {
                guest_cid: DEVICE_PROOF_CID,
                uds_path: dir.join("proof-a.vsock").display().to_string(),
            });
            boot_probe_guest(&vmm, &probe_guest_calls(kernel, tools, true, vec![vsock]))?;
            std::thread::sleep(DEVICE_PROOF_RUN);
            ProofVm { vmm: &vmm, dir }.pause()?;
            let snapshot = ApiCall::SnapshotCreate(SnapshotCreate {
                snapshot_type: SnapshotType::Diff,
                snapshot_path: dir.join("proof.vmstate").display().to_string(),
                mem_file_path: dir.join("proof.memory").display().to_string(),
                sync_snapshot_files: false,
                mem_file_offset: None,
                mem_file_direct: false,
                mem_file_skip_zero: false,
            });
            vmm.client
                .call(&snapshot, &[], REQUEST_BOUND * 4)
                .map_err(|error| format!("snapshot: {error}"))?;
        }
        let found = {
            let vmm = restored_on_pagemap(binary, dir, runtime, "proof-b.vsock", true)?;
            one_harvest(&vmm, dir, ROUND_RUN)?
        };
        let vmm = restored_on_pagemap(binary, dir, runtime, "proof-c.vsock", false)?;
        let log = ApiCall::WrittenPages(WrittenPages {
            source: WrittenPagesSource::DirtyLog,
        });
        vmm.client
            .call(&log, &[], REQUEST_BOUND)
            .map_err(|error| format!("a paused VM's start of the dirty log: {error}"))?;
        Ok(format!(
            "on pagemap, {found}; a paused VM on pagemap starts the dirty log"
        ))
    })();
    clear(dir);
    answer
}

#[cfg(test)]
#[path = "rounds_proof.test.rs"]
mod tests;
