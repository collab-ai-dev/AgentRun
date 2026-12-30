//! The maintenance ledger: the bytes the node's maintenance jobs (the decode of a flat memory
//! image, the compaction of a disk chain, the export of a root-disk checkpoint) hold on each
//! filesystem, and the room they are admitted by. They are work the node chose, never work a
//! guest's read waits on, so they take this ledger and never a foreground permit.
//!
//! A job reserves three kinds of bytes, released at different times: its **staging** (its own,
//! given back by [`Charge::staged`] or when the job ends), its **output** (held until the
//! replacement is installed: the charge's drop) and its **input pins** (immutable objects, each
//! counted once at its size however many jobs pin it, released by the last holder). No count of
//! jobs bounds admission: the workers that start jobs bound how many run.
//!
//! Room is read per job from the filesystem of the job's directory, never from a constant: the
//! ceiling is the filesystem's size times `capacity.disk.evict_above`, and a job fits where the
//! used bytes plus `held` stay under it and the available bytes cover `held`, `held` being what
//! every running job on that filesystem holds, counted whole since it may not be written yet,
//! plus the job's new bytes. A filesystem that cannot be measured admits every job.
//!
//! A **foreground** job waits for room until its deadline, and while one waits no background job
//! is admitted, so the room a running job gives back goes to it; with no job running it is
//! answered at once, since nothing could give room back. A **background** job is admitted only
//! where there is room now and no foreground job waits; otherwise it is refused and its owner
//! tries again.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};

use crate::flat::{DiskMeter, DiskReading, DiskWatermarks};
use crate::metrics::METRICS;

const PPM: u128 = 1_000_000;

/// What a job asks the ledger to hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Need {
    /// The bytes it writes and removes before it ends.
    pub staging: u64,
    /// The bytes it leaves behind: held until the replacement is installed.
    pub output: u64,
    /// The immutable objects it reads, by name, each with its size.
    pub pins: Vec<(String, u64)>,
}

/// Why the ledger did not admit a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The filesystem has no room for the job: now (a background job), or by its deadline (a
    /// foreground one).
    Room,
    /// A foreground job waits for room: no background job is admitted meanwhile.
    ForegroundWaits,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refused::Room => "the maintenance ledger has no room for the job",
            Refused::ForegroundWaits => "a foreground job waits for the maintenance ledger",
        })
    }
}

#[derive(Debug)]
struct Pin {
    device: u64,
    size: u64,
    holders: usize,
}

#[derive(Debug, Default)]
struct State {
    /// The staging and output bytes running jobs hold, by filesystem.
    held: AHashMap<u64, u64>,
    /// The pinned objects, by name.
    pins: AHashMap<String, Pin>,
    running: usize,
    waiting: usize,
}

impl State {
    /// What the running jobs hold on `device`.
    fn held_on(&self, device: u64) -> u64 {
        let pinned = self
            .pins
            .values()
            .filter(|pin| pin.device == device)
            .fold(0u64, |sum, pin| sum.saturating_add(pin.size));
        self.held
            .get(&device)
            .copied()
            .unwrap_or(0)
            .saturating_add(pinned)
    }

    /// The bytes `need` adds to what is held: its staging and output, and each pin no running
    /// job holds yet.
    fn new_bytes(&self, need: &Need) -> u64 {
        let mut seen: AHashSet<&str> = AHashSet::new();
        let pinned = need
            .pins
            .iter()
            .filter(|(name, _)| !self.pins.contains_key(name) && seen.insert(name.as_str()))
            .fold(0u64, |sum, (_, size)| sum.saturating_add(*size));
        need.staging
            .saturating_add(need.output)
            .saturating_add(pinned)
    }

    fn take(&mut self, device: u64, need: &Need) -> Taken {
        let bytes = need.staging.saturating_add(need.output);
        let held = self.held.entry(device).or_insert(0);
        *held = held.saturating_add(bytes);
        let mut pins = Vec::with_capacity(need.pins.len());
        for (name, size) in &need.pins {
            if pins.contains(name) {
                continue;
            }
            self.pins
                .entry(name.clone())
                .or_insert(Pin {
                    device,
                    size: *size,
                    holders: 0,
                })
                .holders += 1;
            pins.push(name.clone());
        }
        self.running += 1;
        Taken {
            device,
            staging: need.staging,
            output: need.output,
            pins,
        }
    }

    fn give_back(&mut self, device: u64, bytes: u64) {
        if let Some(held) = self.held.get_mut(&device) {
            *held = held.saturating_sub(bytes);
            if *held == 0 {
                self.held.remove(&device);
            }
        }
    }
}

#[derive(Debug)]
struct Taken {
    device: u64,
    staging: u64,
    output: u64,
    pins: Vec<String>,
}

/// The bytes of a running job: given back when it drops.
#[derive(Debug)]
pub struct Charge<'a> {
    ledger: &'a MaintenanceLedger,
    taken: Taken,
}

impl Charge<'_> {
    /// The job's staging is gone: its bytes go back to the ledger.
    pub fn staged(&mut self) {
        let staging = std::mem::take(&mut self.taken.staging);
        if staging == 0 {
            return;
        }
        self.ledger
            .state
            .lock()
            .give_back(self.taken.device, staging);
        self.ledger.released.notify_all();
    }
}

impl Drop for Charge<'_> {
    fn drop(&mut self) {
        {
            let mut state = self.ledger.state.lock();
            let bytes = self.taken.staging.saturating_add(self.taken.output);
            state.give_back(self.taken.device, bytes);
            for name in &self.taken.pins {
                if let Some(pin) = state.pins.get_mut(name) {
                    pin.holders = pin.holders.saturating_sub(1);
                    if pin.holders == 0 {
                        state.pins.remove(name);
                    }
                }
            }
            state.running = state.running.saturating_sub(1);
        }
        self.ledger.released.notify_all();
    }
}

/// The node's maintenance ledger.
pub struct MaintenanceLedger {
    meter: Arc<dyn DiskMeter>,
    marks: DiskWatermarks,
    state: Mutex<State>,
    released: Condvar,
}

impl std::fmt::Debug for MaintenanceLedger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MaintenanceLedger")
            .field("marks", &self.marks)
            .field("state", &*self.state.lock())
            .finish_non_exhaustive()
    }
}

impl MaintenanceLedger {
    /// A ledger that reads each job's room with `meter` against `marks`.
    pub fn new(meter: Arc<dyn DiskMeter>, marks: DiskWatermarks) -> Self {
        MaintenanceLedger {
            meter,
            marks,
            state: Mutex::new(State::default()),
            released: Condvar::new(),
        }
    }

    /// Admits a background job writing under `dir` where its filesystem has room now and no
    /// foreground job waits.
    pub fn background(&self, dir: &Path, need: &Need) -> Result<Charge<'_>, Refused> {
        let device = device_of(dir);
        let reading = self.meter.measure(dir);
        let mut state = self.state.lock();
        let answer = if state.waiting > 0 {
            Err(Refused::ForegroundWaits)
        } else if fits(
            reading,
            state.held_on(device).saturating_add(state.new_bytes(need)),
            self.marks,
        ) {
            Ok(Charge {
                ledger: self,
                taken: state.take(device, need),
            })
        } else {
            Err(Refused::Room)
        };
        if answer.is_err() {
            METRICS.maintenance_ledger_refused_total.inc();
        }
        answer
    }

    /// Admits a job writing under `dir` that gives back more than it takes, where its filesystem
    /// can hold it at all: above the level that other work stops at it is the one that helps, and
    /// a foreground job that waits for room waits for it too.
    pub fn relieving(&self, dir: &Path, need: &Need) -> Result<Charge<'_>, Refused> {
        let device = device_of(dir);
        let reading = self.meter.measure(dir);
        let mut state = self.state.lock();
        let held = state.held_on(device).saturating_add(state.new_bytes(need));
        if reading.is_none_or(|reading| reading.available >= held) {
            Ok(Charge {
                ledger: self,
                taken: state.take(device, need),
            })
        } else {
            METRICS.maintenance_ledger_refused_total.inc();
            Err(Refused::Room)
        }
    }

    /// Admits a foreground job writing under `dir`, waiting for room until `deadline`; with no
    /// job running, it is answered at once.
    pub fn foreground(
        &self,
        dir: &Path,
        need: &Need,
        deadline: Instant,
    ) -> Result<Charge<'_>, Refused> {
        let device = device_of(dir);
        let mut state = self.state.lock();
        state.waiting += 1;
        let answer = loop {
            let reading = self.meter.measure(dir);
            if fits(
                reading,
                state.held_on(device).saturating_add(state.new_bytes(need)),
                self.marks,
            ) {
                break Ok(state.take(device, need));
            }
            if state.running == 0 || self.released.wait_until(&mut state, deadline).timed_out() {
                let reading = self.meter.measure(dir);
                if fits(
                    reading,
                    state.held_on(device).saturating_add(state.new_bytes(need)),
                    self.marks,
                ) {
                    break Ok(state.take(device, need));
                }
                break Err(Refused::Room);
            }
        };
        state.waiting -= 1;
        drop(state);
        match answer {
            Ok(taken) => Ok(Charge {
                ledger: self,
                taken,
            }),
            Err(refused) => {
                METRICS.maintenance_ledger_refused_total.inc();
                // A background job refused while this one waited may try again.
                self.released.notify_all();
                Err(refused)
            }
        }
    }

    /// Whether a running job pins the object `name`.
    pub fn pinned(&self, name: &str) -> bool {
        self.state.lock().pins.contains_key(name)
    }

    /// Whether no job holds anything: the reclamation of objects runs only then.
    pub fn idle(&self) -> bool {
        self.state.lock().running == 0
    }

    /// What the running jobs hold on the filesystem of `dir`.
    #[cfg(test)]
    pub fn held(&self, dir: &Path) -> u64 {
        self.state.lock().held_on(device_of(dir))
    }
}

/// Whether `held` bytes fit the filesystem `reading` measured: the used bytes plus them stay
/// under `evict_above`, and the available bytes cover them. A filesystem not measured admits
/// them.
pub(crate) fn fits(reading: Option<DiskReading>, held: u64, marks: DiskWatermarks) -> bool {
    let Some(reading) = reading else {
        return true;
    };
    let ceiling = u128::from(reading.size) * u128::from(marks.evict_above_ppm) / PPM;
    u128::from(reading.used()) + u128::from(held) <= ceiling && reading.available >= held
}

/// The filesystem that holds `dir`, or would: its nearest ancestor that exists.
fn device_of(dir: &Path) -> u64 {
    dir.ancestors()
        .find_map(|dir| fs::metadata(dir).ok())
        .map_or(0, |meta| meta.dev())
}

#[cfg(test)]
#[path = "ledger.test.rs"]
mod tests;
