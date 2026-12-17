//! A spawn: the control channel's `Spawn` makes a process.
//!
//! Steps 1 to 9 ([`Kernel::make_process`]) check the request and make the process and its first
//! thread in the table; step 10 gives the job to a sentry thread with a channel of one answer;
//! step 11 waits for that answer. A thread that could not start, or a job dropped before it ran
//! (its channel closes unanswered), answers `EAGAIN`. Any error ends the process with status 127
//! and takes its thread out of the table.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};

use crate::context::{ThreadContext, Worn};
use crate::kernel::{Kernel, KernelEvent};
use crate::platform::{CLOCK_BOOTTIME, Errno, Host, Space, SysResult};
use crate::run::run;
use crate::serve::wear_identity;
use crate::signals::SIGKILL;
use crate::task::{
    CapSets, Credentials, ExitStatus, PidNamespace, Process, ProcessInit, ProcessState, Thread,
    ThreadInit,
};
use crate::wait::{WaitEnd, Watch};
use crate::{exec, fs, mm, proc, pseudo};

/// The search path when the environment names none.
pub const DEFAULT_PATH: &[u8] = b"/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// A process to start, as the binary's control server hands it over.
#[derive(Clone, Debug, Default)]
pub struct SpawnRequest {
    pub argv: Vec<Vec<u8>>,
    pub envp: Vec<Vec<u8>>,
    pub cwd: Vec<u8>,
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
    /// The descriptors that become the process's numbers.
    pub attached: Vec<fs::Attached>,
    /// A terminal of (rows, columns) as the controlling terminal and descriptors 0 to 2.
    pub terminal: Option<(u16, u16)>,
    pub new_session: bool,
    /// The process waits for `Release` before its program runs.
    pub held: bool,
    pub caps: Option<CapSets>,
    pub no_new_privs: bool,
    /// Absent is `022`; masked with `0o777`.
    pub umask: Option<u32>,
    /// (resource, soft, hard).
    pub rlimits: Vec<(u32, u64, u64)>,
    pub oom_score_adj: Option<i16>,
    /// A classic BPF program and its "log" flag.
    pub seccomp: Option<(Vec<u8>, bool)>,
    pub read_only_paths: Vec<Vec<u8>>,
    pub masked_paths: Vec<Vec<u8>>,
    pub new_pid_ns: bool,
    pub pid_ns_of: Option<i32>,
}

/// A process and its first thread, made and in the table, whose job has not run.
#[derive(Debug)]
pub struct Made {
    pub process: Arc<Process>,
    pub thread: Arc<Thread>,
    pub space: Arc<dyn Space>,
}

const GATE_HELD: u8 = 0;
const GATE_OPEN: u8 = 1;
const GATE_CLOSED: u8 = 2;

/// The gate a held process waits at until `Release`, or until its tied connection leaves.
#[derive(Debug)]
pub struct Gate {
    state: AtomicU8,
    thread: Arc<Thread>,
}

impl Gate {
    pub(crate) fn new(thread: Arc<Thread>) -> Gate {
        Gate {
            state: AtomicU8::new(GATE_HELD),
            thread,
        }
    }

    /// `Release`.
    pub(crate) fn open(&self, host: &dyn Host) {
        self.state.store(GATE_OPEN, Ordering::SeqCst);
        self.thread.wake(host);
    }

    /// The tied connection left.
    pub(crate) fn close(&self, host: &dyn Host) {
        self.state.store(GATE_CLOSED, Ordering::SeqCst);
        self.thread.wake(host);
    }

    /// Waits at the gate; answers whether it opened. An end of the process ends the wait.
    fn wait(&self, host: &Arc<dyn Host>, process: &Process) -> bool {
        loop {
            let state = self.thread.block_until(host, None, Watch::Park, |_| {
                let s = self.state.load(Ordering::SeqCst);
                (s != GATE_HELD).then_some(s)
            });
            match state {
                Ok(s) => return s == GATE_OPEN,
                Err(WaitEnd::Interrupted) => {
                    self.thread.take_interrupt();
                    if self.thread.ended_elsewhere() || process.state.lock().exiting.is_some() {
                        return false;
                    }
                }
                Err(_) => {}
            }
        }
    }
}

/// The program search: an `argv[0]` that is empty or holds `/` loads directly. Otherwise each
/// directory of the **last** `PATH=` of the environment is tried, an empty element meaning `.`.
/// `ENOENT` and `ENOTDIR` go on; `EACCES` is remembered; another error answers. The answer is
/// `EACCES` if one was seen, else `ENOENT`.
pub fn program_search(
    argv0: &[u8],
    envp: &[Vec<u8>],
    mut load: impl FnMut(&[u8]) -> SysResult<()>,
) -> SysResult<()> {
    if argv0.is_empty() || argv0.contains(&b'/') {
        return load(argv0);
    }
    let path = envp
        .iter()
        .rev()
        .find_map(|e| e.strip_prefix(b"PATH=".as_slice()))
        .unwrap_or(DEFAULT_PATH);
    let mut denied = false;
    for dir in path.split(|&b| b == b':') {
        let dir: &[u8] = if dir.is_empty() { b"." } else { dir };
        let mut full = Vec::with_capacity(dir.len() + 1 + argv0.len());
        full.extend_from_slice(dir);
        if !dir.ends_with(b"/") {
            full.push(b'/');
        }
        full.extend_from_slice(argv0);
        match load(&full) {
            Ok(()) => return Ok(()),
            Err(e) if e == Errno::ENOENT || e == Errno::ENOTDIR => {}
            Err(e) if e == Errno::EACCES => denied = true,
            Err(e) => return Err(e),
        }
    }
    Err(if denied { Errno::EACCES } else { Errno::ENOENT })
}

/// The bytes after the last `/`.
fn basename(path: &[u8]) -> &[u8] {
    path.rsplit(|&b| b == b'/').next().unwrap_or(path)
}

impl Kernel {
    /// Spawns a process; answers its ID once its program loaded.
    pub fn spawn(self: &Arc<Self>, req: SpawnRequest) -> SysResult<i32> {
        let made = self.make_process(&req)?;
        let pid = made.process.id();
        // A spawned terminal's pump starts before the program can write to it.
        let tty = made.process.state.lock().pseudo.tty.clone();
        if let Some(t) = tty
            && pseudo::pty::start_pump(self, &t).is_err()
        {
            proc::end_unstarted(self, &made.process, &made.thread);
            return Err(Errno::EAGAIN);
        }
        let gate = req
            .held
            .then(|| Arc::new(Gate::new(Arc::clone(&made.thread))));
        if let Some(g) = &gate {
            self.hold(pid, Arc::clone(g));
        }
        let (answer_to, answer) = sync_channel(1);
        // The space goes to the job's context alone, so the space an exec leaves is freed.
        let space = Arc::clone(&made.space);
        let job = Job {
            kernel: Arc::clone(self),
            process: Arc::clone(&made.process),
            thread: Arc::clone(&made.thread),
            argv: req.argv,
            envp: req.envp,
            read_only: req.read_only_paths,
            masked: req.masked_paths,
            gate: gate.clone(),
            answer: answer_to,
        };
        let answered = match self
            .host()
            .spawn_tenant(Box::new(move |fresh| job.run(fresh, space)))
        {
            Ok(()) => answer.recv().unwrap_or(Err(Errno::EAGAIN)),
            Err(_) => Err(Errno::EAGAIN),
        };
        match answered {
            Ok(()) => Ok(pid),
            Err(e) => {
                if gate.is_some() {
                    self.drop_gate(pid);
                }
                proc::end_unstarted(self, &made.process, &made.thread);
                Err(e)
            }
        }
    }

    /// Steps 1 to 9 of a spawn: the process and its first thread, in the table, counted as
    /// started.
    pub fn make_process(self: &Arc<Self>, req: &SpawnRequest) -> SysResult<Made> {
        // 1. Credentials.
        let creds = Arc::new(Credentials::for_spawn(
            req.uid,
            req.gid,
            &req.groups,
            req.caps,
            req.no_new_privs,
            self.host().one_user(),
        )?);
        // 2. Limits.
        let mut limits = self.first_rlimits();
        for &(resource, soft, hard) in &req.rlimits {
            limits.set(resource, soft, hard)?;
        }
        // 3. The tenant filter.
        let filter = match &req.seccomp {
            Some((program, log)) => Some(proc::compile_filter(program, *log)?),
            None => None,
        };
        // 4. The PID namespace.
        let pidns = if req.new_pid_ns {
            PidNamespace::child(self.first_pidns(), self.pidns_live())?
        } else if let Some(of) = req.pid_ns_of {
            let found = self.table.lock().process(of).map(|p| Arc::clone(p.pidns()));
            found.ok_or(Errno::ESRCH)?
        } else {
            Arc::clone(self.first_pidns())
        };
        // 5. The ID, in the table and in the namespace.
        let pid = self.table.lock().new_id().ok_or(Errno::EAGAIN)?;
        if let Err(e) = pidns.attach(pid) {
            self.table.lock().give_back(pid);
            return Err(e);
        }
        let undo = |e: Errno| {
            pidns.give_back(pid);
            self.table.lock().give_back(pid);
            e
        };
        // 6. The space, the address map, the descriptor table, the working directory and the
        //    filesystem context.
        let space = self.host().create_space().map_err(undo)?;
        let mm = mm::ProcessPart::for_spawn(self).map_err(undo)?;
        // A terminal spawn's two descriptors are the agent's pipes (input, then output), not
        // numbers of the table; with none, the terminal has no pump.
        let (fs, pipes) = match req.terminal {
            Some(_) => {
                let mut pipes = req.attached.iter().map(|a| a.fd.clone());
                let pipes = match (pipes.next(), pipes.next()) {
                    (Some(i), Some(o)) => Some((i, o)),
                    (None, None) => None,
                    _ => return Err(undo(Errno::EINVAL)),
                };
                let bare = SpawnRequest {
                    attached: Vec::new(),
                    ..req.clone()
                };
                (fs::ThreadPart::for_spawn(self, &bare).map_err(undo)?, pipes)
            }
            None => (fs::ThreadPart::for_spawn(self, req).map_err(undo)?, None),
        };
        // 7. The group and session: its own, or process 1's, read under one guard.
        let (pgid, sid) = if req.new_session {
            (pid, pid)
        } else {
            let s = self.init().state.lock();
            (s.pgid, s.sid)
        };
        // 8. The process, with process 1 as parent.
        let mut state = ProcessState::new(pgid, sid, limits);
        state.parent = Arc::downgrade(self.init());
        state.oom_score_adj = req.oom_score_adj.map_or(0, |v| v.clamp(-1000, 1000));
        state.set_comm(basename(req.argv.first().map_or(&[][..], Vec::as_slice)));
        let process = Process::new(ProcessInit {
            id: pid,
            pidns: Arc::clone(&pidns),
            creds: Arc::clone(&creds),
            state,
            mm,
        });
        process.set_parent_id(1);
        if let Some(size) = req.terminal {
            let files = fs.files.get();
            pseudo::pty::make_spawn_terminal_files(self, &process, &files, size, pipes)
                .map_err(undo)?;
        }
        // 9. The thread, with the first namespaces and the filter; both in the table.
        let start_ns = self
            .host()
            .clock_gettime(CLOCK_BOOTTIME)
            .map(|(s, ns)| (s.max(0) as u64) * 1_000_000_000 + ns.max(0) as u64)
            .unwrap_or(0);
        let thread = Thread::new(ThreadInit {
            id: pid,
            process: Arc::downgrade(&process),
            start_ns,
            creds,
            fs,
        });
        if let Some(f) = filter {
            proc::install_filter(&thread, f);
        }
        {
            // The thread holds its own name: the process's, before it joins.
            let mut s = process.state.lock();
            thread.proc.set_name(s.comm());
            s.threads.push(Arc::clone(&thread));
        }
        {
            let mut t = self.table.lock();
            t.insert_process(Arc::clone(&process));
            t.insert_thread(Arc::clone(&thread));
        }
        self.init().state.lock().children.push(Arc::clone(&process));
        self.stats.processes_started.fetch_add(1, Ordering::Relaxed);
        self.stats.threads_started.fetch_add(1, Ordering::Relaxed);
        Ok(Made {
            process,
            thread,
            space,
        })
    }
}

/// The job a sentry thread runs for a spawned process.
struct Job {
    kernel: Arc<Kernel>,
    process: Arc<Process>,
    thread: Arc<Thread>,
    argv: Vec<Vec<u8>>,
    envp: Vec<Vec<u8>>,
    read_only: Vec<Vec<u8>>,
    masked: Vec<Vec<u8>>,
    gate: Option<Arc<Gate>>,
    answer: SyncSender<SysResult<()>>,
}

impl Job {
    /// Step 10, in order: the identity marked unknown on a reused thread; the host thread ID; the
    /// view's read-only and masked paths; the working directory; the identity; the program. Then
    /// the answer. A job that failed returns after it; a held process waits for `Release`; then
    /// the FPU reset, `Started`, and the loop. The context holds the space, and nothing else
    /// of the job does.
    fn run(self, fresh: bool, space: Arc<dyn Space>) {
        let host = Arc::clone(self.kernel.host());
        let mut ctx = ThreadContext::new(
            Arc::clone(&self.kernel),
            Arc::clone(&self.thread),
            Arc::clone(&self.process),
            space,
        );
        if !fresh {
            ctx.worn = Worn::Unknown;
        }
        self.thread.set_host_tid(host.gettid());
        let loaded = self.body(&mut ctx);
        let failed = loaded.is_err();
        let _ = self.answer.send(loaded);
        if failed {
            self.thread.set_host_tid(0);
            return;
        }
        let opened = self
            .gate
            .as_ref()
            .is_none_or(|g| g.wait(&host, &self.process));
        if !opened {
            proc::kill_process(
                &self.kernel,
                &self.process,
                ExitStatus::Signaled {
                    signo: SIGKILL,
                    core: false,
                },
            );
        } else if host.fpu_set(None).is_err() {
            proc::exit_group(&mut ctx, ExitStatus::Exited(127));
        } else {
            self.kernel.emit(KernelEvent::Started {
                pid: self.process.id(),
            });
        }
        run(&mut ctx);
        // Every job of a tenant thread ends so: the sentry thread can serve another tenant thread
        // next, and a reader of the ended thread's time must not read the next one's.
        self.thread.old_space.let_go();
        self.thread.set_host_tid(0);
    }

    fn body(&self, ctx: &mut ThreadContext) -> SysResult<()> {
        fs::prepare_paths(ctx, &self.read_only, &self.masked)?;
        fs::resolve_cwd(ctx)?;
        wear_identity(ctx)?;
        let argv0 = self.argv.first().map_or(&[][..], Vec::as_slice);
        program_search(argv0, &self.envp, |path| {
            exec::load(ctx, path, &self.argv, &self.envp)
        })
    }
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
