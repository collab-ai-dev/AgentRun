//! The keepers' judgment of backings: a memory keeper and a root keeper run every second, in
//! this order:
//!
//! 1. **The remote process is not serving** (down, hung, recovering, another major): nothing is
//!    judged; its guests are stalled, not lost.
//! 2. **A backing hangs while its process serves**: a device it reads through holds requests
//!    (the kernel's count of requests in flight) and its count of answered requests does not
//!    move for `remote_block.device.worker_stall_secs` under a root backing, or for the guest
//!    read deadline plus 30 s under a memory backing. Every VM that reads through the device is
//!    ended. When several devices hang at once, the keeper waits 60 s for a process restart
//!    first. A device whose count of requests in flight cannot be read is not judged that pass
//!    and keeps its clock.
//! 3. **A backing ended**, or a serving replacement did not reopen it: the VM is ended. So is it
//!    where the serving process lists a backing no longer that it listed before, in
//!    [`MISSING_PASSES`] passes in a row: nobody will give its guest its device again.
//!
//! The judgment is pure: what it reads is handed to it, so every rule is tested on every host.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use tokio::time::Instant;

use crate::backing::{BackingKey, BackingKind};

/// How much longer than the guest read deadline a memory backing may hold faults.
pub const MEMORY_HANG_GRACE: Duration = Duration::from_secs(30);

/// How long several devices that hang at once wait for a process restart.
pub const MANY_HANG_WAIT: Duration = Duration::from_secs(60);

/// The passes in a row in which a backing must be missing from the list. The list of one pass may
/// be read before an open ends that another record of the pass knows of already.
pub const MISSING_PASSES: u32 = 3;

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

/// A device a backing reads through: its ID and its disk's sequence number, which the kernel
/// gives no other disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceKey {
    pub id: u32,
    pub disk_sequence: u64,
}

/// One device as the pass sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeenDevice {
    pub device: DeviceKey,
    /// The kernel's count of requests in flight; none where it could not be read, which leaves
    /// the device unjudged this pass and its clock where it was.
    pub in_flight: Option<u64>,
    /// The requests the device answered, as its serving process counts them.
    pub answered: u64,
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
    /// The devices it reads through.
    pub devices: Vec<SeenDevice>,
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

/// The device a hung backing waits on, as the pass judged it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HungDevice {
    pub device: DeviceKey,
    pub in_flight: u64,
    /// Its count of answered requests, which has not moved since `unmoved` ago.
    pub answered: u64,
    pub unmoved: Duration,
}

/// A VM to end, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub reason: EndReason,
    /// The device it hangs on, where it hangs.
    pub device: Option<HungDevice>,
}

#[derive(Debug, Clone, Copy)]
struct Watch {
    answered: u64,
    in_flight: u64,
    since: Instant,
    hang_after: Duration,
}

/// A keeper's memory across passes: each device's last count of answered requests and since
/// when it held requests without moving, and since when several devices hang at once. A device
/// is watched once, however many backings read through it.
#[derive(Debug)]
pub struct Keeper {
    settings: KeeperSettings,
    process: Option<(i32, u64)>,
    watches: HashMap<DeviceKey, Watch>,
    /// Since when more than one device hangs under the serving process.
    many_since: Option<Instant>,
    /// The backings listed so far on which a run stands, each with the passes in a row in which the
    /// process `known_by` listed it no longer.
    known: HashMap<BackingKey, u32>,
    known_by: Option<(i32, u64)>,
}

impl Keeper {
    /// A keeper with nothing watched.
    pub fn new(settings: KeeperSettings) -> Self {
        Keeper {
            settings,
            process: None,
            watches: HashMap::new(),
            many_since: None,
            known: HashMap::new(),
            known_by: None,
        }
    }

    /// The backings that `process` does not know although a run stands on them (`stands`): each was
    /// listed before, and is missing from `listed` for [`MISSING_PASSES`] passes in a row. The
    /// caller observes them as not served.
    pub fn missing(
        &mut self,
        process: ProcessState,
        listed: &HashSet<BackingKey>,
        stands: impl Fn(&BackingKey) -> bool,
    ) -> Vec<BackingKey> {
        let ProcessState::Serving { pid, start_time } = process else {
            return Vec::new();
        };
        if self.known_by.replace((pid, start_time)) != Some((pid, start_time)) {
            self.known.values_mut().for_each(|missed| *missed = 0);
        }
        self.known
            .retain(|key, _| listed.contains(key) || stands(key));
        for (key, missed) in &mut self.known {
            *missed = if listed.contains(key) { 0 } else { *missed + 1 };
        }
        for key in listed {
            self.known.entry(key.clone()).or_default();
        }
        let missing = self.known.iter().filter(|(_, n)| **n >= MISSING_PASSES);
        missing.map(|(key, _)| key.clone()).collect()
    }

    fn hang_after(&self, kind: BackingKind) -> Duration {
        match kind {
            BackingKind::Rootfs => self.settings.worker_stall,
            BackingKind::Memory => self.settings.guest_read_deadline + MEMORY_HANG_GRACE,
        }
    }

    /// The longest a device has held requests without answering one, as of the last pass; zero
    /// where none holds any.
    pub fn oldest_unanswered(&self, now: Instant) -> Duration {
        let ages = self.watches.values();
        let age = |watch: &Watch| now.saturating_duration_since(watch.since);
        ages.map(age).max().unwrap_or_default()
    }

    /// One pass at `now`: the VMs to end and why. A device that holds requests and whose count
    /// does not move for its limit hangs, and with it every backing that reads through it. One
    /// that hangs alone is ended at once; when several do, the keeper waits
    /// [`MANY_HANG_WAIT`] for a process restart first.
    pub fn pass(
        &mut self,
        now: Instant,
        process: ProcessState,
        observed: &[Observed],
    ) -> Vec<(BackingKey, Verdict)> {
        let ProcessState::Serving { pid, start_time } = process else {
            self.watches.clear();
            self.many_since = None;
            return Vec::new();
        };
        if self.process != Some((pid, start_time)) {
            // Another process serves: every clock starts again under it.
            self.process = Some((pid, start_time));
            self.watches.clear();
            self.many_since = None;
        }
        let mut seen: HashSet<DeviceKey> = HashSet::new();
        let mut blind: HashSet<DeviceKey> = HashSet::new();
        for backing in observed.iter().filter(|b| !b.ended && b.served) {
            let hang_after = self.hang_after(backing.key.kind);
            for device in &backing.devices {
                if !seen.insert(device.device) {
                    continue;
                }
                let Some(in_flight) = device.in_flight else {
                    blind.insert(device.device);
                    continue;
                };
                if in_flight == 0 {
                    self.watches.remove(&device.device);
                    continue;
                }
                let watch = self.watches.entry(device.device).or_insert(Watch {
                    answered: device.answered,
                    in_flight,
                    since: now,
                    hang_after,
                });
                watch.in_flight = in_flight;
                watch.hang_after = watch.hang_after.min(hang_after);
                if watch.answered != device.answered {
                    watch.answered = device.answered;
                    watch.since = now;
                }
            }
        }
        self.watches.retain(|device, _| seen.contains(device));
        let hung: HashMap<DeviceKey, HungDevice> = self
            .watches
            .iter()
            .filter(|(device, _)| !blind.contains(device))
            .filter_map(|(device, watch)| {
                let unmoved = now.saturating_duration_since(watch.since);
                (unmoved >= watch.hang_after).then_some((
                    *device,
                    HungDevice {
                        device: *device,
                        in_flight: watch.in_flight,
                        answered: watch.answered,
                        unmoved,
                    },
                ))
            })
            .collect();
        let release = if hung.len() > 1 {
            let since = *self.many_since.get_or_insert(now);
            now.saturating_duration_since(since) >= MANY_HANG_WAIT
        } else {
            self.many_since = None;
            true
        };
        let mut verdicts = Vec::new();
        for backing in observed {
            let verdict = |reason, device| (backing.key.clone(), Verdict { reason, device });
            if backing.ended {
                verdicts.push(verdict(EndReason::Ended, None));
            } else if !backing.served {
                verdicts.push(verdict(EndReason::NotReopened, None));
            } else if release {
                let mut hangs = backing.devices.iter();
                if let Some(device) = hangs.find_map(|device| hung.get(&device.device)) {
                    verdicts.push(verdict(EndReason::Hung, Some(*device)));
                }
            }
        }
        verdicts
    }
}

#[cfg(test)]
#[path = "keeper.test.rs"]
mod tests;
