//! The Linux host: VMMs spawned under their jail, watched through pidfds, held in cgroup v2
//! leaves; `/proc` for discovery, pagemaps and rounds.
//!
//! A spawn makes the leaf (and a resizable VM's `vcpus` child), opens the leaf's `memory.max`,
//! `cgroup.threads` and `cgroup.procs`, builds the Landlock ruleset in the control process, and
//! starts the VMM through a hook that runs in the child before `exec`, making system calls only,
//! on descriptors and values prepared before the fork:
//!
//! 1. it enters the node's empty network namespace and joins its leaf (a write of `0` to the
//!    leaf's `cgroup.procs`);
//! 2. it sets `no_new_privs` and restricts itself to its ruleset;
//! 3. it marks every descriptor above the standard ones close-on-exec, sets its descriptor and
//!    core limits and its mask;
//! 4. it gives its `vmm/` directory to its account (base plus its pid), takes the account's groups
//!    and IDs, and checks that it holds no capability;
//!
//! then the VMM is executed with an empty environment in its run directory.

use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use agentrun_vmm_driver::discovery::{HostView, ProcFs, parse_start_ticks};
use agentrun_vmm_driver::jail::account::{AccountConfig, NO_CORE_LIMIT_BYTES};
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CpuShare, write_memory_max};
use agentrun_vmm_driver::jail::ruleset::RulesetPlan;
use agentrun_vmm_driver::{ExitSignal, ExitStatus, ExitWatch, VmUsage};
use parking_lot::Mutex;
use rustix::process::{Gid, Pid, PidfdFlags, Signal, Uid};

use crate::host::{ChHost, LeafControl, SpawnRequest, Spawned, VmmProcess};

/// The Linux host.
#[derive(Debug)]
pub struct LinuxHost {
    /// The node's empty network namespace, bound under `/run/netns`.
    netns: OwnedFd,
    view: ProcFs,
    /// The node's runtime, where a task waits on each VMM's exit and runs its callbacks.
    runtime: tokio::runtime::Handle,
}

impl LinuxHost {
    /// The host whose VMMs run in the namespace bound at `netns_path`, their exits watched on
    /// `runtime`.
    pub fn new(netns_path: &Path, runtime: tokio::runtime::Handle) -> io::Result<Self> {
        let netns = File::open(netns_path)?.into();
        Ok(LinuxHost {
            netns,
            view: ProcFs,
            runtime,
        })
    }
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

// ---- Landlock, built in the control process

const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;
const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

/// The size of the ruleset attribute an ABI knows: the network field from ABI 4, the scopes
/// from ABI 6.
fn attr_size(abi: u32) -> usize {
    match abi {
        0..=3 => 8,
        4 | 5 => 16,
        _ => 24,
    }
}

fn syscall_result(answer: libc::c_long) -> io::Result<libc::c_long> {
    if answer < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(answer)
    }
}

/// Builds a ruleset descriptor of the plan: every right the ABI knows handled, each rule added
/// beneath its path (opened `O_PATH`).
#[allow(unsafe_code)]
fn build_ruleset(plan: &RulesetPlan) -> io::Result<OwnedFd> {
    let attr = RulesetAttr {
        handled_access_fs: plan.handled_fs,
        handled_access_net: 0,
        scoped: plan.scoped,
    };
    let size = attr_size(plan.abi);
    // SAFETY: `attr` lives across the call and `size` is at most its size; the kernel reads
    // `size` bytes of it.
    let fd = syscall_result(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::from_ref(&attr),
            size,
            0u32,
        )
    })?;
    let fd = i32::try_from(fd).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    // SAFETY: the kernel answered a new descriptor that nothing else owns.
    let ruleset: OwnedFd = unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) };
    for rule in &plan.rules {
        let path = match rustix::fs::open(
            rule.path.as_path(),
            rustix::fs::OFlags::PATH | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        ) {
            Ok(path) => path,
            Err(rustix::io::Errno::NOENT) => {
                tracing::warn!(path = %rule.path.display(), "a ruleset grant names no file");
                continue;
            }
            Err(errno) => return Err(errno.into()),
        };
        let beneath = PathBeneathAttr {
            allowed_access: rule.access,
            parent_fd: path.as_raw_fd(),
        };
        // SAFETY: `beneath` and both descriptors live across the call.
        syscall_result(unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                ruleset.as_raw_fd(),
                LANDLOCK_RULE_PATH_BENEATH,
                std::ptr::from_ref(&beneath),
                0u32,
            )
        })?;
    }
    Ok(ruleset)
}

/// The kernel's Landlock ABI.
#[allow(unsafe_code)]
pub fn landlock_abi() -> io::Result<u32> {
    // SAFETY: the version query reads no attribute (a null pointer and size 0).
    let abi = syscall_result(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    })?;
    u32::try_from(abi).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}

/// What the child's hook needs, prepared before the fork.
struct Hook {
    netns: i32,
    procs: i32,
    ruleset: i32,
    vmm_dir: i32,
    nofile: u64,
    core_limit: Option<u64>,
    account: AccountConfig,
}

impl Hook {
    /// Runs in the child between fork and exec: system calls only, no allocation, no lock.
    #[allow(unsafe_code)]
    fn run(&self) -> io::Result<()> {
        // SAFETY: each number is a descriptor the parent opened and keeps open across the spawn;
        // the borrows end before `exec`.
        let (netns, procs, vmm_dir) = unsafe {
            (
                BorrowedFd::borrow_raw(self.netns),
                BorrowedFd::borrow_raw(self.procs),
                BorrowedFd::borrow_raw(self.vmm_dir),
            )
        };
        rustix::thread::move_into_link_name_space(
            netns,
            Some(rustix::thread::LinkNameSpaceType::Network),
        )?;
        rustix::io::write(procs, b"0")?;
        rustix::thread::set_no_new_privs(true)?;
        // SAFETY: the ruleset descriptor is open; the call takes no pointer.
        syscall_result(unsafe {
            libc::syscall(libc::SYS_landlock_restrict_self, self.ruleset, 0u32)
        })?;
        // SAFETY: marks descriptors close-on-exec; it takes no pointer.
        syscall_result(unsafe {
            libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            )
        })?;
        let limit = rustix::process::Rlimit {
            current: Some(self.nofile),
            maximum: Some(self.nofile),
        };
        rustix::process::setrlimit(rustix::process::Resource::Nofile, limit)?;
        if let Some(core) = self.core_limit {
            rustix::process::setrlimit(
                rustix::process::Resource::Core,
                rustix::process::Rlimit {
                    current: Some(core),
                    maximum: Some(core),
                },
            )?;
        }
        rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
        let pid = u32::try_from(rustix::process::getpid().as_raw_nonzero().get())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // The account is the base plus the pid, computed here without the allocation a refusal
        // would make: the child of a fork must not allocate.
        let id = self
            .account
            .base
            .checked_add(pid)
            .filter(|id| *id != u32::MAX)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let uid = Uid::from_raw(id);
        let gid = Gid::from_raw(id);
        rustix::fs::fchown(vmm_dir, Some(uid), Some(gid))?;
        let groups = [
            Gid::from_raw(self.account.group_gid),
            Gid::from_raw(self.account.kvm_gid),
        ];
        rustix::thread::set_thread_groups(&groups)?;
        rustix::thread::set_thread_res_gid(gid, gid, gid)?;
        rustix::thread::set_thread_res_uid(uid, uid, uid)?;
        let caps = rustix::thread::capabilities(None)?;
        if !caps.effective.is_empty() || !caps.permitted.is_empty() || !caps.inheritable.is_empty()
        {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Ok(())
    }
}

#[allow(unsafe_code)]
fn install_hook(command: &mut Command, hook: Hook) {
    // SAFETY: the hook runs in the forked child before exec. It makes system calls only, on
    // descriptors and values prepared before the fork; it takes no lock and allocates nothing,
    // so it is async-signal-safe.
    unsafe {
        command.pre_exec(move || hook.run());
    }
}

impl ChHost for LinuxHost {
    fn spawn(&self, request: &SpawnRequest<'_>) -> io::Result<Spawned> {
        request.leaf.make(request.resizable)?;
        let started = (|| -> io::Result<Spawned> {
            for dir in request.make_dirs {
                fs::create_dir_all(dir)?;
            }
            let leaf = Arc::new(LinuxLeaf::open(request.leaf, request.resizable));
            let procs = OpenOptions::new()
                .write(true)
                .open(request.leaf.path().join("cgroup.procs"))?;
            let ruleset = build_ruleset(request.ruleset)?;
            let vmm_dir = File::open(request.run_dir.vmm_dir())?;
            let mut command = Command::new(&request.command.binary);
            command
                .args(&request.command.args)
                .env_clear()
                .current_dir(&request.command.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            install_hook(
                &mut command,
                Hook {
                    netns: self.netns.as_raw_fd(),
                    procs: procs.as_raw_fd(),
                    ruleset: ruleset.as_raw_fd(),
                    vmm_dir: vmm_dir.as_raw_fd(),
                    nofile: request.nofile,
                    core_limit: (!request.account.core_dumps).then_some(NO_CORE_LIMIT_BYTES),
                    account: request.account,
                },
            );
            let child = command.spawn()?;
            let pid = child.id();
            // The watcher reaps the child through its pidfd; the handle is not waited on.
            drop(child);
            let process = LinuxProcess::bind(pid, None, true, &self.runtime)?;
            Ok(Spawned {
                process,
                leaf: leaf as Arc<dyn LeafControl>,
            })
        })();
        if started.is_err() {
            let _ = request.leaf.remove();
        }
        started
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
