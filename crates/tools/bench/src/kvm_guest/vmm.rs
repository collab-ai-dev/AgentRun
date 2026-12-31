//! A Firecracker that the bench starts itself, with the flags that a node starts it with: no
//! node, no pool, no jail and no network.

use std::fs::File;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agentrun_agent_link::{AgentLink, GuestSession, LinkConfig, VsockTarget};
use agentrun_bench::levels::error::{NodeSnafu, Result};
use agentrun_guest_wire::Hello;
use agentrun_vmm_firecracker::api::model::{
    BootSource, Drive, DriveEngine, HugePages, MachineConfig, MemBackend, MemBackendType,
    MemoryLayers, SnapshotCreate, SnapshotLoad, SnapshotType, Topology, VmRunState, Vsock,
    VsockOverride,
};
use agentrun_vmm_firecracker::api::{ApiCall, ApiClient};

use crate::Args;
use crate::layers::Layer;

/// The longest that a request, a start or a guest's first answer may take.
pub(crate) const BOUND: Duration = Duration::from_secs(120);
/// The names of a guest's files in its own directory: the snapshot names each so, and a restore
/// in another directory finds its own.
const TOOLS: &str = "tools.img";
const UPPER: &str = "upper.ext4";
const LOWER: &str = "lower.erofs";
const API: &str = "api.sock";
/// What a node's guest boots with.
const BOOT_ARGS: &str = "console=off reboot=k panic=1 quiet init=/agentrun/init \
    agentrun_root=block:/dev/vdb agentrun_lower=/dev/vdc";

/// A running VMM and its directory, both gone when it is dropped.
#[derive(Debug)]
pub(crate) struct Vmm {
    child: Child,
    client: ApiClient,
    dir: tempfile::TempDir,
    group: Option<PathBuf>,
}

impl Drop for Vmm {
    fn drop(&mut self) {
        self.kill();
        self.reap();
        if let Some(group) = &self.group {
            let _ = std::fs::remove_dir(group);
        }
    }
}

fn failed(
    what: &str,
    reason: impl std::fmt::Display,
) -> agentrun_bench::levels::error::LevelsError {
    NodeSnafu {
        what: what.to_owned(),
        reason: reason.to_string(),
    }
    .build()
}

impl Vmm {
    /// Starts a VMM in a new directory of `work`, whose guest writes to a copy of `disk`.
    pub(crate) fn start(args: &Args, work: &Path, disk: &Path) -> Result<Self> {
        let what = "the start of a VMM";
        let io = |error: std::io::Error| failed(what, error);
        let dir = tempfile::Builder::new()
            .prefix("g")
            .tempdir_in(work)
            .map_err(io)?;
        std::fs::copy(disk, dir.path().join(UPPER)).map_err(io)?;
        std::os::unix::fs::symlink(&args.tools, dir.path().join(TOOLS)).map_err(io)?;
        std::os::unix::fs::symlink(&args.lower, dir.path().join(LOWER)).map_err(io)?;
        let log = File::create(dir.path().join("vmm.log")).map_err(io)?;
        let mut command = Command::new(&args.firecracker);
        command
            .current_dir(dir.path())
            .args(["--api-sock", API, "--enable-pci"])
            .args(args.flags())
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(io)?)
            .stderr(log);
        let child = command.spawn().map_err(io)?;
        let mut vmm = Vmm {
            child,
            client: ApiClient::new(dir.path().join(API)),
            dir,
            group: None,
        };
        if let Some(parent) = &args.cgroup {
            let group = parent.join(format!("kvm-guest-{}", vmm.pid()));
            std::fs::create_dir(&group).map_err(io)?;
            std::fs::write(group.join("cgroup.procs"), vmm.pid().to_string()).map_err(io)?;
            vmm.group = Some(group);
        }
        let deadline = Instant::now() + BOUND;
        while std::os::unix::net::UnixStream::connect(vmm.client.socket()).is_err() {
            if vmm.child.try_wait().map_err(io)?.is_some() || Instant::now() >= deadline {
                return Err(failed(what, vmm.log()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(vmm)
    }

    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    pub(crate) fn group(&self) -> Option<&Path> {
        self.group.as_deref()
    }

    /// The disk that the guest writes to.
    pub(crate) fn disk(&self) -> PathBuf {
        self.dir.path().join(UPPER)
    }

    pub(crate) fn dir(&self) -> &Path {
        self.dir.path()
    }

    pub(crate) fn kill(&mut self) {
        let _ = self.child.kill();
    }

    pub(crate) fn reap(&mut self) {
        let _ = self.child.wait();
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("vmm.log")).unwrap_or_default()
    }

    /// Sends a request; one that fails says what the VMM logged.
    fn call(&self, call: &ApiCall) -> Result<()> {
        self.client
            .call(call, &[], BOUND)
            .map(drop)
            .map_err(|error| failed(call.name(), format!("{error}\n{}", self.log())))
    }

    /// Boots a guest: its two CPUs or more, its memory, the drives of an overlay root.
    pub(crate) fn boot(&self, args: &Args) -> Result<()> {
        let drive = |id: &str, path: &str, root: bool, read_only: bool| {
            ApiCall::Drive(Drive {
                drive_id: id.to_owned(),
                path_on_host: path.to_owned(),
                is_root_device: root,
                is_read_only: read_only,
                io_engine: DriveEngine::Sync,
                rate_limiter: None,
                num_queues: None,
                discard: false,
                blk_size: 4_096,
                topology: Topology {
                    physical_block_exp: 0,
                    alignment_offset: 0,
                    min_io_size: 0,
                    opt_io_size: 0,
                },
            })
        };
        for call in [
            ApiCall::MachineConfig(MachineConfig {
                vcpu_count: args.vcpus,
                mem_size_mib: args.memory_mib,
                smt: false,
                track_dirty_pages: true,
            }),
            ApiCall::BootSource(BootSource {
                kernel_image_path: args.kernel.display().to_string(),
                boot_args: boot_args(&args.extra_boot_args),
            }),
            drive("tools", TOOLS, true, true),
            drive("upper", UPPER, false, false),
            drive("lower", LOWER, false, true),
            ApiCall::Vsock(Vsock {
                guest_cid: 3,
                uds_path: agentrun_guest_wire::transport::VSOCK_SOCKET.to_owned(),
            }),
            ApiCall::InstanceStart,
        ] {
            self.call(&call)?;
        }
        Ok(())
    }

    /// Runs `read` while the guest's CPUs stand still, so that it changes nothing meanwhile.
    pub(crate) fn paused<T>(&self, read: impl FnOnce() -> Result<T>) -> Result<T> {
        self.call(&ApiCall::PatchVm(VmRunState::Paused))?;
        let answer = read();
        self.call(&ApiCall::PatchVm(VmRunState::Resumed))?;
        answer
    }

    /// Pauses the guest for good and writes its state and its memory into its directory.
    pub(crate) fn snapshot(&self, memory_mib: u64) -> Result<Saved> {
        self.call(&ApiCall::PatchVm(VmRunState::Paused))?;
        let saved = Saved {
            state: self.dir.path().join("state"),
            memory: self.dir.path().join("memory"),
        };
        // The VMM writes into a file of the memory's size and makes none.
        File::create(&saved.memory)
            .and_then(|file| file.set_len(memory_mib << 20))
            .map_err(|error| failed("the memory file", error))?;
        self.call(&ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: saved.state.display().to_string(),
            mem_file_path: saved.memory.display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: None,
            mem_file_direct: false,
            mem_file_skip_zero: true,
        }))?;
        Ok(saved)
    }

    /// Lends the VMM a memory layer for the load that follows.
    pub(crate) fn lend(&self, layer: &Layer) -> Result<()> {
        let open = |path: &Path| File::open(path).map_err(|error| failed("a layer", error));
        let (table, pages) = (open(&layer.table)?, open(&layer.pages)?);
        let call = ApiCall::MemoryLayers(MemoryLayers { layers: 1 });
        self.client
            .call(&call, &[table.as_fd(), pages.as_fd()], BOUND)
            .map(drop)
            .map_err(|error| failed(call.name(), format!("{error}\n{}", self.log())))
    }

    /// Restores a guest and lets it run.
    pub(crate) fn load(&self, saved: &Saved) -> Result<()> {
        self.call(&ApiCall::SnapshotLoad(SnapshotLoad {
            snapshot_path: saved.state.display().to_string(),
            mem_backend: MemBackend {
                backend_type: MemBackendType::File,
                backend_path: saved.memory.display().to_string(),
            },
            track_dirty_pages: true,
            resume_vm: true,
            huge_pages: HugePages::None,
            vsock_override: VsockOverride {
                uds_path: agentrun_guest_wire::transport::VSOCK_SOCKET.to_owned(),
            },
            network_overrides: Vec::new(),
            mem_runs: None,
        }))
    }

    /// A session with the guest's agent, which answers once it takes `hello`.
    pub(crate) async fn agent(&self, hello: &Hello) -> Result<GuestSession> {
        let target = VsockTarget::hybrid_in(self.dir());
        let link = AgentLink::new(
            target,
            agentrun_guest_wire::transport::MANAGEMENT_PORT,
            LinkConfig::default(),
        );
        link.wait_ready(hello, tokio::time::Instant::now() + BOUND)
            .await
            .map(|connected| connected.session)
            .map_err(|error| failed("the guest's agent", format!("{error}\n{}", self.log())))
    }
}

/// The files of a guest at rest.
#[derive(Clone, Debug)]
pub(crate) struct Saved {
    state: PathBuf,
    pub(crate) memory: PathBuf,
}

/// The guest's command line: what a node boots with, then the caller's words.
pub(crate) fn boot_args(extra: &str) -> String {
    let line = format!("{BOOT_ARGS} {extra}");
    line.trim_end().to_owned()
}
