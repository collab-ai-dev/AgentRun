//! The rounds proofs: two harvests of written pages on a probe VM through the requests a running
//! migration's rounds use, the first while the guest runs and the second with it paused, as a
//! handoff takes its rounds and then its stop's last set; and the same on a VM restored from a
//! file that takes its written pages from pagemap, with a paused VM's start of the dirty log.
//!
//! Each harvest lends `round-set/set` in the proof's directory, which is the VMM's working
//! directory, exactly as a round lends it in a run directory. A set reads back where it decodes
//! whole; the two sets of a proof must describe the same slots, cover the guest's memory, and each
//! hold written pages: the probe guest keeps writing its memory while it runs (its timer tick
//! alone writes the kernel's clock), so a harvest that finds nothing did not take the log.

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

/// How long the guest runs between its first harvest and the pause before the second.
pub const ROUND_RUN: Duration = Duration::from_millis(100);
/// The files a proof leaves in its directory, removed before and after it.
const PROOF_FILES: [&str; 5] = [
    "proof.vmstate",
    "proof.memory",
    "proof-a.vsock",
    "proof-b.vsock",
    "proof-c.vsock",
];

/// The verdict of a proof's two harvests over a guest of `memory_bytes`: both sets describe the
/// same slots, which cover the guest's memory, and each holds written pages.
pub fn harvests_verdict(
    first: &DirtySet,
    second: &DirtySet,
    memory_bytes: u64,
) -> Result<String, String> {
    let slots = |set: &DirtySet| -> Vec<(u32, u64, u64, u64)> {
        set.slots
            .iter()
            .map(|slot| (slot.slot, slot.guest_address, slot.size, slot.host_address))
            .collect()
    };
    if first.page_size != second.page_size || slots(first) != slots(second) {
        return Err("the two harvests describe different memory slots".to_owned());
    }
    let covered: u64 = first.slots.iter().map(|slot| slot.size).sum();
    if covered < memory_bytes {
        return Err(format!(
            "the harvests cover {covered} bytes of the guest's {memory_bytes}"
        ));
    }
    let written = |set: &DirtySet| -> u64 { set.slots.iter().map(DirtySlot::written_count).sum() };
    let (before, after) = (written(first), written(second));
    if before == 0 {
        return Err("the first harvest, while the guest ran, holds no written page".to_owned());
    }
    if after == 0 {
        return Err("the second harvest, with the guest paused, holds no written page".to_owned());
    }
    Ok(format!(
        "two harvests of a {} MiB guest read back over {} slots: {before} pages written while it ran, then {after} at its pause",
        memory_bytes >> 20,
        first.slots.len()
    ))
}

/// One harvest on `vmm`, whose working directory is `dir`: lends `round-set/set` there, asks the
/// VMM, and reads the set back.
fn harvest(vmm: &ProofVmm, dir: &Path, which: &str) -> Result<DirtySet, String> {
    let lent = LentSet::prepare(dir, None, &[])
        .map_err(|error| format!("lend round-set/ for the {which} harvest: {error}"))?;
    let call = ApiCall::DirtyPagesHarvest(DirtyBitmap {
        bitmap_path: bitmap_path(),
    });
    let set = vmm
        .client
        .call(&call, &[], REQUEST_BOUND)
        .map_err(|error| format!("the {which} harvest: {error}"))
        .and_then(|_| {
            lent.read()
                .map_err(|error| format!("the {which} harvest's set: {error}"))
        });
    let _ = lent.remove();
    set
}

/// Pauses the VM of `vmm`.
fn pause(vmm: &ProofVmm) -> Result<(), String> {
    vmm.client
        .call(&ApiCall::PatchVm(VmRunState::Paused), &[], REQUEST_BOUND)
        .map(drop)
        .map_err(|error| format!("pause: {error}"))
}

/// Two harvests on the running VM of `vmm`: one after `run`, then one after the guest ran
/// [`ROUND_RUN`] more and was paused.
fn two_harvests(vmm: &ProofVmm, dir: &Path, run: Duration) -> Result<String, String> {
    std::thread::sleep(run);
    let first = harvest(vmm, dir, "first")?;
    std::thread::sleep(ROUND_RUN);
    pause(vmm)?;
    let second = harvest(vmm, dir, "second")?;
    harvests_verdict(&first, &second, DEVICE_PROOF_MEM_MIB << 20)
}

fn clear(dir: &Path) {
    for name in PROOF_FILES {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir_all(dir.join(crate::rounds::ROUND_SET_DIR));
}

/// The rounds proof (optional): a guest of one vCPU and 128 MiB booted on `kernel` (with the tools
/// drive `tools` as its root where the node names one) with dirty page tracking on; two harvests
/// of it, the first while it runs and the second with it paused, read back. Answers what it found,
/// or why it fails. The VMM and the proof's files are gone before it answers.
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
        two_harvests(&vmm, dir, DEVICE_PROOF_RUN)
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
/// loads it with tracking on and runs it, and its two harvests (the first scans pagemap and moves
/// the VM to the log) read back; a third loads it paused on pagemap and moves it to the dirty log.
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
            pause(&vmm)?;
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
            two_harvests(&vmm, dir, ROUND_RUN)?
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
