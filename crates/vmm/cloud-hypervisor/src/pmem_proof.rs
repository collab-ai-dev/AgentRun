//! The pmem (DAX) start-up proof on Cloud Hypervisor: whether a guest runs programs from a
//! read-only pmem device mounted with DAX, the way the node attaches a template's overlay lowers
//! where it decides `lower_dax`.
//!
//! The proof boots the node's kernel with the tools drive as a read-only pmem device
//! (`discard_writes`, as every lower is), mounted with `dax=always`. The guest's init, a shell
//! of the tools drive run from that device, runs one more program from it and has the shell
//! compute a mark it prints on the serial console. Cloud Hypervisor resets a guest that reboots
//! rather than ending, so the proof reads the mark and ends the VMM itself. A host whose KVM
//! cannot run a program from a read-only DAX mapping prints no mark, and the node falls back to
//! block lowers rather than losing its guests.
//!
//! The answer is kept per binary, kernel, tools drive and host kernel: a restart proves again
//! only what failed or changed.

use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agentrun_capability::{HostCapability, ProbeOutcome};
use agentrun_vmm_driver::proofs::{
    KeptProof, every_pmem_guest, host_answer_key, keep_answer, kept_answer,
};

/// The capabilities Cloud Hypervisor proves before its driver is composed.
pub const START_PROOFS: [HostCapability; 1] = [HostCapability::LowerDax];

/// How long the proof's guest has to boot and print its mark.
pub const PMEM_PROOF_RUN: Duration = Duration::from_secs(30);
/// The proof guest's memory, in MiB.
const PMEM_PROOF_MEM_MIB: u32 = 256;
/// The mark the guest's shell computes and prints: never a literal of its command line, so only
/// a shell that ran from the device prints it.
pub const MARK: &str = "agentrun-pmem-42";
/// How often the serial console is read for the mark.
const POLL: Duration = Duration::from_millis(20);
/// The proof guest's command line: its console on the serial port, a kernel that stops at a
/// panic (its init exits) rather than rebooting, the read-only pmem device as its root mounted
/// with DAX, and as init a shell of the device that runs another of its programs and prints the
/// mark it computes.
pub const BOOT_ARGS: &str = "console=ttyS0 quiet panic=0 root=/dev/pmem0 ro rootfstype=erofs \
     rootflags=dax=always init=/agentrun/bin/sh -- -c \
     \"/agentrun/bin/cat /agentrun/bin/busybox >/dev/null && echo agentrun-pmem-$((6*7))\"";
/// The file the proof's answer is kept in, under the proofs directory.
pub const KEPT_FILE: &str = "pmem-dax.json";
/// The proof's work directory, under the proofs directory; removed once it answers.
const WORK_DIR: &str = "pmem-dax";

/// Whether the serial console's text holds the guest's mark.
pub fn marked(text: &str) -> bool {
    text.contains(MARK)
}

/// What the proof is run with: the node file's Cloud Hypervisor binary and kernel, its tools
/// drive, and the directory proofs keep their answers in.
#[derive(Clone, Copy, Debug)]
pub struct PmemInputs<'a> {
    pub binary: Option<&'a Path>,
    pub kernel: Option<&'a Path>,
    pub tools: Option<&'a Path>,
    pub dir: &'a Path,
}

/// The proof's answer for `lower_dax`: why it cannot run where a file is not named, the answer
/// kept for the same files where one held, else the proof run now (and kept where it holds).
pub fn prove(inputs: &PmemInputs<'_>) -> ProbeOutcome {
    let Some(binary) = inputs.binary else {
        return ProbeOutcome::absent("no proof ran: vmm.cloud_hv.binary names no binary");
    };
    let Some(kernel) = inputs.kernel else {
        return ProbeOutcome::absent("no proof ran: vmm.cloud_hv.kernel names no kernel");
    };
    let Some(tools) = inputs.tools else {
        return ProbeOutcome::absent(
            "no proof ran: vmm.tools_drive names no tools drive for a guest to run from a pmem \
             device",
        );
    };
    let key = match host_answer_key(&[binary, kernel, tools]) {
        Ok(key) => key,
        Err(error) => {
            return ProbeOutcome::absent(format!(
                "no proof ran: the binary, kernel or tools drive is unreadable: {error}"
            ));
        }
    };
    let file = inputs.dir.join(KEPT_FILE);
    if let Some(kept) = kept_answer(&file, &key)
        && kept.proved
    {
        return ProbeOutcome::present(format!("kept: {}", kept.found));
    }
    let work = inputs.dir.join(WORK_DIR);
    let answer = pmem_device(binary, kernel, tools, &work);
    let _ = fs::remove_dir_all(&work);
    match answer {
        Ok(found) => {
            let kept = KeptProof {
                key,
                proved: true,
                found: found.clone(),
            };
            if let Err(error) = keep_answer(&file, &kept) {
                tracing::warn!(%error, "the pmem proof's answer is not kept");
            }
            ProbeOutcome::present(found)
        }
        Err(why) => ProbeOutcome::absent(why),
    }
}

/// The proof itself: several VMMs of `binary` at once, each in a directory of its own under
/// `dir`, boot `kernel` from the tools drive `tools` as a read-only pmem device mounted with DAX,
/// and each guest prints its mark within [`PMEM_PROOF_RUN`]. Answers what it found, or why it
/// fails; the VMMs are gone before it answers.
pub fn pmem_device(
    binary: &Path,
    kernel: &Path,
    tools: &Path,
    dir: &Path,
) -> Result<String, String> {
    every_pmem_guest(dir, |dir| pmem_guest(binary, kernel, tools, dir))
}

/// One guest of the proof, in `dir`.
fn pmem_guest(binary: &Path, kernel: &Path, tools: &Path, dir: &Path) -> Result<String, String> {
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let serial = dir.join("serial.log");
    let log = dir.join("vmm.log");
    let started = Instant::now();
    let child = Command::new(binary)
        .arg("--kernel")
        .arg(kernel)
        .arg("--cmdline")
        .arg(BOOT_ARGS)
        .arg("--cpus")
        .arg("boot=1")
        .arg("--memory")
        .arg(format!("size={PMEM_PROOF_MEM_MIB}M"))
        .arg("--pmem")
        .arg(format!("file={},discard_writes=on", tools.display()))
        .arg("--serial")
        .arg(format!("file={}", serial.display()))
        .arg("--console")
        .arg("off")
        .arg("--log-file")
        .arg(&log)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("the proof's VMM did not start: {error}"))?;
    let mut vmm = Ended(child);
    let deadline = started + PMEM_PROOF_RUN;
    loop {
        if fs::read(&serial).is_ok_and(|text| marked(&String::from_utf8_lossy(&text))) {
            return Ok(format!(
                "a guest ran programs from a read-only pmem device mounted with DAX and printed \
                 its mark {} ms after its VMM started",
                started.elapsed().as_millis()
            ));
        }
        if let Ok(Some(status)) = vmm.0.try_wait() {
            return Err(format!(
                "the VMM ended with {status} before its guest printed its mark from a read-only \
                 pmem device mounted with DAX{}",
                log_tail(&log)
            ));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "the guest printed no mark within {} s of its boot from a read-only pmem device \
                 mounted with DAX{}",
                PMEM_PROOF_RUN.as_secs(),
                log_tail(&log)
            ));
        }
        std::thread::sleep(POLL);
    }
}

/// The last lines of the VMM's log, where it wrote one.
fn log_tail(log: &Path) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().rev().take(3).collect();
    if lines.is_empty() {
        return String::new();
    }
    let tail: Vec<&str> = lines.into_iter().rev().collect();
    format!("; its log ends: {}", tail.join(" | "))
}

/// The proof's VMM, killed and reaped when the proof answers.
struct Ended(Child);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
#[path = "pmem_proof.test.rs"]
mod tests;
