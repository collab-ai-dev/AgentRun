//! The memory watch: it ends one tenant process before the guest's OOM killer would end the
//! sentry, while memory reclaim cannot drop is at the cgroup's soft limit (`memory.high`) or
//! while file pages churn there. The rules (the reading, the judge, the choice) are the shared
//! memory library's; this is the loop around them, with its reads and its end behind two traits.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_sentry_memory::{
    Candidate, Cause, Choice, ChoiceRule, Judge, JudgeLimit, MemoryLook, PAGE_BYTES, Verdict,
    margin, parse_limit,
};

/// The four files the watch reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Events,
    Stat,
    High,
    Max,
}

/// The file names, as `memory watch off` names one.
pub const FILE_NAMES: [(File, &str); 4] = [
    (File::Events, "memory.events"),
    (File::Stat, "memory.stat"),
    (File::High, "memory.high"),
    (File::Max, "memory.max"),
];

/// The text buffer, written whole when made.
pub const TEXT: usize = 8 * 1024;
/// The list's first room.
pub const LIST: usize = 256;
/// The pause after a look that ended nothing.
pub const PAUSE: Duration = Duration::from_millis(50);
/// The wait while a churn count is in progress.
pub const CHURN_WAIT: Duration = Duration::from_secs(1);
/// The wait for the memory to come back after an end, and its read period.
pub const RECOVER: Duration = Duration::from_secs(2);
pub const RECOVER_PERIOD: Duration = Duration::from_millis(20);
/// The longest the watch waits for the process it ended last to let go of its memory before it
/// ends another: one of some hundred MiB takes more than a second on a busy host.
pub const EXIT_WAIT: Duration = Duration::from_secs(10);
/// The watch thread's stack.
pub const STACK: usize = 128 * 1024;

/// The cgroup as the watch reads it.
pub trait Cgroup {
    /// `pread` at offset 0 into `buf`: the bytes, or the errno.
    fn read(&self, file: File, buf: &mut [u8]) -> Result<usize, i32>;
    /// Waits in `ppoll` for `POLLPRI` on `memory.events`, at most `timeout`.
    fn wait(&self, timeout: Option<Duration>);
    /// A monotonic time.
    fn now(&self) -> Duration;
    /// A pause.
    fn pause(&self, d: Duration);
}

/// One process the choice weighs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Victim {
    pub pid: i32,
    pub comm: String,
    pub pages: u64,
    pub oom_score_adj: i16,
}

/// The table as the watch ends a process in it.
pub trait Ender {
    /// Copies the processes worth weighing into `out` (cleared first): not exiting, no zombie,
    /// no `SIGKILL` pending, a thread, not a `vfork` child whose parent waits.
    fn candidates(&self, out: &mut Vec<Victim>);
    /// Logs `memory end`, sends `EndedForMemory`, then `SIGKILL` to the victim and to every
    /// process that shares its address map.
    fn end(&self, victim: &Victim, cause: Cause);
    /// Whether the process ended last still holds its address space.
    fn last_holds_memory(&self) -> bool;
}

/// The watch.
#[derive(Debug)]
pub struct MemoryWatch {
    judge: Judge,
    /// "Early kills off": `MemoryGuard {early_kill}` stores its opposite.
    off: Arc<AtomicBool>,
    text: Vec<u8>,
    list: Vec<Victim>,
    /// When the watch last ended a process.
    ended_at: Option<Duration>,
    /// The held memory and the hard limit's events at the last end.
    at_end: (u64, u64),
}

/// What a look did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Nothing ended: pause 50 ms.
    Nothing,
    /// A process ended for this cause; the watch waited for the memory to come back.
    Ended(Cause),
}

impl MemoryWatch {
    pub fn new(off: Arc<AtomicBool>) -> MemoryWatch {
        MemoryWatch {
            judge: Judge::new(JudgeLimit::Soft),
            off,
            text: vec![0u8; TEXT],
            list: Vec::with_capacity(LIST),
            ended_at: None,
            at_end: (0, 0),
        }
    }

    /// The first look, made at the start where `memory.high` holds a number: it sets where
    /// counting starts.
    pub fn first_look(&mut self, cg: &dyn Cgroup) {
        let Some(high) = self.limit(cg, File::High) else {
            return;
        };
        if let Some(reading) = self.reading(cg) {
            let _ = self.judge.look(&reading, cg.now(), high);
        }
    }

    /// Runs for the sentry's life.
    pub fn run(mut self, cg: &dyn Cgroup, ender: &dyn Ender) {
        loop {
            self.wait(cg);
            if self.look(cg, ender) == Look::Nothing {
                cg.pause(PAUSE);
            }
        }
    }

    /// Step 1: the wait, with no timeout unless a churn count is in progress.
    pub fn wait(&self, cg: &dyn Cgroup) {
        let timeout = (self.judge.churn_count() > 0).then_some(CHURN_WAIT);
        cg.wait(timeout);
    }

    /// Steps 2 to 8 of one look.
    pub fn look(&mut self, cg: &dyn Cgroup, ender: &dyn Ender) -> Look {
        // 2. The reading: memory.events always first, which clears POLLPRI.
        let reading = self.reading(cg);
        // 3. The soft limit.
        let high = self.limit(cg, File::High);
        let (Some(reading), Some(high)) = (reading, high) else {
            return Look::Nothing;
        };
        // 4. The judge.
        let Verdict::End(cause) = self.judge.look(&reading, cg.now(), high) else {
            return Look::Nothing;
        };
        // 5. Early kills off.
        if self.off.load(Ordering::Acquire) {
            return Look::Nothing;
        }
        // 6. The memory of the process ended last is on its way back: to end another frees nothing
        // sooner. Unless others still charge past it: held memory grew since that end, or the hard
        // limit was met, and the guest kernel's OOM killer is a second away.
        let recent = self
            .ended_at
            .is_some_and(|at| cg.now().saturating_sub(at) < EXIT_WAIT);
        if recent && ender.last_holds_memory() && !grows(&reading, high, self.at_end) {
            self.recover(cg, high, self.at_end);
            return Look::Nothing;
        }
        // 7. The choice, against memory.max, or memory.high where max is "max" or unread.
        let limit = self.limit(cg, File::Max).unwrap_or(high);
        ender.candidates(&mut self.list);
        let mut choice = Choice::new(ChoiceRule::Kernel, limit / PAGE_BYTES);
        for (i, v) in self.list.iter().enumerate() {
            choice.consider(Candidate {
                pid: i as u32,
                resident_pages: v.pages,
                oom_score_adj: i32::from(v.oom_score_adj),
            });
        }
        let Some(pick) = choice.victim() else {
            return Look::Nothing;
        };
        let Some(victim) = self.list.get(pick.pid as usize).cloned() else {
            return Look::Nothing;
        };
        ender.end(&victim, cause);
        self.ended_at = Some(cg.now());
        self.at_end = (reading.held().0, reading.max_events);
        // 8. Wait for the memory to come back.
        self.recover(cg, high, self.at_end);
        Look::Ended(cause)
    }

    /// Waits for the memory to come back, or for others to charge on past `at` (the held memory
    /// and the hard limit's events it counts from): either lifts the gap.
    fn recover(&mut self, cg: &dyn Cgroup, high: u64, at: (u64, u64)) {
        let until = cg.now() + RECOVER;
        while cg.now() < until {
            cg.pause(RECOVER_PERIOD);
            if let Some(r) = self.reading(cg)
                && (r.held().0.saturating_add(margin(high)) < high || grows(&r, high, at))
            {
                self.judge.lift_gap();
                return;
            }
        }
    }

    fn reading(&mut self, cg: &dyn Cgroup) -> Option<MemoryLook> {
        let n = cg.read(File::Events, &mut self.text).ok()?;
        let events = self.text[..n].to_vec();
        let m = cg.read(File::Stat, &mut self.text).ok()?;
        MemoryLook::parse(&events, &self.text[..m]).ok()
    }

    fn limit(&mut self, cg: &dyn Cgroup, file: File) -> Option<u64> {
        let n = cg.read(file, &mut self.text).ok()?;
        parse_limit(&self.text[..n]).ok().flatten()
    }
}

/// Whether memory is still charged past `at`, the held memory and the hard limit's events of an
/// end: held memory grew by more than the margin, or the hard limit was met.
fn grows(reading: &MemoryLook, high: u64, at: (u64, u64)) -> bool {
    reading.held().0 > at.0.saturating_add(margin(high)) || reading.max_events > at.1
}

#[cfg(test)]
#[path = "watch.test.rs"]
mod tests;
