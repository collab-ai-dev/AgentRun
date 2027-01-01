//! The diagnostics recorder: what the guest looked like while the node records it.
//!
//! - **Lease.** `GetDiagnostics` starts the recording and renews its lease; with no request for
//!   the lease's length the recorder stops sampling and its thread ends. A restore forgets the
//!   recording. A guest whose create did not ask is never asked, and runs none of this.
//! - **Looks.** A thread looks every period from a random point. A guest below the watermark
//!   (its workload's memory the kernel cannot reclaim, as a share of its limit, and its CPUs'
//!   busy share) with no new kill and no new OOM event ends the look there, taking no sample.
//!   Past the watermark it samples memory, online CPUs, use, load, the workload cgroup, what the
//!   memory guard did and the largest and busiest processes into a ring of 8 to 64 slots that
//!   covers 90 s. A new kill or OOM event samples whatever the watermark says.
//! - **Offers.** Each answer holds the samples no request confirmed, oldest first, and names an
//!   offer; the next request confirms it, so a guest that answers late loses nothing. A sample the
//!   ring overwrote before a request confirmed it is counted.
//! - **Bounds.** A sample scans at most 4,096 processes; a command line, sampled only where the
//!   request asks, is at most 256 bytes; an answer at most 512 KiB.
//! - **The agent's sentry.** Once attached, it comes first in each drain and each dump, and each
//!   look asks its check (`Health`), whether or not the look takes a sample: the lease paces its
//!   watchdog, and with no lease no check runs.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    DiagnosticCpu, DiagnosticGuard, DiagnosticMemory, DiagnosticProcess, DiagnosticSample,
    DiagnosticTrigger, DiagnosticWorkload, GetDiagnosticsRequest, GetDiagnosticsResponse,
    GetSentryDumpsRequest, GetSentryDumpsResponse,
};
use parking_lot::{Condvar, Mutex};

use agentrun_agent_core::sentries::{self, Cursors, OwnSentry};

use crate::guard::GuardShared;
use crate::oom::OomRecord;

/// The time the ring covers.
pub const RING_SPAN: Duration = Duration::from_secs(90);
/// The ring's slots, at least and at most.
pub const RING_SLOTS: (usize, usize) = (8, 64);
/// The processes a sample scans at most.
pub const PROCESSES_SCANNED: usize = 4096;
/// The longest command line sampled, in bytes.
pub const CMDLINE_MOST: usize = 256;
/// The largest answer, in bytes.
pub const ANSWER_MOST: usize = 512 << 10;
/// The time between two looks that a kill asks for: kills one after the other fill no ring.
pub const KILL_LOOKS_APART: Duration = Duration::from_secs(1);
/// The offers open at once.
const OFFERS_OPEN: usize = 8;
/// The answer's room kept for its frame and counts.
const ENVELOPE: usize = 4 << 10;
/// The kernel's clock ticks a second, for `/proc` CPU times.
const TICKS: u64 = 100;
/// A page, for the resident pages of `/proc/<pid>/stat` and `/proc/<pid>/statm`.
const PAGE: u64 = agentrun_sentry_memory::PAGE_BYTES;
/// The bytes of a `/proc/<pid>/statm` read: its seven numbers.
const STATM_MOST: usize = 128;

/// Where a look reads.
#[derive(Clone, Debug)]
pub struct DiagnosticsPaths {
    /// `/proc`.
    pub proc: PathBuf,
    /// The online CPUs' list.
    pub cpu_online: PathBuf,
    /// The workload cgroup, where the agent made one.
    pub workload: Option<PathBuf>,
    /// The root, whose filesystem's use a sample carries.
    pub root: PathBuf,
    /// The OCI runtime's index of the sentries it started.
    pub sentry_index: PathBuf,
}

impl DiagnosticsPaths {
    /// The guest's own files.
    pub fn of_guest(pid1: bool) -> DiagnosticsPaths {
        DiagnosticsPaths {
            proc: "/proc".into(),
            cpu_online: "/sys/devices/system/cpu/online".into(),
            workload: pid1.then(|| crate::cgroup::WORKLOAD.into()),
            root: "/".into(),
            sentry_index: agentrun_agent_core::sentries::INDEX.into(),
        }
    }
}

/// What the request sets for the looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settings {
    period: Duration,
    top_n: usize,
    cmdline: bool,
    watermark_percent: u32,
}

#[derive(Debug, Default)]
struct State {
    settings: Option<Settings>,
    lease_until: Option<Instant>,
    /// Whether the looking thread runs.
    looking: bool,
    /// Whether a kill was recorded since the last look.
    killed: bool,
    /// Counts restores: a thread of an earlier one ends.
    epoch: u64,
    ring: VecDeque<DiagnosticSample>,
    slots: usize,
    seq: u64,
    overwritten: u64,
    next_offer: u64,
    /// Each open offer and the last sample it holds.
    offers: VecDeque<(u64, u64)>,
}

impl State {
    /// Confirms the samples of `offer`.
    fn confirm(&mut self, offer: u64) {
        let Some(position) = self.offers.iter().position(|(held, _)| *held == offer) else {
            return;
        };
        let last = self.offers[position].1;
        self.ring.retain(|sample| sample.seq > last);
        self.offers.drain(..=position);
    }

    /// Keeps a sample, overwriting the oldest past the slots.
    fn keep(&mut self, mut sample: DiagnosticSample) {
        self.seq += 1;
        sample.seq = self.seq;
        self.ring.push_back(sample);
        while self.ring.len() > self.slots.max(1) {
            self.ring.pop_front();
            self.overwritten += 1;
        }
    }

    /// The answer: the unconfirmed samples, oldest first, within `room` bytes, under a new
    /// offer.
    fn answer(&mut self, room: usize) -> GetDiagnosticsResponse {
        let mut used = 0usize;
        let mut samples = Vec::new();
        for sample in &self.ring {
            let size = estimate(sample);
            if !samples.is_empty() && used + size > room {
                break;
            }
            used += size;
            samples.push(sample.clone());
        }
        self.next_offer += 1;
        let offer = self.next_offer;
        if let Some(last) = samples.last() {
            if self.offers.len() >= OFFERS_OPEN {
                self.offers.pop_front();
            }
            self.offers.push_back((offer, last.seq));
        }
        GetDiagnosticsResponse {
            samples,
            overwritten: self.overwritten,
            offer,
            sentries: None,
        }
    }
}

/// The bytes a sample takes in an answer, at most.
fn estimate(sample: &DiagnosticSample) -> usize {
    let processes: usize = sample
        .top
        .iter()
        .map(|process| {
            200 + process.comm.len()
                + process.state.len()
                + process.cmdline.as_ref().map_or(0, String::len) * 2
        })
        .sum();
    let kills: usize = sample
        .kills
        .iter()
        .map(|kill| 160 + kill.process.len())
        .sum();
    let tasks: usize = sample
        .kernel_tasks
        .iter()
        .flatten()
        .map(|row| row.len() * 2 + 4)
        .sum();
    1500 + processes + kills + tasks
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    paths: DiagnosticsPaths,
    guard: Arc<GuardShared>,
    oom: Arc<OomRecord>,
    /// The sentries' log cursors; a drain holds them.
    cursors: Mutex<Cursors>,
    /// The agent's own sentry, in a sentry guest.
    own: OnceLock<Arc<dyn OwnSentry>>,
}

impl Shared {
    fn own(&self) -> Option<&dyn OwnSentry> {
        self.own.get().map(|own| &**own)
    }
}

/// The recorder.
#[derive(Clone)]
pub struct Recorder {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recorder")
            .field("paths", &self.shared.paths)
            .finish_non_exhaustive()
    }
}

/// Refuses a request out of its bounds: a lease of 1 s to 1 h, a period of 1 s to 60 s, 1 to 32
/// processes a list, a watermark of at most 100 percent.
pub fn check(request: &GetDiagnosticsRequest) -> Result<(), AgentError> {
    let refuse = |what: &str| {
        Err(agentrun_agent_core::invalid(format!(
            "get_diagnostics: {what}"
        )))
    };
    if !(1000..=3_600_000).contains(&request.lease_ms) {
        return refuse("lease_ms is 1000 to 3600000");
    }
    if !(1000..=60_000).contains(&request.period_ms) {
        return refuse("period_ms is 1000 to 60000");
    }
    if !(1..=32).contains(&request.top_n) {
        return refuse("top_n is 1 to 32");
    }
    if request.watermark_percent > 100 {
        return refuse("watermark_percent is at most 100");
    }
    Ok(())
}

/// Refuses a dump request out of its bounds: at most 64 containers of at most 1,024 bytes.
pub fn check_dumps(request: &GetSentryDumpsRequest) -> Result<(), AgentError> {
    let containers = request.containers.as_deref().unwrap_or_default();
    if containers.len() > sentries::SENTRIES_MOST
        || containers.iter().any(|container| container.len() > 1024)
    {
        return Err(agentrun_agent_core::invalid(
            "get_sentry_dumps: at most 64 containers of at most 1024 bytes",
        ));
    }
    Ok(())
}

fn slots_for(period: Duration) -> usize {
    let period = period.as_millis().max(1);
    let slots = RING_SPAN.as_millis().div_ceil(period);
    usize::try_from(slots)
        .unwrap_or(RING_SLOTS.1)
        .clamp(RING_SLOTS.0, RING_SLOTS.1)
}

/// A random share of `period`, so the guests of a host do not look at once.
fn random_offset(period: Duration) -> Duration {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(crate::unix_ms());
    let millis = u64::try_from(period.as_millis()).unwrap_or(u64::MAX).max(1);
    Duration::from_millis(hasher.finish() % millis)
}

impl Recorder {
    /// A recorder over `paths`, reading the guard's counts and the OOM record.
    pub fn new(paths: DiagnosticsPaths, guard: Arc<GuardShared>, oom: Arc<OomRecord>) -> Recorder {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            paths,
            guard,
            oom,
            cursors: Mutex::new(Cursors::default()),
            own: OnceLock::new(),
        });
        // A look a period later finds the victim gone and the memory free.
        let told = Arc::downgrade(&shared);
        shared.oom.on_kill(move || {
            if let Some(shared) = told.upgrade() {
                let mut state = shared.state.lock();
                if state.looking {
                    state.killed = true;
                    shared.wake.notify_all();
                }
            }
        });
        Recorder { shared }
    }

    /// Attaches the agent's own sentry: it is drained and dumped first, and each look asks its
    /// check. Attached once.
    pub fn attach_sentry(&self, own: Arc<dyn OwnSentry>) {
        let _ = self.shared.own.set(own);
    }

    /// Answers a request, with each sentry of the guest where it asks. Blocks: a drain of the
    /// sentries waits on their sockets, 10 s at most.
    pub fn answer(&self, request: &GetDiagnosticsRequest) -> GetDiagnosticsResponse {
        let drain = request.sentry.unwrap_or(false);
        let room = if drain {
            ANSWER_MOST - sentries::DRAIN_ROOM - ENVELOPE
        } else {
            ANSWER_MOST - ENVELOPE
        };
        let mut answer = self.request(request, room);
        if drain {
            let mut cursors = self.shared.cursors.lock();
            if let Some(offer) = request.ack_offer {
                cursors.confirm(offer);
            }
            answer.sentries = Some(sentries::drain(
                &self.shared.paths.sentry_index,
                &self.shared.paths.proc,
                self.shared.own(),
                &mut cursors,
                answer.offer,
            ));
        }
        answer
    }

    /// Answers a request's samples: confirms its offer, renews the lease and the settings,
    /// starts the looks where none run, and answers what no request confirmed within `room`
    /// bytes.
    pub fn request(&self, request: &GetDiagnosticsRequest, room: usize) -> GetDiagnosticsResponse {
        let settings = Settings {
            period: Duration::from_millis(u64::from(request.period_ms.max(1))),
            top_n: usize::try_from(request.top_n).unwrap_or(1).max(1),
            cmdline: request.include_cmdline.unwrap_or(false),
            watermark_percent: request.watermark_percent.min(100),
        };
        let mut state = self.shared.state.lock();
        if let Some(offer) = request.ack_offer {
            state.confirm(offer);
        }
        state.settings = Some(settings);
        state.lease_until =
            Some(Instant::now() + Duration::from_millis(u64::from(request.lease_ms)));
        state.slots = slots_for(settings.period);
        while state.ring.len() > state.slots {
            state.ring.pop_front();
            state.overwritten += 1;
        }
        if !state.looking {
            state.looking = true;
            let shared = Arc::clone(&self.shared);
            let epoch = state.epoch;
            // The kills before the lease are no news to it; those from here on are, also where one
            // asks for the thread's first look.
            let sampler = Sampler {
                kills_seen: Some(self.shared.oom.snapshot().0),
                ..Sampler::default()
            };
            let started = std::thread::Builder::new()
                .name("agentrun-diagnostics".to_string())
                .stack_size(256 << 10)
                .spawn(move || look_while_leased(&shared, epoch, sampler));
            if let Err(error) = started {
                state.looking = false;
                crate::log::line(&format!("the diagnostics thread did not start: {error}"));
            }
        } else {
            self.shared.wake.notify_all();
        }
        state.answer(room)
    }

    /// Reads every sentry of the guest from outside it, only those of the named containers
    /// where the request names some. Blocks. Leaves the recording as it is.
    pub fn dumps(&self, request: &GetSentryDumpsRequest) -> GetSentryDumpsResponse {
        GetSentryDumpsResponse {
            sentries: sentries::dumps(
                &self.shared.paths.sentry_index,
                &self.shared.paths.proc,
                self.shared.own(),
                request.containers.as_deref(),
            ),
        }
    }

    /// A restore forgets the recording: its lease, its samples and its offers.
    pub fn forget(&self) {
        let mut state = self.shared.state.lock();
        state.epoch += 1;
        state.lease_until = None;
        state.settings = None;
        state.ring.clear();
        state.offers.clear();
        state.looking = false;
        state.killed = false;
        self.shared.wake.notify_all();
    }

    /// Takes one look now, as the thread does (for tests).
    #[cfg(test)]
    fn look_now(&self, sampler: &mut Sampler) {
        let Some(settings) = self.shared.state.lock().settings else {
            return;
        };
        if let Some(sample) = sampler.look(&self.shared, settings) {
            self.shared.state.lock().keep(sample);
        }
    }
}

/// Looks every period from a random point, and at once where a process was killed for memory, until
/// the lease ends or a restore forgets it.
fn look_while_leased(shared: &Arc<Shared>, epoch: u64, mut sampler: Sampler) {
    let mut next: Option<Instant> = None;
    let mut last: Option<Instant> = None;
    loop {
        let settings = {
            let mut state = shared.state.lock();
            loop {
                let now = Instant::now();
                let leased = state.epoch == epoch
                    && state.lease_until.is_some_and(|until| now < until)
                    && state.settings.is_some();
                if !leased {
                    if state.epoch == epoch {
                        state.looking = false;
                    }
                    return;
                }
                let Some(settings) = state.settings else {
                    return;
                };
                let at = *next.get_or_insert_with(|| now + random_offset(settings.period));
                if now >= at {
                    // A look that came late by a period or more takes the next from now.
                    next = Some(if now.saturating_duration_since(at) >= settings.period {
                        now + settings.period
                    } else {
                        at + settings.period
                    });
                    break settings;
                }
                let mut until = state.lease_until.map_or(at, |lease| lease.min(at));
                if state.killed {
                    let due = last.map_or(now, |last| last + KILL_LOOKS_APART);
                    if now >= due {
                        break settings;
                    }
                    until = until.min(due);
                }
                shared.wake.wait_until(&mut state, until);
            }
        };
        last = Some(Instant::now());
        shared.state.lock().killed = false;
        let sample = sampler.look(shared, settings);
        if let Some(sample) = sample {
            let mut state = shared.state.lock();
            if state.epoch == epoch {
                state.keep(sample);
            }
        }
    }
}

/// What a look remembers of the one before.
#[derive(Debug, Default)]
struct Sampler {
    cpu: Option<CpuTimes>,
    process_ticks: HashMap<u32, u64>,
    kills_seen: Option<u64>,
    guard_seen: Option<(u64, u64)>,
    events_seen: Option<(u64, u64, u64)>,
}

/// The guest's CPU times of `/proc/stat`, in ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CpuTimes {
    total: u64,
    idle: u64,
    iowait: u64,
    steal: u64,
}

/// The first `cpu` line of `/proc/stat`, and its `procs_running` and `procs_blocked`.
fn parse_stat(text: &str) -> (CpuTimes, u64, u64) {
    let mut times = CpuTimes::default();
    let mut running = 0;
    let mut blocked = 0;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("cpu") => {
                let values: Vec<u64> = words.filter_map(|word| word.parse().ok()).collect();
                let at = |index: usize| values.get(index).copied().unwrap_or(0);
                times = CpuTimes {
                    // user nice system idle iowait irq softirq steal; guest time is in user.
                    total: (0..8).map(at).sum(),
                    idle: at(3),
                    iowait: at(4),
                    steal: at(7),
                };
            }
            Some("procs_running") => {
                running = words.next().and_then(|n| n.parse().ok()).unwrap_or(0)
            }
            Some("procs_blocked") => {
                blocked = words.next().and_then(|n| n.parse().ok()).unwrap_or(0)
            }
            _ => {}
        }
    }
    (times, running, blocked)
}

fn permille(part: u64, whole: u64) -> u32 {
    if whole == 0 {
        return 0;
    }
    u32::try_from(part.saturating_mul(1000) / whole)
        .unwrap_or(1000)
        .min(1000)
}

fn cpu_since(before: Option<CpuTimes>, now: CpuTimes) -> DiagnosticCpu {
    let Some(before) = before else {
        return DiagnosticCpu {
            busy_permille: 0,
            iowait_permille: 0,
            steal_permille: 0,
        };
    };
    let total = now.total.saturating_sub(before.total);
    let idle = now.idle.saturating_sub(before.idle);
    let iowait = now.iowait.saturating_sub(before.iowait);
    DiagnosticCpu {
        busy_permille: permille(total.saturating_sub(idle + iowait), total),
        iowait_permille: permille(iowait, total),
        steal_permille: permille(now.steal.saturating_sub(before.steal), total),
    }
}

/// A field of `/proc/meminfo`, in bytes.
fn meminfo_field(text: &str, name: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        .and_then(|rest| {
            rest.trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kib| kib.saturating_mul(1024))
}

fn parse_memory(text: &str) -> DiagnosticMemory {
    let field = |name: &str| meminfo_field(text, name);
    DiagnosticMemory {
        anon_bytes: field("AnonPages"),
        available_bytes: field("MemAvailable"),
        buffers_bytes: field("Buffers"),
        cached_bytes: field("Cached"),
        dirty_bytes: field("Dirty"),
        free_bytes: field("MemFree"),
        mapped_bytes: field("Mapped"),
        page_tables_bytes: field("PageTables"),
        shmem_bytes: field("Shmem"),
        slab_bytes: field("Slab"),
        slab_reclaimable_bytes: field("SReclaimable"),
        total_bytes: field("MemTotal"),
        writeback_bytes: field("Writeback"),
    }
}

/// A `key value` file's field (`memory.stat`, `memory.events`).
fn keyed(text: &str, key: &str) -> u64 {
    text.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(' ')?;
            (name == key).then(|| value.trim().parse().ok())?
        })
        .unwrap_or(0)
}

/// The count of an online-CPU list (`0-3,5`).
fn online_cpus(text: &str) -> u64 {
    text.trim()
        .split(',')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('-') {
            Some((low, high)) => match (low.parse::<u64>(), high.parse::<u64>()) {
                (Ok(low), Ok(high)) if high >= low => high - low + 1,
                _ => 0,
            },
            None => u64::from(part.parse::<u64>().is_ok()),
        })
        .sum()
}

/// `load1 load5 load15 running/total ...` in thousandths.
fn parse_load(text: &str) -> [u64; 3] {
    let mut words = text.split_whitespace();
    [(); 3].map(|()| words.next().map_or(0, crate::metrics::load1_milli))
}

/// One process of `/proc/<pid>/stat`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProcStat {
    pid: u32,
    comm: String,
    state: String,
    ppid: u64,
    ticks: u64,
    threads: u64,
    rss_bytes: u64,
}

fn parse_proc_stat(pid: u32, text: &str) -> Option<ProcStat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_string();
    let rest: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    let number = |index: usize| rest.get(index).and_then(|word| word.parse::<u64>().ok());
    Some(ProcStat {
        pid,
        comm,
        state: (*rest.first()?).to_string(),
        ppid: number(1)?,
        ticks: number(11)?.saturating_add(number(12)?),
        threads: number(17)?,
        rss_bytes: number(21)?.saturating_mul(PAGE),
    })
}

/// A command line as a sample carries it: arguments joined by spaces, at most
/// [`CMDLINE_MOST`] bytes of whole characters.
fn cmdline_text(raw: &[u8]) -> String {
    let joined: Vec<u8> = raw
        .iter()
        .map(|byte| if *byte == 0 { b' ' } else { *byte })
        .collect();
    let text = String::from_utf8_lossy(&joined);
    let text = text.trim_end();
    let mut end = text.len().min(CMDLINE_MOST);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

impl Sampler {
    /// One look: a sample, or none where the guest is below the watermark with nothing new.
    /// Each look first asks the check of the agent's sentry, which paces its watchdog.
    fn look(&mut self, shared: &Shared, settings: Settings) -> Option<DiagnosticSample> {
        if let Some(own) = shared.own() {
            own.pace();
        }
        let paths = &shared.paths;
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
        let (cpu_now, procs_running, procs_blocked) = parse_stat(&read(paths.proc.join("stat")));
        let cpu = cpu_since(self.cpu.replace(cpu_now), cpu_now);
        let (kills_count, kills_kept) = shared.oom.snapshot();
        let new_kills =
            kills_count.saturating_sub(self.kills_seen.replace(kills_count).unwrap_or(kills_count));
        let guard = crate::metrics::GuardReport::of(&shared.guard);
        let guard_now = (guard.early_kills, guard.rescues);
        let guard_acted = self
            .guard_seen
            .replace(guard_now)
            .is_some_and(|seen| seen != guard_now);
        let (stat, events, limit) = match &paths.workload {
            Some(workload) => (
                read(workload.join("memory.stat")),
                read(workload.join("memory.events")),
                read(workload.join("memory.max")).trim().parse::<u64>().ok(),
            ),
            None => (String::new(), String::new(), None),
        };
        let events_now = (
            keyed(&events, "max"),
            keyed(&events, "oom"),
            keyed(&events, "oom_kill"),
        );
        let event_seen = self
            .events_seen
            .replace(events_now)
            .is_some_and(|seen| seen != events_now);
        let meminfo = read(paths.proc.join("meminfo"));
        let limit = limit.unwrap_or_else(|| meminfo_field(&meminfo, "MemTotal"));
        let unreclaimable = if paths.workload.is_some() {
            keyed(&stat, "anon") + keyed(&stat, "shmem") + keyed(&stat, "kernel")
        } else {
            meminfo_field(&meminfo, "AnonPages") + meminfo_field(&meminfo, "Shmem")
        };
        let watermark = u64::from(settings.watermark_percent);
        let memory_high =
            limit > 0 && unreclaimable.saturating_mul(100) >= watermark.saturating_mul(limit);
        let busy_high = u64::from(cpu.busy_permille) >= watermark.saturating_mul(10);
        let event = new_kills > 0 || guard_acted || event_seen;
        if !event && !memory_high && !busy_high {
            return None;
        }
        let (top, process_count, thread_count, truncated) = self.processes(paths, settings);
        let [load1, load5, load15] = parse_load(&read(paths.proc.join("loadavg")));
        let workload = paths.workload.as_ref().map(|workload| DiagnosticWorkload {
            anon_bytes: keyed(&stat, "anon"),
            current_bytes: read(workload.join("memory.current"))
                .trim()
                .parse()
                .unwrap_or(0),
            file_bytes: keyed(&stat, "file"),
            file_refaults: keyed(&stat, "workingset_refault_file"),
            kernel_bytes: keyed(&stat, "kernel"),
            limit_bytes: limit,
            major_faults: keyed(&stat, "pgmajfault"),
            max_events: events_now.0,
            oom_events: events_now.1,
            oom_kills: events_now.2,
            shmem_bytes: keyed(&stat, "shmem"),
        });
        let root = rustix::fs::statvfs(&paths.root).ok();
        let kept = usize::try_from(new_kills)
            .unwrap_or(usize::MAX)
            .min(kills_kept.len());
        let kills = kills_kept[kills_kept.len() - kept..].to_vec();
        Some(DiagnosticSample {
            seq: 0,
            at_unix_ms: crate::unix_ms(),
            uptime_ms: crate::metrics::uptime_from(&read(paths.proc.join("uptime"))) / 1000,
            trigger: if event {
                DiagnosticTrigger::Event
            } else {
                DiagnosticTrigger::Timer
            },
            period_ms: u64::try_from(settings.period.as_millis()).unwrap_or(u64::MAX),
            top_n: settings.top_n as u64,
            online_cpus: online_cpus(&read(paths.cpu_online.clone())),
            load1_milli: load1,
            load5_milli: load5,
            load15_milli: load15,
            procs_running,
            procs_blocked,
            process_count,
            thread_count,
            truncated,
            cpu,
            memory: parse_memory(&meminfo),
            workload,
            guard: DiagnosticGuard {
                early_kills: guard.early_kills,
                rescues: guard.rescues,
                rescued: guard.rescued,
                early_kill: guard.early_kill,
            },
            root_used_bytes: root.as_ref().map(|stat| {
                stat.f_blocks
                    .saturating_sub(stat.f_bfree)
                    .saturating_mul(stat.f_frsize)
            }),
            root_total_bytes: root
                .as_ref()
                .map(|stat| stat.f_blocks.saturating_mul(stat.f_frsize)),
            top,
            kills,
            kernel_tasks: event.then(|| shared.oom.take_tasks()).flatten(),
        })
    }

    /// The largest and the busiest processes, largest first; the processes and threads read,
    /// and whether more were there than a sample reads. The walk ranks each process by the
    /// resident pages of its `stat`, one read a process; a row of the list then takes them from
    /// its `statm`, whose count the kernel sums across CPUs (a guest of many vCPUs reads `stat`
    /// short by tens of MiB), and keeps the `stat` count where the process is gone.
    fn processes(
        &mut self,
        paths: &DiagnosticsPaths,
        settings: Settings,
    ) -> (Vec<DiagnosticProcess>, u64, u64, bool) {
        let mut stats: Vec<(ProcStat, u64)> = Vec::new();
        let mut truncated = false;
        let mut ticks = HashMap::with_capacity(self.process_ticks.len());
        if let Ok(entries) = std::fs::read_dir(&paths.proc) {
            for entry in entries.filter_map(Result::ok) {
                let Some(pid) = entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.parse::<u32>().ok())
                else {
                    continue;
                };
                if stats.len() >= PROCESSES_SCANNED {
                    truncated = true;
                    break;
                }
                let Ok(text) = std::fs::read_to_string(entry.path().join("stat")) else {
                    continue;
                };
                let Some(stat) = parse_proc_stat(pid, &text) else {
                    continue;
                };
                // The CPU used since the sample before, or since the process started where no
                // sample saw it: a look below the watermark reads no process.
                let used = stat
                    .ticks
                    .saturating_sub(self.process_ticks.get(&pid).copied().unwrap_or(0));
                ticks.insert(pid, stat.ticks);
                stats.push((stat, used));
            }
        }
        self.process_ticks = ticks;
        let process_count = stats.len() as u64;
        let thread_count = stats.iter().map(|(stat, _)| stat.threads).sum();
        let mut chosen: Vec<usize> = (0..stats.len()).collect();
        chosen.sort_by_key(|index| std::cmp::Reverse(stats[*index].0.rss_bytes));
        chosen.truncate(settings.top_n);
        let mut busiest: Vec<usize> = (0..stats.len())
            .filter(|index| stats[*index].1 > 0)
            .collect();
        busiest.sort_by_key(|index| std::cmp::Reverse(stats[*index].1));
        for index in busiest.into_iter().take(settings.top_n) {
            if !chosen.contains(&index) {
                chosen.push(index);
            }
        }
        let mut top: Vec<DiagnosticProcess> = chosen
            .into_iter()
            .map(|index| {
                let (stat, used) = &stats[index];
                let dir = paths.proc.join(stat.pid.to_string());
                DiagnosticProcess {
                    pid: u64::from(stat.pid),
                    ppid: stat.ppid,
                    state: stat.state.clone(),
                    comm: stat.comm.clone(),
                    rss_bytes: statm_rss_bytes(&dir).unwrap_or(stat.rss_bytes),
                    cpu_ms: used.saturating_mul(1000) / TICKS,
                    threads: stat.threads,
                    oom_score_adj: std::fs::read_to_string(dir.join("oom_score_adj"))
                        .ok()
                        .and_then(|text| text.trim().parse().ok())
                        .unwrap_or(0),
                    cmdline: settings
                        .cmdline
                        .then(|| read_prefix(&dir.join("cmdline"), CMDLINE_MOST * 4))
                        .map(|raw| cmdline_text(&raw)),
                }
            })
            .collect();
        top.sort_by_key(|process| std::cmp::Reverse(process.rss_bytes));
        (top, process_count, thread_count, truncated)
    }
}

/// The first `most` bytes of a file.
fn read_prefix(path: &Path, most: usize) -> Vec<u8> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(most as u64).read_to_end(&mut bytes);
    }
    bytes
}

/// The resident bytes of the process whose `/proc` directory is `dir`, from its `statm`; none
/// where it cannot be read (the process ended).
fn statm_rss_bytes(dir: &Path) -> Option<u64> {
    let statm = read_prefix(&dir.join("statm"), STATM_MOST);
    crate::guard::statm_resident_pages(&statm).map(|pages| pages.saturating_mul(PAGE))
}

/// Whether the recorder's thread looks (for tests).
#[cfg(test)]
fn looking(recorder: &Recorder) -> bool {
    recorder.shared.state.lock().looking
}

#[cfg(test)]
#[path = "diagnostics.test.rs"]
mod tests;
