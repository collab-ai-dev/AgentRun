//! How many builds of a pool run at once, and when none begins: one beside starts, half as many
//! after a slow one, and none for as long as a slow one was late. A build that fails holds the
//! next back, longer with each failure in a row.

use std::time::{Duration, Instant};

/// How soon a worker that was refused a build looks again.
pub const BUILD_RECHECK: Duration = Duration::from_millis(20);

/// No build under this is slow.
pub const SLOW_BUILD: Duration = Duration::from_millis(20);

/// A build is slow only above this many times the fast one.
pub const SLOW_FACTOR: u32 = 4;

/// The builds that run beside a start.
pub const BUILDS_BESIDE_A_START: usize = 1;

/// The fast build follows slower ones by this part of the difference.
const FAST_DRIFT: u32 = 64;

/// The first wait after a build that failed; each further failure in a row doubles it.
pub const FIRST_BACKOFF: Duration = Duration::from_millis(100);

/// The longest wait after a build that failed.
pub const LAST_BACKOFF: Duration = Duration::from_secs(5);

/// How often failures that go on are told.
pub const FAILURES_TOLD: Duration = Duration::from_secs(60);

/// A build under way: whoever runs it reports its end under this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BuildTicket(u64);

#[derive(Clone, Copy, Debug)]
struct Running {
    ticket: BuildTicket,
    /// The most builds that ran at once while this one did, itself among them.
    beside: usize,
}

/// The pace of one pool's builds. Whether to build and the count of those that run change in one
/// step, under the pool's lock: workers that wake together never each see the place free.
#[derive(Debug)]
pub struct Pace {
    running: Vec<Running>,
    next: u64,
    /// The builds that may run at once: one more than have proved fast side by side, so no
    /// setting is needed.
    allowed: usize,
    fast: Option<Duration>,
    resume_at: Option<Instant>,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            running: Vec::new(),
            next: 0,
            allowed: usize::MAX,
            fast: None,
            resume_at: None,
        }
    }
}

impl Pace {
    /// The builds that run.
    pub fn running(&self) -> usize {
        self.running.len()
    }

    /// The builds that may run at once, where no start does.
    pub fn allowed(&self) -> usize {
        self.allowed
    }

    /// How long no build begins; none where one may now. `beside_starts` keeps them to
    /// [`BUILDS_BESIDE_A_START`].
    pub fn wait(&self, now: Instant, beside_starts: bool) -> Option<Duration> {
        if let Some(at) = self.resume_at.filter(|at| *at > now) {
            return Some(at - now);
        }
        let most = if beside_starts {
            self.allowed.min(BUILDS_BESIDE_A_START)
        } else {
            self.allowed
        };
        (self.running.len() >= most).then_some(BUILD_RECHECK)
    }

    /// A build begins, where [`Pace::wait`] answered none.
    pub fn begin(&mut self) -> BuildTicket {
        let ticket = BuildTicket(self.next);
        self.next += 1;
        self.running.push(Running { ticket, beside: 0 });
        let running = self.running.len();
        for build in &mut self.running {
            build.beside = build.beside.max(running);
        }
        ticket
    }

    /// A build ended with nothing to learn from its time: it failed, or never ran.
    pub fn end(&mut self, ticket: BuildTicket) {
        self.take(ticket);
    }

    /// A build ended after `took`. One above [`SLOW_BUILD`] and [`SLOW_FACTOR`] times the fast one
    /// halves the builds that ran beside it and holds the next back for as long as it was late;
    /// any other lets one more run than ran beside it.
    pub fn built(&mut self, ticket: BuildTicket, took: Duration, now: Instant) {
        let Some(beside) = self.take(ticket) else {
            return;
        };
        let took = took.max(Duration::from_micros(1));
        let fast = match self.fast {
            Some(fast) if took >= fast => fast + (took - fast) / FAST_DRIFT,
            _ => took,
        };
        self.fast = Some(fast);
        if took > SLOW_BUILD && took > fast * SLOW_FACTOR {
            self.allowed = self.allowed.min((beside / 2).max(1));
            let until = now + (took - fast);
            self.resume_at = Some(self.resume_at.map_or(until, |at| at.max(until)));
        } else {
            self.allowed = self.allowed.min(beside).saturating_add(1);
        }
    }

    fn take(&mut self, ticket: BuildTicket) -> Option<usize> {
        let at = self
            .running
            .iter()
            .position(|build| build.ticket == ticket)?;
        Some(self.running.swap_remove(at).beside)
    }
}

/// What a failure asks to be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    /// The failures in a row.
    pub failures: u64,
    /// Since the first of them.
    pub since: Duration,
}

/// The wait of a pool after builds that failed: one for all its workers.
#[derive(Debug, Default)]
pub struct Backoff {
    failures: u64,
    first: Option<Instant>,
    told: Option<Instant>,
    until: Option<Instant>,
}

impl Backoff {
    /// How long no build begins; none where one may now.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        self.until.filter(|at| *at > now).map(|at| at - now)
    }

    /// A build failed: the next waits [`FIRST_BACKOFF`], doubled with each failure in a row up to
    /// [`LAST_BACKOFF`]. Answers what to tell, of the first failure and then once in
    /// [`FAILURES_TOLD`].
    pub fn failed(&mut self, now: Instant) -> Option<Told> {
        let doublings = u32::try_from(self.failures).unwrap_or(u32::MAX).min(16);
        self.failures += 1;
        self.until = Some(now + (FIRST_BACKOFF * (1 << doublings)).min(LAST_BACKOFF));
        let first = *self.first.get_or_insert(now);
        let due = self
            .told
            .is_none_or(|at| now.saturating_duration_since(at) >= FAILURES_TOLD);
        due.then(|| {
            self.told = Some(now);
            Told {
                failures: self.failures,
                since: now.saturating_duration_since(first),
            }
        })
    }

    /// A build made what it was to make: answers the failures it ends, where there were any.
    pub fn succeeded(&mut self, now: Instant) -> Option<Told> {
        let first = self.first?;
        let ended = Told {
            failures: self.failures,
            since: now.saturating_duration_since(first),
        };
        *self = Backoff::default();
        Some(ended)
    }
}

#[cfg(test)]
#[path = "pace.test.rs"]
mod tests;
