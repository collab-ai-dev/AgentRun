//! The driver's settings: the node's choices, the features its start decided, and the facts of
//! the binary it probed.

use std::fmt;
use std::path::PathBuf;
use std::process::Command;

use agentrun_capability::{HostCapabilities, HostCapability};
use agentrun_vmm_driver::jail::cgroup::MemoryOverhead;
use agentrun_vmm_driver::proofs::firecracker_proofs;
use agentrun_vmm_driver::timeouts::Timeouts;
use agentrun_vmm_ir::{HostPath, HostProofs, IoEngine, KvmAbiClass, OwnerKey};
use tokio::runtime::Handle;

use crate::error::{FirecrackerError, Result};

/// The snapshot state format the pinned Firecracker writes with the changes.
pub const STATE_FORMAT: (u64, u64) = (14, 0);
/// The default `vmm.firecracker.guest_disk_read_ahead_kib`.
pub const DEFAULT_READ_AHEAD_KIB: u32 = 1024;
/// The default `vmm.firecracker.disk_queues`.
pub const DEFAULT_DISK_QUEUES: u16 = 4;
/// The default `burst_restores_at`.
pub const DEFAULT_BURST_RESTORES_AT: u32 = 10;
/// The flags every node VMM starts with.
pub const REQUIRED_FLAGS: [&str; 3] = ["--enable-pci", "--create-vm-ahead", "--threads-ahead"];
/// The process flag of direct I/O on host block devices.
pub const DIRECT_IO_FLAG: &str = "--direct-io-block-devices";
/// The flag that leaves the host's huge pages whole in what a guest gives back.
pub const GIVEN_BACK_HUGE_PAGES_FLAG: &str = "--given-back-huge-pages";

/// How a capture writes the guest's memory (`vmm.capture_writes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureWrites {
    /// `O_DIRECT`, at most 16 MiB a write: the leaf holds no page cache of the capture.
    Direct,
    /// Through the page cache: the leaf's limit is raised by the guest's memory for the capture.
    Buffered,
}

/// What the node's start decided of the optional Firecracker changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeFeatures {
    /// The engine of raw drives: `Async` where `io_uring` was decided.
    pub io_engine: IoEngine,
    /// `--direct-io-block-devices`.
    pub direct_io_block_devices: bool,
    /// Writable drives offer discard and write-zeroes.
    pub discard: bool,
    /// Dirty page rounds.
    pub rounds: bool,
    /// A VM restored from a file takes its written pages from pagemap.
    pub pagemap: bool,
    /// The memory read advice of restore bursts.
    pub read_advice: bool,
    /// The proofs of the features offered only after them.
    pub proofs: HostProofs,
}

impl NodeFeatures {
    /// The features of a node's decided capabilities.
    pub fn from_capabilities(capabilities: &HostCapabilities) -> Self {
        let on = |capability| capabilities.is_enabled(capability);
        NodeFeatures {
            io_engine: if on(HostCapability::FirecrackerIoUring) {
                IoEngine::Async
            } else {
                IoEngine::Sync
            },
            direct_io_block_devices: on(HostCapability::FirecrackerDirectIo),
            discard: on(HostCapability::FirecrackerDiscard),
            rounds: on(HostCapability::FirecrackerRounds),
            pagemap: on(HostCapability::FirecrackerPagemap),
            read_advice: on(HostCapability::FirecrackerReadAdvice),
            proofs: firecracker_proofs(capabilities),
        }
    }

    /// A node with no optional feature: synchronous drives, the dirty log, no rounds.
    pub const fn minimal() -> Self {
        NodeFeatures {
            io_engine: IoEngine::Sync,
            direct_io_block_devices: false,
            discard: false,
            rounds: false,
            pagemap: false,
            read_advice: false,
            proofs: HostProofs {
                vcpu_cgroup: false,
                memory_grow: false,
                memory_shrink: false,
                memory_device: false,
                pmem_over_served_device: false,
                pager: false,
            },
        }
    }
}

/// What the node's start probed of the binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryFacts {
    /// The version the binary reports.
    pub version: String,
    /// The snapshot state format (major, minor).
    pub state_format: (u64, u64),
    /// The flags its `--help` names.
    pub flags: Vec<String>,
}

impl BinaryFacts {
    /// The facts of the pinned binary with the changes, for a node whose start proved them.
    pub fn pinned(version: impl Into<String>) -> Self {
        let mut flags: Vec<String> = REQUIRED_FLAGS.iter().map(|f| (*f).to_string()).collect();
        flags.push(DIRECT_IO_FLAG.to_string());
        BinaryFacts {
            version: version.into(),
            state_format: STATE_FORMAT,
            flags,
        }
    }

    /// Probes a binary: `--version`, `--snapshot-version` and `--help`.
    pub fn probe(binary: &std::path::Path) -> Result<Self> {
        let run = |flag: &str| -> Result<String> {
            let output = Command::new(binary)
                .arg(flag)
                .env_clear()
                .output()
                .map_err(|error| {
                    FirecrackerError::host(format!("{} {flag}", binary.display()), error)
                })?;
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            Ok(text)
        };
        let version = parse_version(&run("--version")?)
            .ok_or_else(|| FirecrackerError::refused("the binary's --version names no version"))?;
        let state_format = parse_state_format(&run("--snapshot-version")?).ok_or_else(|| {
            FirecrackerError::refused("the binary's --snapshot-version names no state format")
        })?;
        let flags = parse_flags(&run("--help")?);
        Ok(BinaryFacts {
            version,
            state_format,
            flags,
        })
    }

    /// The required flags the binary's `--help` does not name: a node refuses such a binary.
    pub fn missing_flags(&self) -> Vec<&'static str> {
        REQUIRED_FLAGS
            .iter()
            .copied()
            .filter(|flag| !self.flags.iter().any(|f| f == flag))
            .collect()
    }

    /// Whether the binary names a flag.
    pub fn names(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }
}

/// The first `v?<digits>.<digits>...` word of a `--version` text.
pub fn parse_version(text: &str) -> Option<String> {
    text.split_ascii_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| {
            let mut parts = word.split('.');
            matches!(
                (parts.next(), parts.next()),
                (Some(a), Some(b)) if !a.is_empty()
                    && a.bytes().all(|c| c.is_ascii_digit())
                    && b.bytes().take_while(u8::is_ascii_digit).count() > 0
            )
        })
        .map(str::to_string)
}

/// The (major, minor) of a `--snapshot-version` text such as `v14.0.0`.
pub fn parse_state_format(text: &str) -> Option<(u64, u64)> {
    let word = parse_version(text)?;
    let mut parts = word.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor: String = parts
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    Some((major, minor.parse().ok()?))
}

/// The long flags a `--help` text names.
pub fn parse_flags(text: &str) -> Vec<String> {
    let mut flags: Vec<String> = text
        .split(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | '[' | ']' | '=' | '<'))
        .filter(|word| word.starts_with("--") && word.len() > 2)
        .map(|word| {
            word.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .to_string()
        })
        .collect();
    flags.sort();
    flags.dedup();
    flags
}

/// The driver's settings.
#[derive(Clone)]
pub struct FirecrackerConfig {
    /// The node's system directory: `vms/` is under it.
    pub system_dir: PathBuf,
    /// The Firecracker binary.
    pub binary: PathBuf,
    /// Firecracker's CPU template helper, where the node has a template catalog.
    pub template_helper: Option<PathBuf>,
    /// The node's owner key, which verifies the claims discovery reads.
    pub owner_key: OwnerKey,
    /// The host CPU identity a node with no catalog names its template by.
    pub host_cpu_identity: Vec<u8>,
    pub facts: BinaryFacts,
    /// The host's KVM ABI class.
    pub kvm_abi: KvmAbiClass,
    /// What the state of the node's guests is marked with beside the VMM's format; none for
    /// Linux guests.
    pub guest_mark: Option<String>,
    pub features: NodeFeatures,
    /// The node's dirty-page tracking (`snapshot.mode = soft-dirty`); a layered memory always
    /// tracks.
    pub track_dirty_pages: bool,
    pub capture_writes: CaptureWrites,
    /// `vmm.firecracker.guest_disk_read_ahead_kib`: a multiple of 8 from 128 to 8,192.
    pub guest_disk_read_ahead_kib: u32,
    /// `vmm.firecracker.disk_queues`.
    pub disk_queues: u16,
    /// `burst_restores_at`: 0 turns the read advice off.
    pub burst_restores_at: u32,
    /// The node's empty network namespace, which every VMM runs in.
    pub netns_path: HostPath,
    pub timeouts: Timeouts,
    pub overhead: MemoryOverhead,
    /// The node's async runtime, on which the API exchanges and exit watches run.
    pub runtime: Handle,
}

impl FirecrackerConfig {
    /// Checks the settings together.
    pub fn check(&self) -> Result<()> {
        let kib = self.guest_disk_read_ahead_kib;
        if !(128..=8192).contains(&kib) || !kib.is_multiple_of(8) {
            return Err(FirecrackerError::refused(format!(
                "guest_disk_read_ahead_kib {kib} is not a multiple of 8 from 128 to 8,192"
            )));
        }
        if self.disk_queues == 0 {
            return Err(FirecrackerError::refused("disk_queues is 0"));
        }
        let missing = self.facts.missing_flags();
        if !missing.is_empty() {
            return Err(FirecrackerError::refused(format!(
                "the binary's --help does not name {}",
                missing.join(", ")
            )));
        }
        if self.features.direct_io_block_devices && !self.facts.names(DIRECT_IO_FLAG) {
            return Err(FirecrackerError::refused(format!(
                "direct I/O is on and the binary does not name {DIRECT_IO_FLAG}"
            )));
        }
        Ok(())
    }

    /// The optimal I/O size every drive tells the guest, in 4096-byte blocks: half the guest's
    /// read-ahead.
    pub fn opt_io_blocks(&self) -> u32 {
        (self.guest_disk_read_ahead_kib << 9) / 4096
    }
}

impl fmt::Debug for FirecrackerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FirecrackerConfig")
            .field("system_dir", &self.system_dir)
            .field("binary", &self.binary)
            .field("facts", &self.facts)
            .field("kvm_abi", &self.kvm_abi)
            .field("features", &self.features)
            .field("track_dirty_pages", &self.track_dirty_pages)
            .field("capture_writes", &self.capture_writes)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
