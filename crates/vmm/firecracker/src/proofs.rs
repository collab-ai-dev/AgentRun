//! The start-up proofs a node asks of its Firecracker binary that need no guest, each against the
//! binary itself, never its version string: the data runs of a load (required), the discard of an
//! `Async` drive and the direct I/O of a host block device (optional). Each starts a VMM of its own
//! in a directory the caller owns and ends it before it answers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tokio::runtime::Handle;

use crate::api::model::{
    Drive, DriveEngine, HugePages, MemBackend, MemBackendType, SnapshotLoad, Topology,
    VsockOverride,
};
use crate::api::{ApiCall, ApiClient};
use crate::error::{FirecrackerError, Result};

/// How long a proof's VMM has to listen.
const LISTEN_WAIT: Duration = Duration::from_secs(2);
/// The bound of a proof's request.
const REQUEST_BOUND: Duration = Duration::from_secs(5);
/// `O_DIRECT` in a `flags:` line of `/proc/<pid>/fdinfo` (octal).
#[cfg(target_arch = "aarch64")]
const O_DIRECT_FLAG: u64 = 0o200000;
#[cfg(not(target_arch = "aarch64"))]
const O_DIRECT_FLAG: u64 = 0o40000;

/// A VMM started for a proof, killed when dropped.
#[derive(Debug)]
struct ProofVmm {
    child: Child,
    client: ApiClient,
}

impl ProofVmm {
    fn start(binary: &Path, dir: &Path, flags: &[&str], runtime: &Handle) -> Result<Self> {
        let socket = dir.join("proof.sock");
        let _ = fs::remove_file(&socket);
        let child = Command::new(binary)
            .arg("--api-sock")
            .arg(&socket)
            .args(["--id", "proof"])
            .args(flags)
            .env_clear()
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                FirecrackerError::host(format!("start {}", binary.display()), error)
            })?;
        let mut vmm = ProofVmm {
            child,
            client: ApiClient::new(socket.clone(), runtime.clone()),
        };
        let deadline = Instant::now() + LISTEN_WAIT;
        while std::os::unix::net::UnixStream::connect(&socket).is_err() {
            if Instant::now() > deadline || vmm.child.try_wait().ok().flatten().is_some() {
                return Err(FirecrackerError::refused(format!(
                    "the proof's VMM ({}) did not listen on {}",
                    binary.display(),
                    socket.display()
                )));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(vmm)
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for ProofVmm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The answer of the data runs proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryRunsAnswer {
    /// The VMM took the field and refused the missing state file: it knows `mem_runs`.
    RefusedTheFile(String),
    /// The VMM refused the request for its field: it does not know `mem_runs`.
    RefusedTheField(String),
}

/// The data runs proof (required): a VMM asked to load a missing state file with `mem_runs: []`
/// refuses the file, not the field.
pub fn memory_runs(binary: &Path, dir: &Path, runtime: &Handle) -> Result<MemoryRunsAnswer> {
    let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)?;
    let missing = |name: &str| -> String { dir.join(name).display().to_string() };
    let load = ApiCall::SnapshotLoad(SnapshotLoad {
        snapshot_path: missing("missing.vmstate"),
        mem_backend: MemBackend {
            backend_type: MemBackendType::File,
            backend_path: missing("missing.memory"),
        },
        track_dirty_pages: false,
        resume_vm: false,
        huge_pages: HugePages::None,
        vsock_override: VsockOverride {
            uds_path: missing("missing.vsock"),
        },
        network_overrides: Vec::new(),
        mem_runs: Some(Vec::new()),
    });
    match vmm.client.call(&load, &[], REQUEST_BOUND) {
        Ok(_) => Err(FirecrackerError::refused(
            "a load of a missing state file succeeded",
        )),
        Err(FirecrackerError::Fault { fault, .. }) => {
            if fault.contains("mem_runs") || fault.contains("unknown field") {
                Ok(MemoryRunsAnswer::RefusedTheField(fault))
            } else {
                Ok(MemoryRunsAnswer::RefusedTheFile(fault))
            }
        }
        Err(error) => Err(error),
    }
}

/// The topology of a proof's drive.
const PROOF_TOPOLOGY: Topology = Topology {
    physical_block_exp: 0,
    alignment_offset: 0,
    min_io_size: 0,
    opt_io_size: 128,
};

/// The discard proof (optional): a VMM takes a writable `Async` drive with `discard`; false where
/// it refuses the drive.
pub fn discard(binary: &Path, dir: &Path, runtime: &Handle) -> Result<bool> {
    let backing = dir.join("discard.img");
    fs::File::create(&backing)
        .and_then(|file| file.set_len(1 << 20))
        .map_err(|error| FirecrackerError::host(format!("create {}", backing.display()), error))?;
    let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)?;
    let drive = ApiCall::Drive(Drive {
        drive_id: "proof".into(),
        path_on_host: backing.display().to_string(),
        is_root_device: false,
        is_read_only: false,
        io_engine: DriveEngine::Async,
        rate_limiter: None,
        num_queues: None,
        discard: true,
        blk_size: 4096,
        topology: PROOF_TOPOLOGY,
    });
    let answer = vmm.client.call(&drive, &[], REQUEST_BOUND);
    drop(vmm);
    let _ = fs::remove_file(&backing);
    match answer {
        Ok(_) => Ok(true),
        Err(FirecrackerError::Fault { .. }) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The `flags:` of each descriptor of process `pid` that names `target`.
fn descriptor_flags(pid: u32, target: &Path) -> Vec<u64> {
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| fs::read_link(entry.path()).is_ok_and(|link| link == target))
        .filter_map(|entry| {
            let info = fs::read_to_string(format!(
                "/proc/{pid}/fdinfo/{}",
                entry.file_name().to_string_lossy()
            ))
            .ok()?;
            let line = info.lines().find(|line| line.starts_with("flags:"))?;
            u64::from_str_radix(line.trim_start_matches("flags:").trim(), 8).ok()
        })
        .collect()
}

/// The direct I/O proof (optional): a VMM started with `--direct-io-block-devices`, given
/// `device` (a loop device) as a drive, holds it open with `O_DIRECT`.
pub fn direct_io(binary: &Path, dir: &Path, device: &Path, runtime: &Handle) -> Result<bool> {
    let vmm = ProofVmm::start(
        binary,
        dir,
        &["--enable-pci", "--direct-io-block-devices"],
        runtime,
    )?;
    let drive = ApiCall::Drive(Drive {
        drive_id: "proof".into(),
        path_on_host: device.display().to_string(),
        is_root_device: false,
        is_read_only: true,
        io_engine: DriveEngine::Sync,
        rate_limiter: None,
        num_queues: None,
        discard: false,
        blk_size: 4096,
        topology: PROOF_TOPOLOGY,
    });
    vmm.client.call(&drive, &[], REQUEST_BOUND)?;
    let target: PathBuf = fs::canonicalize(device)
        .map_err(|error| FirecrackerError::host(format!("resolve {}", device.display()), error))?;
    Ok(descriptor_flags(vmm.pid(), &target)
        .iter()
        .any(|flags| flags & O_DIRECT_FLAG != 0))
}

#[cfg(test)]
#[path = "proofs.test.rs"]
mod tests;
