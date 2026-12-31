//! The probes: what the running kernel, its devices and the node's binaries answer.
//!
//! A feature is judged by a probe of the running kernel, never by its release number. Each probe
//! is a Linux function; off Linux every probe answers "absent: not Linux". A feature whose proof
//! needs the crate that uses it (a VMM booted, a namespace built) takes that proof as an input
//! ([`HostProber::with_proof`]) after the kernel precondition this crate checks.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use crate::capability::{HostCapability, ProbeSource};
use crate::decision::ProbeOutcome;
use crate::doctor::HostLines;

mod command;
pub(crate) mod judge;
#[cfg(target_os = "linux")]
mod linux;

pub use judge::{Access, VmmAccount};

/// What answers a capability's probe.
pub trait Prober {
    /// Probes `capability` once.
    fn probe(&self, capability: HostCapability) -> ProbeOutcome;

    /// What the operator should know that refuses nothing: the doctor prints it.
    fn warnings(&self) -> Vec<String> {
        Vec::new()
    }

    /// What the host says of itself that no check judges.
    fn host_lines(&self) -> HostLines {
        HostLines::default()
    }

    /// The kernel precondition of `capability`, probed before its proof is taken: a crate that
    /// proves a capability asks it first, so a host without the precondition runs no proof.
    /// Present, with nothing to probe, unless the prober knows one.
    fn precondition(&self, capability: HostCapability) -> ProbeOutcome {
        let _ = capability;
        ProbeOutcome::present("no kernel precondition")
    }

    /// Whether `capability` is absent only because the proof that decides it did not run: the
    /// host may well have it.
    fn awaits_proof(&self, capability: HostCapability) -> bool {
        let _ = capability;
        false
    }
}

/// A path a VMM account must be able to use, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathAccess {
    /// The path.
    pub path: PathBuf,
    /// What the account does with it.
    pub access: Access,
}

/// What the host probes need of the node's configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeContext {
    /// The Firecracker binary.
    pub firecracker: PathBuf,
    /// The Cloud Hypervisor binary.
    pub cloud_hypervisor: PathBuf,
    /// Features the Cloud Hypervisor binary must list besides the ones every node build has.
    pub cloud_hypervisor_features: Vec<String>,
    /// `mkfs.erofs`.
    pub mkfs_erofs: PathBuf,
    /// The node's cgroup root.
    pub cgroup_root: PathBuf,
    /// Whether the network profile uses IPv4.
    pub ipv4: bool,
    /// Whether the network profile uses IPv6.
    pub ipv6: bool,
    /// The VMM account, where the node runs its VMMs under one.
    pub vmm_account: Option<VmmAccount>,
    /// The paths the VMM account must be able to use: the binary, the kernel, `/dev/kvm` and
    /// each node directory.
    pub vmm_paths: Vec<PathAccess>,
    /// The longest a binary's probe runs before it is killed.
    pub command_timeout: Duration,
}

impl Default for ProbeContext {
    fn default() -> Self {
        Self {
            firecracker: PathBuf::from("firecracker"),
            cloud_hypervisor: PathBuf::from("cloud-hypervisor"),
            cloud_hypervisor_features: Vec::new(),
            mkfs_erofs: PathBuf::from("mkfs.erofs"),
            cgroup_root: PathBuf::from("/sys/fs/cgroup"),
            ipv4: true,
            ipv6: true,
            vmm_account: None,
            vmm_paths: Vec::new(),
            command_timeout: Duration::from_secs(10),
        }
    }
}

/// The prober of the running host: the kernel and binary probes of this crate, and the proofs
/// the crates that use a feature hand it.
pub struct HostProber {
    context: ProbeContext,
    proofs: BTreeMap<HostCapability, ProbeOutcome>,
    /// The ublk driver's feature word, read once for every ublk capability.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    ublk_word: OnceLock<Result<u64, String>>,
}

impl HostProber {
    /// A prober of the host with `context`.
    pub fn new(context: ProbeContext) -> Self {
        Self {
            context,
            proofs: BTreeMap::new(),
            ublk_word: OnceLock::new(),
        }
    }

    /// The prober with the proof of `capability`, which the crate that uses the feature ran.
    pub fn with_proof(mut self, capability: HostCapability, proof: ProbeOutcome) -> Self {
        self.add_proof(capability, proof);
        self
    }

    /// Hands the prober the proof of `capability`, replacing an earlier one.
    pub fn add_proof(&mut self, capability: HostCapability, proof: ProbeOutcome) {
        self.proofs.insert(capability, proof);
    }

    /// The configuration the probes read.
    pub fn context(&self) -> &ProbeContext {
        &self.context
    }

    #[cfg(target_os = "linux")]
    fn ublk_word(&self) -> Result<u64, String> {
        self.ublk_word.get_or_init(linux::ublk_features).clone()
    }
}

impl Prober for HostProber {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        #[cfg(target_os = "linux")]
        {
            let source = capability.spec().source;
            let kernel = match source {
                ProbeSource::Proof => ProbeOutcome::present("no kernel precondition"),
                ProbeSource::Kernel | ProbeSource::Binary | ProbeSource::KernelAndProof => {
                    linux::probe(self, capability)
                }
            };
            combine(capability, source, kernel, self.proofs.get(&capability))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = capability;
            ProbeOutcome::not_linux()
        }
    }

    fn warnings(&self) -> Vec<String> {
        #[cfg(target_os = "linux")]
        {
            linux::warnings(self)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }

    fn host_lines(&self) -> HostLines {
        #[cfg(target_os = "linux")]
        let kernel = Some(linux::kernel_release());
        #[cfg(not(target_os = "linux"))]
        let kernel = None;
        HostLines {
            kernel,
            meltdown: crate::meltdown_line(),
            kvm_abi: None,
        }
    }

    fn awaits_proof(&self, capability: HostCapability) -> bool {
        let proved = matches!(
            capability.spec().source,
            ProbeSource::Proof | ProbeSource::KernelAndProof
        );
        proved && !self.proofs.contains_key(&capability) && self.precondition(capability).present
    }

    /// The kernel part of a capability's probe alone, whatever proof the prober was handed:
    /// present with nothing to probe for a capability whose answer is its proof alone.
    fn precondition(&self, capability: HostCapability) -> ProbeOutcome {
        #[cfg(target_os = "linux")]
        {
            match capability.spec().source {
                ProbeSource::Proof => ProbeOutcome::present("no kernel precondition"),
                ProbeSource::Kernel | ProbeSource::Binary | ProbeSource::KernelAndProof => {
                    linux::probe(self, capability)
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = capability;
            ProbeOutcome::not_linux()
        }
    }
}

impl fmt::Debug for HostProber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostProber")
            .field("context", &self.context)
            .field("proofs", &self.proofs.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// The answer of a capability from its kernel precondition and the proof handed in: a kernel or
/// binary probe is its own answer; a proof-backed one needs its proof, after its precondition.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn combine(
    capability: HostCapability,
    source: ProbeSource,
    kernel: ProbeOutcome,
    proof: Option<&ProbeOutcome>,
) -> ProbeOutcome {
    let proof = || {
        proof.cloned().unwrap_or_else(|| {
            ProbeOutcome::absent(format!("no proof ran: {}", capability.spec().probe))
        })
    };
    match source {
        ProbeSource::Kernel | ProbeSource::Binary => kernel,
        ProbeSource::Proof => proof(),
        ProbeSource::KernelAndProof => kernel.and(proof()),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
