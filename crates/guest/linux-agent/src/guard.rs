//! The memory guard: a thread at nice -20 that waits on `memory.events` of the workload cgroup
//! `user`, so it does not run until a charge reaches the limit, and then looks at most once a
//! second; while a rescue holds the limit up it looks once a second without an event, since
//! letting go of memory raises none. It judges the hard limit with the rules it shares with the sentry:
//!
//! | The look finds | The guard |
//! |---|---|
//! | The kernel ended a process | Waits for its memory to come back |
//! | Memory the kernel cannot reclaim, within a margin of the limit | Ends a process |
//! | File pages that fault back in fast enough, for several looks in a row | Ends a process |
//! | A killed process that still exits | Waits: its memory is on its way back |
//! | No process worth ending | Raises the limit by half the reserve, up to a rescue cap |
//! | The workload let go during a rescue | Lowers the limit again |
//!
//! Early kills may be turned off; the guard then ends nothing, and rescues only where no process is
//! worth ending: else the kernel ends one, with the reserve still whole. In a sentry guest it ends
//! no process: memory it cannot reclaim takes a rescue, and churn alone does nothing.
//!
//! The guard is needed when memory is short, so it asks for none then: it does all that a look does
//! once before the agent enters the workload's cgroup ([`spawn`]), whose limit its stack, its
//! buffers and the kernel's pages behind the walk would count against otherwise. A process is ended
//! through a descriptor, which no other process can take the number of, and a second thread has the
//! kernel give its memory back at once: a victim that is stuck in the kernel would keep it.

use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::Duration;

use agentrun_sentry_memory::{Cause, Judge, JudgeLimit, MemoryLook, PAGE_BYTES, Verdict, margin};

/// The kernel's floor: a rescue never takes the last 48 MiB of the guest.
pub const KERNEL_FLOOR: u64 = 48 << 20;
/// The largest rescue step.
pub const RESCUE_STEP_MAX: u64 = 64 << 20;
/// The most a workload's limit leaves the agent and the kernel.
pub const RESERVE_MAX: u64 = 128 << 20;
/// The time between two looks.
pub const LOOK_INTERVAL: Duration = Duration::from_secs(1);
/// How long the guard waits for a killed process to give its memory back before it ends another.
/// A process of some hundred MiB takes more than a second on a busy host.
pub const EXIT_WAIT: Duration = Duration::from_secs(10);
/// Processes walked in a look.
pub const WALK_MAX: usize = 4096;
/// The time a walk may take.
pub const WALK_TIME: Duration = Duration::from_millis(500);

/// The workload's limit of a guest of `mem_total` bytes: an eighth less, at most 128 MiB less,
/// rounded down to a page.
pub fn workload_limit(mem_total: u64) -> u64 {
    let limit = mem_total - (mem_total / 8).min(RESERVE_MAX);
    limit - limit % PAGE_BYTES
}

/// What the guard and the agent share: the early-kill switch and the counts.
#[derive(Debug)]
pub struct GuardShared {
    /// Whether the guard ends a process before the kernel would.
    pub early_kill: AtomicBool,
    /// Processes the guard ended.
    pub early_kills: AtomicU64,
    /// Times it raised the limit because nothing was left to end.
    pub rescues: AtomicU64,
    /// Whether the limit is raised now.
    pub rescued: AtomicBool,
    /// A new base limit and memory a resize wrote, which the guard takes at its next look.
    pub resized: parking_lot::Mutex<Option<(u64, u64)>>,
}

impl Default for GuardShared {
    fn default() -> GuardShared {
        GuardShared {
            early_kill: AtomicBool::new(true),
            early_kills: AtomicU64::new(0),
            rescues: AtomicU64::new(0),
            rescued: AtomicBool::new(false),
            resized: parking_lot::Mutex::new(None),
        }
    }
}

/// What a look asks of the guard's thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Nothing.
    Wait,
    /// End a process for this cause; where none is worth ending, rescue.
    End(Cause),
    /// Early kills are off: leave a process that is worth ending to the kernel; where there is
    /// none, rescue.
    Spare,
    /// Write this limit: a rescue's raise.
    Rescue(u64),
    /// Write this limit: the base again, the workload let go.
    Lower(u64),
}

/// The guard's state: the judge, the base limit and the limit now.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    judge: Judge,
    base: u64,
    limit: u64,
    step: u64,
    cap: u64,
    sentry: bool,
}

impl Guard {
    /// A guard of a workload held to `base` in a guest of `mem_total` bytes.
    pub fn new(base: u64, mem_total: u64, sentry: bool) -> Guard {
        let reserve = mem_total.saturating_sub(base);
        let room = reserve.saturating_sub(KERNEL_FLOOR);
        let step = (reserve / 2).min(RESCUE_STEP_MAX).min(room);
        Guard {
            judge: Judge::new(JudgeLimit::Hard),
            base,
            limit: base,
            step,
            cap: base + room,
            sentry,
        }
    }

    /// The limit now.
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Whether a churn count is in progress: the wait then has a timeout.
    pub fn counting(&self) -> bool {
        self.judge.churn_count() > 0
    }

    /// The memory came back after an end.
    pub fn lift_gap(&mut self) {
        self.judge.lift_gap();
    }

    /// Judges one reading at `now`.
    pub fn look(&mut self, reading: &MemoryLook, now: Duration, early_kill: bool) -> Decision {
        if self.limit > self.base && reading.held().0.saturating_add(margin(self.base)) < self.base
        {
            self.limit = self.base;
            return Decision::Lower(self.base);
        }
        match self.judge.look(reading, now, self.limit) {
            Verdict::Wait => Decision::Wait,
            Verdict::End(cause) if !self.sentry && early_kill => Decision::End(cause),
            Verdict::End(Cause::Churn) => Decision::Wait,
            Verdict::End(Cause::Wall) if self.sentry => {
                self.rescue().map_or(Decision::Wait, Decision::Rescue)
            }
            Verdict::End(Cause::Wall) => Decision::Spare,
        }
    }

    /// Raises the limit by a step, never into the kernel's floor; `None` at the cap.
    pub fn rescue(&mut self) -> Option<u64> {
        let raised = self.limit.saturating_add(self.step).min(self.cap);
        if raised <= self.limit {
            return None;
        }
        self.limit = raised;
        Some(raised)
    }

    /// Takes the base a resize wrote for a guest of `mem_total` bytes, whose workload holds `held`:
    /// the rescue's step and cap are those of the new memory, and the limit is the base again,
    /// unless a rescue stands and the workload still holds what it was raised for.
    pub fn rebase(&mut self, base: u64, mem_total: u64, held: u64) {
        let raised = self.rescued().then_some(self.limit);
        *self = Guard::new(base, mem_total, self.sentry);
        if let Some(raised) = raised
            && held.saturating_add(margin(base)) >= base
        {
            self.limit = raised.clamp(self.base, self.cap);
        }
    }

    /// Whether `limit` is a rescue's raise.
    pub fn rescued(&self) -> bool {
        self.limit > self.base
    }

    /// Whether the guard looks again without an event: a churn count runs, or a rescue holds
    /// the limit up and waits for the workload to let go.
    pub fn looks_again(&self) -> bool {
        self.counting() || self.rescued()
    }
}

/// The resident pages of a process, the second field of its `/proc/<pid>/statm`. The kernel (6.16
/// and later) sums its per-CPU counters for this file, as for `status`, where `/proc/<pid>/stat`
/// reads them unsummed: short by up to a batch of pages a CPU. The diagnostics recorder's rows
/// read it too.
pub(crate) fn statm_resident_pages(statm: &[u8]) -> Option<u64> {
    statm.split(|b| *b == b' ').nth(1).and_then(|field| {
        field
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .try_fold(0u64, |n, d| {
                n.checked_mul(10)?.checked_add(u64::from(d - b'0'))
            })
    })
}

/// The guard's reads and writes of its cgroup's files and of `/proc`: plain descriptor calls,
/// so they build and are tested over any directory tree.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod files {
    use rustix::fd::OwnedFd;
    use rustix::fs::{CWD, Mode, OFlags, openat};
    use rustix::io::{Errno, pread, write};

    use agentrun_sentry_memory::{Candidate, MemoryLook};

    /// What the guard's thread holds.
    pub struct GuardFiles {
        pub(super) events: OwnedFd,
        pub(super) stat: OwnedFd,
        pub(super) max: OwnedFd,
    }

    impl GuardFiles {
        /// Opens the cgroup's `memory.events`, `memory.stat` and `memory.max` in `dir`.
        pub(super) fn open(dir: &str) -> Result<GuardFiles, Errno> {
            Ok(GuardFiles {
                events: open(dir, "memory.events", OFlags::RDONLY)?,
                stat: open(dir, "memory.stat", OFlags::RDONLY)?,
                max: open(dir, "memory.max", OFlags::WRONLY)?,
            })
        }
    }

    fn open(dir: &str, name: &str, flags: OFlags) -> Result<OwnedFd, Errno> {
        openat(
            CWD,
            format!("{dir}/{name}"),
            flags | OFlags::CLOEXEC,
            Mode::empty(),
        )
    }

    fn read_into(fd: &OwnedFd, buffer: &mut [u8]) -> Result<usize, Errno> {
        pread(fd, buffer, 0)
    }

    pub(super) fn write_limit(files: &GuardFiles, limit: u64) {
        let mut text = [0u8; 24];
        let length = decimal(limit, &mut text);
        let _ = write(&files.max, &text[..length]);
    }

    pub(super) fn decimal(mut value: u64, out: &mut [u8; 24]) -> usize {
        let mut digits = [0u8; 20];
        let mut count = 0;
        loop {
            digits[count] = b'0' + (value % 10) as u8;
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        for index in 0..count {
            out[index] = digits[count - 1 - index];
        }
        count
    }

    pub(super) fn read_look(
        files: &GuardFiles,
        events: &mut [u8],
        stat: &mut [u8],
    ) -> Option<MemoryLook> {
        let events_length = read_into(&files.events, events).ok()?;
        let stat_length = read_into(&files.stat, stat).ok()?;
        MemoryLook::parse(&events[..events_length], &stat[..stat_length]).ok()
    }

    pub(super) fn parse_pid(name: &[u8]) -> Option<u32> {
        if name.is_empty() || !name.iter().all(u8::is_ascii_digit) {
            return None;
        }
        name.iter().try_fold(0u32, |n, d| {
            n.checked_mul(10)?.checked_add(u32::from(d - b'0'))
        })
    }

    /// `<pid>/<file>` as a NUL-terminated path in a stack buffer.
    pub(super) fn path<'a>(
        pid: u32,
        file: &[u8],
        out: &'a mut [u8; 48],
    ) -> Option<&'a std::ffi::CStr> {
        let mut digits = [0u8; 24];
        let length = decimal(u64::from(pid), &mut digits);
        let total = length + 1 + file.len() + 1;
        if total > out.len() {
            return None;
        }
        out[..length].copy_from_slice(&digits[..length]);
        out[length] = b'/';
        out[length + 1..length + 1 + file.len()].copy_from_slice(file);
        out[total - 1] = 0;
        std::ffi::CStr::from_bytes_with_nul(&out[..total]).ok()
    }

    fn read_small(proc_dir: &OwnedFd, pid: u32, file: &[u8], out: &mut [u8]) -> Option<usize> {
        let mut name = [0u8; 48];
        let name = path(pid, file, &mut name)?;
        let fd = openat(
            proc_dir,
            name,
            OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()?;
        pread(&fd, out, 0).ok()
    }

    /// Process `pid` as `/proc` (open at `proc_dir`) shows it: its resident pages and its
    /// `oom_score_adj`; none where either cannot be read.
    pub(super) fn candidate(proc_dir: &OwnedFd, pid: u32) -> Option<Candidate> {
        let mut statm = [0u8; 128];
        let length = read_small(proc_dir, pid, b"statm", &mut statm)?;
        let resident = super::statm_resident_pages(&statm[..length])?;
        let mut adj = [0u8; 16];
        let length = read_small(proc_dir, pid, b"oom_score_adj", &mut adj)?;
        let text = std::str::from_utf8(&adj[..length]).ok()?;
        let oom_score_adj = text.trim().parse().ok()?;
        Some(Candidate {
            pid,
            resident_pages: resident,
            oom_score_adj,
        })
    }

    /// Whether process `pid` has not let go of its memory yet: it is there, and is no zombie whose
    /// threads have all ended.
    pub(super) fn holds_memory(proc_dir: &OwnedFd, pid: u32) -> bool {
        let mut stat = [0u8; 512];
        let Some(length) = read_small(proc_dir, pid, b"stat", &mut stat) else {
            return false;
        };
        // The command name, in parentheses, may hold anything: the fields count from the last one.
        let Some(name_end) = stat[..length].iter().rposition(|byte| *byte == b')') else {
            return false;
        };
        let mut fields = stat[name_end + 1..length]
            .split(|byte| *byte == b' ')
            .filter(|field| !field.is_empty());
        let ended = matches!(fields.next(), Some(b"Z" | b"X"));
        // The 20th field, counted from the PID: the threads that have not ended, a zombie leader
        // among them.
        let threads = fields.nth(16).and_then(|field| {
            std::str::from_utf8(field)
                .ok()
                .and_then(|text| text.parse::<u64>().ok())
        });
        !ended || threads.is_some_and(|threads| threads > 1)
    }

    /// Process `pid`'s command name.
    pub(super) fn command(proc_dir: &OwnedFd, pid: u32) -> String {
        let mut comm = [0u8; 64];
        read_small(proc_dir, pid, b"comm", &mut comm)
            .map(|length| {
                String::from_utf8_lossy(&comm[..length])
                    .trim_end_matches('\n')
                    .to_string()
            })
            .unwrap_or_default()
    }
}

#[cfg(all(test, target_os = "linux"))]
use linux::process_mrelease;
#[cfg(target_os = "linux")]
pub use linux::spawn;

#[cfg(target_os = "linux")]
mod linux {
    use std::mem::MaybeUninit;
    use std::os::fd::AsRawFd as _;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::time::{Duration, Instant};

    use agentrun_sentry_memory::{
        Candidate, Choice, ChoiceRule, MemoryLook, PAGE_BYTES, Wall, margin,
    };
    use rustix::event::{PollFd, PollFlags, poll};
    use rustix::fd::{AsFd, OwnedFd};
    use rustix::fs::{CWD, Mode, OFlags, RawDir, openat};
    use rustix::io::Errno;
    use rustix::process::{Pid, PidfdFlags, Signal, kill_process, pidfd_open, pidfd_send_signal};
    use rustix::time::Timespec;

    use super::files::{
        GuardFiles, candidate, command, holds_memory, parse_pid, read_look, write_limit,
    };
    use super::{Decision, EXIT_WAIT, Guard, GuardShared, LOOK_INTERVAL, WALK_MAX, WALK_TIME};
    use crate::oom::{OomKill, OomRecord, OomScope};

    /// How long the agent waits for the guard's first look.
    const FIRST_LOOK: Duration = Duration::from_secs(1);
    /// How often, and how many times, the kernel is asked for the memory of a process that ends:
    /// it gives none back while it cannot take the process's map.
    const RELEASE_EVERY: Duration = Duration::from_millis(50);
    const RELEASE_ASKS: u32 = 20;

    /// Starts the guard's thread over the cgroup at `dir`, and answers once it did all that a look
    /// does: what that takes is then charged where the agent is now. `mark` marks a leader the
    /// guard is about to end.
    pub fn spawn(
        dir: &str,
        guard: Guard,
        shared: Arc<GuardShared>,
        record: Arc<OomRecord>,
        mark: impl Fn(u32) + Send + 'static,
    ) -> std::io::Result<std::thread::JoinHandle<()>> {
        let files = GuardFiles::open(dir)?;
        let proc_dir = openat(
            CWD,
            "/proc",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let (release, ended) = sync_channel::<OwnedFd>(1);
        std::thread::Builder::new()
            .name("agentrun-agent-release".to_string())
            .stack_size(64 * 1024)
            .spawn(move || {
                while let Ok(process) = ended.recv() {
                    release_memory(&process);
                }
            })?;
        let (looked, first) = sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("agentrun-agent-guard".to_string())
            .stack_size(256 * 1024)
            .spawn(move || {
                let tid = rustix::thread::gettid();
                let _ = rustix::process::setpriority_process(Some(tid), -20);
                let mut watch = Watch {
                    files,
                    proc_dir,
                    guard,
                    shared: &shared,
                    record: &record,
                    mark: &mark,
                    release,
                    origin: Instant::now(),
                    events: vec![0u8; 1024],
                    stat: vec![0u8; 8 * 1024],
                    entries: vec![MaybeUninit::<u8>::uninit(); 8 * 1024],
                };
                watch.rehearse();
                let _ = looked.send(());
                watch.run();
            })?;
        if first.recv_timeout(FIRST_LOOK).is_err() {
            crate::log::line("the memory guard's first look takes long: the agent goes on");
        }
        Ok(thread)
    }

    /// What the guard's thread holds, and its buffers: it asks for no memory once it runs.
    struct Watch<'a> {
        files: GuardFiles,
        proc_dir: OwnedFd,
        guard: Guard,
        shared: &'a GuardShared,
        record: &'a OomRecord,
        mark: &'a dyn Fn(u32),
        /// Takes a process whose memory is to come back at once.
        release: SyncSender<OwnedFd>,
        origin: Instant,
        events: Vec<u8>,
        stat: Vec<u8>,
        entries: Vec<MaybeUninit<u8>>,
    }

    impl Watch<'_> {
        /// All that a look does, with nothing to decide: the first reading only sets where the
        /// counts start.
        fn rehearse(&mut self) {
            if let Some(reading) = self.read() {
                let _ = self.guard.look(&reading, self.origin.elapsed(), true);
            }
            let _ = self.choose();
            write_limit(&self.files, self.guard.limit());
        }

        fn run(&mut self) {
            let mut last_look: Option<Instant> = None;
            loop {
                let timeout = self
                    .guard
                    .looks_again()
                    .then(|| Timespec::try_from(LOOK_INTERVAL).ok())
                    .flatten();
                let mut fds = [PollFd::new(&self.files.events, PollFlags::PRI)];
                let _ = poll(&mut fds, timeout.as_ref());
                if let Some(last) = last_look {
                    let since = last.elapsed();
                    if since < LOOK_INTERVAL {
                        std::thread::sleep(LOOK_INTERVAL - since);
                    }
                }
                last_look = Some(Instant::now());
                // The read of memory.events comes first: it clears the wakeup.
                if let Some(reading) = self.read() {
                    self.look(&reading);
                }
            }
        }

        fn read(&mut self) -> Option<MemoryLook> {
            read_look(&self.files, &mut self.events, &mut self.stat)
        }

        fn look(&mut self, reading: &MemoryLook) {
            if let Some((base, mem_total)) = self.shared.resized.lock().take() {
                self.guard.rebase(base, mem_total, reading.held().0);
                write_limit(&self.files, self.guard.limit());
                let rescued = self.guard.rescued();
                self.shared.rescued.store(rescued, Ordering::Release);
            }
            let early_kill = self.shared.early_kill.load(Ordering::Acquire);
            match self.guard.look(reading, self.origin.elapsed(), early_kill) {
                Decision::Wait => {}
                Decision::Lower(limit) => {
                    write_limit(&self.files, limit);
                    self.shared.rescued.store(false, Ordering::Release);
                }
                Decision::Rescue(limit) => self.raised(limit),
                Decision::Spare => {
                    if self.choose().is_none() {
                        self.rescue();
                    }
                }
                // The memory of the last kill, the kernel's or the guard's own, is on its way back: to
                // end another process, or the same one again, frees nothing sooner.
                Decision::End(_)
                    if self
                        .record
                        .killed_within(EXIT_WAIT)
                        .is_some_and(|pid| holds_memory(&self.proc_dir, pid)) =>
                {
                    self.wait_for_memory(reading);
                }
                Decision::End(_) => match self.choose() {
                    Some(victim) => {
                        // The kernel may have ended a process during the walk, most likely
                        // this one; it counts the kill before it sends the signal.
                        match self.read() {
                            Some(now) if now.oom_kills > reading.oom_kills => {
                                self.wait_for_memory(&now);
                            }
                            _ => self.end(victim, reading),
                        }
                    }
                    None => self.rescue(),
                },
            }
        }

        /// A choice of the guard's rule at the limit now, with no candidate yet.
        fn choice(&self) -> Choice {
            let limit = self.guard.limit();
            let margin_pages = margin(limit) / PAGE_BYTES;
            Choice::new(ChoiceRule::Guard { margin_pages }, limit / PAGE_BYTES)
        }

        /// The process to end, where one is worth ending.
        fn choose(&mut self) -> Option<Candidate> {
            let mut choice = self.choice();
            walk(&self.proc_dir, &mut self.entries, &mut choice);
            choice.victim()
        }

        /// Raises the limit into the reserve, where a rescue has one left.
        fn rescue(&mut self) {
            if let Some(limit) = self.guard.rescue() {
                self.raised(limit);
            }
        }

        fn raised(&self, limit: u64) {
            write_limit(&self.files, limit);
            self.shared.rescues.fetch_add(1, Ordering::AcqRel);
            self.shared.rescued.store(true, Ordering::Release);
        }

        /// Ends `victim`, and waits for its memory. One that ended since the walk is left alone,
        /// and so is the process that has its number now, unless that one is worth ending too.
        fn end(&mut self, victim: Candidate, reading: &MemoryLook) {
            let Some(pid) = i32::try_from(victim.pid).ok().and_then(Pid::from_raw) else {
                return;
            };
            let process = match pidfd_open(pid, PidfdFlags::empty()) {
                Ok(process) => Some(process),
                Err(Errno::SRCH) => return,
                // No memory or descriptor is left for one: the signal goes by the number.
                Err(_) => None,
            };
            // Read under the descriptor, which the number cannot leave any more.
            let mut choice = self.choice();
            if let Some(now) = candidate(&self.proc_dir, victim.pid) {
                choice.consider(now);
            }
            let Some(victim) = choice.victim() else {
                return;
            };
            let name = command(&self.proc_dir, victim.pid);
            // The mark comes before the signal: the end of a leader may be told
            // before this thread runs again.
            (self.mark)(victim.pid);
            let sent = match &process {
                Some(process) => pidfd_send_signal(process, Signal::KILL),
                None => kill_process(pid, Signal::KILL),
            };
            if sent.is_err() {
                return;
            }
            // One whose memory still comes back holds the thread: this one's comes by its end.
            if let Some(process) = process {
                let _ = self.release.try_send(process);
            }
            let first = self.record.record(OomKill {
                pid: u64::from(victim.pid),
                process: name,
                at_unix_ms: crate::unix_ms(),
                scope: OomScope::Early,
                rss_bytes: Some(victim.resident_pages * PAGE_BYTES),
            });
            if first {
                self.shared.early_kills.fetch_add(1, Ordering::AcqRel);
            }
            self.wait_for_memory(reading);
        }

        /// After an end, waits at most 2 s, reading every 20 ms, for the memory to come back.
        fn wait_for_memory(&mut self, before: &MemoryLook) {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
                let Some(reading) = self.read() else {
                    continue;
                };
                if !Wall::of(self.guard.limit()).reached_by(reading.held())
                    || reading.max_events > before.max_events
                {
                    self.guard.lift_gap();
                    return;
                }
            }
        }
    }

    /// Has the kernel give back the memory of `process`, which a signal ends, before its threads
    /// have ended. A kernel without the call gives it back at the end as ever.
    fn release_memory(process: &OwnedFd) {
        for _ in 0..RELEASE_ASKS {
            match process_mrelease(process) {
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(RELEASE_EVERY);
                }
                _ => return,
            }
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn process_mrelease(process: &OwnedFd) -> std::io::Result<()> {
        let descriptor = libc::c_long::from(process.as_raw_fd());
        let flags: libc::c_long = 0;
        // SAFETY: the call takes a descriptor, which `process` keeps open, and a word of flags; it
        // reads and writes no memory of this process.
        let done = unsafe { libc::syscall(libc::SYS_process_mrelease, descriptor, flags) };
        if done == 0 {
            return Ok(());
        }
        Err(std::io::Error::last_os_error())
    }

    /// Walks at most 4,096 processes within 500 ms into `choice`.
    fn walk(proc_dir: &OwnedFd, buffer: &mut [MaybeUninit<u8>], choice: &mut Choice) {
        let started = Instant::now();
        let Ok(dir) = openat(
            proc_dir,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            return;
        };
        let mut entries = RawDir::new(dir.as_fd(), buffer);
        let mut walked = 0;
        while let Some(entry) = entries.next() {
            if walked >= WALK_MAX || started.elapsed() > WALK_TIME {
                break;
            }
            let Ok(entry) = entry else {
                break;
            };
            let name = entry.file_name().to_bytes();
            let Some(pid) = parse_pid(name) else {
                continue;
            };
            walked += 1;
            if let Some(candidate) = candidate(proc_dir, pid) {
                choice.consider(candidate);
            }
        }
    }
}

#[cfg(test)]
#[path = "guard.test.rs"]
mod tests;
