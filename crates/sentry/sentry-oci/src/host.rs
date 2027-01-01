//! What the runtime asks of the guest kernel and of the processes it starts, behind one trait so
//! that the commands' logic runs against a fake in tests. [`SystemHost`] is the real one: the
//! Linux-only steps answer a typed refusal on any other system.

use std::fs::File;
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};

use agentrun_sentry_control::TerminalSize;

use crate::error::Error;
use crate::idmap::IdMap;
use crate::spec::{Namespaces, SpecView, UserNamespace};

/// The container's user namespace as the runtime holds it: its descriptor and its maps.
#[derive(Debug)]
pub struct UserNs {
    pub fd: OwnedFd,
    pub uid: Vec<IdMap>,
    pub gid: Vec<IdMap>,
}

/// What the view's preparation needs.
#[derive(Debug)]
pub struct ViewRequest<'a> {
    pub view: &'a SpecView,
    /// The container's state directory; the mount area is its `mnt/`.
    pub dir: &'a Path,
    /// The container's user namespace.
    pub userns: Option<&'a UserNs>,
}

/// A directory of the view: `--bind-flags LETTERS --bind-fd FD PLACE`.
#[derive(Debug)]
pub struct DirBind {
    pub letters: String,
    pub fd: OwnedFd,
    pub place: String,
}

/// One file of the view: `--bind-flags LETTERS --bind-file-fd FD NAME PLACE`.
#[derive(Debug)]
pub struct FileBind {
    pub letters: String,
    pub dir: OwnedFd,
    pub name: String,
    pub place: String,
}

/// The prepared view: the root's bind first, then each mount's in the spec's order with its
/// submounts, then the binds of one file; and the first process's working directory.
#[derive(Debug, Default)]
pub struct View {
    pub binds: Vec<DirBind>,
    pub files: Vec<FileBind>,
    /// The working directory resolved through the root's links.
    pub cwd: String,
}

/// What entering the namespaces needs.
#[derive(Debug)]
pub struct EnterRequest<'a> {
    pub namespaces: &'a Namespaces,
    /// A keeper makes its own IPC namespace; an application container's sentry makes its own.
    pub keeper: bool,
    pub userns: Option<&'a UserNs>,
    pub hostname: Option<&'a str>,
    pub domainname: Option<&'a str>,
    pub sysctls: &'a [(String, String)],
    pub oom_score_adj: Option<i16>,
}

/// A pseudo-terminal: the master goes to the console socket, the slave to the process.
#[derive(Debug)]
pub struct Console {
    pub master: OwnedFd,
    pub slave: OwnedFd,
}

/// The sentry's start.
#[derive(Debug)]
pub struct SentryStart<'a> {
    pub program: &'a Path,
    /// Every argument, in order.
    pub args: Vec<String>,
    /// The descriptors the arguments name, made inheritable.
    pub fds: Vec<BorrowedFd<'a>>,
    /// The listening control socket (also among `fds`).
    pub control: BorrowedFd<'a>,
    /// The sentry's standard error.
    pub log: &'a File,
}

/// The start of a helper of the runtime itself (`__keeper`, `__exec-proxy`), which reports on a
/// ready descriptor.
#[derive(Debug)]
pub struct HelperStart<'a> {
    pub program: &'a Path,
    /// The words before `--ready-fd N`.
    pub before: Vec<String>,
    /// The words after it.
    pub after: Vec<String>,
    /// A user namespace the child joins between its fork and its exec.
    pub userns: Option<BorrowedFd<'a>>,
    /// Null standard I/O (the keeper); otherwise the runtime's own (the exec proxy).
    pub null_stdio: bool,
}

/// What the runtime asks of the guest kernel.
pub trait Host: Sync {
    /// The start time of a process in clock ticks; `None` when it has no stat or is a zombie.
    fn start_time(&self, pid: i32) -> Option<u64>;
    /// Sends a signal to a process.
    fn signal(&self, pid: i32, signal: i32) -> io::Result<()>;
    /// The first argument of a process's command line.
    fn first_argument(&self, pid: i32) -> Option<Vec<u8>>;
    /// The runtime's own cgroup: the line `0::` of `/proc/self/cgroup`.
    fn own_cgroup(&self) -> io::Result<String>;
    /// The runtime's own PID.
    fn own_pid(&self) -> i32;

    /// Reads a cgroup file.
    fn cgroup_read(&self, path: &Path) -> io::Result<String>;
    /// Writes a cgroup file, which must exist.
    fn cgroup_write(&self, path: &Path, value: &str) -> io::Result<()>;
    /// Makes a cgroup directory.
    fn cgroup_make(&self, path: &Path) -> io::Result<()>;
    /// Removes a cgroup directory.
    fn cgroup_remove(&self, path: &Path) -> io::Result<()>;

    /// Makes or opens the container's user namespace.
    fn user_namespace(&self, plan: &UserNamespace) -> Result<Option<UserNs>, Error>;
    /// Prepares the mount area, the mount points and the working directory.
    fn prepare_view(&self, request: &ViewRequest<'_>) -> Result<View, Error>;
    /// Detaches the mount area; one that is not mounted is fine.
    fn detach_area(&self, area: &Path) -> Result<(), Error>;
    /// Enters the namespaces, writes the sysctls, the ping range and `oom_score_adj`.
    fn enter(&self, request: &EnterRequest<'_>) -> Result<(), Error>;
    /// Brings a program's loaded segments into the page cache; a failure only costs time.
    fn read_ahead(&self, program: &Path);
    /// Opens the switcher's device.
    fn open_aspace(&self) -> Result<OwnedFd, Error>;
    /// The guest kernel's command line; empty where it cannot be read.
    fn command_line(&self) -> String;
    /// Opens a pseudo-terminal of a size.
    fn open_console(&self, size: Option<TerminalSize>) -> Result<Console, Error>;
    /// Makes a terminal the runtime's controlling terminal.
    fn take_terminal(&self, slave: BorrowedFd<'_>) -> Result<(), Error>;
    /// Starts the sentry; answers its PID.
    fn start_sentry(&self, start: &SentryStart<'_>) -> Result<i32, Error>;
    /// Starts a helper; answers its PID and the read end of its ready descriptor.
    fn start_helper(&self, start: &HelperStart<'_>) -> Result<(i32, File), Error>;
    /// Runs the sentry's dump tool with the runtime's standard output; answers its status.
    fn run_dump(&self, program: &Path, args: &[String]) -> Result<i32, Error>;
}

/// The guest kernel's paths the runtime reads and writes, beside the state directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// The cgroup2 hierarchy.
    pub cgroup_root: PathBuf,
    /// The guest index the agent reads.
    pub index_dir: PathBuf,
    /// The runtime's own executable.
    pub executable: PathBuf,
}

impl Paths {
    /// The paths of a guest.
    pub fn system() -> Paths {
        Paths {
            cgroup_root: PathBuf::from("/sys/fs/cgroup"),
            index_dir: PathBuf::from(crate::index::INDEX_DIR),
            executable: std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("/agentrun/bin/agentrun-sentry-oci")),
        }
    }

    /// The sentry beside the runtime's executable.
    pub fn sentry(&self) -> Result<PathBuf, Error> {
        let sentry = self
            .executable
            .parent()
            .map(|p| p.join("agentrun-sentry"))
            .filter(|p| p.is_file());
        sentry.ok_or_else(|| {
            crate::error::refused(format!(
                "no agentrun-sentry beside {}",
                self.executable.display()
            ))
        })
    }
}

/// The real host.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemHost;

/// Parses field 22 (the start time) of `/proc/<pid>/stat`; `None` for a zombie or a dead process.
pub fn parse_stat_start(stat: &str) -> Option<u64> {
    let after = &stat[stat.rfind(')')? + 1..];
    let fields: Vec<&str> = after.split_whitespace().collect();
    // The first field after the name is field 3, the state.
    let state = *fields.first()?;
    if state == "Z" || state == "X" || state == "x" {
        return None;
    }
    fields.get(22 - 3)?.parse().ok()
}

/// The path of a cgroup from the `0::` line of `/proc/self/cgroup`.
pub fn parse_own_cgroup(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("0::"))
        .map(str::to_owned)
}

/// Whether the kernel command line holds a word, as a whole word.
pub fn cmdline_has(cmdline: &str, word: &str) -> bool {
    cmdline.split_whitespace().any(|w| w == word)
}

/// The value of an argument `key=value` of the kernel command line: the last of several.
pub fn cmdline_value<'a>(cmdline: &'a str, key: &str) -> Option<&'a str> {
    let of = |w: &'a str| w.strip_prefix(key)?.strip_prefix('=');
    cmdline.split_whitespace().filter_map(of).next_back()
}

#[cfg(test)]
#[path = "host.test.rs"]
mod tests;
