//! Starting a process on a macOS guest. A command runs as root, outside the user's session, in a
//! process group of its own with three pipes.
//!
//! - The program is resolved to an absolute path before the start (against the command's `PATH`
//!   and its working directory), so the standard library starts it with `posix_spawn`, which
//!   takes a process group, a working directory and the pipes as attributes and file actions.
//! - macOS sets close-on-exec apart from creating a descriptor, so every start, and every
//!   descriptor the agent makes, holds the [`SpawnGate`]: no child inherits a pipe of another
//!   start or a vsock connection of the agent.
//! - One kqueue tells each leader's end, with its status, without reaping it: the leader stays a
//!   zombie until its output drains, so its process group cannot be reused under a kill.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;

use agentrun_agent_core::SpawnError;
use parking_lot::{Mutex, MutexGuard};

/// The `PATH` a command gets unless its request names one.
pub const DEFAULT_PATH: &str = "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// Root's home, a command's working directory unless its request names one.
pub const ROOT_HOME: &str = "/var/root";

/// The lock every start and every descriptor the agent makes holds: on macOS a descriptor is
/// made first and marked close-on-exec after, and no start may come between.
#[derive(Clone, Debug, Default)]
pub struct SpawnGate {
    lock: Arc<Mutex<()>>,
}

impl SpawnGate {
    /// Starts `command` under the gate.
    pub fn spawn(&self, command: &mut Command) -> std::io::Result<Child> {
        let _held = self.lock.lock();
        command.spawn()
    }

    /// Holds the gate while a descriptor is made and marked close-on-exec.
    pub fn hold(&self) -> MutexGuard<'_, ()> {
        self.lock.lock()
    }
}

/// A command's environment: root's defaults, then the request's own values over them.
pub fn environment(request: &[(String, String)]) -> Vec<(String, String)> {
    let mut env: BTreeMap<String, String> = [
        ("HOME", ROOT_HOME),
        ("LOGNAME", "root"),
        ("PATH", DEFAULT_PATH),
        ("SHELL", "/bin/zsh"),
        ("USER", "root"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .collect();
    for (name, value) in request {
        env.insert(name.clone(), value.clone());
    }
    env.into_iter().collect()
}

/// A command's working directory: the request's, else root's home where it exists, else `/`.
pub fn working_directory(requested: Option<&str>, home_exists: bool) -> String {
    match requested {
        Some(cwd) => cwd.to_string(),
        None if home_exists => ROOT_HOME.to_string(),
        None => "/".to_string(),
    }
}

/// The absolute path of `program`: itself where absolute, joined to `cwd` where it names a
/// directory, else the first executable of that name in `path`.
pub fn resolve_program(
    program: &str,
    path: &str,
    cwd: &str,
    executable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    if program.contains('/') {
        let candidate = Path::new(cwd).join(program);
        return executable(&candidate).then_some(candidate);
    }
    path.split(':')
        .filter(|directory| !directory.is_empty())
        .map(|directory| Path::new(cwd).join(directory).join(program))
        .find(|candidate| executable(candidate))
}

/// Whether `path` is a regular file someone may execute.
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// The exit code of a wait status: the exit status, or 128 plus the signal that ended it.
pub fn exit_code_of_status(status: i32) -> i64 {
    let signal = status & 0x7f;
    if signal == 0 {
        i64::from((status >> 8) & 0xff)
    } else if signal != 0x7f {
        128 + i64::from(signal)
    } else {
        -1
    }
}

/// The refusal of a start that failed before a child existed.
pub fn spawn_refusal(error: &std::io::Error, program: &str) -> SpawnError {
    use std::io::ErrorKind;
    let refusal = match error.kind() {
        ErrorKind::NotFound | ErrorKind::PermissionDenied => {
            agentrun_agent_core::invalid(format!("`{program}` is missing or not executable"))
        }
        ErrorKind::OutOfMemory => {
            agentrun_agent_core::exhausted(format!("short of memory to start `{program}`"))
        }
        _ if matches!(
            error.raw_os_error(),
            Some(libc::EAGAIN | libc::EMFILE | libc::ENFILE | libc::ENOMEM)
        ) =>
        {
            agentrun_agent_core::exhausted(format!(
                "short of processes, descriptors or memory to start `{program}`"
            ))
        }
        _ => agentrun_agent_core::internal(format!("cannot start `{program}`: {error}")),
    };
    SpawnError::refused(refusal)
}

#[cfg(target_os = "macos")]
pub use macos::{ExitWatcher, Launcher};

#[cfg(target_os = "macos")]
mod macos {
    use std::collections::HashMap;
    use std::mem::MaybeUninit;
    use std::os::fd::OwnedFd;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_agent_core::{
        BoxFuture, ExitInfo, LaunchSpec, ProcessControl, ProcessInput, ProcessOutput, Signal,
        SpawnError, SpawnedProcess,
    };
    use agentrun_guest_wire::operations::OutputStream;
    use parking_lot::Mutex;
    use rustix::event::kqueue::{Event, EventFilter, EventFlags, ProcessEvents, kevent, kqueue};
    use rustix::io::Errno;
    use rustix::process::{
        Pid, WaitId, WaitIdOptions, WaitOptions, kill_process_group, test_kill_process,
        test_kill_process_group, waitid, waitpid,
    };
    use tokio::io::unix::AsyncFd;
    use tokio::sync::oneshot;

    use super::{
        ROOT_HOME, SpawnGate, environment, exit_code_of_status, is_executable, resolve_program,
        spawn_refusal, working_directory,
    };
    use crate::profile::ProfileAdmission;
    use crate::stream::FdStream;

    /// The end of a process the agent cannot watch.
    fn unwatched() -> ExitInfo {
        ExitInfo {
            code: -1,
            setup_error: Some("the agent cannot watch the process".to_string()),
        }
    }

    /// One kqueue that tells each watched leader's end and its status, without reaping it.
    #[derive(Debug)]
    pub struct ExitWatcher {
        queue: AsyncFd<OwnedFd>,
        waiters: Mutex<HashMap<u32, oneshot::Sender<ExitInfo>>>,
    }

    impl ExitWatcher {
        /// Makes the kqueue and starts the task that reads it. Must run on the runtime.
        pub fn start(gate: &SpawnGate) -> std::io::Result<Arc<ExitWatcher>> {
            let queue = {
                let _held = gate.hold();
                let queue = kqueue()?;
                rustix::io::fcntl_setfd(&queue, rustix::io::FdFlags::CLOEXEC)?;
                queue
            };
            let watcher = Arc::new(ExitWatcher {
                queue: crate::stream::register(queue, tokio::io::Interest::READABLE)?,
                waiters: Mutex::new(HashMap::new()),
            });
            tokio::spawn(Arc::clone(&watcher).read());
            Ok(watcher)
        }

        /// Watches the leader `pid`, a child of the agent: answers its end once.
        pub fn watch(&self, pid: u32) -> oneshot::Receiver<ExitInfo> {
            let (done, end) = oneshot::channel();
            let Some(process) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
                let _ = done.send(unwatched());
                return end;
            };
            self.waiters.lock().insert(pid, done);
            let flags =
                ProcessEvents::EXIT | ProcessEvents::from_bits_retain(libc::NOTE_EXITSTATUS);
            let change = Event::new(
                EventFilter::Proc {
                    pid: process,
                    flags,
                },
                EventFlags::ADD | EventFlags::ONESHOT,
                std::ptr::null_mut(),
            );
            let mut none: [MaybeUninit<Event>; 0] = [];
            // SAFETY: the change names a process, no descriptor, and the call lends no buffer
            // past its return.
            #[allow(unsafe_code)]
            let registered = unsafe {
                kevent(
                    self.queue.get_ref(),
                    &[change],
                    &mut none,
                    Some(Duration::ZERO),
                )
            };
            // A leader that ended before the registration fires no event: its status is read
            // without reaping it.
            let ended = waitid(
                WaitId::Pid(process),
                WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
            );
            let info = match (ended, registered) {
                (Ok(Some(status)), _) => Some(ExitInfo {
                    code: match (status.exit_status(), status.terminating_signal()) {
                        (Some(code), _) => i64::from(code),
                        (None, Some(signal)) => 128 + i64::from(signal),
                        (None, None) => -1,
                    },
                    setup_error: None,
                }),
                (_, Err(_)) => Some(unwatched()),
                (_, Ok(_)) => None,
            };
            if let Some(info) = info {
                self.finish(pid, info);
            }
            end
        }

        fn finish(&self, pid: u32, info: ExitInfo) {
            if let Some(done) = self.waiters.lock().remove(&pid) {
                let _ = done.send(info);
            }
        }

        /// Reads the kqueue's events for the life of the agent.
        async fn read(self: Arc<ExitWatcher>) {
            loop {
                let Ok(mut guard) = self.queue.readable().await else {
                    return;
                };
                let mut events = [const { MaybeUninit::<Event>::uninit() }; 32];
                // SAFETY: no change is made, and the events are written into the buffer only.
                #[allow(unsafe_code)]
                let fetched =
                    unsafe { kevent(self.queue.get_ref(), &[], &mut events, Some(Duration::ZERO)) };
                match fetched {
                    Ok((ready, _)) if !ready.is_empty() => {
                        for event in ready.iter() {
                            if let EventFilter::Proc { pid, .. } = event.filter() {
                                let status = i32::try_from(event.data()).unwrap_or(-1);
                                self.finish(
                                    pid.as_raw_nonzero().get().unsigned_abs(),
                                    ExitInfo {
                                        code: exit_code_of_status(status),
                                        setup_error: None,
                                    },
                                );
                            }
                        }
                    }
                    Ok(_) => guard.clear_ready(),
                    Err(_) => return,
                }
            }
        }
    }

    /// Starts processes.
    #[derive(Clone, Debug)]
    pub struct Launcher {
        /// The lock of starts and descriptors.
        pub gate: SpawnGate,
        /// The leaders' ends.
        pub exits: Arc<ExitWatcher>,
    }

    fn undriven(error: std::io::Error) -> SpawnError {
        SpawnError {
            error: agentrun_agent_core::internal(format!("cannot drive the child: {error}")),
            indeterminate: true,
        }
    }

    impl Launcher {
        /// Builds and starts a process. Blocks for the start; must run on the runtime.
        pub fn start(&self, spec: LaunchSpec) -> Result<SpawnedProcess, SpawnError> {
            ProfileAdmission::check_launch(&spec).map_err(SpawnError::refused)?;
            let env = environment(&spec.env);
            let path = env
                .iter()
                .find(|(name, _)| name == "PATH")
                .map_or("", |(_, value)| value.as_str());
            // Root's home is the default where the agent may enter it (it runs as root).
            let cwd = working_directory(spec.cwd.as_deref(), std::fs::read_dir(ROOT_HOME).is_ok());
            if !std::path::Path::new(&cwd).is_dir() {
                return Err(SpawnError::refused(agentrun_agent_core::invalid(format!(
                    "the working directory `{cwd}` is not a directory"
                ))));
            }
            let name = spec.argv[0].clone();
            let program = resolve_program(&name, path, &cwd, is_executable).ok_or_else(|| {
                SpawnError::refused(agentrun_agent_core::invalid(format!(
                    "`{name}` is missing or not executable"
                )))
            })?;
            let mut command = Command::new(&program);
            command
                .arg0(&name)
                .args(&spec.argv[1..])
                .env_clear()
                .envs(env)
                .current_dir(&cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .process_group(0);
            let mut child = self
                .gate
                .spawn(&mut command)
                .map_err(|error| spawn_refusal(&error, &name))?;
            let pid = child.id();
            let exit = self.exits.watch(pid);
            let control = Box::new(MacProcess {
                pid,
                exit: Mutex::new(Some(exit)),
                left: Mutex::new(None),
            });
            let stream = |fd: Option<OwnedFd>| -> Result<FdStream, SpawnError> {
                let fd = fd.ok_or_else(|| undriven(std::io::ErrorKind::NotFound.into()))?;
                FdStream::new(fd, false).map_err(undriven)
            };
            let streams = stream(child.stdin.take().map(OwnedFd::from)).and_then(|stdin| {
                Ok((
                    stdin,
                    stream(child.stdout.take().map(OwnedFd::from))?,
                    stream(child.stderr.take().map(OwnedFd::from))?,
                ))
            });
            let (stdin, stdout, stderr) = match streams {
                Ok(streams) => streams,
                Err(error) => {
                    let _ = control.signal(Signal::Kill);
                    return Err(error);
                }
            };
            Ok(SpawnedProcess {
                pid,
                input: Some(Box::new(stdin) as ProcessInput),
                outputs: vec![
                    (OutputStream::Stdout, Box::new(stdout) as ProcessOutput),
                    (OutputStream::Stderr, Box::new(stderr) as ProcessOutput),
                ],
                control,
            })
        }
    }

    /// A started process's handle.
    struct MacProcess {
        pid: u32,
        exit: Mutex<Option<oneshot::Receiver<ExitInfo>>>,
        /// Whether the leader left something in its group when it was reaped, and nobody ended
        /// it since; none while the leader is unreaped.
        left: Mutex<Option<bool>>,
    }

    impl MacProcess {
        fn group(&self) -> std::io::Result<Pid> {
            i32::try_from(self.pid)
                .ok()
                .and_then(Pid::from_raw)
                .ok_or_else(|| std::io::ErrorKind::InvalidInput.into())
        }
    }

    impl ProcessControl for MacProcess {
        fn signal(&self, signal: Signal) -> std::io::Result<()> {
            let signal = match signal {
                Signal::Terminate => rustix::process::Signal::TERM,
                Signal::Kill => rustix::process::Signal::KILL,
            };
            kill_process_group(self.group()?, signal).map_err(Into::into)
        }

        fn resize(&self, _rows: u16, _columns: u16) -> std::io::Result<()> {
            Err(std::io::ErrorKind::Unsupported.into())
        }

        fn exited(&self) -> BoxFuture<ExitInfo> {
            let exit = self.exit.lock().take();
            Box::pin(async move {
                match exit {
                    Some(exit) => exit.await.unwrap_or_else(|_| unwatched()),
                    None => std::future::pending().await,
                }
            })
        }

        fn reap(&self) {
            let mut left = self.left.lock();
            let mut found = false;
            if let Ok(pid) = self.group() {
                let _ = waitpid(Some(pid), WaitOptions::NOHANG);
                found = test_kill_process_group(pid).is_ok();
            }
            *left = Some(found);
        }

        fn end_left(&self) -> bool {
            let mut left = self.left.lock();
            let Ok(group) = self.group() else {
                return false;
            };
            // The kernel gives a number out again only once no group has it: where nobody is the
            // leader and the group has a member, the group is the one that the leader left.
            let is_ours = match *left {
                None => true,
                Some(found) => {
                    *left = Some(false);
                    found && test_kill_process(group) == Err(Errno::SRCH)
                }
            };
            is_ours && kill_process_group(group, rustix::process::Signal::KILL).is_ok()
        }
    }
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
