//! The watchdog's check: a tenant thread whose progress word has not moved for the bound (and
//! that is neither in its application nor waiting), a control request served for longer than the
//! bound, and an asynchronous dispatch round open for the bound are stuck. Each stop is logged
//! once and counted; every check lists every stuck item.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use agentrun_sentry_control::{HealthItem, HealthReport, ThreadInfo};
use parking_lot::Mutex;

use crate::control::Serving;

/// The bound a sentry with no `--watchdog` holds.
pub const DEFAULT_BOUND: Duration = Duration::from_secs(180);
/// How long a check waits for the thread table, and its retry.
pub const TABLE_WAIT: Duration = Duration::from_secs(1);
pub const TABLE_RETRY: Duration = Duration::from_millis(5);
/// The watchdog thread's stack.
pub const STACK: usize = 128 * 1024;

/// One tenant thread as a check sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadLook {
    pub info: ThreadInfo,
    /// The progress word: its sequence and the "in application" bit.
    pub progress: u64,
    /// The call's first three arguments from the thread's page, where it reads.
    pub args: Option<[u64; 3]>,
}

/// What one check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub table_busy: bool,
    /// Stuck threads with how long.
    pub threads: Vec<(ThreadLook, Duration)>,
    pub requests: Vec<(Serving, Duration)>,
    pub async_stuck: Option<Duration>,
    /// The stops this check logs for the first time.
    pub new_threads: Vec<usize>,
    pub new_requests: Vec<usize>,
    pub new_async: bool,
}

impl Findings {
    /// Whether the check found anything (a held table among them).
    pub fn any(&self) -> bool {
        self.table_busy
            || !self.threads.is_empty()
            || !self.requests.is_empty()
            || self.async_stuck.is_some()
    }

    /// Stops logged for the first time: the count `stuck_found_total` adds.
    pub fn new_count(&self) -> usize {
        self.new_threads.len() + self.new_requests.len() + usize::from(self.new_async)
    }

    /// The `Health` reply.
    pub fn report(&self, bound: Duration) -> HealthReport {
        let mut items: Vec<HealthItem> = self
            .threads
            .iter()
            .map(|(t, d)| HealthItem {
                thread: Some(t.info.clone()),
                request: String::new(),
                stuck_ms: d.as_millis() as u64,
            })
            .collect();
        items.extend(self.requests.iter().map(|(r, d)| HealthItem {
            thread: None,
            request: r.kind.to_owned(),
            stuck_ms: d.as_millis() as u64,
        }));
        HealthReport {
            bound_ms: bound.as_millis() as u64,
            table_busy: self.table_busy,
            async_stuck_ms: self.async_stuck.map_or(0, |d| d.as_millis() as u64),
            items,
        }
    }
}

#[derive(Debug, Default)]
struct State {
    /// By thread ID: the word last seen, since when, whether its stop was logged.
    threads: HashMap<i32, (u64, Instant, bool)>,
    /// Requests whose stop was logged, by (kind, ID).
    requests: Vec<(&'static str, u32)>,
    /// The round counter last seen, since when, whether its stop was logged.
    round: Option<(u64, Instant, bool)>,
}

/// The check's state, held whether or not the watchdog thread exists.
#[derive(Debug)]
pub struct Watchdog {
    bound: Duration,
    state: Mutex<State>,
}

impl Watchdog {
    pub fn new(bound: Duration) -> Watchdog {
        Watchdog {
            bound,
            state: Mutex::new(State::default()),
        }
    }

    pub fn bound(&self) -> Duration {
        self.bound
    }

    /// One check at `now`: `threads` is `None` when the table stayed held; `round` is the
    /// asynchronous dispatch's counter (odd during a round).
    pub fn check(
        &self,
        threads: Option<&[ThreadLook]>,
        requests: &[Serving],
        round: u64,
        now: Instant,
    ) -> Findings {
        let mut s = self.state.lock();
        let mut f = Findings::default();
        match threads {
            None => f.table_busy = true,
            Some(list) => {
                let mut seen = HashMap::with_capacity(list.len());
                for t in list {
                    let tid = t.info.tid;
                    if t.info.in_application || t.info.waiting {
                        continue;
                    }
                    let (word, since, logged) = match s.threads.get(&tid) {
                        Some(&(w, since, logged)) if w == t.progress => (w, since, logged),
                        _ => (t.progress, now, false),
                    };
                    let mut logged = logged;
                    let stuck = now.saturating_duration_since(since);
                    if stuck >= self.bound {
                        if !logged {
                            f.new_threads.push(f.threads.len());
                            logged = true;
                        }
                        f.threads.push((t.clone(), stuck));
                    }
                    seen.insert(tid, (word, since, logged));
                }
                s.threads = seen;
            }
        }
        let mut still = Vec::new();
        for r in requests {
            if r.age >= self.bound {
                let key = (r.kind, r.id);
                if !s.requests.contains(&key) {
                    f.new_requests.push(f.requests.len());
                }
                still.push(key);
                f.requests.push((r.clone(), r.age));
            }
        }
        s.requests = still;
        if round % 2 == 1 {
            let (since, logged) = match s.round {
                Some((r, since, logged)) if r == round => (since, logged),
                _ => (now, false),
            };
            let stuck = now.saturating_duration_since(since);
            let mut logged = logged;
            if stuck >= self.bound {
                f.async_stuck = Some(stuck);
                if !logged {
                    f.new_async = true;
                    logged = true;
                }
            }
            s.round = Some((round, since, logged));
        } else {
            s.round = None;
        }
        f
    }
}

/// The `args` field of a `thread stuck` record: each `0x` and lower-case hexadecimal, joined by
/// `,` with no space; empty where the page does not read.
pub fn args_text(args: Option<[u64; 3]>) -> String {
    args.map_or_else(String::new, |a| {
        a.iter()
            .map(|v| format!("{v:#x}"))
            .collect::<Vec<_>>()
            .join(",")
    })
}

#[cfg(test)]
#[path = "watchdog.test.rs"]
mod tests;
