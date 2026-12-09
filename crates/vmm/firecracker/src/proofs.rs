//! The start-up proofs a node asks of its Firecracker binary, each against the binary itself, never
//! its version string: the data runs of a load (required), the discard of an `Async` drive, the
//! direct I/O of a host block device and the read advice a load keeps (optional), which need no
//! guest; and the memory device, memory hotplug and pmem device proofs (optional), which boot a
//! small guest. Each starts a VMM of its own in a directory the caller owns and ends it before it
//! answers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tokio::runtime::Handle;

use serde::{Deserialize, Serialize};

use crate::api::model::{
    BootSource, Drive, DriveEngine, HotplugMemory, HotplugMemoryStatus, HotplugMemoryUpdate,
    HugePages, InstanceInfo, MachineConfig, MemBackend, MemBackendType, MemoryReadAdvice,
    NetworkInterface, Pmem, ReadAdvice, SnapshotCreate, SnapshotLoad, SnapshotType, Topology,
    VmRunState, Vsock, VsockOverride,
};
use crate::api::{ApiCall, ApiClient};
use crate::error::{FirecrackerError, Result};

/// How long a proof's VMM has to listen.
const LISTEN_WAIT: Duration = Duration::from_secs(2);
/// The bound of a proof's request.
pub(crate) const REQUEST_BOUND: Duration = Duration::from_secs(5);
/// `O_DIRECT` in a `flags:` line of `/proc/<pid>/fdinfo` (octal).
#[cfg(target_arch = "aarch64")]
const O_DIRECT_FLAG: u64 = 0o200000;
#[cfg(not(target_arch = "aarch64"))]
const O_DIRECT_FLAG: u64 = 0o40000;

/// A VMM started for a proof, killed when dropped.
#[derive(Debug)]
pub(crate) struct ProofVmm {
    child: Child,
    pub(crate) client: ApiClient,
}

impl ProofVmm {
    /// Starts `binary` with `flags` in `dir`, its API socket `dir/proof.sock`, and waits until it
    /// listens.
    pub(crate) fn start(
        binary: &Path,
        dir: &Path,
        flags: &[&str],
        runtime: &Handle,
    ) -> Result<Self> {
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

    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Waits up to `bound` for the VMM to exit; answers its status, or none while it runs.
    pub(crate) fn wait_exit(&mut self, bound: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + bound;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Some(status);
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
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
pub(crate) const PROOF_TOPOLOGY: Topology = Topology {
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

/// The read advice proof (optional): a VMM keeps advice for a load, asked before any load with
/// `PUT /memory-read-advice` `random`; false where it refuses the request.
pub fn read_advice(binary: &Path, dir: &Path, runtime: &Handle) -> Result<bool> {
    let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)?;
    let advice = ApiCall::MemoryReadAdvice(MemoryReadAdvice {
        advice: ReadAdvice::Random,
    });
    match vmm.client.call(&advice, &[], REQUEST_BOUND) {
        Ok(_) => Ok(true),
        Err(FirecrackerError::Fault { .. }) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The requests that boot a proof's guest of one vCPU and 128 MiB on `kernel`, with dirty page
/// tracking as `track_dirty_pages` and `devices` (a vsock a snapshot needs, a pmem device) before
/// its start. With the tools drive `tools` as its read-only root, its shell spins as its init (the
/// hotplug proof's command line); without one, the kernel stops at its missing root and spins in
/// its panic loop. Either guest keeps writing its memory while it runs.
pub(crate) fn probe_guest_calls(
    kernel: &Path,
    tools: Option<&Path>,
    track_dirty_pages: bool,
    devices: Vec<ApiCall>,
) -> Vec<ApiCall> {
    let mut calls = vec![
        ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 1,
            mem_size_mib: DEVICE_PROOF_MEM_MIB,
            smt: false,
            track_dirty_pages,
        }),
        ApiCall::BootSource(BootSource {
            kernel_image_path: kernel.display().to_string(),
            boot_args: if tools.is_some() {
                hotplug_boot_args()
            } else {
                PROBE_BOOT_ARGS.to_owned()
            },
        }),
    ];
    if let Some(tools) = tools {
        calls.push(ApiCall::Drive(Drive {
            drive_id: "tools".into(),
            path_on_host: tools.display().to_string(),
            is_root_device: false,
            is_read_only: true,
            io_engine: DriveEngine::Sync,
            rate_limiter: None,
            num_queues: None,
            discard: false,
            blk_size: 4096,
            topology: PROOF_TOPOLOGY,
        }));
    }
    calls.extend(devices);
    calls.push(ApiCall::InstanceStart);
    calls
}

/// Sends a proof guest's boot requests in order; answers which one failed.
pub(crate) fn boot_probe_guest(
    vmm: &ProofVmm,
    calls: &[ApiCall],
) -> std::result::Result<(), String> {
    for call in calls {
        vmm.client
            .call(call, &[], REQUEST_BOUND)
            .map_err(|error| format!("boot ({}): {error}", call.name()))?;
    }
    Ok(())
}

/// The command line every proof guest starts from: no console, and a kernel that stops at a
/// panic without rebooting. `i8042.dumbkbd` skips the AT keyboard probe, which holds an x86_64
/// guest's boot idle for about half a second: a proof that harvests the pages its guest wrote in
/// that window would find none.
pub const PROBE_BOOT_ARGS: &str = "console=off panic=0 i8042.dumbkbd";

/// The memory device proof's guest: one vCPU and 128 MiB, which its snapshot's memory file holds.
pub(crate) const DEVICE_PROOF_MEM_MIB: u64 = 128;
/// How long the proof's guest runs before it is paused, so its memory holds written pages.
pub(crate) const DEVICE_PROOF_RUN: Duration = Duration::from_millis(300);
/// The vsock CID of the proof's guest.
pub(crate) const DEVICE_PROOF_CID: u32 = 3;

/// The memory device proof (optional): a snapshot loads with its memory file on a block device.
/// A small guest is booted on `kernel` (no drive; its kernel stops at its missing root), paused
/// and snapshotted into `dir`; a second VMM loads the snapshot with the memory file attached
/// read-only to a loop device, which it sizes with `BLKGETSIZE64` and reads with no hole seek,
/// and runs it. Answers what it found, or why it fails. Every VMM, the loop device and the
/// snapshot's files are gone before it answers.
pub fn memory_device(
    binary: &Path,
    kernel: &Path,
    dir: &Path,
    runtime: &Handle,
) -> std::result::Result<String, String> {
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let state = dir.join("proof.vmstate");
    let memory = dir.join("proof.memory");
    let clear = || {
        for name in [
            "proof.vmstate",
            "proof.memory",
            "proof-a.vsock",
            "proof-b.vsock",
        ] {
            let _ = fs::remove_file(dir.join(name));
        }
    };
    clear();
    let answer = snapshot_then_load(binary, kernel, dir, &state, &memory, runtime);
    clear();
    answer
}

fn snapshot_then_load(
    binary: &Path,
    kernel: &Path,
    dir: &Path,
    state: &Path,
    memory: &Path,
    runtime: &Handle,
) -> std::result::Result<String, String> {
    let step = |what: &'static str| move |error: FirecrackerError| format!("{what}: {error}");
    {
        let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)
            .map_err(|error| format!("the proof's VMM did not start: {error}"))?;
        let calls = [
            ApiCall::MachineConfig(MachineConfig {
                vcpu_count: 1,
                mem_size_mib: DEVICE_PROOF_MEM_MIB,
                smt: false,
                track_dirty_pages: true,
            }),
            ApiCall::BootSource(BootSource {
                kernel_image_path: kernel.display().to_string(),
                boot_args: PROBE_BOOT_ARGS.to_owned(),
            }),
            ApiCall::Vsock(Vsock {
                guest_cid: DEVICE_PROOF_CID,
                uds_path: dir.join("proof-a.vsock").display().to_string(),
            }),
            ApiCall::InstanceStart,
        ];
        for call in &calls {
            vmm.client
                .call(call, &[], REQUEST_BOUND)
                .map_err(|error| format!("boot ({}): {error}", call.name()))?;
        }
        std::thread::sleep(DEVICE_PROOF_RUN);
        vmm.client
            .call(&ApiCall::PatchVm(VmRunState::Paused), &[], REQUEST_BOUND)
            .map_err(step("pause"))?;
        vmm.client
            .call(
                &ApiCall::SnapshotCreate(SnapshotCreate {
                    snapshot_type: SnapshotType::Diff,
                    snapshot_path: state.display().to_string(),
                    mem_file_path: memory.display().to_string(),
                    sync_snapshot_files: false,
                    mem_file_offset: None,
                    mem_file_direct: false,
                    mem_file_skip_zero: false,
                }),
                &[],
                REQUEST_BOUND * 4,
            )
            .map_err(step("snapshot"))?;
    }
    let size = fs::metadata(memory)
        .map_err(|error| format!("the snapshot's memory file: {error}"))?
        .len();
    if size != DEVICE_PROOF_MEM_MIB << 20 {
        return Err(format!(
            "the snapshot's memory file holds {size} bytes, not the guest's {} MiB",
            DEVICE_PROOF_MEM_MIB
        ));
    }
    let device = LoopDevice::attach(memory)?;
    let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)
        .map_err(|error| format!("the loading VMM did not start: {error}"))?;
    vmm.client
        .call(
            &ApiCall::SnapshotLoad(SnapshotLoad {
                snapshot_path: state.display().to_string(),
                mem_backend: MemBackend {
                    backend_type: MemBackendType::File,
                    backend_path: device.path.display().to_string(),
                },
                track_dirty_pages: false,
                resume_vm: true,
                huge_pages: HugePages::None,
                vsock_override: VsockOverride {
                    uds_path: dir.join("proof-b.vsock").display().to_string(),
                },
                network_overrides: Vec::new(),
                mem_runs: None,
            }),
            &[],
            REQUEST_BOUND * 4,
        )
        .map_err(|error| {
            format!(
                "a load with its memory on {} is refused: {error}",
                device.path.display()
            )
        })?;
    let info: InstanceInfo = vmm
        .client
        .get(&ApiCall::GetInstanceInfo, REQUEST_BOUND)
        .map_err(step("read the loaded VM's state"))?;
    if info.state != InstanceInfo::RUNNING {
        return Err(format!(
            "the loaded VM is {}, not {}",
            info.state,
            InstanceInfo::RUNNING
        ));
    }
    Ok(format!(
        "a snapshot of a {DEVICE_PROOF_MEM_MIB} MiB guest loads and runs with its memory on {}",
        device.path.display()
    ))
}

/// A loop device over a file, read-only, detached when dropped.
#[derive(Debug)]
pub(crate) struct LoopDevice {
    pub(crate) path: PathBuf,
}

impl LoopDevice {
    /// Attaches a loop device over `file`, read-only.
    pub(crate) fn attach(file: &Path) -> std::result::Result<LoopDevice, String> {
        let out = Command::new("losetup")
            .args(["--find", "--show", "--read-only"])
            .arg(file)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("losetup: {error}"))?;
        let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !out.status.success() || path.is_empty() {
            return Err(format!(
                "no loop device over {}: {}",
                file.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(LoopDevice {
            path: PathBuf::from(path),
        })
    }
}

impl Drop for LoopDevice {
    fn drop(&mut self) {
        let _ = Command::new("losetup")
            .arg("--detach")
            .arg(&self.path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// How long the pmem device proof's guest has to boot, run its program and end.
const PMEM_PROOF_RUN: Duration = Duration::from_secs(30);

/// The pmem device proof's guest: its root is the read-only pmem device, mounted with DAX; its
/// init, a shell of the tools drive run from that device, runs one more program from it and
/// exits, so the kernel panics and reboots after 1 s, which ends the VMM cleanly.
const PMEM_PROOF_BOOT_ARGS: &str = "console=off panic=1 reboot=k root=/dev/pmem0 ro \
     rootfstype=erofs rootflags=dax=always init=/agentrun/bin/sh -- -c \
     \"/agentrun/bin/cat /agentrun/bin/busybox >/dev/null\"";

/// The pmem device proof (optional): a guest boots on `kernel` from the tools drive `tools`,
/// attached as a read-only pmem device over a loop device (which the VMM sizes with
/// `BLKGETSIZE64`) and mounted with DAX, runs programs from it and ends, and the VMM exits
/// cleanly. A host whose KVM cannot serve a read-only pmem device's DAX mapping to the guest (an
/// access it cannot emulate) ends the VMM with an error instead. Without a tools drive no guest
/// can run from the device and the proof does not run. Answers what it found, or why it fails.
/// The VMM and the loop device are gone before it answers.
pub fn pmem_device(
    binary: &Path,
    kernel: &Path,
    tools: Option<&Path>,
    dir: &Path,
    runtime: &Handle,
) -> std::result::Result<String, String> {
    let tools = tools.ok_or(
        "no proof ran: vmm.tools_drive names no tools drive for a guest to run from a pmem device",
    )?;
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let device = LoopDevice::attach(tools)?;
    // The VMM ends before the loop device is detached.
    let mut vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime)
        .map_err(|error| format!("the proof's VMM did not start: {error}"))?;
    let calls = [
        ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 1,
            mem_size_mib: DEVICE_PROOF_MEM_MIB,
            smt: false,
            track_dirty_pages: false,
        }),
        ApiCall::BootSource(BootSource {
            kernel_image_path: kernel.display().to_string(),
            boot_args: PMEM_PROOF_BOOT_ARGS.to_owned(),
        }),
        ApiCall::Pmem(Pmem {
            id: "proof".into(),
            path_on_host: device.path.display().to_string(),
            root_device: false,
            read_only: true,
        }),
        ApiCall::InstanceStart,
    ];
    boot_probe_guest(&vmm, &calls)?;
    match vmm.wait_exit(PMEM_PROOF_RUN) {
        Some(status) if status.success() => Ok(format!(
            "a guest ran programs from a read-only pmem device over {} mounted with DAX and ended",
            device.path.display()
        )),
        Some(status) => Err(format!(
            "the VMM ended with {status} while its guest ran from a read-only pmem device mounted with DAX"
        )),
        None => Err(format!(
            "the guest did not end within {} s of its boot from a read-only pmem device",
            PMEM_PROOF_RUN.as_secs()
        )),
    }
}

/// The MAC of the TAP queue proof's NIC: locally administered.
const TAP_PROOF_MAC: &str = "02:00:00:00:00:01";

/// The TAP queue proof (required): a VMM takes a NIC on an inherited TAP queue, named as
/// `fd:<N>`, and, with a guest kernel `kernel` (and the tools drive `tools` where the node names
/// one), a VM starts with it and runs. A binary without inherited queues refuses the NIC: no
/// interface name holds `:`. The VMM inherits a copy of `queue` that the parent closes once it
/// has spawned; a proof spawned at the same moment may inherit that copy too, and closes it when
/// it ends. Answers what it found, or why it fails; the VMM is gone before it answers.
pub fn tap_queue(
    binary: &Path,
    kernel: Option<&Path>,
    tools: Option<&Path>,
    dir: &Path,
    queue: std::os::fd::BorrowedFd<'_>,
    runtime: &Handle,
) -> std::result::Result<String, String> {
    use std::os::fd::AsRawFd as _;
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    // `dup` leaves the copy inheritable, so the VMM finds it at the same number.
    let lent = rustix::io::dup(queue).map_err(|error| format!("copy the TAP queue: {error}"))?;
    let number = lent.as_raw_fd();
    let vmm = ProofVmm::start(binary, dir, &["--enable-pci"], runtime);
    drop(lent);
    let vmm = vmm.map_err(|error| format!("the proof's VMM did not start: {error}"))?;
    let nic = ApiCall::NetworkInterface(NetworkInterface {
        iface_id: "eth0".into(),
        host_dev_name: format!("fd:{number}"),
        guest_mac: TAP_PROOF_MAC.into(),
        tx_rate_limiter: None,
    });
    let Some(kernel) = kernel else {
        vmm.client
            .call(&nic, &[], REQUEST_BOUND)
            .map_err(|error| format!("the NIC on the inherited queue: {error}"))?;
        return Ok(format!(
            "a VMM takes a NIC on the TAP queue it inherited at descriptor {number} (no guest \
             kernel is named, so no VM starts)"
        ));
    };
    boot_probe_guest(&vmm, &probe_guest_calls(kernel, tools, false, vec![nic]))?;
    let info: InstanceInfo = vmm
        .client
        .get(&ApiCall::GetInstanceInfo, REQUEST_BOUND)
        .map_err(|error| format!("read the VM's state: {error}"))?;
    if info.state != InstanceInfo::RUNNING {
        return Err(format!(
            "the VM is {}, not {}",
            info.state,
            InstanceInfo::RUNNING
        ));
    }
    Ok(format!(
        "a VM runs with a NIC on the TAP queue it inherited at descriptor {number}"
    ))
}

/// The step the memory hotplug proofs plug and unplug, in MiB.
const HOTPLUG_STEP_MIB: u64 = 128;
/// How long each hotplug step may take.
const HOTPLUG_STEP_BOUND: Duration = Duration::from_secs(5);
/// How long the hotplug guest has to boot before its first step is asked.
const HOTPLUG_BOOT_BOUND: Duration = Duration::from_secs(10);

/// The command line of the hotplug proof's guest: the tools drive as its read-only root and its
/// shell as its init, which waits on the kernel's log forever (spinning where it cannot open it),
/// so the guest's virtio-mem driver keeps running; plugged memory goes online movable.
pub fn hotplug_boot_args() -> String {
    format!(
        "{PROBE_BOOT_ARGS} root=/dev/vda ro rootfstype=erofs memhp_default_state=online_movable \
         init=/agentrun/bin/sh -- -c \"while read x; do :; done </dev/kmsg; while :; do :; done\""
    )
}

/// The verdict of the hotplug proofs from the plugged size after the plug and after the unplug:
/// whether memory grows, whether it shrinks, and what was found.
pub fn hotplug_verdict(after_plug: Option<u64>, after_unplug: Option<u64>) -> (bool, bool, String) {
    match (after_plug, after_unplug) {
        (Some(HOTPLUG_STEP_MIB), Some(0)) => (
            true,
            true,
            format!("one {HOTPLUG_STEP_MIB} MiB step plugged and unplugged"),
        ),
        (Some(HOTPLUG_STEP_MIB), unplugged) => (
            true,
            false,
            format!(
                "one {HOTPLUG_STEP_MIB} MiB step plugged; {} MiB stayed plugged after the unplug",
                unplugged.map_or_else(|| "unknown".to_owned(), |mib| mib.to_string())
            ),
        ),
        (plugged, _) => (
            false,
            false,
            format!(
                "{} MiB plugged of a {HOTPLUG_STEP_MIB} MiB step within {} s",
                plugged.map_or_else(|| "unknown".to_owned(), |mib| mib.to_string()),
                HOTPLUG_STEP_BOUND.as_secs()
            ),
        ),
    }
}

/// What the hotplug proofs found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotplugAnswer {
    /// One step plugged within its bound.
    pub grow: bool,
    /// The step unplugged again within its bound.
    pub shrink: bool,
    /// What was found, or why a proof failed.
    pub found: String,
}

/// The memory hotplug proofs (optional): one VM, booted on `kernel` with the tools drive `tools`
/// as its root and a hotplug region of one step, plugs one 128 MiB step and unplugs it, each
/// within 5 s. The VM ends before the proofs answer.
pub fn memory_hotplug(
    binary: &Path,
    kernel: &Path,
    tools: &Path,
    dir: &Path,
    runtime: &Handle,
) -> HotplugAnswer {
    let failed = |found: String| HotplugAnswer {
        grow: false,
        shrink: false,
        found,
    };
    if let Err(error) = fs::create_dir_all(dir) {
        return failed(format!("{}: {error}", dir.display()));
    }
    let vmm = match ProofVmm::start(binary, dir, &["--enable-pci"], runtime) {
        Ok(vmm) => vmm,
        Err(error) => return failed(format!("the proof's VMM did not start: {error}")),
    };
    let calls = [
        ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 1,
            mem_size_mib: DEVICE_PROOF_MEM_MIB,
            smt: false,
            track_dirty_pages: false,
        }),
        ApiCall::HotplugMemory(HotplugMemory {
            total_size_mib: HOTPLUG_STEP_MIB,
            block_size_mib: crate::plan::HOTPLUG_BLOCK_MIB,
            slot_size_mib: crate::plan::HOTPLUG_SLOT_MIB,
        }),
        ApiCall::BootSource(BootSource {
            kernel_image_path: kernel.display().to_string(),
            boot_args: hotplug_boot_args(),
        }),
        ApiCall::Drive(Drive {
            drive_id: "tools".into(),
            path_on_host: tools.display().to_string(),
            is_root_device: false,
            is_read_only: true,
            io_engine: DriveEngine::Sync,
            rate_limiter: None,
            num_queues: None,
            discard: false,
            blk_size: 4096,
            topology: PROOF_TOPOLOGY,
        }),
        ApiCall::InstanceStart,
    ];
    for call in &calls {
        if let Err(error) = vmm.client.call(call, &[], REQUEST_BOUND) {
            return failed(format!("boot ({}): {error}", call.name()));
        }
    }
    // The first step is asked again until the guest's driver takes it, within the boot's bound.
    let plugged = step_to(
        &vmm,
        HOTPLUG_STEP_MIB,
        HOTPLUG_BOOT_BOUND + HOTPLUG_STEP_BOUND,
    );
    let unplugged = match plugged {
        Some(HOTPLUG_STEP_MIB) => step_to(&vmm, 0, HOTPLUG_STEP_BOUND),
        _ => None,
    };
    drop(vmm);
    let (grow, shrink, found) = hotplug_verdict(plugged, unplugged);
    HotplugAnswer {
        grow,
        shrink,
        found,
    }
}

/// Asks the VM's hotplug region for `requested` MiB and answers the plugged size once it is
/// reached or `bound` passes (`None` where the VMM answered no size).
fn step_to(vmm: &ProofVmm, requested: u64, bound: Duration) -> Option<u64> {
    let deadline = Instant::now() + bound;
    let ask = ApiCall::PatchHotplugMemory(HotplugMemoryUpdate {
        requested_size_mib: requested,
    });
    let mut asked = false;
    let mut plugged = None;
    while Instant::now() < deadline {
        if !asked {
            asked = vmm.client.call(&ask, &[], REQUEST_BOUND).is_ok();
        }
        if asked {
            let status: Option<HotplugMemoryStatus> = vmm
                .client
                .get(&ApiCall::GetHotplugMemory, REQUEST_BOUND)
                .ok();
            plugged = status.map(|status| status.plugged_size_mib);
            if plugged == Some(requested) {
                return plugged;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    plugged
}

/// A proof's answer as a node keeps it, for the binary and kernel its key names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptProof {
    pub key: String,
    pub proved: bool,
    pub found: String,
}

/// The key a proof's answer is kept under: each file's path, size and modification time, so a
/// replaced binary or kernel is proved again.
pub fn proof_key(binary: &Path, kernel: &Path) -> std::io::Result<String> {
    files_key(&[binary, kernel])
}

/// The key of `files`: each one's path, size and modification time, in order.
pub fn files_key(files: &[&Path]) -> std::io::Result<String> {
    let mut key = String::new();
    for path in files {
        let meta = fs::metadata(path)?;
        let modified = meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        key.push_str(&format!("{}:{}:{modified};", path.display(), meta.len()));
    }
    Ok(key)
}

/// The answer kept at `file` for `key`, where one is.
pub fn kept_answer(file: &Path, key: &str) -> Option<KeptProof> {
    let kept: KeptProof = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    (kept.key == key).then_some(kept)
}

/// Keeps `answer` at `file`.
pub fn keep_answer(file: &Path, answer: &KeptProof) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(answer).map_err(std::io::Error::other)?;
    let staged = file.with_extension("tmp");
    fs::write(&staged, bytes)?;
    fs::rename(&staged, file)
}

#[cfg(test)]
#[path = "proofs.test.rs"]
mod tests;
