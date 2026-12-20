//! The Linux host: VMMs spawned under their jail, watched through pidfds, held in cgroup v2
//! leaves; `/proc` for discovery, pagemaps and rounds.
//!
//! A spawn makes the leaf (and a resizable VM's `vcpus` child) and the directories its ruleset
//! grants, plans the spawn ([`LinuxHost::plan`]: no descriptor is given, the TAP queues and the
//! vCPU cgroup descriptor travel over the API socket) and runs it with the spawn every backend
//! shares: a `clone3` into the leaf whose child takes a descriptor table of its own holding only
//! the spawn block, so no descriptor of the node (a held VM among them) is ever the VMM's. The
//! child enters the node's empty network namespace, gives its `vmm/` directory and log to its
//! account, sets `no_new_privs`, restricts itself to its ruleset, sets its limits and mask, takes
//! its account (base plus its pid), checks that it holds no capability, and executes the VMM with
//! an empty environment in its run directory.

use std::ffi::CString;
use std::fs::{self, File};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_vmm_driver::discovery::{HostView, ProcFs, parse_start_ticks};
use agentrun_vmm_driver::jail::account::{NO_CORE_LIMIT_BYTES, VMM_UMASK};
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CpuShare, write_memory_max};
use agentrun_vmm_driver::jail::descriptors::{DescriptorPlan, SHARED_DEVNULL_FD};
use agentrun_vmm_driver::jail::run_dir::VMM_SUBDIR;
use agentrun_vmm_driver::jail::spawn::{self as shared, SpawnBlock, SpawnPlan};
use agentrun_vmm_driver::vmm_log::VMM_LOG_FILE;
use agentrun_vmm_driver::{ExitSignal, ExitStatus, ExitWatch, VmUsage};
use parking_lot::Mutex;
use rustix::process::{Pid, PidfdFlags, Signal};

/// The kernel's Landlock ABI.
pub use agentrun_vmm_driver::jail::spawn::landlock_abi;

/// The program name a VMM runs under.
pub const PROGRAM: &str = "cloud-hypervisor";

use crate::host::{ChHost, LeafControl, SpawnRequest, Spawned, VmmProcess};

/// The Linux host.
#[derive(Debug)]
pub struct LinuxHost {
    /// The node's empty network namespace, bound under `/run/netns`.
    netns: PathBuf,
    /// The spawn block: its shared `/dev/null` is every VMM's standard descriptors' source.
    _block: SpawnBlock,
    view: ProcFs,
    /// The node's runtime, where a task waits on each VMM's exit and runs its callbacks.
    runtime: tokio::runtime::Handle,
}

impl LinuxHost {
    /// The host whose VMMs run in the namespace bound at `netns_path`, their exits watched on
    /// `runtime`. It takes the spawn block the process reserved at its start, else reserves it.
    pub fn new(netns_path: &Path, runtime: tokio::runtime::Handle) -> io::Result<Self> {
        drop(File::open(netns_path)?);
        let block = SpawnBlock::taken_or_reserved(1)?;
        Ok(LinuxHost {
            netns: netns_path.to_path_buf(),
            _block: block,
            view: ProcFs,
            runtime,
        })
    }

    /// The spawn of `request`'s VMM ([`plan_spawn`] in this host's namespace).
    pub fn plan(&self, request: &SpawnRequest<'_>) -> io::Result<SpawnPlan> {
        plan_spawn(&self.netns, request)
    }

    /// Spawns `request`'s VMM by `plan`, this host's plan of it ([`LinuxHost::plan`]) or one
    /// altered from it: the leaf and the directories made, the plan run, the process bound to
    /// the clone's pidfd and reaped by its exit watcher. [`ChHost::spawn`] runs this host's own
    /// plan; a binary in the VMM's place that runs other words (a multi-call binary picks its
    /// program by its first word) is given its own argument list.
    pub fn spawn_planned(
        &self,
        request: &SpawnRequest<'_>,
        plan: &SpawnPlan,
    ) -> io::Result<Spawned> {
        if !request.ready {
            request.leaf.make(request.resizable)?;
        } else if request.resizable {
            request.leaf.make_vcpus()?;
        }
        for dir in request.make_dirs {
            fs::create_dir_all(dir)?;
        }
        let leaf = Arc::new(LinuxLeaf::open(request.leaf, request.resizable));
        let spawned = shared::execute(plan)?;
        // The watcher reaps the child through the clone's pidfd.
        let process =
            LinuxProcess::with_pidfd(spawned.pid, spawned.pidfd, None, true, &self.runtime)?;
        Ok(Spawned {
            process,
            leaf: leaf as Arc<dyn LeafControl>,
        })
    }
}

/// The spawn of `request`'s VMM in the namespace bound at `netns`: no descriptor given, its
/// standard descriptors the shared `/dev/null`, its log made in `vmm/` for its account.
pub fn plan_spawn(netns: &Path, request: &SpawnRequest<'_>) -> io::Result<SpawnPlan> {
    let text = |arg: &std::ffi::OsStr| {
        arg.to_str().map(str::to_owned).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "a VMM argument is not UTF-8")
        })
    };
    let mut argv = vec![PROGRAM.to_owned()];
    for arg in &request.command.args {
        argv.push(text(arg)?);
    }
    let descriptors = DescriptorPlan::with_nofile(&[], request.nofile)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    Ok(SpawnPlan {
        binary: request.command.binary.clone(),
        argv,
        env: Vec::new(),
        cwd: request.command.cwd.clone(),
        cgroup: request.leaf.path().to_path_buf(),
        netns: netns.to_path_buf(),
        ruleset: request.ruleset.clone(),
        account: request.account,
        umask: VMM_UMASK,
        core_limit: (!request.account.core_dumps).then_some(NO_CORE_LIMIT_BYTES),
        descriptors,
        stdio_from: SHARED_DEVNULL_FD,
        vmm_dir: VMM_SUBDIR.into(),
        log: format!("{VMM_SUBDIR}/{VMM_LOG_FILE}"),
    })
}

/// A VMM process this host started or bound.
struct LinuxProcess {
    pid: u32,
    start_ticks: u64,
    pidfd: OwnedFd,
    exit: ExitSignal,
    watch: ExitWatch,
    killed: Mutex<bool>,
}

impl std::fmt::Debug for LinuxProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxProcess")
            .field("pid", &self.pid)
            .field("exit", &self.watch.status())
            .finish()
    }
}

impl LinuxProcess {
    /// Binds a process by pid: a pidfd, then the start ticks read again, so the pidfd names the
    /// process the ticks name; a task on `runtime` waits on its exit.
    pub(crate) fn bind(
        pid: u32,
        start_ticks: Option<u64>,
        child: bool,
        runtime: &tokio::runtime::Handle,
    ) -> io::Result<Arc<Self>> {
        let raw = i32::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let Some(process) = Pid::from_raw(raw) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let pidfd = rustix::process::pidfd_open(process, PidfdFlags::empty())?;
        LinuxProcess::with_pidfd(pid, pidfd, start_ticks, child, runtime)
    }

    /// Binds a process through a pidfd that names it (the clone's, for a spawned VMM).
    fn with_pidfd(
        pid: u32,
        pidfd: OwnedFd,
        start_ticks: Option<u64>,
        child: bool,
        runtime: &tokio::runtime::Handle,
    ) -> io::Result<Arc<Self>> {
        let ticks = fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| parse_start_ticks(&stat))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the process is gone"))?;
        if start_ticks.is_some_and(|expected| expected != ticks) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the pid now names another process",
            ));
        }
        let (exit, watch) = ExitSignal::new();
        let process = Arc::new(LinuxProcess {
            pid,
            start_ticks: ticks,
            pidfd,
            exit,
            watch,
            killed: Mutex::new(false),
        });
        watch_exit(&process, child, runtime)?;
        Ok(process)
    }

    /// The status of the exited process: reaped through its pidfd where it is a child of this
    /// process; an adopted VMM is `KILLED` where it was killed, else `Exited(-1)`.
    fn reaped(&self, child: bool) -> ExitStatus {
        if child {
            match rustix::process::waitid(
                rustix::process::WaitId::PidFd(self.pidfd.as_fd()),
                rustix::process::WaitIdOptions::EXITED,
            ) {
                Ok(Some(status)) => match (status.exit_status(), status.terminating_signal()) {
                    (Some(code), _) => ExitStatus::Exited(code),
                    (None, Some(signal)) => ExitStatus::Signaled(signal),
                    (None, None) => ExitStatus::KILLED,
                },
                _ => ExitStatus::KILLED,
            }
        } else if *self.killed.lock() {
            ExitStatus::KILLED
        } else {
            ExitStatus::Exited(-1)
        }
    }
}

/// Waits on the process's exit with a task on `runtime`: the reap runs on a blocking thread, and
/// the exit's callbacks on the task, with a runtime worker's stack. No thread waits per VMM.
fn watch_exit(
    process: &Arc<LinuxProcess>,
    child: bool,
    runtime: &tokio::runtime::Handle,
) -> io::Result<()> {
    use tokio::io::Interest;
    use tokio::io::unix::AsyncFd;
    let fd = process.pidfd.try_clone()?;
    // A bind may run on a thread of no runtime, as a refill's.
    let _guard = runtime.enter();
    #[allow(unsafe_code)]
    // SAFETY: `fd` is an `OwnedFd` the `AsyncFd` takes ownership of: it stays open and names the
    // same pidfd until the `AsyncFd` drops it, and `as_raw_fd` always answers that number.
    let fd = unsafe { AsyncFd::register_with_interest(fd, Interest::READABLE) }?;
    let watched = Arc::clone(process);
    runtime.spawn(async move {
        // Only a reactor shutting down fails the wait: the node stops, so nothing fires and a
        // process that may still run is not reaped.
        if fd.readable().await.is_err() {
            return;
        }
        drop(fd);
        let reaping = Arc::clone(&watched);
        let status = tokio::task::spawn_blocking(move || reaping.reaped(child))
            .await
            .unwrap_or(ExitStatus::KILLED);
        watched.exit.fire(status);
    });
    Ok(())
}

impl VmmProcess for LinuxProcess {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn start_ticks(&self) -> u64 {
        self.start_ticks
    }

    fn kill(&self) -> io::Result<()> {
        *self.killed.lock() = true;
        match rustix::process::pidfd_send_signal(&self.pidfd, Signal::KILL) {
            Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
            Err(errno) => Err(errno.into()),
        }
    }

    fn exit(&self) -> ExitWatch {
        self.watch.clone()
    }

    fn exit_fd(&self) -> Option<BorrowedFd<'_>> {
        Some(self.pidfd.as_fd())
    }

    fn set_oom_score_adj(&self, value: i32) -> io::Result<()> {
        fs::write(
            format!("/proc/{}/oom_score_adj", self.pid),
            value.to_string(),
        )
    }
}

/// A leaf this host made or bound.
#[derive(Debug)]
struct LinuxLeaf {
    leaf: CgroupLeaf,
    memory_max: Option<File>,
    vcpu_threads: Option<File>,
}

impl LinuxLeaf {
    fn open(leaf: &CgroupLeaf, resizable: bool) -> Self {
        LinuxLeaf {
            memory_max: leaf.open_memory_max().ok(),
            vcpu_threads: resizable.then(|| leaf.open_vcpu_threads().ok()).flatten(),
            leaf: leaf.clone(),
        }
    }

    fn read(&self, name: &str) -> io::Result<String> {
        fs::read_to_string(self.leaf.path().join(name))
    }
}

fn field(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(' ')?;
        (key == name).then(|| value.trim().parse().ok()).flatten()
    })
}

impl LeafControl for LinuxLeaf {
    fn write_memory_max(&self, bytes: u64) -> io::Result<()> {
        match &self.memory_max {
            Some(file) => write_memory_max(file, bytes),
            None => fs::write(self.leaf.memory_max(), bytes.to_string()),
        }
    }

    fn write_vcpu_max(&self, vcpus: u32) -> io::Result<()> {
        self.leaf.write_cpu_max(vcpus)
    }

    fn vcpu_threads(&self) -> Option<BorrowedFd<'_>> {
        self.vcpu_threads.as_ref().map(AsFd::as_fd)
    }

    fn write_share(&self, share: CpuShare) -> io::Result<()> {
        self.leaf.write_share(share)
    }

    fn memory_current(&self) -> io::Result<u64> {
        self.read("memory.current")?
            .trim()
            .parse()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    }

    fn usage(&self) -> io::Result<VmUsage> {
        let cpu = self.read("cpu.stat")?;
        Ok(VmUsage {
            cpu_usec: field(&cpu, "usage_usec").unwrap_or(0),
            memory_bytes: self.memory_current()?,
        })
    }

    fn anon_bytes(&self) -> io::Result<u64> {
        field(&self.read("memory.stat")?, "anon")
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
    }

    fn oom_kills(&self) -> io::Result<u64> {
        Ok(field(&self.read("memory.events")?, "oom_kill").unwrap_or(0))
    }

    fn remove(&self) -> io::Result<()> {
        match self.leaf.remove() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

impl ChHost for LinuxHost {
    fn spawn(&self, request: &SpawnRequest<'_>) -> io::Result<Spawned> {
        // The plan touches nothing: a request it refuses makes no leaf.
        let plan = self.plan(request)?;
        self.spawn_planned(request, &plan)
    }

    fn make_leaf(&self, leaf: &CgroupLeaf) -> io::Result<()> {
        leaf.make(false)
    }

    fn remove_leaf(&self, leaf: &CgroupLeaf) -> io::Result<()> {
        match leaf.remove() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }

    fn adopt(&self, leaf: &CgroupLeaf, pid: u32, start_ticks: u64) -> io::Result<Spawned> {
        let process = LinuxProcess::bind(pid, Some(start_ticks), false, &self.runtime)?;
        let resizable = leaf.vcpus().exists();
        Ok(Spawned {
            process,
            leaf: Arc::new(LinuxLeaf::open(leaf, resizable)),
        })
    }

    fn view(&self) -> &dyn HostView {
        &self.view
    }

    fn open_pagemap(&self, pid: u32) -> io::Result<OwnedFd> {
        let path = CString::new(format!("/proc/{pid}/pagemap").as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let before = rustix::thread::capabilities(None)?;
        let mut lowered = before;
        lowered
            .effective
            .remove(rustix::thread::CapabilitySet::SYS_ADMIN);
        rustix::thread::set_capabilities(None, lowered)?;
        let opened = rustix::fs::open(
            path.as_c_str(),
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        );
        rustix::thread::set_capabilities(None, before)?;
        Ok(opened?)
    }

    #[allow(unsafe_code)]
    fn read_process_memory(&self, pid: u32, address: u64, out: &mut [u8]) -> io::Result<()> {
        let raw =
            libc::pid_t::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut done = 0usize;
        while done < out.len() {
            let local = libc::iovec {
                iov_base: out[done..].as_mut_ptr().cast(),
                iov_len: out.len() - done,
            };
            let remote = libc::iovec {
                iov_base: usize::try_from(address + done as u64)
                    .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?
                    as *mut libc::c_void,
                iov_len: out.len() - done,
            };
            // SAFETY: `local` names the rest of `out`, which this call borrows mutably; the
            // kernel checks the remote range against the other process's mappings.
            let read = unsafe { libc::process_vm_readv(raw, &local, 1, &remote, 1, 0) };
            if read < 0 {
                return Err(io::Error::last_os_error());
            }
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            done += usize::try_from(read).unwrap_or(0);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "linux.test.rs"]
mod tests;
