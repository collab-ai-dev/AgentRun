//! The agent's sentry on Linux: the steps of a start and of an end, as system calls.
//!
//! - **Start**: a private tmpfs at `/run/agentrun-sentry` unless one is there; the control
//!   directory `<n>` with its listening socket and the sentry's empty root; `/dev/aspace` and the
//!   tenant tree's root; the bind point, a shared tmpfs at `<n>/mounts`; the stage; the log pipe;
//!   the user namespace where the command line asks one; the sentry, executed with an empty
//!   environment, standard input from `/dev/null`, its errors on its log, a process group of its
//!   own and only the named descriptors inheritable; then the connection, made before the
//!   listener is dropped, so a sentry that died resets it.
//! - **End**: a short wait for the status of a sentry that ended by itself, left unreaped so its
//!   PID names no other; `SIGKILL` to the sentry's process group, the sentry reaped, and a wait until no
//!   process of the group is left (the orphan collector reaps the rest); then the bind point and
//!   each bind left in the stage detached, and each directory removed where it is empty.
//! - **A bind of the view**: the tenant's place, opened within the tree, bound (not recursively)
//!   in the private stage, made private, remounted `nodev,nosuid` with the flags of its line,
//!   then moved below the shared bind point, where the sentry's slave copy takes it with those
//!   flags. Its unbind unmounts it there, strictly or detached, and removes its directory.

use std::os::fd::{AsRawFd as _, BorrowedFd, OwnedFd, RawFd};
use std::os::unix::fs::DirBuilderExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rustix::fs::{Mode, OFlags};
use rustix::mount::{MountFlags, MountPropagationFlags, UnmountFlags};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, WaitOptions};

use super::args::{Launch, control_name, sentry_args};
use super::view::BindFlags;
use super::{Booted, SentryHost, StartPlan, Unbound, ended};

/// Where every control directory of the agent's sentries lives.
pub const RUN_DIR: &str = "/run/agentrun-sentry";
/// The device of the sentry's address spaces.
pub const ASPACE: &str = "/dev/aspace";
/// The longest pause between two looks for a process of an ended sentry's group.
const LOOK_MOST: Duration = Duration::from_millis(50);
/// The tries at a control directory's name that no other start took.
const NAME_TRIES: u32 = 8;

/// The system under the agent's sentry.
#[derive(Debug)]
pub struct KernelHost {
    /// The sentry's binary.
    pub binary: PathBuf,
    /// The tenant's tree, the view's `/`.
    pub tree: PathBuf,
}

fn failed(what: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |error| format!("cannot {what}: {error}")
}

fn errno(what: &str) -> impl Fn(rustix::io::Errno) -> String + '_ {
    move |error| format!("cannot {what}: {error}")
}

/// Makes the directory where the control directories live a private tmpfs, unless one is
/// mounted there.
fn run_dir() -> Result<(), String> {
    let run = Path::new(RUN_DIR);
    if !run.is_dir() {
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(run)
            .map_err(failed("make the sentry's run directory"))?;
    }
    let parent = run.parent().unwrap_or(Path::new("/"));
    let mounted = rustix::fs::stat(run)
        .and_then(|own| Ok(own.st_dev != rustix::fs::stat(parent)?.st_dev))
        .map_err(errno("look at the sentry's run directory"))?;
    if !mounted {
        rustix::mount::mount(
            "tmpfs",
            run,
            "tmpfs",
            MountFlags::NODEV | MountFlags::NOSUID | MountFlags::NOEXEC,
            c"mode=0700,size=64k",
        )
        .map_err(errno("mount the sentry's run directory"))?;
    }
    Ok(())
}

/// Makes a control directory `<n>` that no other start took.
fn control_dir() -> Result<PathBuf, String> {
    let pid = rustix::process::getpid()
        .as_raw_nonzero()
        .get()
        .unsigned_abs();
    let mut last = None;
    for _ in 0..NAME_TRIES {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let dir = Path::new(RUN_DIR).join(control_name(pid, nanos));
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => return Err(failed("make the control directory")(error)),
        }
    }
    Err(format!(
        "cannot name a control directory: {}",
        last.map_or_else(String::new, |error| error.to_string())
    ))
}

fn make_dir(path: &Path, mode: u32, what: &str) -> Result<(), String> {
    std::fs::DirBuilder::new()
        .mode(mode)
        .create(path)
        .map_err(failed(what))
}

fn open_path(path: &Path, what: &str) -> Result<OwnedFd, String> {
    rustix::fs::open(
        path,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(errno(what))
}

/// Makes the named descriptors inheritable in the child alone, between its fork and its exec,
/// so a process another thread starts meanwhile inherits none of them.
#[allow(unsafe_code)]
fn inherit_in_child(command: &mut Command, fds: Vec<RawFd>) {
    // SAFETY: the hook runs in the forked child before exec and makes one system call for each
    // descriptor, allocating nothing. Each descriptor is open in the child: the parent holds it
    // open across the spawn, and the child's table is a copy of the parent's.
    unsafe {
        command.pre_exec(move || {
            for fd in &fds {
                // SAFETY: as above, `fd` is open in this process for the call.
                let fd = BorrowedFd::borrow_raw(*fd);
                rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::empty())?;
            }
            Ok(())
        });
    }
}

impl KernelHost {
    fn start_in(&self, dir: &Path, plan: &StartPlan) -> Result<Booted, String> {
        let socket = dir.join("control.sock");
        let listener = UnixListener::bind(&socket).map_err(failed("bind the control socket"))?;
        let root = dir.join("root");
        make_dir(&root, 0o700, "make the sentry's root")?;
        let aspace = rustix::fs::open(ASPACE, OFlags::RDWR | OFlags::CLOEXEC, Mode::empty())
            .map_err(errno("open /dev/aspace"))?;
        let tree = open_path(&self.tree, "open the tenant's tree")?;
        let mounts = dir.join("mounts");
        make_dir(&mounts, 0o755, "make the bind point")?;
        rustix::mount::mount(
            "tmpfs",
            &mounts,
            "tmpfs",
            MountFlags::NODEV | MountFlags::NOSUID | MountFlags::NOEXEC,
            c"mode=0755,size=64k",
        )
        .map_err(errno("mount the bind point"))?;
        rustix::mount::mount_change(&mounts, MountPropagationFlags::SHARED)
            .map_err(errno("share the bind point"))?;
        let bind_point = open_path(&mounts, "open the bind point")?;
        // A bind moves out of the stage only where the mount it sits on is not shared.
        rustix::mount::mount_change(RUN_DIR, MountPropagationFlags::PRIVATE)
            .map_err(errno("make the control directory's mount private"))?;
        make_dir(&dir.join("stage"), 0o700, "make the stage")?;
        let (log_read, log_write) = std::io::pipe().map_err(failed("make the log pipe"))?;
        let log_write = OwnedFd::from(log_write);
        let userns = if plan.settings.userns {
            Some(
                crate::tenant::make_user_namespace(&crate::tenant::tenant_map())
                    .map_err(|error| format!("cannot make the user namespace: {error}"))?,
            )
        } else {
            None
        };
        let launch = Launch {
            log: log_write.as_raw_fd(),
            aspace: aspace.as_raw_fd(),
            control: listener.as_raw_fd(),
            confine: &root,
            bind_point: bind_point.as_raw_fd(),
            barrier: plan.settings.barrier,
            closed: plan.settings.closed,
            network_namespaces: plan.settings.network_namespaces,
            userns: userns.as_ref().map(|fd| fd.as_raw_fd()),
            file_rules: plan.settings.file_rules,
            tenant_user: plan.tenant_user.as_ref(),
            root: tree.as_raw_fd(),
        };
        let mut inherited = vec![
            launch.log,
            launch.aspace,
            launch.control,
            launch.bind_point,
            launch.root,
        ];
        inherited.extend(launch.userns);
        let pid = {
            let errors = log_write
                .try_clone()
                .map_err(failed("open the sentry's log"))?;
            let mut command = Command::new(&self.binary);
            command
                .args(sentry_args(&launch))
                .env_clear()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::from(errors))
                .process_group(0);
            inherit_in_child(&mut command, inherited);
            let child = command
                .spawn()
                .map_err(failed(&format!("start {}", self.binary.display())))?;
            child.id()
        };
        let pid = i32::try_from(pid).map_err(|_| "the sentry's PID is out of range".to_string())?;
        drop(userns);
        let control = match UnixStream::connect(&socket) {
            Ok(control) => control,
            Err(error) => {
                self.stop(pid);
                return Err(failed("connect to the sentry")(error));
            }
        };
        drop(listener);
        drop(aspace);
        drop(tree);
        drop(bind_point);
        drop(log_write);
        Ok(Booted {
            control,
            log: Box::new(log_read),
            pid,
            dir: dir.to_path_buf(),
        })
    }
}

impl SentryHost for KernelHost {
    fn start(&self, plan: &StartPlan) -> Result<Booted, String> {
        run_dir()?;
        let dir = control_dir()?;
        let started = self.start_in(&dir, plan);
        if started.is_err() {
            self.clear(&dir);
        }
        started
    }

    fn ended(&self, pid: i32, most: Duration) -> Option<i32> {
        let pid = Pid::from_raw(pid)?;
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        let until = Instant::now() + most;
        let mut pause = Duration::from_millis(1);
        loop {
            match rustix::process::waitid(WaitId::Pid(pid), options) {
                Ok(Some(status)) => {
                    let signal = || Some(ended::SIGNALLED + status.terminating_signal()?);
                    return status.exit_status().or_else(signal);
                }
                Ok(None) if Instant::now() < until => {
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(LOOK_MOST);
                }
                Err(rustix::io::Errno::INTR) => {}
                Ok(None) | Err(_) => return None,
            }
        }
    }

    fn stop(&self, pid: i32) {
        let Some(group) = Pid::from_raw(pid) else {
            return;
        };
        let _ = rustix::process::kill_process_group(group, Signal::KILL);
        // The sentry is a birth thread's child, reaped here; its own children are the orphan
        // collector's.
        while let Err(rustix::io::Errno::INTR) =
            rustix::process::waitpid(Some(group), WaitOptions::empty())
        {}
        let mut pause = Duration::from_millis(1);
        while rustix::process::test_kill_process_group(group).is_ok() {
            let _ = rustix::process::kill_process_group(group, Signal::KILL);
            std::thread::sleep(pause);
            pause = (pause * 2).min(LOOK_MOST);
        }
    }

    fn clear(&self, dir: &Path) {
        let mounts = dir.join("mounts");
        let stage = dir.join("stage");
        let _ = rustix::mount::unmount(&mounts, UnmountFlags::DETACH);
        if let Ok(entries) = std::fs::read_dir(&stage) {
            for entry in entries.flatten() {
                let _ = rustix::mount::unmount(entry.path(), UnmountFlags::DETACH);
            }
        }
        // A directory is removed where it is empty, never emptied.
        let _ = std::fs::remove_dir(&stage);
        let _ = std::fs::remove_file(dir.join("control.sock"));
        let _ = std::fs::remove_dir(dir.join("root"));
        let _ = std::fs::remove_dir(&mounts);
        let _ = std::fs::remove_dir(dir);
    }

    fn mountinfo(&self) -> Result<String, String> {
        std::fs::read_to_string("/proc/self/mountinfo").map_err(failed("read the mount table"))
    }

    fn bind(&self, dir: &Path, name: &str, path: &str, flags: BindFlags) -> Result<(), String> {
        let stage = dir.join("stage").join(name);
        let below = dir.join("mounts").join(name);
        make_dir(&stage, 0o700, "make a bind's stage")?;
        let staged = self.stage(&stage, path, flags).and_then(|()| {
            make_dir(&below, 0o755, "make a bind's place below the bind point")?;
            rustix::mount::mount_move(&stage, &below).map_err(|error| {
                let _ = std::fs::remove_dir(&below);
                errno(&format!("move the bind of {path} below the bind point"))(error)
            })
        });
        if staged.is_err() {
            let _ = rustix::mount::unmount(&stage, UnmountFlags::DETACH);
        }
        let _ = std::fs::remove_dir(&stage);
        staged
    }

    fn unbind(&self, dir: &Path, name: &str, strict: bool) -> Result<(), Unbound> {
        let below = dir.join("mounts").join(name);
        let flags = if strict {
            UnmountFlags::NOFOLLOW
        } else {
            UnmountFlags::NOFOLLOW | UnmountFlags::DETACH
        };
        match rustix::mount::unmount(&below, flags) {
            // Not mounted (any more): nothing holds it.
            Ok(()) | Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOENT) => {}
            Err(rustix::io::Errno::BUSY) => return Err(Unbound::Busy),
            Err(error) => {
                return Err(Unbound::Failed(format!(
                    "cannot unmount the bind {name}: {error}"
                )));
            }
        }
        let _ = std::fs::remove_dir(&below);
        Ok(())
    }
}

impl KernelHost {
    /// Binds the tenant's place of `path` at `stage` and gives the bind its flags.
    fn stage(&self, stage: &Path, path: &str, flags: BindFlags) -> Result<(), String> {
        let tree = self.tree.to_string_lossy();
        let place = crate::within::resolve::open(
            &tree,
            path,
            OFlags::PATH | OFlags::DIRECTORY,
            Mode::empty(),
        )
        .map_err(failed(&format!("open {path} in the tenant's tree")))?;
        rustix::mount::mount_bind(crate::within::resolve::through(&place).as_str(), stage)
            .map_err(errno(&format!("bind {path} in the stage")))?;
        // Its own: no later mount or unmount at the tenant's place reaches the sentry's copy.
        rustix::mount::mount_change(stage, MountPropagationFlags::PRIVATE)
            .map_err(errno(&format!("make the bind of {path} private")))?;
        rustix::mount::mount_remount(stage, remount_flags(flags), c"")
            .map_err(errno(&format!("give the bind of {path} its flags")))
    }
}

/// The flags a bind's remount sets: `nodev,nosuid` and its line's, `strictatime` where the line
/// has neither `noatime` nor `relatime`, since a remount sets every flag anew.
fn remount_flags(flags: BindFlags) -> MountFlags {
    let mut bits = MountFlags::BIND | MountFlags::NODEV | MountFlags::NOSUID;
    for (on, bit) in [
        (flags.read_only, MountFlags::RDONLY),
        (flags.noexec, MountFlags::NOEXEC),
        (flags.noatime, MountFlags::NOATIME),
        (flags.nodiratime, MountFlags::NODIRATIME),
        (flags.relatime, MountFlags::RELATIME),
        (flags.strictatime(), MountFlags::STRICTATIME),
    ] {
        if on {
            bits |= bit;
        }
    }
    bits
}

/// Reads the sentry binary's loaded segments ahead, so their page cache pages are charged to
/// the agent's cgroup; a failure is logged.
pub fn read_ahead(binary: &Path) {
    if let Err(error) = agentrun_sentry_memory::read_ahead(binary) {
        crate::log::line(&format!(
            "cannot read the sentry's binary ahead, the boot goes on: {error}"
        ));
    }
}

#[cfg(test)]
#[path = "system.test.rs"]
mod tests;
