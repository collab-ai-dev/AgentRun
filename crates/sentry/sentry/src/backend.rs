//! The control channel's requests over the core: each request of the server becomes calls of the
//! kernel's public interface. What the kernel does not offer answers a refusal, never a success
//! that changes nothing.

use std::os::fd::{AsRawFd, IntoRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_sentry_control::{
    HealthReport, MetricSample, ProcessEntry, Spawn, ThreadInfo, ThreadsReport,
};
use agentrun_sentry_kernel::fs::holders::holders;
use agentrun_sentry_kernel::fs::view::{GuestFlags, Mount, MountLive, Source, new_mount_id};
use agentrun_sentry_kernel::fs::{Attached, AttachedKind};
use agentrun_sentry_kernel::log::{Level, Limit, LogSink, Value};
use agentrun_sentry_kernel::platform::{Errno, HostFd, Space};
use agentrun_sentry_kernel::proc::end_in_place;
use agentrun_sentry_kernel::pseudo::tty::Terminal;
use agentrun_sentry_kernel::signals::{SI_USER, SIGKILL, SIGWINCH, SigInfo, send_process};
use agentrun_sentry_kernel::task::{CapSets, Process};
use agentrun_sentry_kernel::{Kernel, SpawnRequest};
use agentrun_sentry_memory::Cause;
use parking_lot::Mutex;

use crate::control::{Backend, Broadcast, Serving};
use crate::endwait::Events;
use crate::log::Log;
use crate::metrics::{self, Snapshot};
use crate::watch::{Ender, Victim};
use crate::watchdog::{TABLE_RETRY, TABLE_WAIT, ThreadLook, Watchdog, args_text};

const EINVAL: i32 = 22;
const ESRCH: i32 = 3;

/// What the backend asks of the platform beside the kernel.
pub trait Platform: Send + Sync + std::fmt::Debug {
    /// A received descriptor's status (the access mode, `O_APPEND`, `O_DIRECT`, `O_NOATIME`) and
    /// kind; a pipe or a socket is made non-blocking, and so is any descriptor that a terminal's
    /// pump takes (`pumped`), which waits for each of its ends by `poll`.
    fn describe(&self, fd: i32, pumped: bool) -> (u32, AttachedKind);
    /// Opens `below` under the sentry's copy of the bind point: the descriptor, the `MS_` flags
    /// the view shows, the filesystem's type. `EOPNOTSUPP` with no bind point.
    fn open_bind(&self, below: &str) -> Result<(i32, u32, Vec<u8>), i32>;
    /// The sentry's own resident bytes, threads and descriptors, where they read.
    fn own_usage(&self) -> (Option<u64>, Option<u64>, Option<u64>);
    /// A sentry thread's state letter, its call and its first argument, from its own `/proc`.
    fn host_thread(&self, host_tid: i32) -> (String, i64, Option<u64>);
    /// The call a tenant thread serves and its first three arguments, from its page.
    fn page_call(&self, host_tid: i32) -> Option<(u64, [u64; 3])>;
    /// The device that a character device names; None for any other file.
    fn device(&self, fd: i32) -> Option<u64>;
}

/// The console of `--console-fd` and the terminals whose pump it is: a resize of the console
/// resizes each of them.
#[derive(Debug, Default)]
pub struct Console {
    /// The console's device; None without a console.
    device: Option<u64>,
    terminals: Mutex<Vec<Weak<Terminal>>>,
}

impl Console {
    /// The console of `device`, with no terminal yet.
    pub fn new(device: Option<u64>) -> Console {
        Console {
            device,
            terminals: Mutex::new(Vec::new()),
        }
    }

    /// Whether `device` is the console's.
    pub fn is(&self, device: Option<u64>) -> bool {
        self.device.is_some() && self.device == device
    }

    /// Adds a terminal on the console, dropping those that ended.
    pub fn add(&self, terminal: &Arc<Terminal>) {
        let mut terminals = self.terminals.lock();
        terminals.retain(|t| t.strong_count() > 0);
        terminals.push(Arc::downgrade(terminal));
    }

    /// The terminals on the console that live.
    pub fn terminals(&self) -> Vec<Arc<Terminal>> {
        let mut terminals = self.terminals.lock();
        terminals.retain(|t| t.strong_count() > 0);
        terminals.iter().filter_map(Weak::upgrade).collect()
    }
}

/// The control requests over a kernel.
pub struct KernelBackend {
    pub kernel: Arc<Kernel>,
    pub events: Arc<Events>,
    pub broadcast: Arc<Broadcast>,
    pub log: Arc<Log>,
    pub watchdog: Arc<Watchdog>,
    pub platform: Arc<dyn Platform>,
    /// "Early kills off".
    pub early_off: Arc<AtomicBool>,
    /// The address space of the process that the memory watch ended last: it lives as long as a
    /// thread of the process, or of one that shares the map, does.
    pub ended_space: Mutex<Option<Weak<dyn Space>>>,
    /// The console and the terminals on it.
    pub console: Console,
}

impl std::fmt::Debug for KernelBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KernelBackend").finish_non_exhaustive()
    }
}

/// A signal from the control channel: `SI_USER`, sender pid 0 and uid 0.
fn user_signal(signo: u32) -> SigInfo {
    SigInfo {
        signo,
        code: SI_USER,
        pid: 0,
        uid: 0,
        ..SigInfo::default()
    }
}

/// The kernel's spawn request of a control `Spawn` and its received descriptors. A terminal
/// spawn's two descriptors are the agent's pipes, input then output: the kernel's terminal pump
/// takes them, and the terminal's slave becomes descriptors 0 to 2.
pub fn spawn_request(spawn: &Spawn, attached: Vec<Attached>) -> Result<SpawnRequest, i32> {
    if spawn.terminal.is_some() && attached.len() != 2 {
        return Err(EINVAL);
    }
    for r in &spawn.rlimits {
        if r.resource > 15 || r.soft > r.hard {
            return Err(EINVAL);
        }
    }
    if let Some(c) = &spawn.capabilities
        && (c.effective & !c.permitted != 0 || c.ambient & !(c.permitted & c.inheritable) != 0)
    {
        return Err(EINVAL);
    }
    Ok(SpawnRequest {
        argv: spawn.argv.clone(),
        envp: spawn.envp.clone(),
        cwd: spawn.cwd.as_bytes().to_vec(),
        uid: spawn.uid,
        gid: spawn.gid,
        groups: spawn.groups.clone(),
        attached,
        terminal: spawn.terminal.map(|t| (t.rows, t.columns)),
        new_session: spawn.new_session,
        held: spawn.held,
        caps: spawn.capabilities.map(|c| CapSets {
            bounding: c.bounding,
            effective: c.effective,
            permitted: c.permitted,
            inheritable: c.inheritable,
            ambient: c.ambient,
        }),
        no_new_privs: spawn.no_new_privs,
        umask: Some(spawn.effective_umask()),
        rlimits: spawn
            .rlimits
            .iter()
            .map(|r| (r.resource, r.soft, r.hard))
            .collect(),
        oom_score_adj: spawn.effective_oom_score_adj(),
        seccomp: spawn.seccomp.as_ref().map(|f| (f.program.clone(), f.log)),
        read_only_paths: spawn.read_only_paths.clone(),
        masked_paths: spawn.masked_paths.clone(),
        new_pid_ns: spawn.new_pid_ns,
        pid_ns_of: spawn.pid_ns_of,
    })
}

impl KernelBackend {
    fn process(&self, pid: i32) -> Option<Arc<Process>> {
        self.kernel.table.lock().process(pid).cloned()
    }

    fn processes(&self) -> Vec<Arc<Process>> {
        self.kernel.table.lock().processes().cloned().collect()
    }

    fn entry(&self, p: &Arc<Process>) -> ProcessEntry {
        let (comm, adj) = {
            let s = p.state.lock();
            (
                String::from_utf8_lossy(s.comm()).into_owned(),
                s.oom_score_adj,
            )
        };
        ProcessEntry {
            pid: p.id(),
            parent: p.parent_id(),
            comm,
            resident_pages: resident_pages(p),
            oom_score_adj: adj,
        }
    }

    /// `SIGKILL` to a process from the sentry itself; then a thread of it that sleeps on in a
    /// killable sleep of the guest is ended in its place.
    /// Sizes `tty` as (rows, columns); a change sends `SIGWINCH` to its foreground group.
    fn size(&self, tty: &Arc<Terminal>, rows: u16, columns: u16) {
        let changed = tty.change(|s| {
            let old = s.winsize;
            s.winsize[0] = rows;
            s.winsize[1] = columns;
            old != s.winsize
        });
        if changed {
            let pgid = tty.foreground();
            for q in self.processes() {
                if q.state.lock().pgid == pgid {
                    let _ = send_process(&self.kernel, &q, user_signal(SIGWINCH), false);
                }
            }
        }
    }

    /// Sizes every terminal on the console as (rows, columns).
    pub fn size_console(&self, rows: u16, columns: u16) {
        for tty in self.console.terminals() {
            self.size(&tty, rows, columns);
        }
    }

    pub fn kill(&self, p: &Arc<Process>) {
        if send_process(&self.kernel, p, user_signal(SIGKILL), false).is_ok() {
            end_in_place(&self.kernel, p);
        }
    }

    /// The tenant threads as the watchdog and `Threads` read them, or `None` when the table
    /// stays held for 1 s.
    pub fn thread_looks(&self) -> Option<Vec<ThreadLook>> {
        let until = Instant::now() + TABLE_WAIT;
        let threads = loop {
            if let Some(t) = self.kernel.table.try_lock() {
                break t.threads().cloned().collect::<Vec<_>>();
            }
            if Instant::now() >= until {
                return None;
            }
            crate::pause::pause(TABLE_RETRY);
        };
        Some(
            threads
                .iter()
                .map(|t| {
                    let host_tid = t.host_tid();
                    let page = self.platform.page_call(host_tid);
                    let (pid, comm) = t.process().map_or((0, String::new()), |p| {
                        let c = String::from_utf8_lossy(p.state.lock().comm()).into_owned();
                        (p.id(), c)
                    });
                    let progress = t.progress();
                    ThreadLook {
                        info: ThreadInfo {
                            pid,
                            tid: t.id(),
                            host_tid,
                            comm,
                            in_application: t.in_application(),
                            waiting: t.waiting(),
                            call: page.map(|(c, _)| c),
                            enters: (progress >> 32) as u32,
                        },
                        progress,
                        args: page.map(|(_, a)| a),
                    }
                })
                .collect(),
        )
    }

    /// The watchdog's check now: logs each new stop and counts it.
    pub fn check(&self, serving: &[Serving]) -> crate::watchdog::Findings {
        let threads = self.thread_looks();
        let round = self.kernel.signals.watcher.round();
        let f = self
            .watchdog
            .check(threads.as_deref(), serving, round, Instant::now());
        if f.table_busy {
            self.log.record(
                Level::Error,
                Limit::Watchdog,
                "thread table held",
                &[("waited_ms", Value::Uint(TABLE_WAIT.as_millis() as u64))],
            );
        }
        for &i in &f.new_threads {
            let (t, d) = &f.threads[i];
            let (state, host_call, arg0) = self.platform.host_thread(t.info.host_tid);
            let args = args_text(t.args);
            let arg0 = arg0.map_or_else(String::new, |a| format!("{a:#x}"));
            self.log.record(
                Level::Error,
                Limit::Watchdog,
                "thread stuck",
                &[
                    ("pid", Value::Int(i64::from(t.info.pid))),
                    ("tid", Value::Int(i64::from(t.info.tid))),
                    ("host_tid", Value::Int(i64::from(t.info.host_tid))),
                    ("comm", Value::Str(&t.info.comm)),
                    ("call", Value::Int(t.info.call.map_or(-1, |c| c as i64))),
                    ("args", Value::Str(&args)),
                    ("stuck_ms", Value::Uint(d.as_millis() as u64)),
                    ("host_state", Value::Str(&state)),
                    ("host_call", Value::Int(host_call)),
                    ("host_arg0", Value::Str(&arg0)),
                ],
            );
        }
        for &i in &f.new_requests {
            let (r, d) = &f.requests[i];
            self.log.record(
                Level::Error,
                Limit::Watchdog,
                "control request stuck",
                &[
                    ("request", Value::Str(r.kind)),
                    ("id", Value::Uint(u64::from(r.id))),
                    ("stuck_ms", Value::Uint(d.as_millis() as u64)),
                ],
            );
        }
        if f.new_async {
            let ms = f.async_stuck.map_or(0, |d| d.as_millis() as u64);
            self.log.record(
                Level::Error,
                Limit::Watchdog,
                "async dispatch stuck",
                &[("stuck_ms", Value::Uint(ms))],
            );
        }
        self.kernel
            .stats
            .stuck_found
            .fetch_add(f.new_count() as u64, Ordering::Relaxed);
        f
    }

    /// The metrics now.
    pub fn snapshot(&self) -> Snapshot {
        let stats = &self.kernel.stats;
        let (processes, threads) = {
            let t = self.kernel.table.lock();
            (t.process_count() as u64, t.thread_count() as u64)
        };
        let mut refused_calls = Vec::new();
        for (nr, c) in stats.refusals.calls.iter().enumerate() {
            let v = c.load(Ordering::Relaxed);
            if v > 0 {
                refused_calls.push((nr as u32, v));
            }
        }
        let refused_requests = agentrun_sentry_kernel::refusal::RefusalKind::ALL
            .iter()
            .filter_map(|&k| {
                let v = stats.refusals.kind(k);
                (v > 0).then_some((k.name(), v))
            })
            .collect();
        let totals = &stats.calls;
        let mut calls = Vec::new();
        for (nr, c) in totals.calls.iter().enumerate() {
            let v = c.load(Ordering::Relaxed);
            if v > 0 {
                calls.push((nr as u32, v));
            }
        }
        let switches = totals.switches();
        let (resident_bytes, host_threads, descriptors) = self.platform.own_usage();
        Snapshot {
            exits: std::array::from_fn(|i| stats.exits[i].load(Ordering::Relaxed)),
            refused_calls,
            refused_requests,
            processes,
            threads,
            processes_started: stats.processes_started.load(Ordering::Relaxed),
            threads_started: stats.threads_started.load(Ordering::Relaxed),
            stuck_found: stats.stuck_found.load(Ordering::Relaxed),
            log_suppressed: [Limit::Refused, Limit::Control, Limit::Watchdog]
                .map(|l| self.log.suppressed(l)),
            log_lost: self.log.lost(),
            resident_bytes,
            host_threads,
            descriptors,
            call_metrics_on: switches & 1 != 0,
            dispatch_metrics_on: switches & 2 != 0,
            calls,
            dispatch_buckets: std::array::from_fn(|i| {
                totals
                    .buckets
                    .get(i)
                    .map_or(0, |b| b.load(Ordering::Relaxed))
            }),
            dispatch_sum: totals.cycles_sum.load(Ordering::Relaxed),
            dispatch_count: totals.count.load(Ordering::Relaxed),
        }
    }
}

/// The resident pages of a process's address space, through its first thread's space; 0 when
/// the read fails.
fn resident_pages(p: &Arc<Process>) -> u64 {
    p.threads()
        .first()
        .and_then(|t| t.space())
        .and_then(|s| s.stat().ok())
        .map_or(0, |(resident, _)| resident)
}

impl Backend for KernelBackend {
    fn spawn(&self, spawn: &Spawn, fds: Vec<OwnedFd>) -> Result<i32, i32> {
        let host = self.kernel.host();
        // A terminal whose pump is the console follows its size.
        let on_console = spawn.terminal.is_some()
            && fds
                .first()
                .is_some_and(|fd| self.console.is(self.platform.device(fd.as_raw_fd())));
        // A terminal spawn's targets are not read: its two pipes go to the pump in order.
        let targets: Vec<i32> = if spawn.terminal.is_some() {
            vec![0, 1]
        } else {
            spawn.targets.clone()
        };
        let attached: Vec<Attached> = fds
            .into_iter()
            .zip(targets)
            .map(|(fd, target)| {
                let raw = fd.into_raw_fd();
                let (status, kind) = self.platform.describe(raw, spawn.terminal.is_some());
                Attached {
                    target,
                    fd: HostFd::new(raw, Arc::clone(host)),
                    status,
                    kind,
                }
            })
            .collect();
        let req = spawn_request(spawn, attached)?;
        let pid = self.kernel.spawn(req).map_err(|e: Errno| e.0)?;
        if on_console
            && let Some(tty) = self
                .process(pid)
                .and_then(|p| p.state.lock().pseudo.tty.clone())
        {
            self.console.add(&tty);
        }
        if spawn.init {
            self.events.set_first(pid);
        }
        Ok(pid)
    }

    fn release(&self, pid: i32) -> Result<(), i32> {
        self.kernel.release(pid).map_err(|e| e.0)
    }

    fn signal(&self, pid: i32, signal: u32, group: bool) -> Result<(), i32> {
        let targets: Vec<Arc<Process>> = if group {
            self.processes()
                .into_iter()
                .filter(|p| p.state.lock().pgid == pid)
                .collect()
        } else {
            self.process(pid).into_iter().collect()
        };
        if targets.is_empty() {
            return Err(ESRCH);
        }
        if signal == 0 {
            return Ok(());
        }
        for p in &targets {
            send_process(&self.kernel, p, user_signal(signal), false).map_err(|e| e.0)?;
            if signal == SIGKILL {
                end_in_place(&self.kernel, p);
            }
        }
        Ok(())
    }

    fn resize(&self, pid: i32, rows: u16, columns: u16) -> Result<(), i32> {
        let p = self.process(pid).ok_or(ESRCH)?;
        let tty = p.state.lock().pseudo.tty.clone().ok_or(EINVAL)?;
        self.size(&tty, rows, columns);
        Ok(())
    }

    fn list(&self) -> Vec<ProcessEntry> {
        let mut out: Vec<ProcessEntry> = self.processes().iter().map(|p| self.entry(p)).collect();
        out.sort_by_key(|e| e.pid);
        out
    }

    /// The `List` entries of the processes that hold `path` or a file below it, by pid.
    fn holders(&self, path: &str, limit: u32) -> Vec<ProcessEntry> {
        holders(&self.kernel, path.as_bytes(), limit as usize)
            .iter()
            .map(|p| self.entry(p))
            .collect()
    }

    fn kill_session(&self, session: i32) {
        for p in self.processes() {
            if p.state.lock().sid == session {
                self.kill(&p);
            }
        }
    }

    fn add_bind(&self, path: &str, below: &str) -> Result<(), i32> {
        if !path.starts_with('/') {
            return Err(EINVAL);
        }
        let (fd, flags, fs_type) = self.platform.open_bind(below)?;
        let host = self.kernel.host();
        let mount = Mount {
            id: new_mount_id(),
            parent: 0,
            path: path.as_bytes().into(),
            root_path: Arc::from(&b"/"[..]),
            source: Source::Real {
                root: HostFd::new(fd, Arc::clone(host)),
                file: None,
            },
            flags,
            locked: 0,
            fs_type: fs_type.into(),
            // No mount call named a source: the tables show the filesystem type, as Linux does.
            src: b"".as_slice().into(),
            own: None,
            made: None,
            guest: GuestFlags::new(flags),
            live: MountLive::new(flags),
            held: true,
            holds: None,
            devpts: None,
        };
        self.kernel.fs.first_view.add(mount);
        Ok(())
    }

    fn remove_bind(&self, path: &str) {
        let view = &self.kernel.fs.first_view;
        let found = view
            .mounts()
            .iter()
            .rev()
            .find(|m| &*m.path == path.as_bytes() && m.root().is_some())
            .map(|m| m.id);
        if let Some(id) = found {
            drop(view.remove(id));
        }
    }

    fn metrics(&self) -> Vec<MetricSample> {
        metrics::samples(&self.snapshot())
    }

    fn metrics_set(&self, switches: u8) {
        self.kernel.stats.calls.set_switches(switches);
    }

    fn health(&self, serving: &[Serving]) -> HealthReport {
        self.check(serving).report(self.watchdog.bound())
    }

    fn threads(&self) -> ThreadsReport {
        match self.thread_looks() {
            Some(list) => ThreadsReport {
                table_busy: false,
                threads: list.into_iter().map(|t| t.info).collect(),
            },
            None => ThreadsReport {
                table_busy: true,
                threads: Vec::new(),
            },
        }
    }

    fn memory_guard(&self, early_kill: bool) {
        self.early_off.store(!early_kill, Ordering::Release);
    }

    fn drop_tied(&self, pid: i32) {
        self.kernel.drop_gate(pid);
        if let Some(p) = self.process(pid) {
            self.kill(&p);
        }
    }
}

impl Ender for KernelBackend {
    fn candidates(&self, out: &mut Vec<Victim>) {
        out.clear();
        let all = self.processes();
        out.reserve(all.len() + 64);
        for p in all {
            let threads = p.threads();
            let s = p.state.lock();
            if s.exiting.is_some() || s.zombie.is_some() || threads.is_empty() {
                continue;
            }
            let comm = String::from_utf8_lossy(s.comm()).into_owned();
            let adj = s.oom_score_adj;
            drop(s);
            if p.signals.pending.has(SIGKILL)
                || threads.iter().any(|t| t.signals.pending.has(SIGKILL))
            {
                continue;
            }
            out.push(Victim {
                pid: p.id(),
                comm,
                pages: resident_pages(&p),
                oom_score_adj: adj,
            });
        }
    }

    fn end(&self, v: &Victim, cause: Cause) {
        let cause_name = match cause {
            Cause::Wall => "wall",
            Cause::Churn => "churn",
        };
        self.log.record(
            Level::Warn,
            Limit::None,
            "memory end",
            &[
                ("pid", Value::Int(i64::from(v.pid))),
                ("comm", Value::Str(&v.comm)),
                ("rss_pages", Value::Uint(v.pages)),
                ("cause", Value::Str(cause_name)),
            ],
        );
        self.broadcast
            .send(&agentrun_sentry_control::Event::EndedForMemory {
                pid: v.pid,
                cause: match cause {
                    Cause::Wall => agentrun_sentry_control::MemoryCause::Wall,
                    Cause::Churn => agentrun_sentry_control::MemoryCause::Churn,
                },
                comm: v.comm.clone(),
                resident_pages: v.pages,
            });
        if let Some(p) = self.process(v.pid) {
            let space = p.threads().first().and_then(|t| t.space());
            *self.ended_space.lock() = space.as_ref().map(Arc::downgrade);
            self.kill(&p);
        }
    }

    fn last_holds_memory(&self) -> bool {
        let space = self.ended_space.lock();
        space.as_ref().is_some_and(|space| space.strong_count() > 0)
    }
}

/// The pause between two checks of the watchdog thread: a quarter of the bound.
pub fn check_period(bound: Duration) -> Duration {
    bound / 4
}

#[cfg(test)]
#[path = "backend.test.rs"]
mod tests;
