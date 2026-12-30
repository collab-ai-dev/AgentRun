//! The stores whose versions wait for the origin, which of them has the next turn, and the turns
//! that run.
//!
//! Four turns run at once, one for a store at a time. A free place goes to the tenant with the
//! fewest turns that run, and of its stores to the one that is due the longest: a tenant with
//! many disks keeps another one waiting for one turn at the most, and has all four places while
//! nobody else waits. What a store knows of its uploads between two turns is kept here.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{DiskVersionId, SandboxId, TenantId};
use agentrun_publication::Stop;
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

use super::turn::{SendRefused, UploadState, VersionOrigin};

/// How many turns run at once: the threads that a node uploads with.
pub const LANES: usize = 4;

/// The longest that a thread sleeps: a store whose event was lost is looked at by then.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

/// No store waits longer than this between two turns. A due time further ahead was set by a
/// clock that has gone back since.
const LONGEST_WAIT_MS: u64 = 300_000;

/// One turn while it runs: what a delete and the end of the process stop it by.
#[derive(Debug, Default)]
struct Running {
    stop: Stop,
    version: Mutex<Option<DiskVersionId>>,
    /// The object that is being sent.
    sending: Mutex<Option<String>>,
}

impl Running {
    /// Asks the turn to stop. The send that runs is given up too: it would hold the turn for as
    /// long as the origin takes.
    fn stop(&self, origin: &dyn VersionOrigin) {
        self.stop.stop();
        let sending = self.sending.lock().clone();
        if let Some(key) = sending {
            origin.let_go(&[key]);
        }
    }
}

#[derive(Debug)]
enum Place {
    /// The store waits for its turn, and this is what it knows.
    Waits(Box<UploadState>),
    /// Its turn runs.
    Runs(Arc<Running>),
}

#[derive(Debug)]
struct Store {
    due_ms: u64,
    /// An event came while the turn ran.
    again: bool,
    place: Place,
}

#[derive(Debug, Default)]
struct State {
    open: bool,
    stores: AHashMap<SandboxId, Store>,
}

impl State {
    /// The turns that run, by tenant.
    fn running(&self) -> AHashMap<TenantId, usize> {
        let mut running = AHashMap::new();
        for (sandbox, store) in &self.stores {
            if matches!(store.place, Place::Runs(_)) {
                *running.entry(sandbox.tenant()).or_default() += 1;
            }
        }
        running
    }

    /// The due store whose turn is next.
    fn next(&self, now_ms: u64) -> Option<SandboxId> {
        let running = self.running();
        let of = |sandbox: &SandboxId| running.get(&sandbox.tenant()).copied().unwrap_or(0);
        self.stores
            .iter()
            .filter(|(_, store)| matches!(store.place, Place::Waits(_)))
            .filter(|(_, store)| store.is_due(now_ms))
            .min_by_key(|(sandbox, store)| (of(sandbox), store.due_ms, **sandbox))
            .map(|(sandbox, _)| *sandbox)
    }

    /// How long no store is due.
    fn sleep(&self, now_ms: u64) -> Duration {
        self.stores
            .values()
            .filter(|store| matches!(store.place, Place::Waits(_)))
            .map(|store| Duration::from_millis(store.due_ms.saturating_sub(now_ms)))
            .min()
            .unwrap_or(LONGEST_SLEEP)
            .min(LONGEST_SLEEP)
    }
}

impl Store {
    fn is_due(&self, now_ms: u64) -> bool {
        self.due_ms <= now_ms || self.due_ms > now_ms.saturating_add(LONGEST_WAIT_MS)
    }
}

/// The stores that wait for the origin.
#[derive(Debug, Default)]
pub struct Lanes {
    state: Mutex<State>,
    woken: Condvar,
}

/// A turn that a thread has taken.
#[derive(Debug)]
pub struct Work {
    /// The sandbox of the store.
    pub sandbox: SandboxId,
    /// What the store knows of its uploads.
    pub state: Box<UploadState>,
    running: Arc<Running>,
}

impl Work {
    /// The stop of the turn.
    pub fn stop(&self) -> Stop {
        self.running.stop.clone()
    }

    /// Notes the version that has the turn: a delete of it stops the turn from now on.
    pub fn began(&self) -> impl Fn(DiskVersionId) + Sync + use<> {
        let running = Arc::clone(&self.running);
        move |version| *running.version.lock() = Some(version)
    }

    /// `origin` as the turn sends by it: what stops the turn ends the send too.
    pub fn origin<'a>(&self, origin: &'a dyn VersionOrigin) -> impl VersionOrigin + use<'a> {
        Sending {
            origin,
            running: Arc::clone(&self.running),
        }
    }
}

struct Sending<'a> {
    origin: &'a dyn VersionOrigin,
    running: Arc<Running>,
}

impl VersionOrigin for Sending<'_> {
    fn send(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        digest: &str,
        bound: Duration,
    ) -> Result<(), SendRefused> {
        *self.running.sending.lock() = Some(key.to_owned());
        // Asked after the key is there: a stop either finds the key or is seen here.
        let sent = if self.running.stop.is_stopped() {
            Err(SendRefused {
                operator: false,
                reason: "the upload was stopped".to_owned(),
            })
        } else {
            self.origin.send(key, path, size, digest, bound)
        };
        *self.running.sending.lock() = None;
        sent
    }

    fn let_go(&self, keys: &[String]) {
        self.origin.let_go(keys);
    }
}

impl Lanes {
    /// Lets turns begin. Without it nothing is taken: a node that has no origin has no threads.
    pub fn open(&self) {
        self.state.lock().open = true;
    }

    /// Ends the waits of the threads and stops every turn that runs.
    pub fn close(&self, origin: &dyn VersionOrigin) {
        let running: Vec<Arc<Running>> = {
            let mut state = self.state.lock();
            state.open = false;
            state
                .stores
                .values()
                .filter_map(|store| match &store.place {
                    Place::Runs(running) => Some(Arc::clone(running)),
                    Place::Waits(_) => None,
                })
                .collect()
        };
        self.woken.notify_all();
        for turn in running {
            turn.stop(origin);
        }
    }

    /// An event of the store of `sandbox`: a version of it waits, or waits no more. It moves no
    /// wait that a failure set.
    pub fn push(&self, sandbox: SandboxId, now_ms: u64) {
        let mut state = self.state.lock();
        let store = state.stores.entry(sandbox).or_insert_with(|| Store {
            due_ms: now_ms,
            again: false,
            place: Place::Waits(Box::default()),
        });
        match &store.place {
            Place::Waits(known) => store.due_ms = store.due_ms.min(known.wake_at(now_ms)),
            Place::Runs(_) => store.again = true,
        }
        drop(state);
        self.woken.notify_one();
    }

    /// The next turn, once one is due. `None` when the lanes are closed.
    pub fn next(&self, now_ms: impl Fn() -> u64) -> Option<Work> {
        let mut state = self.state.lock();
        loop {
            if !state.open {
                return None;
            }
            let now = now_ms();
            if let Some(work) = take(&mut state, now) {
                return Some(work);
            }
            let sleep = state.sleep(now);
            self.woken.wait_for(&mut state, sleep);
        }
    }

    /// The turn that is due now, without a wait.
    #[cfg(test)]
    pub(crate) fn next_due(&self, now_ms: u64) -> Option<Work> {
        take(&mut self.state.lock(), now_ms)
    }

    /// The turn of `work` is over; the store has its next one at `next_ms`, or none where no
    /// version of it waits.
    pub fn done(&self, work: Work, next_ms: Option<u64>, now_ms: u64) {
        let mut state = self.state.lock();
        let Some(store) = state.stores.get_mut(&work.sandbox) else {
            return;
        };
        let again = std::mem::take(&mut store.again).then(|| work.state.wake_at(now_ms));
        match next_ms.into_iter().chain(again).min() {
            Some(due_ms) => {
                store.due_ms = due_ms;
                store.place = Place::Waits(work.state);
            }
            None => {
                state.stores.remove(&work.sandbox);
            }
        }
        drop(state);
        self.woken.notify_one();
    }

    /// `version` waits no more: the turn that it has is stopped.
    pub fn stop_version(&self, version: DiskVersionId, origin: &dyn VersionOrigin) {
        let running = {
            let state = self.state.lock();
            match state.stores.get(&version.sandbox()).map(|s| &s.place) {
                Some(Place::Runs(running)) => Some(Arc::clone(running)),
                _ => None,
            }
        };
        if let Some(turn) = running.filter(|turn| *turn.version.lock() == Some(version)) {
            turn.stop(origin);
        }
    }

    /// The sandboxes whose stores wait or have their turn.
    pub fn sandboxes(&self) -> Vec<SandboxId> {
        self.state.lock().stores.keys().copied().collect()
    }
}

fn take(state: &mut State, now_ms: u64) -> Option<Work> {
    let sandbox = state.next(now_ms)?;
    let store = state.stores.get_mut(&sandbox)?;
    let running = Arc::new(Running::default());
    let before = std::mem::replace(&mut store.place, Place::Runs(Arc::clone(&running)));
    let Place::Waits(known) = before else {
        return None;
    };
    Some(Work {
        sandbox,
        state: known,
        running,
    })
}

#[cfg(test)]
#[path = "lanes.test.rs"]
mod tests;
