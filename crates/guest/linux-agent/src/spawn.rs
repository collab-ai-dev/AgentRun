//! Starting a process: one launcher turns a request into a command before anything starts.
//!
//! - Every child is born on one of four birth threads that live as long as the agent: a child
//!   belongs to the thread that forked it, so the orphan collector, on another thread, never
//!   sees one. Births run beside each other; at most [`BIRTHS_QUEUED`] wait for a thread, and
//!   one more is refused as busy before anything is written for it.
//! - Pipes put the child in a process group of its own; a PTY puts it in a session of its own
//!   with the PTY as its terminal. A kill reaches the group, or every process of the session.
//! - A child whose end must reach everything it started is also put in a cgroup of its own. Any
//!   other child pays nothing for it.
//! - What a child does before it runs its program is a fixed list of system calls
//!   ([`crate::launch`]): the cgroup, the session or group, the terminal, the OOM score, the
//!   groups and the IDs, and what a confined one gives up ([`crate::confine`]). A sandboxed one
//!   runs bubblewrap, which runs the command ([`crate::bubble`]).
//! - On Linux, each child's pidfd tells when the leader ended, with a wait that does not consume
//!   the status: the leader stays unreaped until its output drains.

use std::os::fd::OwnedFd;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::mpsc;
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use agentrun_agent_core::{
    BoxFuture, ExitInfo, LaunchKind, LaunchSpec, ProcessControl, ProcessInput, ProcessOutput,
    Signal, SpawnError, SpawnedProcess, WholeTree, WriteTries,
};
use agentrun_guest_wire::operations::{Confinement, OutputStream, SandboxConfinement};
use parking_lot::{Condvar, Mutex};
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::oneshot;

use crate::confine::Confine;
use crate::launch::{Child, Hook, Ids, Launch, NOT_ENTERED};
use crate::oom::OomRecord;
use crate::run_tree::{RunTree, RunTrees};
use crate::users::{Identity, environment, resolve};
use crate::workspaces::Held;

/// The birth threads.
pub(crate) const BIRTH_THREADS: usize = 4;
/// The births that wait for a thread at most.
pub const BIRTHS_QUEUED: usize = 256;

type Job = Box<dyn FnOnce() + Send>;

/// The threads every child is born on. Cloning it shares them.
#[derive(Clone, Debug)]
pub struct Births {
    jobs: mpsc::SyncSender<Job>,
    gate: Arc<Gate>,
}

/// Why a birth gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoBirth {
    /// Too many births wait: nothing was begun.
    Busy,
    /// The birth ended without an answer, so a child may exist.
    Broken,
}

impl From<NoBirth> for SpawnError {
    fn from(reason: NoBirth) -> Self {
        match reason {
            NoBirth::Busy => SpawnError::refused(agentrun_agent_core::exhausted(
                "too many processes wait for their start",
            )),
            NoBirth::Broken => SpawnError {
                error: agentrun_agent_core::internal("the start of the process broke off"),
                indeterminate: true,
            },
        }
    }
}

/// Whether births may begin, and how many run.
#[derive(Debug, Default)]
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct GateState {
    running: usize,
    is_shut: bool,
}

/// One birth that runs.
struct Birth<'a>(&'a Gate);

impl Gate {
    /// Begins a birth, once the gate is open.
    fn begin(&self) -> Birth<'_> {
        let mut state = self.state.lock();
        self.changed.wait_while(&mut state, |state| state.is_shut);
        state.running += 1;
        Birth(self)
    }
}

impl Drop for Birth<'_> {
    fn drop(&mut self) {
        self.0.state.lock().running -= 1;
        self.0.changed.notify_all();
    }
}

impl Births {
    /// Starts the birth threads.
    pub fn start() -> std::io::Result<Births> {
        let (jobs, queue) = mpsc::sync_channel::<Job>(BIRTHS_QUEUED);
        let queue = Arc::new(Mutex::new(queue));
        let gate = Arc::new(Gate::default());
        for index in 0..BIRTH_THREADS {
            let queue = Arc::clone(&queue);
            let gate = Arc::clone(&gate);
            std::thread::Builder::new()
                .name(format!("agentrun-birth-{index}"))
                .spawn(move || {
                    loop {
                        let job = queue.lock().recv();
                        match job {
                            Ok(job) => {
                                let _birth = gate.begin();
                                // The thread outlives a job that panics: a child that asked for a
                                // signal at its parent's end would get it with the thread's.
                                let job = std::panic::AssertUnwindSafe(job);
                                if std::panic::catch_unwind(job).is_err() {
                                    crate::log::line("the start of a process panicked");
                                }
                            }
                            Err(_) => return,
                        }
                    }
                })?;
        }
        Ok(Births { jobs, gate })
    }

    /// Lets no birth begin and waits until `deadline` for those that run; answers whether they
    /// ended. Where they did not, births begin again. A birth asked for meanwhile waits.
    pub fn pause(&self, deadline: Instant) -> bool {
        let mut state = self.gate.state.lock();
        state.is_shut = true;
        while state.running > 0 {
            if self
                .gate
                .changed
                .wait_until(&mut state, deadline)
                .timed_out()
            {
                break;
            }
        }
        let ended = state.running == 0;
        if !ended {
            state.is_shut = false;
            self.gate.changed.notify_all();
        }
        ended
    }

    /// Lets births begin again.
    pub fn resume(&self) {
        self.gate.state.lock().is_shut = false;
        self.gate.changed.notify_all();
    }

    /// Runs `work` on a birth thread; the answer borrows nothing. Refused at once where too many
    /// wait.
    pub fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> impl std::future::Future<Output = Result<T, NoBirth>> + Send + 'static {
        let (done, result) = oneshot::channel();
        let sent = self
            .jobs
            .try_send(Box::new(move || {
                let _ = done.send(work());
            }))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => NoBirth::Busy,
                mpsc::TrySendError::Disconnected(_) => NoBirth::Broken,
            });
        async move {
            sent?;
            result.await.map_err(|_| NoBirth::Broken)
        }
    }
}

/// A non-blocking descriptor as an async byte stream: a pipe end, a PTY master or a socket.
#[derive(Debug)]
pub struct FdStream {
    fd: AsyncFd<OwnedFd>,
    socket: bool,
    tries: WriteTries,
}

/// Registers an owned descriptor with the runtime's reactor. Must run on the runtime.
#[allow(unsafe_code)]
pub fn register(fd: OwnedFd, interest: tokio::io::Interest) -> std::io::Result<AsyncFd<OwnedFd>> {
    // SAFETY: an `OwnedFd` is a valid open descriptor that stays open, naming the same file
    // description, until it is dropped, and the `AsyncFd` owns it for its whole life.
    unsafe { AsyncFd::register_with_interest(fd, interest) }.map_err(std::io::Error::from)
}

impl FdStream {
    /// Wraps `fd`, made non-blocking. Must run on the runtime.
    pub fn new(fd: OwnedFd, socket: bool) -> std::io::Result<FdStream> {
        let flags = rustix::fs::fcntl_getfl(&fd)?;
        rustix::fs::fcntl_setfl(&fd, flags | rustix::fs::OFlags::NONBLOCK)?;
        Ok(FdStream {
            fd: register(
                fd,
                tokio::io::Interest::READABLE | tokio::io::Interest::WRITABLE,
            )?,
            socket,
            tries: WriteTries::default(),
        })
    }
}

impl AsyncRead for FdStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        loop {
            let mut guard = ready!(self.fd.poll_read_ready(cx))?;
            let unfilled = buf.initialize_unfilled();
            match guard
                .try_io(|fd| rustix::io::read(fd.get_ref(), &mut *unfilled).map_err(Into::into))
            {
                Ok(Ok(read)) => {
                    buf.advance(read);
                    return Poll::Ready(Ok(()));
                }
                // A PTY master reads EIO once its last slave closed: the end of its output.
                Ok(Err(error)) if error.raw_os_error() == Some(libc::EIO) => {
                    return Poll::Ready(Ok(()));
                }
                Ok(Err(error)) => return Poll::Ready(Err(error)),
                Err(_would_block) => {}
            }
        }
    }
}

impl FdStream {
    /// Writes what `write` writes, once there is room. A socket's write that waits is also tried
    /// from time to time: one whose peer left may never be told that it can write.
    fn poll_write_with(
        &mut self,
        cx: &mut Context<'_>,
        write: impl Fn(&OwnedFd) -> rustix::io::Result<usize>,
    ) -> Poll<std::io::Result<usize>> {
        let write = |fd: &OwnedFd| rustix::io::retry_on_intr(|| write(fd));
        loop {
            let result = match self.fd.poll_write_ready(cx) {
                Poll::Ready(guard) => {
                    match guard?.try_io(|fd| write(fd.get_ref()).map_err(Into::into)) {
                        Ok(result) => result,
                        Err(_would_block) => continue,
                    }
                }
                Poll::Pending if !self.socket => return Poll::Pending,
                Poll::Pending => {
                    ready!(self.tries.poll_due(cx));
                    match write(self.fd.get_ref()) {
                        Err(rustix::io::Errno::AGAIN) => continue,
                        result => result.map_err(Into::into),
                    }
                }
            };
            self.tries.went();
            return Poll::Ready(result);
        }
    }
}

impl AsyncWrite for FdStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.get_mut()
            .poll_write_with(cx, |fd| rustix::io::write(fd, data))
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        slices: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        self.get_mut()
            .poll_write_with(cx, |fd| rustix::io::writev(fd, slices))
    }

    fn is_write_vectored(&self) -> bool {
        true
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.socket {
            let _ = rustix::net::shutdown(self.fd.get_ref(), rustix::net::Shutdown::Write);
        }
        Poll::Ready(Ok(()))
    }
}

/// Everything a spawn needs that the request does not carry.
#[derive(Clone, Debug)]
pub struct Launcher {
    /// The image's users and groups.
    pub users: Arc<crate::users::UserFiles>,
    /// Whether the agent may change a child's IDs (it runs as root).
    pub privileged: bool,
    /// The guest's OOM kills, which the end of a child asks for its own.
    pub oom: Arc<OomRecord>,
    /// The cgroups of the commands that end with everything they started, in an agent that has
    /// the guest's cgroups.
    pub trees: Option<Arc<RunTrees>>,
    /// The program that makes a sandbox.
    pub bubblewrap: std::path::PathBuf,
    /// What a sandbox may write into.
    pub workspaces: Option<Arc<crate::workspaces::Workspaces>>,
}

/// The refusal of a start that failed before a child existed.
fn spawn_refusal(error: &std::io::Error, program: &str) -> SpawnError {
    use std::io::ErrorKind;
    if error.raw_os_error() == Some(NOT_ENTERED) {
        return not_held("the command could not enter its cgroup");
    }
    let refusal = match error.kind() {
        // The OS error is kept: the start of a child also enters its directory and runs the
        // hook, whose failures carry the same kinds as a missing or forbidden program.
        ErrorKind::NotFound | ErrorKind::PermissionDenied => agentrun_agent_core::invalid(format!(
            "`{program}` is missing or not executable: {error}"
        )),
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

/// Starts a process: in the agent's sentry in a sentry guest (the sentry's start and the request
/// on a birth thread), else on a birth thread of its own.
pub fn start(
    births: &Births,
    launcher: &Launcher,
    sentry: Option<&crate::sentry::AgentSentry>,
    spec: LaunchSpec,
) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
    if let Some(sentry) = sentry {
        let sentry = sentry.clone();
        let asked = births.run(move || sentry.ask_start(&spec));
        return Box::pin(async move { asked.await??.started().await });
    }
    let launcher = launcher.clone();
    let started = births.run(move || start_blocking(&launcher, spec));
    Box::pin(async move { drive(started.await??) })
}

/// Builds and starts a process, on a birth thread.
pub fn start_blocking(launcher: &Launcher, spec: LaunchSpec) -> Result<Started, SpawnError> {
    let unsupported = |why| SpawnError::refused(agentrun_agent_core::unsupported(why));
    let (confine, sandbox) = match &spec.confinement {
        None | Some(Confinement::None(_)) => (Confine::Free, None),
        Some(Confinement::Kernel(_)) => {
            return Err(unsupported("this guest was not built with the sentry"));
        }
        Some(_) if !cfg!(target_os = "linux") => {
            return Err(unsupported("only a Linux kernel confines a process"));
        }
        Some(Confinement::Hardened(_)) => {
            let hardened = Confine::Hardened {
                filter: crate::confine::filter(),
                privileged: launcher.privileged,
            };
            (hardened, None)
        }
        Some(Confinement::Sandbox(asked)) => (Confine::NoNewPrivileges, Some(asked.clone())),
    };
    // Two looks at the files' versions: their text is read again only once it changed.
    let (passwd, group) = launcher.users.read();
    let identity: Identity =
        resolve(spec.run_as.as_ref(), &passwd, &group).map_err(SpawnError::refused)?;
    if !identity.is_root() && !launcher.privileged {
        return Err(SpawnError::refused(agentrun_agent_core::unsupported(
            "this agent cannot change a process's user",
        )));
    }
    if sandbox.is_some() && identity.is_root() {
        return Err(SpawnError::refused(agentrun_agent_core::invalid(
            "a sandboxed process runs as a user other than root",
        )));
    }
    let program = spec.argv[0].clone();
    let environment = environment(std::env::vars(), &spec.env, &identity);
    // The home where the agent can enter it (the child changes directory before it takes the
    // identity's IDs), else the root.
    let directory = spec.cwd.clone().unwrap_or_else(|| {
        let home = std::path::Path::new(&identity.home);
        if home.is_dir() && rustix::fs::access(home, rustix::fs::Access::EXEC_OK).is_ok() {
            identity.home.clone()
        } else {
            "/".to_string()
        }
    });
    let (tree, door) = tree_of(launcher, &spec)?.unzip();
    let hook = Hook {
        door,
        must_enter: spec.whole_tree == WholeTree::Required,
        pty: matches!(spec.kind, LaunchKind::Pty { .. }),
        oom_score_adj: spec.oom_score_adj.map(|adj| adj.to_string().into_bytes()),
        ids: (launcher.privileged && !identity.is_root()).then(|| Ids {
            uid: rustix::process::Uid::from_raw(identity.uid),
            gid: rustix::process::Gid::from_raw(identity.gid),
            groups: identity
                .groups
                .iter()
                .map(|gid| rustix::process::Gid::from_raw(*gid))
                .collect(),
        }),
        confine,
    };
    let refused = |error: std::io::Error| spawn_refusal(&error, &program);
    let (stdio, streams) = match spec.kind {
        LaunchKind::Pipes => pipes().map_err(refused)?,
        LaunchKind::Pty { rows, columns } => {
            // Root's terminal is root's already.
            let owner = (launcher.privileged && !identity.is_root())
                .then(|| rustix::process::Uid::from_raw(identity.uid));
            let (master, slave) = open_pty(rows, columns, owner).map_err(refused)?;
            let clone = || slave.try_clone().map_err(refused);
            ([clone()?, clone()?, slave], Streams::Pty { master })
        }
    };
    let boxed = match sandbox {
        Some(asked) => {
            // A command of a workspace works in it, unless it names another place.
            let directory = match (&spec.cwd, &asked.workspace_id) {
                (None, Some(_)) => crate::bubble::WORKSPACE.to_owned(),
                _ => directory,
            };
            sandboxed(launcher, &asked, &hook, directory, spec.argv)?
        }
        None => Boxed {
            argv: spec.argv,
            kept: Vec::new(),
            directory,
            sandbox: None,
            workspace: None,
        },
    };
    let born = Instant::now();
    let launch = Launch {
        argv: boxed.argv,
        environment,
        directory: boxed.directory,
        stdio,
        kept: boxed.kept,
        hook,
    };
    let (child, watch) = crate::launch::start(launch).map_err(refused)?;
    Ok(Started {
        pid: child.id(),
        streams,
        child: Newborn(Some(child)),
        watch: ExitWatch(watch),
        born,
        oom: Arc::clone(&launcher.oom),
        tree,
        sandbox: boxed.sandbox,
        workspace: boxed.workspace,
    })
}

/// A command as the child runs it.
struct Boxed {
    argv: Vec<String>,
    kept: Vec<OwnedFd>,
    directory: String,
    sandbox: Option<Sandbox>,
    workspace: Option<Held>,
}

/// What is kept of a sandbox while its process runs.
#[derive(Debug)]
struct Sandbox {
    /// What bubblewrap tells of the command.
    #[cfg(target_os = "linux")]
    status: crate::bubble::Status,
    /// How long the process may run.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    most: Duration,
}

/// `argv` in the sandbox that `asked` names.
#[cfg(target_os = "linux")]
fn sandboxed(
    launcher: &Launcher,
    asked: &SandboxConfinement,
    hook: &Hook,
    directory: String,
    argv: Vec<String>,
) -> Result<Boxed, SpawnError> {
    let unsupported = |why| SpawnError::refused(agentrun_agent_core::unsupported(why));
    if !launcher.bubblewrap.is_file() {
        return Err(unsupported("the guest's tools have no bubblewrap"));
    }
    let workspace = match (&asked.workspace_id, &launcher.workspaces) {
        (None, _) => None,
        (Some(id), Some(workspaces)) => Some(
            workspaces
                .hold_for_process(id)
                .map_err(SpawnError::refused)?,
        ),
        (Some(_), None) => return Err(unsupported("this guest has no workspaces")),
    };
    let wrapped = crate::bubble::wrap(
        &launcher.bubblewrap,
        &crate::bubble::Asked {
            network: asked.network,
            workspace: workspace.as_ref().map(|held| held.view.as_str()),
            pty: hook.pty,
            directory: &directory,
        },
        argv,
    )
    .map_err(|error| {
        let refusal = format!("cannot make a sandbox ready: {error}");
        SpawnError::refused(agentrun_agent_core::internal(refusal))
    })?;
    Ok(Boxed {
        argv: wrapped.argv,
        kept: wrapped.kept,
        // bubblewrap enters the command's own directory, in the sandbox.
        directory: "/".to_owned(),
        sandbox: Some(Sandbox {
            status: wrapped.status,
            most: Duration::from_millis(asked.timeout_ms.into()),
        }),
        workspace,
    })
}

/// Another system's start refuses every sandbox before this.
#[cfg(not(target_os = "linux"))]
fn sandboxed(
    _launcher: &Launcher,
    _asked: &SandboxConfinement,
    _hook: &Hook,
    _directory: String,
    _argv: Vec<String>,
) -> Result<Boxed, SpawnError> {
    Err(SpawnError::refused(agentrun_agent_core::unsupported(
        "only a Linux kernel confines a process",
    )))
}

/// A child's input, output and errors as pipes: the child's ends, and the agent's.
fn pipes() -> std::io::Result<([OwnedFd; 3], Streams)> {
    let (child_input, stdin) = std::io::pipe()?;
    let (stdout, child_output) = std::io::pipe()?;
    let (stderr, child_errors) = std::io::pipe()?;
    Ok((
        [child_input.into(), child_output.into(), child_errors.into()],
        Streams::Pipes {
            stdin: stdin.into(),
            stdout: stdout.into(),
            stderr: stderr.into(),
        },
    ))
}

/// The cgroup of a command whose end reaches everything it started, and the way into it. Where
/// none can be made the command runs without one, unless it must have one.
fn tree_of(
    launcher: &Launcher,
    spec: &LaunchSpec,
) -> Result<Option<(RunTree, OwnedFd)>, SpawnError> {
    let is_required = spec.whole_tree == WholeTree::Required;
    let trees = match &launcher.trees {
        _ if spec.whole_tree == WholeTree::Unasked => return Ok(None),
        Some(trees) => trees,
        None if is_required => return Err(not_held("its agent is not the guest's first process")),
        None => return Ok(None),
    };
    match trees.make() {
        Ok(made) => Ok(Some(made)),
        Err(error) if is_required => Err(not_held(&format!("no cgroup can be made: {error}"))),
        Err(error) => {
            crate::log::line(&format!(
                "a command has no cgroup of its own, and a kill reaches its group alone: {error}"
            ));
            Ok(None)
        }
    }
}

/// The refusal of a command that had to be held together with what it starts.
fn not_held(why: &str) -> SpawnError {
    SpawnError::refused(agentrun_agent_core::unsupported(format!(
        "this guest cannot hold a command together with everything it starts: {why}"
    )))
}

/// A child that nobody drives yet. One that nobody comes to drive is ended with its group and
/// reaped: it would run unseen, and nobody else waits for a child of the agent's own.
struct Newborn(Option<Child>);

impl Newborn {
    /// The child, which is watched from now on.
    fn taken(mut self) -> Option<Child> {
        self.0.take()
    }
}

impl Drop for Newborn {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else {
            return;
        };
        if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
        let reaped = std::thread::Builder::new()
            .name("agentrun-reap".to_owned())
            .spawn(move || {
                let _ = child.wait();
            });
        if let Err(error) = reaped {
            crate::log::line(&format!(
                "nobody reaps a child that was not driven: {error}"
            ));
        }
    }
}

/// A child's descriptors, as the birth thread hands them over.
enum Streams {
    Pipes {
        stdin: OwnedFd,
        stdout: OwnedFd,
        stderr: OwnedFd,
    },
    Pty {
        master: OwnedFd,
    },
}

/// A child a birth thread started, before the runtime drives it.
pub struct Started {
    pid: u32,
    streams: Streams,
    child: Newborn,
    watch: ExitWatch,
    born: Instant,
    oom: Arc<OomRecord>,
    tree: Option<RunTree>,
    sandbox: Option<Sandbox>,
    workspace: Option<Held>,
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Started").field("pid", &self.pid).finish()
    }
}

fn undriven(error: std::io::Error) -> SpawnError {
    SpawnError {
        error: agentrun_agent_core::internal(format!("cannot drive the child: {error}")),
        indeterminate: true,
    }
}

/// Drives a started child on the runtime: its descriptors become streams, and its end is watched. One
/// that cannot be driven is ended, and how far it came is not known.
pub fn drive(started: Started) -> Result<SpawnedProcess, SpawnError> {
    let Started {
        pid,
        streams,
        child,
        watch,
        born,
        oom,
        tree,
        sandbox,
        workspace,
    } = started;
    let watched = watch.on_runtime().map_err(undriven)?;
    let mut pty = None;
    let (input, outputs): (Option<ProcessInput>, Vec<(OutputStream, ProcessOutput)>) = match streams
    {
        Streams::Pipes {
            stdin,
            stdout,
            stderr,
        } => {
            let stream = |fd: OwnedFd| FdStream::new(fd, false).map_err(undriven);
            (
                Some(Box::new(stream(stdin)?)),
                vec![
                    (
                        OutputStream::Stdout,
                        Box::new(stream(stdout)?) as ProcessOutput,
                    ),
                    (
                        OutputStream::Stderr,
                        Box::new(stream(stderr)?) as ProcessOutput,
                    ),
                ],
            )
        }
        Streams::Pty { master } => {
            let writer = master.try_clone().map_err(undriven)?;
            pty = Some(master.try_clone().map_err(undriven)?);
            let reader = FdStream::new(master, false).map_err(undriven)?;
            let writer = FdStream::new(writer, false).map_err(undriven)?;
            (
                Some(Box::new(writer)),
                vec![(OutputStream::Pty, Box::new(reader) as ProcessOutput)],
            )
        }
    };
    Ok(SpawnedProcess {
        pid,
        input,
        outputs,
        control: Box::new(LinuxProcess {
            pid,
            child: Mutex::new(child.taken()),
            watch: Mutex::new(Some(watched)),
            pty,
            leader: Mutex::new(Leader::Held),
            born,
            oom,
            tree: Mutex::new(tree),
            sandbox: Mutex::new(sandbox),
            workspace: Mutex::new(workspace),
        }),
    })
}

/// Opens a PTY of `rows` by `columns`: its master and its slave, which is `owner`'s where one is
/// named. A program that opens its terminal by its name needs it to be its user's own.
fn open_pty(
    rows: u16,
    columns: u16,
    owner: Option<rustix::process::Uid>,
) -> std::io::Result<(OwnedFd, OwnedFd)> {
    use rustix::pty::{OpenptFlags, grantpt, openpt, unlockpt};
    #[cfg(target_os = "linux")]
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    #[cfg(not(target_os = "linux"))]
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
    let master = openpt(flags)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let slave = slave_of(&master)?;
    if let Some(owner) = owner {
        rustix::fs::fchown(&slave, Some(owner), None)?;
    }
    resize(&master, rows, columns)?;
    Ok((master, slave))
}

/// The slave of `master`, from the master itself: what lies at its name in `/dev/pts` is whatever
/// the guest mounted there.
#[cfg(target_os = "linux")]
fn slave_of(master: &OwnedFd) -> std::io::Result<OwnedFd> {
    use rustix::pty::{OpenptFlags, ioctl_tiocgptpeer};
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    Ok(ioctl_tiocgptpeer(master, flags)?)
}

#[cfg(not(target_os = "linux"))]
fn slave_of(master: &OwnedFd) -> std::io::Result<OwnedFd> {
    let name = rustix::pty::ptsname(master, Vec::new())?;
    Ok(rustix::fs::open(
        name.as_c_str(),
        rustix::fs::OFlags::RDWR | rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

fn resize(fd: &OwnedFd, rows: u16, columns: u16) -> std::io::Result<()> {
    rustix::termios::tcsetwinsize(
        fd,
        rustix::termios::Winsize {
            ws_row: rows,
            ws_col: columns,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .map_err(Into::into)
}

/// A child's exit code: its status, or 128 plus the signal that ended it.
pub fn exit_code(exited: Option<i32>, signal: Option<i32>) -> i64 {
    match (exited, signal) {
        (Some(code), _) => i64::from(code),
        (None, Some(signal)) => 128 + i64::from(signal),
        (None, None) => -1,
    }
}

/// Watches a leader's end: its pidfd on Linux.
#[cfg(target_os = "linux")]
#[derive(Debug)]
struct ExitWatch(OwnedFd);
#[cfg(not(target_os = "linux"))]
#[derive(Debug)]
struct ExitWatch(());

/// A watch the runtime wakes: a start is answered only once its end is sure to be seen.
#[cfg(target_os = "linux")]
type Watched = AsyncFd<OwnedFd>;
#[cfg(not(target_os = "linux"))]
#[derive(Debug)]
struct Watched;

#[cfg(target_os = "linux")]
impl ExitWatch {
    /// Must run on the runtime.
    fn on_runtime(self) -> std::io::Result<Watched> {
        register(self.0, tokio::io::Interest::READABLE)
    }
}

#[cfg(not(target_os = "linux"))]
impl ExitWatch {
    fn on_runtime(self) -> std::io::Result<Watched> {
        Ok(Watched)
    }
}

/// What is known of a process's leader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leader {
    /// It runs, or ended and was not reaped: its PID is its own.
    Held,
    /// Its PID may be another process's.
    Reaped {
        /// Whether something was left in its group, its session or its cgroup at that moment, and
        /// nobody ended it since.
        left: bool,
    },
}

/// A started process's handle.
struct LinuxProcess {
    pid: u32,
    child: Mutex<Option<Child>>,
    watch: Mutex<Option<Watched>>,
    pty: Option<OwnedFd>,
    /// Held over each signal: once the leader is reaped, its PID may be another process's.
    leader: Mutex<Leader>,
    /// Before the leader was forked.
    born: Instant,
    oom: Arc<OomRecord>,
    /// The cgroup of a command that ends with everything it started, until nothing is left in it.
    /// Taken under `leader`'s lock.
    tree: Mutex<Option<RunTree>>,
    /// The sandbox it runs in, until somebody waits for its end.
    sandbox: Mutex<Option<Sandbox>>,
    /// The workspace it has, until it is reaped. What a sandbox that was killed still has running
    /// dies with it, and writes no more than the call it is in.
    workspace: Mutex<Option<Held>>,
}

impl LinuxProcess {
    /// Ends whatever runs in the command's own cgroup. Whether it has one that ends it.
    fn kill_tree(&self) -> bool {
        (self.tree.lock().as_ref()).is_some_and(|tree| tree.kill().is_ok())
    }

    /// Signals the unreaped leader's group, and its session where it leads one. SIGKILL reaches
    /// the whole of its cgroup where it has one.
    fn signal_held(&self, signal: Signal) -> std::io::Result<()> {
        let pid = rustix::process::Pid::from_raw(self.pid as i32)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        let sent = rustix::process::kill_process_group(
            pid,
            match signal {
                Signal::Terminate => rustix::process::Signal::TERM,
                Signal::Kill => rustix::process::Signal::KILL,
            },
        );
        if signal == Signal::Kill {
            // The group was signalled too: what moved to another cgroup may still be in it.
            let whole = self.kill_tree();
            // A PTY's leader leads a session, whose jobs have groups of their own.
            if (self.pty.is_some() && crate::session::kill(pid) > 0) || whole {
                return Ok(());
            }
        }
        sent.map_err(Into::into)
    }
}

impl ProcessControl for LinuxProcess {
    fn signal(&self, signal: Signal) -> std::io::Result<()> {
        let leader = self.leader.lock();
        match *leader {
            Leader::Held => self.signal_held(signal),
            Leader::Reaped { .. } => Err(rustix::io::Errno::SRCH.into()),
        }
    }

    fn resize(&self, rows: u16, columns: u16) -> std::io::Result<()> {
        match &self.pty {
            Some(master) => resize(master, rows, columns),
            None => Err(std::io::ErrorKind::Unsupported.into()),
        }
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        let watch = self.watch.lock().take();
        let child = self.child.lock().take();
        let sandbox = self.sandbox.lock().take();
        let born = self.born;
        Box::pin(async move {
            match (watch, child, sandbox) {
                (Some(watch), Some(child), None) => wait_leader(watch, child).await,
                (Some(watch), Some(_), Some(sandbox)) => wait_sandbox(watch, sandbox, born).await,
                _ => std::future::pending().await,
            }
        })
    }

    fn oom_killed(&self, ended: &ExitInfo) -> bool {
        // An end of its own, or by another signal, was not for memory.
        if ended.code != exit_code(None, Some(libc::SIGKILL)) {
            return false;
        }
        self.oom.catch_up();
        self.oom.killed_since(self.pid, self.born)
    }

    fn cpu_time(&self) -> Option<Duration> {
        self.tree.lock().as_ref().and_then(RunTree::cpu_time)
    }

    fn reap(&self) {
        let mut leader = self.leader.lock();
        let mut left = false;
        if let Some(pid) = rustix::process::Pid::from_raw(self.pid as i32) {
            #[cfg(target_os = "linux")]
            let _ = rustix::process::waitid(
                rustix::process::WaitId::Pid(pid),
                rustix::process::WaitIdOptions::EXITED | rustix::process::WaitIdOptions::NOHANG,
            );
            // One call for a command. The jobs of a terminal have groups of their own.
            left = rustix::process::test_kill_process_group(pid).is_ok()
                || (self.pty.is_some() && crate::session::has_left(pid));
        }
        // An empty one is removed here, and not when the process is forgotten.
        let mut tree = self.tree.lock();
        if (tree.as_ref()).is_some_and(|tree| !tree.holds_a_process()) {
            *tree = None;
        }
        left |= tree.is_some();
        *leader = Leader::Reaped { left };
        drop(self.workspace.lock().take());
    }

    fn end_left(&self) -> bool {
        let mut leader = self.leader.lock();
        match *leader {
            Leader::Held => self.signal_held(Signal::Kill).is_ok(),
            Leader::Reaped { left } => {
                *leader = Leader::Reaped { left: false };
                if !left {
                    return false;
                }
                let held = self
                    .tree
                    .lock()
                    .as_ref()
                    .is_some_and(RunTree::holds_a_process);
                let whole = self.kill_tree() && held;
                let of_group = rustix::process::Pid::from_raw(self.pid as i32)
                    .is_some_and(|pid| crate::session::kill_left(pid) > 0);
                whole || of_group
            }
        }
    }

    fn emptied(&self, most: Duration) -> BoxFuture<()> {
        match self.tree.lock().as_ref().map(RunTree::place) {
            Some(place) => Box::pin(crate::run_tree::emptied(place, most)),
            None => Box::pin(std::future::ready(())),
        }
    }
}

#[cfg(target_os = "linux")]
async fn wait_leader(readable: Watched, _child: Child) -> ExitInfo {
    match leader_ended(&readable).await {
        Ok(status) => ExitInfo::ended(exit_code(status.exit_status(), status.terminating_signal())),
        Err(lost) => lost,
    }
}

/// Waits for the end of a sandbox's process and ends one that runs at its deadline. The end of
/// bubblewrap is the command's only where the command ran: it says so itself, and one that was
/// killed says nothing.
#[cfg(target_os = "linux")]
async fn wait_sandbox(readable: Watched, sandbox: Sandbox, born: Instant) -> ExitInfo {
    let deadline = tokio::time::Instant::from_std(born + sandbox.most);
    let status = match tokio::time::timeout_at(deadline, leader_ended(&readable)).await {
        Ok(ended) => ended,
        Err(_) => {
            // Everything in the sandbox dies with its bubblewrap.
            let _ = rustix::process::pidfd_send_signal(
                readable.get_ref(),
                rustix::process::Signal::KILL,
            );
            leader_ended(&readable).await
        }
    };
    let status = match status {
        Ok(status) => status,
        Err(lost) => return lost,
    };
    if let Some(signal) = status.terminating_signal() {
        return ExitInfo::ended(exit_code(None, Some(signal)));
    }
    match sandbox.status.command_ended() {
        Some(code) => ExitInfo::ended(code),
        None => ExitInfo::unknown(format!(
            "the sandbox did not run the command: bubblewrap ended with {} and says why in the \
             process's errors",
            status.exit_status().unwrap_or(-1)
        )),
    }
}

/// Another system starts no sandbox.
#[cfg(not(target_os = "linux"))]
async fn wait_sandbox(_watch: Watched, _sandbox: Sandbox, _born: Instant) -> ExitInfo {
    ExitInfo::unknown("only a Linux kernel confines a process")
}

/// Waits for a leader's end and leaves its status to be taken; an error is what to tell of an end
/// that is not known.
#[cfg(target_os = "linux")]
async fn leader_ended(readable: &Watched) -> Result<rustix::process::WaitIdStatus, ExitInfo> {
    use rustix::process::{WaitId, WaitIdOptions, waitid};

    // The pidfd tells of its end; its status is taken once its output drained.
    loop {
        let Ok(mut guard) = readable.readable().await else {
            // The runtime ends, and the agent with it: the process may still run.
            return std::future::pending().await;
        };
        let looked = waitid(
            WaitId::PidFd(rustix::fd::AsFd::as_fd(readable.get_ref())),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        );
        match looked {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => guard.clear_ready(),
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => {
                let lost = ExitInfo::unknown(format!("the exit status is lost: {error}"));
                return Err(lost);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
async fn wait_leader(_watch: Watched, mut child: Child) -> ExitInfo {
    // Without pidfds a thread waits for the child, which consumes its status at once.
    let (done, result) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("agentrun-wait".to_string())
        .spawn(move || {
            let status = child.wait();
            let _ = done.send(status);
        });
    if let Err(error) = spawned {
        return ExitInfo::unknown(format!("nobody waits for the process: {error}"));
    }
    match result.await {
        Ok(Ok(status)) => {
            use std::os::unix::process::ExitStatusExt;
            ExitInfo::ended(exit_code(status.code(), status.signal()))
        }
        _ => ExitInfo::unknown("the exit status is lost"),
    }
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
