//! The keepers' judgment of backings: a memory keeper and a root keeper run every second, in
//! this order:
//!
//! 1. **The remote process is not serving** (down, hung, recovering, another major): nothing is
//!    judged; its guests are stalled, not lost.
//! 2. **A backing hangs while its process serves**: a root backing that holds requests and
//!    answers none for `remote_block.device.worker_stall_secs`, or a memory backing that holds
//!    faults past the guest read deadline plus 30 s. The VM is ended. When several root backings
//!    hang at once, the keeper waits 60 s for a process restart first. The kernel's count of
//!    requests or faults in flight is read first, and the liveness record only when that count
//!    is above zero.
//! 3. **A backing ended**, or a serving replacement did not reopen it: the VM is ended.
//!
//! The judgment is pure: what it reads is handed to it, so every rule is tested on every host.

use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::backing::{BackingKey, BackingKind};

/// How much longer than the guest read deadline a memory backing may hold faults.
pub const MEMORY_HANG_GRACE: Duration = Duration::from_secs(30);

/// How long several root backings that hang at once wait for a process restart.
pub const MANY_HANG_WAIT: Duration = Duration::from_secs(60);

/// What a keeper is configured with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeeperSettings {
    /// `remote_block.device.worker_stall_secs`.
    pub worker_stall: Duration,
    /// `remote_read.guest_read_deadline_secs`.
    pub guest_read_deadline: Duration,
}

impl Default for KeeperSettings {
    fn default() -> Self {
        KeeperSettings {
            worker_stall: Duration::from_secs(120),
            guest_read_deadline: Duration::from_secs(30),
        }
    }
}

/// The remote process as the pass sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessState {
    /// Down, hung, recovering, or of another major.
    NotServing,
    /// Serving, as process `pid` started at `start_time`.
    Serving { pid: i32, start_time: u64 },
}

/// One backing an execution of the node holds, as the pass sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub key: BackingKey,
    /// Whether its records say it ended.
    pub ended: bool,
    /// Whether the serving process reopened it (or opened it): false once a replacement serves
    /// without it.
    pub served: bool,
    /// The kernel's count of requests or faults in flight.
    pub in_flight: u64,
}

/// Why a keeper ends a VM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// The backing holds its guest's reads and answers none.
    Hung,
    /// The backing ended.
    Ended,
    /// A serving replacement did not reopen the backing.
    NotReopened,
}

#[derive(Debug, Clone, Copy)]
struct Watch {
    progress: u64,
    since: Instant,
    hung_since: Option<Instant>,
}

/// A keeper's memory across passes: each backing's last liveness count and since when it held
/// requests without moving.
#[derive(Debug)]
pub struct Keeper {
    settings: KeeperSettings,
    process: Option<(i32, u64)>,
    watches: HashMap<BackingKey, Watch>,
}

impl Keeper {
    /// A keeper with nothing watched.
    pub fn new(settings: KeeperSettings) -> Self {
        Keeper {
            settings,
            process: None,
            watches: HashMap::new(),
        }
    }

    fn hang_after(&self, kind: BackingKind) -> Duration {
        match kind {
            BackingKind::Rootfs => self.settings.worker_stall,
            BackingKind::Memory => self.settings.guest_read_deadline + MEMORY_HANG_GRACE,
        }
    }

    /// One pass at `now`: the VMs to end and why. `progress` reads a backing's liveness count,
    /// and is asked only of a backing that holds requests.
    pub fn pass(
        &mut self,
        now: Instant,
        process: ProcessState,
        observed: &[Observed],
        mut progress: impl FnMut(&BackingKey) -> Option<u64>,
    ) -> Vec<(BackingKey, EndReason)> {
        let ProcessState::Serving { pid, start_time } = process else {
            self.watches.clear();
            return Vec::new();
        };
        if self.process != Some((pid, start_time)) {
            // Another process serves: every clock starts again under it.
            self.process = Some((pid, start_time));
            self.watches.clear();
        }
        let mut verdicts = Vec::new();
        let mut hanging: Vec<(BackingKey, Instant)> = Vec::new();
        let mut keep = std::collections::HashSet::new();
        for backing in observed {
            if backing.ended {
                verdicts.push((backing.key.clone(), EndReason::Ended));
                continue;
            }
            if !backing.served {
                verdicts.push((backing.key.clone(), EndReason::NotReopened));
                continue;
            }
            keep.insert(backing.key.clone());
            if backing.in_flight == 0 {
                self.watches.remove(&backing.key);
                continue;
            }
            let count = progress(&backing.key).unwrap_or(0);
            let hang_after = self.hang_after(backing.key.kind);
            let watch = self.watches.entry(backing.key.clone()).or_insert(Watch {
                progress: count,
                since: now,
                hung_since: None,
            });
            if watch.progress != count {
                *watch = Watch {
                    progress: count,
                    since: now,
                    hung_since: None,
                };
                continue;
            }
            if now.saturating_duration_since(watch.since) < hang_after {
                continue;
            }
            let hung_since = *watch.hung_since.get_or_insert(now);
            match backing.key.kind {
                BackingKind::Memory => verdicts.push((backing.key.clone(), EndReason::Hung)),
                BackingKind::Rootfs => hanging.push((backing.key.clone(), hung_since)),
            }
        }
        self.watches.retain(|key, _| keep.contains(key));
        let many = hanging.len() > 1;
        for (key, hung_since) in hanging {
            if !many || now.saturating_duration_since(hung_since) >= MANY_HANG_WAIT {
                verdicts.push((key, EndReason::Hung));
            }
        }
        verdicts
    }
}

#[cfg(test)]
#[path = "keeper.test.rs"]
mod tests;
