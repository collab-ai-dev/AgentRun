//! The start-up proofs a node runs as it decides its capabilities, before its driver is composed:
//! each Firecracker capability whose answer is a proof that needs no node host (no VMM account,
//! cgroup leaf or network), run against the binary as its setting asks. The decision takes each
//! answer as what the probe found, so a required capability whose proof fails, and an optional one
//! set `on`, refuse the start; one set `off` is not proved, and `auto` takes the answer.
//!
//! The proofs run at once, each on a thread of its own in a directory of its own. An answer that
//! held is kept per binary, guest kernel, tools drive and host kernel, so a restart takes it
//! without proving it again; one that failed is not kept, and the next start proves it again, so a
//! passing failure (a loaded host, a VMM slow to listen) never keeps a feature off or a node
//! refused past its start.

use std::fs;
use std::path::Path;

use agentrun_capability::{HostCapability, ProbeOutcome, Setting};
use tokio::runtime::Handle;

use crate::proofs::{self, KeptProof, LoopDevice, MemoryRunsAnswer};
use crate::rounds_proof;

/// The capabilities a node decides at its start by a proof of this crate run before the driver is
/// composed.
pub const START_PROOFS: [HostCapability; 9] = [
    HostCapability::FirecrackerTapQueue,
    HostCapability::FirecrackerMemoryRuns,
    HostCapability::FirecrackerDiscard,
    HostCapability::FirecrackerDirectIo,
    HostCapability::FirecrackerReadAdvice,
    HostCapability::FirecrackerRounds,
    HostCapability::FirecrackerPagemap,
    HostCapability::FirecrackerPmemDevice,
    HostCapability::LowerDax,
];

/// The size of the direct I/O proof's loop device.
const DIRECT_IO_PROOF_BYTES: u64 = 1 << 20;

/// What the start-up proofs run with.
#[derive(Clone, Copy, Debug)]
pub struct ProofInputs<'a> {
    /// The Firecracker binary.
    pub binary: &'a Path,
    /// The guest kernel the proofs that boot a guest boot; without one they do not run.
    pub kernel: Option<&'a Path>,
    /// The tools drive a booted guest takes as its root, where the node names one.
    pub tools: Option<&'a Path>,
    /// The directory the proofs work in and keep their answers in.
    pub dir: &'a Path,
    /// The runtime the proofs' API exchanges run on.
    pub runtime: &'a Handle,
    /// Makes a TAP queue of the MTU given, which the TAP queue proof lends its VM; without one
    /// that proof cannot run.
    pub tap_queue: Option<TapQueueMaker>,
}

/// Makes a TAP queue of an MTU, touching no namespace of the node; answers why it cannot.
pub type TapQueueMaker = fn(u32) -> Result<std::os::fd::OwnedFd, String>;

/// The MTU of the TAP queue proof's TAP.
const TAP_PROOF_MTU: u32 = 1_500;

/// One proof and the capabilities its answer decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    TapQueue,
    MemoryRuns,
    Discard,
    DirectIo,
    ReadAdvice,
    Rounds,
    Pagemap,
    PmemDevice,
}

impl Proof {
    const ALL: [Proof; 8] = [
        Proof::TapQueue,
        Proof::MemoryRuns,
        Proof::Discard,
        Proof::DirectIo,
        Proof::ReadAdvice,
        Proof::Rounds,
        Proof::Pagemap,
        Proof::PmemDevice,
    ];

    /// The proof's name: its directory and its kept answer's file stem.
    const fn name(self) -> &'static str {
        match self {
            Proof::TapQueue => "tap-queue",
            Proof::MemoryRuns => "memory-runs",
            Proof::Discard => "discard",
            Proof::DirectIo => "direct-io",
            Proof::ReadAdvice => "read-advice",
            Proof::Rounds => "rounds",
            Proof::Pagemap => "pagemap",
            // Named after what it runs: a guest from a read-only pmem device mounted with DAX.
            // An answer kept under an earlier proof's name is not read.
            Proof::PmemDevice => "pmem-dax",
        }
    }

    /// The capabilities its answer decides: the pmem device proof's guest runs from a read-only
    /// pmem device mounted with DAX, which is what a lower layer as DAX, and a served image as
    /// pmem, ask of the VMM and its host.
    const fn capabilities(self) -> &'static [HostCapability] {
        match self {
            Proof::TapQueue => &[HostCapability::FirecrackerTapQueue],
            Proof::MemoryRuns => &[HostCapability::FirecrackerMemoryRuns],
            Proof::Discard => &[HostCapability::FirecrackerDiscard],
            Proof::DirectIo => &[HostCapability::FirecrackerDirectIo],
            Proof::ReadAdvice => &[HostCapability::FirecrackerReadAdvice],
            Proof::Rounds => &[HostCapability::FirecrackerRounds],
            Proof::Pagemap => &[HostCapability::FirecrackerPagemap],
            Proof::PmemDevice => &[
                HostCapability::FirecrackerPmemDevice,
                HostCapability::LowerDax,
            ],
        }
    }

    /// Whether the proof boots a guest, and so needs the guest kernel.
    const fn boots(self) -> bool {
        matches!(self, Proof::Rounds | Proof::Pagemap | Proof::PmemDevice)
    }

    /// Whether the proof boots a guest where the node names a kernel, and does less without
    /// one: a required proof never refuses a node for want of a kernel to prove on.
    const fn boots_where_it_can(self) -> bool {
        matches!(self, Proof::TapQueue)
    }
}

/// Whether `wanted` asks the proof of `capability`: it names it, and, where the capability is
/// optional, with a setting (else its default) that is not `off`. A required capability is
/// always proved, whatever setting it is named with.
pub fn asks_proof(
    wanted: &[(HostCapability, Option<Setting>)],
    capability: HostCapability,
) -> bool {
    wanted.iter().any(|(named, setting)| {
        *named == capability
            && match capability.spec().default_setting() {
                Some(default) => setting.unwrap_or(default) != Setting::Off,
                None => true,
            }
    })
}

/// Runs, at once, the proof of each capability of [`START_PROOFS`] that `wanted` asks, after the
/// kernel precondition `precondition` finds of each of its capabilities, and answers what each
/// found for each capability `wanted` asks. A capability whose precondition is absent answers the
/// precondition's finding and its proof does not run.
pub fn prove(
    inputs: &ProofInputs<'_>,
    wanted: &[(HostCapability, Option<Setting>)],
    precondition: &(dyn Fn(HostCapability) -> ProbeOutcome + Sync),
) -> Vec<(HostCapability, ProbeOutcome)> {
    let asked: Vec<Proof> = Proof::ALL
        .into_iter()
        .filter(|proof| {
            proof
                .capabilities()
                .iter()
                .any(|capability| asks_proof(wanted, *capability))
        })
        .collect();
    let answers: Vec<(Proof, ProbeOutcome)> = std::thread::scope(|scope| {
        let running: Vec<_> = asked
            .iter()
            .map(|&proof| {
                (
                    proof,
                    scope.spawn(move || kept_or_proved(inputs, proof, precondition)),
                )
            })
            .collect();
        running
            .into_iter()
            .map(|(proof, thread)| {
                let found = thread.join().unwrap_or_else(|_| {
                    ProbeOutcome::absent(format!("the {} proof's thread failed", proof.name()))
                });
                (proof, found)
            })
            .collect()
    });
    answers
        .into_iter()
        .flat_map(|(proof, found)| {
            proof
                .capabilities()
                .iter()
                .filter(|capability| asks_proof(wanted, **capability))
                .map(move |capability| (*capability, found.clone()))
        })
        .collect()
}

/// The key a proof's answer is kept under: the binary, and for a proof that boots a guest the
/// guest kernel and the tools drive, each by path, size and modification time; then the host
/// kernel's release and version, so a replaced file or a new host kernel is proved again.
fn answer_key(inputs: &ProofInputs<'_>, kernel: Option<&Path>) -> std::io::Result<String> {
    let mut files = vec![inputs.binary];
    if let Some(kernel) = kernel {
        files.push(kernel);
        files.extend(inputs.tools);
    }
    let mut key = proofs::files_key(&files)?;
    for file in ["/proc/sys/kernel/osrelease", "/proc/sys/kernel/version"] {
        key.push_str(fs::read_to_string(file).unwrap_or_default().trim());
        key.push(';');
    }
    Ok(key)
}

/// The answer of `proof`: its kernel precondition where absent, the answer kept for the same
/// files where one held, else the proof run now (and kept where it holds).
fn kept_or_proved(
    inputs: &ProofInputs<'_>,
    proof: Proof,
    precondition: &(dyn Fn(HostCapability) -> ProbeOutcome + Sync),
) -> ProbeOutcome {
    for capability in proof.capabilities() {
        let found = precondition(*capability);
        if !found.present {
            return found;
        }
    }
    let kernel = match (proof.boots(), inputs.kernel) {
        (false, kernel) if proof.boots_where_it_can() => kernel,
        (false, _) => None,
        (true, Some(kernel)) => Some(kernel),
        (true, None) => {
            return ProbeOutcome::absent("no proof ran: vmm.firecracker.kernel names no kernel");
        }
    };
    let key = match answer_key(inputs, kernel) {
        Ok(key) => key,
        Err(error) => {
            return ProbeOutcome::absent(format!(
                "no proof ran: the binary, kernel or tools drive is unreadable: {error}"
            ));
        }
    };
    let file = inputs.dir.join(format!("{}.json", proof.name()));
    if let Some(kept) = proofs::kept_answer(&file, &key)
        && kept.proved
    {
        return ProbeOutcome::present(format!("kept: {}", kept.found));
    }
    let work = inputs.dir.join(proof.name());
    let found = match fs::create_dir_all(&work) {
        Ok(()) => run(inputs, proof, kernel, &work),
        Err(error) => ProbeOutcome::absent(format!("{}: {error}", work.display())),
    };
    let _ = fs::remove_dir_all(&work);
    if found.present {
        let kept = KeptProof {
            key,
            proved: true,
            found: found.found.clone(),
        };
        if let Err(error) = proofs::keep_answer(&file, &kept) {
            tracing::warn!(proof = proof.name(), %error, "a proof's answer is not kept");
        }
    }
    found
}

/// Runs `proof` in `work`; `kernel` is the guest kernel of a proof that boots one.
fn run(inputs: &ProofInputs<'_>, proof: Proof, kernel: Option<&Path>, work: &Path) -> ProbeOutcome {
    let (binary, runtime) = (inputs.binary, inputs.runtime);
    let verdict = |answer: Result<String, String>| match answer {
        Ok(found) => ProbeOutcome::present(found),
        Err(why) => ProbeOutcome::absent(why),
    };
    let held = |answer: crate::error::Result<bool>, holds: &str, fails: &str| match answer {
        Ok(true) => ProbeOutcome::present(holds),
        Ok(false) => ProbeOutcome::absent(fails),
        Err(error) => ProbeOutcome::absent(error.to_string()),
    };
    let booted = |prove: &dyn Fn(&Path) -> Result<String, String>| match kernel {
        Some(kernel) => verdict(prove(kernel)),
        None => ProbeOutcome::absent("no proof ran: vmm.firecracker.kernel names no kernel"),
    };
    match proof {
        Proof::TapQueue => verdict((|| {
            let make = inputs
                .tap_queue
                .ok_or("no proof ran: this node makes no TAP queue")?;
            let queue = make(TAP_PROOF_MTU)?;
            proofs::tap_queue(
                binary,
                kernel,
                inputs.tools,
                work,
                std::os::fd::AsFd::as_fd(&queue),
                runtime,
            )
        })()),
        Proof::MemoryRuns => match proofs::memory_runs(binary, work, runtime) {
            Ok(MemoryRunsAnswer::RefusedTheFile(fault)) => ProbeOutcome::present(format!(
                "a load of a missing state file with mem_runs: [] is refused for its file: {fault}"
            )),
            Ok(MemoryRunsAnswer::RefusedTheField(fault)) => {
                ProbeOutcome::absent(format!("the binary refuses the mem_runs field: {fault}"))
            }
            Err(error) => ProbeOutcome::absent(error.to_string()),
        },
        Proof::Discard => held(
            proofs::discard(binary, work, runtime),
            "a writable Async drive takes discard",
            "the binary refuses a writable Async drive with discard",
        ),
        Proof::DirectIo => direct_io(inputs, work),
        Proof::ReadAdvice => held(
            proofs::read_advice(binary, work, runtime),
            "a VMM keeps random read advice for a load",
            "the binary refuses read advice before a load",
        ),
        Proof::Rounds => {
            booted(&|kernel| rounds_proof::rounds(binary, kernel, inputs.tools, work, runtime))
        }
        Proof::Pagemap => {
            booted(&|kernel| rounds_proof::pagemap(binary, kernel, inputs.tools, work, runtime))
        }
        Proof::PmemDevice => {
            booted(&|kernel| proofs::pmem_device(binary, kernel, inputs.tools, work, runtime))
        }
    }
}

/// The direct I/O proof over a loop device of a 1 MiB file made in `work`.
fn direct_io(inputs: &ProofInputs<'_>, work: &Path) -> ProbeOutcome {
    let backing = work.join("direct-io.img");
    if let Err(error) =
        fs::File::create(&backing).and_then(|file| file.set_len(DIRECT_IO_PROOF_BYTES))
    {
        return ProbeOutcome::absent(format!("{}: {error}", backing.display()));
    }
    let device = match LoopDevice::attach(&backing) {
        Ok(device) => device,
        Err(why) => return ProbeOutcome::absent(why),
    };
    let answer = proofs::direct_io(inputs.binary, work, &device.path, inputs.runtime);
    let path = device.path.display().to_string();
    drop(device);
    match answer {
        Ok(true) => ProbeOutcome::present(format!("a VMM holds the loop drive {path} O_DIRECT")),
        Ok(false) => ProbeOutcome::absent(format!(
            "the VMM holds the loop drive {path} without O_DIRECT"
        )),
        Err(error) => ProbeOutcome::absent(error.to_string()),
    }
}

#[cfg(test)]
#[path = "start_proofs.test.rs"]
mod tests;
