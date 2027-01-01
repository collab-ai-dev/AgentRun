//! The agent's own sentry, in a sentry guest: every execution and session runs in it.
//!
//! - **Start.** With a tenant root the agent starts it at boot, once it moved into the workload
//!   cgroup and before its listeners accept; with none, the first execution starts it as that
//!   execution's user, who stays the user of every later sentry. A start that fails is logged, and
//!   an execution that finds no live sentry starts the next. Starts run one at a time, under the
//!   lock that also checks the one user again.
//! - **A start** asks the system for a connected sentry (its directory, its descriptors, its
//!   process), drains its log into a ring on a thread of its own, says `Hello`, reads the
//!   connection on a second thread, posts `MemoryGuard` where the node set it, before any
//!   process, and synchronizes the view of the mounts; a view that does not synchronize ends the
//!   start, so no process runs without a mount of its tree.
//! - **The view** ([`view`]): after each start and each request that changes mounts, every mount
//!   below the tenant tree but its root enters the sentry through a bind below the bind point and
//!   `AddBind`, and leaves through `RemoveBind` and a detached unmount of the bind, under the
//!   view's lock. Before a strict unmount the sentry's copy is released strictly: a tenant that
//!   holds a file of it keeps the copy busy, which puts it back and names the holders.
//! - **The end** (the connection's end, a read error, a bad length field): pending requests fail;
//!   under the start lock the sentry's process group is killed and waited for, every process in it
//!   ends with 137 and how the sentry ended ([`ended`]), and its directory is cleared. The ring
//!   outlives the sentry, so a drain still reads its last lines.
//! - **Diagnostics** read it in process: the agent is the one writer of its record, as the OCI
//!   runtime is of its index.

pub mod args;
pub mod ended;
pub mod launch;
pub mod link;
pub mod ring;
pub mod view;
// Mounts, the address space device and process groups of the guest's kernel.
#[cfg(target_os = "linux")]
pub mod system;

use std::io::Read;
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_agent_core::sentries::{OwnLog, OwnSentry};
use agentrun_agent_core::{
    LaunchKind, LaunchSpec, ProcessControl as _, ProcessInput, ProcessOutput, Signal, SpawnError,
    SpawnedProcess,
};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::boot::{ClosedSockets, SentryArguments};
use agentrun_guest_wire::operations::OutputStream;
use agentrun_sentry_control::{ControlClient, Reply, Request};
use parking_lot::Mutex;

use self::args::TenantUser;
use self::launch::{
    SentryProcess, check_confinement, check_tenant, check_tree, find_program, other_user,
    refusal_of, spawn_request, tree_is_file, tree_read,
};
use self::link::{Leader, Link, MemoryEnd, ReplyReceiver, SENTRY_ENDED};
use self::ring::LogRing;
use self::view::{BindFlags, Bound, Entered, Viewed};
use crate::oom::{COMMAND_MAX, OomKill, OomRecord, OomScope};
use crate::spawn::FdStream;
use crate::storage::{MAX_HOLDERS, Release, Released};
use crate::users::{environment, resolve};

/// The exit code of every process of a sentry that ended.
pub const ENDED_CODE: i64 = 137;
/// A page of the sentry's resident memory.
const PAGE: u64 = agentrun_sentry_memory::PAGE_BYTES;

/// How the node's command line starts each sentry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SentrySettings {
    /// `--indirect-branch-barrier`.
    pub barrier: bool,
    /// `--close`: what the start closes to the tenants of their sockets.
    pub closed: ClosedSockets,
    /// `--network-namespaces-max`, where the start says.
    pub network_namespaces: Option<u32>,
    /// A user namespace of the tenant's own range.
    pub userns: bool,
    /// Landlock's file rules stay on.
    pub file_rules: bool,
    /// The tenant has a root; without one the first execution names the one user.
    pub tenant_root: bool,
}

impl SentrySettings {
    /// The settings the command line's words give.
    pub fn of(arguments: &SentryArguments) -> SentrySettings {
        SentrySettings {
            barrier: arguments.indirect_branch_barrier,
            closed: arguments.closed,
            network_namespaces: arguments.network_namespaces,
            userns: arguments.user_namespace,
            file_rules: arguments.landlock_file_rules,
            tenant_root: arguments.tenant_root,
        }
    }
}

/// What one start asks of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPlan {
    /// The settings of the command line.
    pub settings: SentrySettings,
    /// The one user of a tenant with no root.
    pub tenant_user: Option<TenantUser>,
}

/// A started sentry, connected, before its `Hello`.
pub struct Booted {
    /// The agent's end of the control connection.
    pub control: UnixStream,
    /// The log pipe's read end.
    pub log: Box<dyn Read + Send>,
    /// The sentry's PID, which leads its process group.
    pub pid: i32,
    /// Its control directory.
    pub dir: PathBuf,
}

impl std::fmt::Debug for Booted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Booted")
            .field("pid", &self.pid)
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

/// Why a bind below the bind point was not unmounted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unbound {
    /// A strict unmount found it busy: a tenant holds a file of the sentry's copy.
    Busy,
    /// Another failure.
    Failed(String),
}

/// The system under the agent's sentry: the steps of a start and of an end, and the binds of
/// the view.
pub trait SentryHost: Send + Sync + 'static {
    /// Prepares the control directory, the descriptors and the namespace, executes the sentry
    /// and connects to it. A start that fails leaves nothing behind.
    fn start(&self, plan: &StartPlan) -> Result<Booted, String>;

    /// Waits, `most` at most, for a sentry whose connection ended to end by itself: the status its
    /// parent ended with, 128 plus the signal where one ended that. None where it did not.
    fn ended(&self, pid: i32, most: Duration) -> Option<i32>;

    /// Kills the sentry's process group and waits until no process of it is left.
    fn stop(&self, pid: i32);

    /// Detaches the sentry's mount area and removes its control directory where it is empty.
    fn clear(&self, dir: &Path);

    /// The agent's mount table, as `/proc/self/mountinfo` reads.
    fn mountinfo(&self) -> Result<String, String>;

    /// Binds the tenant path `path` below the bind point of `dir` as `name`: bound in the stage
    /// (not recursively), remounted with `nodev,nosuid` and `flags`, moved below the bind point.
    /// A failure undoes its steps.
    fn bind(&self, dir: &Path, name: &str, path: &str, flags: BindFlags) -> Result<(), String>;

    /// Unmounts the bind `name` below the bind point of `dir`, strictly or detached, and removes
    /// its directory; one that is not mounted is unbound.
    fn unbind(&self, dir: &Path, name: &str, strict: bool) -> Result<(), Unbound>;
}

/// A sentry the agent started.
#[derive(Debug)]
struct Running {
    /// The start's serial, its ring's.
    serial: u64,
    link: Arc<Link>,
    log: Arc<LogRing>,
    pid: i32,
    dir: PathBuf,
    /// Its end's steps ran.
    ended: AtomicBool,
    /// The binds the sentry holds: the view's lock.
    view: Mutex<Entered>,
}

impl Running {
    fn alive(&self) -> bool {
        self.link.alive()
    }
}

/// What the start lock holds.
#[derive(Debug, Default)]
struct Starts {
    serial: u64,
    /// The one user of a tenant with no root, once a sentry started as that user.
    user: Option<TenantUser>,
}

/// The agent's record of its sentry: the last one, dead or alive, and its log.
#[derive(Debug, Default)]
struct Record {
    running: Option<Arc<Running>>,
    ring: Option<Arc<LogRing>>,
    /// The node's early-kill setting, once set.
    guard: Option<bool>,
}

/// What the link calls on an end for memory.
pub type MemoryHandler = Arc<dyn Fn(&MemoryEnd) + Send + Sync>;

struct Inner {
    host: Box<dyn SentryHost>,
    settings: SentrySettings,
    /// The tenant's tree, where users and programs are resolved.
    tree: PathBuf,
    starts: Mutex<Starts>,
    record: Mutex<Record>,
    on_memory: MemoryHandler,
}

/// The agent's sentry. Cloning it shares it.
#[derive(Clone)]
pub struct AgentSentry {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for AgentSentry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentSentry")
            .field("settings", &self.inner.settings)
            .field("tree", &self.inner.tree)
            .finish_non_exhaustive()
    }
}

fn refused(error: AgentError) -> SpawnError {
    SpawnError::refused(error)
}

impl AgentSentry {
    /// The sentry of a guest with these settings, whose tenant's tree is `tree`.
    pub fn new(
        host: Box<dyn SentryHost>,
        settings: SentrySettings,
        tree: PathBuf,
        on_memory: MemoryHandler,
    ) -> AgentSentry {
        AgentSentry {
            inner: Arc::new(Inner {
                host,
                settings,
                tree,
                starts: Mutex::new(Starts::default()),
                record: Mutex::new(Record::default()),
                on_memory,
            }),
        }
    }

    /// The boot's start: with a tenant root, a sentry starts now; a failure is logged and the
    /// first execution tries again. Blocks, on a birth thread as every start of the sentry: the
    /// orphan collector would reap a child of a thread that ends.
    pub fn boot_start(&self) {
        if !self.inner.settings.tenant_root {
            return;
        }
        if let Err(error) = self.ensure(None) {
            crate::log::line(&format!(
                "the sentry did not start at boot; the first execution starts one: {}",
                error.message
            ));
        }
    }

    fn live(&self) -> Option<Arc<Running>> {
        self.inner
            .record
            .lock()
            .running
            .clone()
            .filter(|running| running.alive())
    }

    /// The live sentry, started where none lives. A tenant with no root names its one user,
    /// checked again under the start lock. Blocks.
    fn ensure(&self, user: Option<&TenantUser>) -> Result<Arc<Running>, AgentError> {
        let mut starts = self.inner.starts.lock();
        if let (Some(asked), Some(one)) = (user, starts.user.as_ref())
            && asked != one
        {
            return Err(other_user(one, asked));
        }
        if let Some(running) = self.live() {
            return Ok(running);
        }
        let dead = self.inner.record.lock().running.clone();
        if let Some(dead) = dead {
            // The dead sentry's area goes before the next sentry starts.
            self.finish(&dead, ended::OWN_END);
        }
        starts.serial += 1;
        let serial = starts.serial;
        let running = self.start(serial, user.cloned())?;
        if let Some(user) = user
            && starts.user.is_none()
        {
            starts.user = Some(user.clone());
        }
        Ok(running)
    }

    /// One start, under the start lock.
    fn start(&self, serial: u64, user: Option<TenantUser>) -> Result<Arc<Running>, AgentError> {
        let failed =
            |why: String| agentrun_agent_core::internal(format!("the sentry did not start: {why}"));
        let plan = StartPlan {
            settings: self.inner.settings,
            tenant_user: user,
        };
        let booted = self.inner.host.start(&plan).map_err(failed)?;
        let Booted {
            control,
            log,
            pid,
            dir,
        } = booted;
        let undo = |why: String| {
            self.inner.host.stop(pid);
            self.inner.host.clear(&dir);
            failed(why)
        };
        let ring = Arc::new(LogRing::new(serial));
        let draining = Arc::clone(&ring);
        std::thread::Builder::new()
            .name("agentrun-sentry-log".to_string())
            .stack_size(ring::DRAIN_STACK)
            .spawn(move || ring::drain(&draining, log))
            .map_err(|error| undo(format!("its log's thread did not start: {error}")))?;
        self.inner.record.lock().ring = Some(Arc::clone(&ring));
        let client = ControlClient::hello(control)
            .map_err(|error| undo(format!("its hello failed: {error}")))?;
        let (sender, reader) = client
            .split()
            .map_err(|error| undo(format!("its connection did not split: {error}")))?;
        let on_memory = Arc::clone(&self.inner.on_memory);
        let link = Link::new(sender, Box::new(move |end: &MemoryEnd| on_memory(end)));
        let running = Arc::new(Running {
            serial,
            link: Arc::clone(&link),
            log: ring,
            pid,
            dir: dir.clone(),
            ended: AtomicBool::new(false),
            view: Mutex::new(Entered::default()),
        });
        let this = self.clone();
        let read = Arc::clone(&running);
        let reading = std::thread::Builder::new()
            .name("agentrun-sentry-control".to_string())
            .stack_size(link::READER_STACK)
            .spawn(move || {
                let why = read.link.read(reader);
                crate::log::line(&format!("the sentry ended: {why}"));
                this.end(&read);
            });
        if let Err(error) = reading {
            link.shutdown();
            return Err(undo(format!("its reader did not start: {error}")));
        }
        // The setting and the record change under one lock, so a setting the node sends during
        // the start reaches this sentry before any process.
        let mut record = self.inner.record.lock();
        if let Some(early_kill) = record.guard
            && let Err(why) = link.post(&Request::MemoryGuard { early_kill })
        {
            crate::log::line(&format!(
                "the memory guard's setting did not reach the sentry: {why}"
            ));
        }
        record.running = Some(Arc::clone(&running));
        drop(record);
        // Every mount the tree holds enters before the first process; a start whose view does
        // not follow the tree ends.
        if let Err(why) = self.sync(&running) {
            self.finish(&running, Duration::ZERO);
            return Err(failed(format!(
                "the sentry's view of the mounts did not change: {why}"
            )));
        }
        Ok(running)
    }

    /// The end of a sentry whose connection ended, on its reader's thread.
    fn end(&self, running: &Arc<Running>) {
        let _starts = self.inner.starts.lock();
        self.finish(running, ended::OWN_END);
    }

    /// The end's steps, once: the link marked dead, `own_end` for the sentry to end by itself, the
    /// process group killed and waited for, every process ended with 137, the directory cleared.
    /// Under the start lock.
    fn finish(&self, running: &Running, own_end: Duration) {
        if running.ended.swap(true, Ordering::AcqRel) {
            return;
        }
        // Dead before the connection shuts: a release or a synchronization from here finds no
        // sentry and changes nothing, rather than sending on a connection the agent shut while
        // the reader has yet to see it end.
        running.link.end();
        running.link.shutdown();
        let status = self.inner.host.ended(running.pid, own_end);
        self.inner.host.stop(running.pid);
        let end = ended::end_of(status, &running.log);
        let at = end.panicked_at.as_deref().unwrap_or("-");
        crate::log::line(&format!("the sentry's end was {}, at {at}", end.kind));
        running.link.finish_all(ENDED_CODE, &end);
        let mut view = running.view.lock();
        self.inner.host.clear(&running.dir);
        *view = Entered::default();
    }

    /// Synchronizes the live sentry's view of the mounts with the agent's mount table; with no
    /// live sentry there is nothing to change, as the next start synchronizes. Blocks.
    pub fn sync_view(&self) -> Result<(), String> {
        match self.live() {
            Some(running) => self.sync(&running),
            None => Ok(()),
        }
    }

    /// One synchronization, under the view's lock. A sentry that ended meanwhile changed
    /// nothing that matters: its binds go with its end.
    fn sync(&self, running: &Running) -> Result<(), String> {
        let mut entered = running.view.lock();
        let mountinfo = self.inner.host.mountinfo()?;
        let tree = self.inner.tree.to_string_lossy();
        let viewed = view::view(&mountinfo, &tree);
        let plan = view::plan(&entered.paths, &viewed, &view::ids(&mountinfo));
        let mut changed = || -> Result<(), String> {
            for path in &plan.leaving {
                self.leave(running, &mut entered, path, false).map_err(
                    |released| match released {
                        Released::Busy(_) => format!("{path} stayed busy"),
                        Released::Failed(why) => why,
                    },
                )?;
            }
            for (path, viewed) in &plan.entering {
                self.enter(running, &mut entered, path, viewed)?;
            }
            Ok(())
        };
        match changed() {
            Err(_) if !running.alive() => Ok(()),
            done => done,
        }
    }

    /// One bind of `path` enters: bound below the bind point, then `AddBind`; the bind of the
    /// mount it covers is detached. Under the view's lock.
    fn enter(
        &self,
        running: &Running,
        entered: &mut Entered,
        path: &str,
        viewed: &Viewed,
    ) -> Result<(), String> {
        let host = &self.inner.host;
        let name = entered.name();
        host.bind(&running.dir, &name, path, viewed.flags)?;
        let added = running.link.call_waiting(&Request::AddBind {
            path: path.to_owned(),
            below: name.clone(),
        });
        let refused = match added {
            Ok(Reply::Done) => None,
            Ok(Reply::Failed { errno }) => {
                Some(format!("the sentry refused {path}: errno {errno}"))
            }
            Ok(other) => Some(format!(
                "the sentry answered the bind of {path} with a reply of kind {}",
                other.kind()
            )),
            Err(why) => Some(why),
        };
        if let Some(why) = refused {
            let _ = host.unbind(&running.dir, &name, false);
            return Err(why);
        }
        let binds = entered.paths.entry(path.to_owned()).or_default();
        if let Some(covered) = binds.last_mut().filter(|covered| covered.mounted) {
            if let Err(Unbound::Failed(why)) = host.unbind(&running.dir, &covered.name, false) {
                crate::log::line(&format!(
                    "the covered bind {} of {path} stays: {why}",
                    covered.name
                ));
            }
            covered.mounted = false;
        }
        binds.push(Bound {
            id: viewed.id,
            name,
            mounted: true,
        });
        Ok(())
    }

    /// The top bind of `path` leaves: `RemoveBind`, then the agent's bind unmounted, strictly or
    /// detached, and its directory removed. A strict unmount the guest refuses puts the bind back
    /// and names the holders. Under the view's lock.
    fn leave(
        &self,
        running: &Running,
        entered: &mut Entered,
        path: &str,
        strict: bool,
    ) -> Result<(), Released> {
        let Some(top) = entered
            .paths
            .get(path)
            .and_then(|binds| binds.last())
            .cloned()
        else {
            return Ok(());
        };
        let link = &running.link;
        link.call_waiting(&Request::RemoveBind {
            path: path.to_owned(),
        })
        .map_err(Released::Failed)?;
        if top.mounted
            && let Err(unbound) = self.inner.host.unbind(&running.dir, &top.name, strict)
        {
            let back = link.call_waiting(&Request::AddBind {
                path: path.to_owned(),
                below: top.name.clone(),
            });
            if !matches!(back, Ok(Reply::Done)) {
                crate::log::line(&format!(
                    "the sentry's copy of {path} did not come back after its release failed"
                ));
            }
            return Err(match unbound {
                Unbound::Busy => Released::Busy(self.holders(running, path)),
                Unbound::Failed(why) => Released::Failed(why),
            });
        }
        if let Some(binds) = entered.paths.get_mut(path) {
            binds.pop();
            if binds.is_empty() {
                entered.paths.remove(path);
            }
        }
        Ok(())
    }

    /// The processes of the sentry that hold `path` or a file below it, as `<pid> (<comm>)`;
    /// a sentry that does not answer names none.
    fn holders(&self, running: &Running, path: &str) -> Vec<String> {
        let asked = running.link.call_waiting(&Request::Holders {
            path: path.to_owned(),
            limit: u32::try_from(MAX_HOLDERS).unwrap_or(u32::MAX),
        });
        match asked {
            Ok(Reply::List(entries)) => entries
                .iter()
                .map(|entry| format!("{} ({})", entry.pid, entry.comm))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The node's early-kill setting: posted to the running sentry at once, and to each sentry
    /// started later before its first process.
    pub fn set_memory_guard(&self, early_kill: bool) {
        let mut record = self.inner.record.lock();
        record.guard = Some(early_kill);
        if let Some(running) = record.running.as_ref().filter(|running| running.alive())
            && let Err(why) = running.link.post(&Request::MemoryGuard { early_kill })
        {
            crate::log::line(&format!(
                "the memory guard's setting did not reach the sentry: {why}"
            ));
        }
    }

    /// Asks the sentry to start `spec`, starting a sentry where none lives. Blocks: runs on a
    /// birth thread.
    pub fn ask_start(&self, spec: &LaunchSpec) -> Result<Asked, SpawnError> {
        check_confinement(spec.confinement.as_ref()).map_err(refused)?;
        check_tree(spec.whole_tree).map_err(refused)?;
        let tree = &self.inner.tree;
        let read = |path: &str| {
            tree_read(tree, path)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default()
        };
        let identity = resolve(
            spec.run_as.as_ref(),
            &read("/etc/passwd"),
            &read("/etc/group"),
        )
        .map_err(refused)?;
        let user = if self.inner.settings.tenant_root {
            None
        } else {
            let recorded = self.inner.starts.lock().user.clone();
            Some(check_tenant(recorded.as_ref(), &identity).map_err(refused)?)
        };
        let running = self.ensure(user.as_ref()).map_err(refused)?;
        let env = environment(std::env::vars(), &spec.env, &identity);
        let name = spec.argv.first().map_or("", String::as_str);
        let agent_path = std::env::var("PATH").ok();
        let program = find_program(name, &env, agent_path.as_deref(), |path| {
            tree_is_file(tree, path)
        })
        .ok_or_else(|| refused(refusal_of(2, name)))?;
        let spawn = spawn_request(spec, &program, &identity, &env);
        let pipe = || {
            std::io::pipe()
                .map(|(read, write)| (OwnedFd::from(read), OwnedFd::from(write)))
                .map_err(|error| {
                    refused(agentrun_agent_core::exhausted(format!(
                        "no pipe for `{program}`: {error}"
                    )))
                })
        };
        let pty = matches!(spec.kind, LaunchKind::Pty { .. });
        // The sentry's ends ride with the request; the agent keeps the others.
        let (sent, input, outputs) = if pty {
            let (input_read, input_write) = pipe()?;
            let (output_read, output_write) = pipe()?;
            (
                vec![input_read, output_write],
                input_write,
                vec![(OutputStream::Pty, output_read)],
            )
        } else {
            let (stdin_read, stdin_write) = pipe()?;
            let (stdout_read, stdout_write) = pipe()?;
            let (stderr_read, stderr_write) = pipe()?;
            (
                vec![stdin_read, stdout_write, stderr_write],
                stdin_write,
                vec![
                    (OutputStream::Stdout, stdout_read),
                    (OutputStream::Stderr, stderr_read),
                ],
            )
        };
        let fds: Vec<_> = sent.iter().map(|fd| fd.as_fd()).collect();
        let (leader, reply) = running
            .link
            .spawn(spawn, &fds)
            .map_err(|why| refused(agentrun_agent_core::internal(why)))?;
        drop(fds);
        drop(sent);
        Ok(Asked {
            leader,
            link: Arc::clone(&running.link),
            reply,
            program,
            pty,
            input,
            outputs,
        })
    }

    /// The sentry's control socket and PID while it lives.
    fn target(&self) -> Option<(i32, PathBuf)> {
        self.live()
            .map(|running| (running.pid, running.dir.join("control.sock")))
    }
}

/// A start the sentry was asked for, before its reply.
pub struct Asked {
    leader: Arc<Leader>,
    link: Arc<Link>,
    reply: ReplyReceiver,
    program: String,
    pty: bool,
    /// The input's write end.
    input: OwnedFd,
    /// The outputs' read ends.
    outputs: Vec<(OutputStream, OwnedFd)>,
}

impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Asked")
            .field("program", &self.program)
            .field("pty", &self.pty)
            .finish_non_exhaustive()
    }
}

impl Asked {
    /// Waits for the sentry's reply and drives the agent's ends on the runtime.
    pub async fn started(self) -> Result<SpawnedProcess, SpawnError> {
        let Asked {
            leader,
            link,
            reply,
            program,
            pty,
            input,
            outputs,
        } = self;
        match reply.await {
            Ok(Ok(Reply::Spawned { .. })) => {}
            Ok(Ok(Reply::Failed { errno })) => return Err(refused(refusal_of(errno, &program))),
            Ok(Ok(other)) => {
                return Err(refused(agentrun_agent_core::internal(format!(
                    "the sentry answered the start of `{program}` with a reply of kind {}",
                    other.kind()
                ))));
            }
            Ok(Err(why)) => {
                return Err(refused(agentrun_agent_core::internal(format!(
                    "the sentry did not start `{program}`: {why}"
                ))));
            }
            Err(_) => {
                return Err(refused(agentrun_agent_core::internal(format!(
                    "the sentry did not start `{program}`: {SENTRY_ENDED}"
                ))));
            }
        }
        let control = SentryProcess { leader, link, pty };
        let driven = (|| -> std::io::Result<(ProcessInput, Vec<(OutputStream, ProcessOutput)>)> {
            let input: ProcessInput = Box::new(FdStream::new(input, false)?);
            let mut driven = Vec::with_capacity(outputs.len());
            for (stream, fd) in outputs {
                driven.push((stream, Box::new(FdStream::new(fd, false)?) as ProcessOutput));
            }
            Ok((input, driven))
        })();
        match driven {
            Ok((input, outputs)) => Ok(SpawnedProcess {
                // A process in the sentry has no guest PID.
                pid: 0,
                input: Some(input),
                outputs,
                control: Box::new(control),
            }),
            Err(error) => {
                let _ = control.signal(Signal::Kill);
                Err(SpawnError {
                    error: agentrun_agent_core::internal(format!(
                        "cannot drive the streams of `{program}`: {error}"
                    )),
                    indeterminate: true,
                })
            }
        }
    }
}

impl Release for AgentSentry {
    /// Releases the live sentry's copy of the mount at `path`; with no live sentry, or one that
    /// ends meanwhile, there is no copy to hold it.
    fn release(&self, path: &str, strict: bool) -> Result<(), Released> {
        let Some(running) = self.live() else {
            return Ok(());
        };
        let mut entered = running.view.lock();
        match self.leave(&running, &mut entered, path, strict) {
            Err(Released::Failed(_)) if !running.alive() => Ok(()),
            released => released,
        }
    }
}

impl OwnSentry for AgentSentry {
    fn log(&self) -> Option<OwnLog> {
        let (ring, running) = {
            let record = self.inner.record.lock();
            let ring = record.ring.clone()?;
            let running = record
                .running
                .as_ref()
                .is_some_and(|running| running.alive() && running.serial == ring.serial());
            (ring, running)
        };
        let (first, bytes) = ring.snapshot();
        Some(OwnLog {
            serial: ring.serial(),
            first,
            bytes,
            running,
        })
    }

    fn ask(&self, request: &Request, wait: Duration) -> Result<Reply, String> {
        let running = self.live().ok_or_else(|| SENTRY_ENDED.to_string())?;
        running.link.call_blocking(request, wait)
    }

    fn dump_target(&self) -> Option<(i32, PathBuf)> {
        self.target()
    }
}

/// Records an end for memory: the leader is marked by the link; here the name (at most 64
/// characters) is logged escaped and the end counts as an OOM kill of the cgroup's scope.
pub fn record_memory_end(oom: &OomRecord, end: &MemoryEnd) {
    let process: String = end.comm.chars().take(COMMAND_MAX).collect();
    let rss_bytes = end.resident_pages.saturating_mul(PAGE);
    crate::log::line(&format!(
        "the sentry ended process {} ({}) for memory: {rss_bytes} resident bytes",
        end.pid,
        process.escape_debug()
    ));
    oom.record(OomKill {
        pid: u64::try_from(end.pid).unwrap_or(0),
        process,
        at_unix_ms: crate::unix_ms(),
        scope: OomScope::Cgroup,
        rss_bytes: Some(rss_bytes),
    });
}

// The sentry's side of the control channel, for the tests of the link and of the sentry.
#[cfg(test)]
#[path = "fake.test.rs"]
mod fake;

// A real sentry over the guest's kernel, for the drills a guest runs.
#[cfg(all(test, target_os = "linux"))]
#[path = "drill.test.rs"]
mod drill;

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
