//! The rest of the SDK daemon while nobody talks to it.
//!
//! The daemon looks at the guest's ports every second for a feature that nothing here uses, and
//! its runtime has timers of its own: an idle guest wakes about twenty times a second for it.
//! Every call from outside the guest reaches it as a forward to its port, so the agent knows
//! when it is needed: [`REST_AFTER`] after the last forward ended it stops the daemon with the
//! platform's freezer, and the next forward lets it go on before it dials.
//!
//! - **The order at a forward** is count, go on, dial: the kernel takes a connection for a
//!   stopped listener, so a dial that came first would succeed and then wait for ever.
//! - **What keeps it awake**: an open forward; anything beside it in its group, which is a
//!   command, a terminal or what one left behind; a directory it watches, whose events would
//!   overflow; the agent's own liveness check of it. Where one does, it is looked at again
//!   after the same time.
//! - **Its end**: a stopped daemon can still be killed, and its group stays stopped. The group
//!   goes on at every end, before every start and before every signal that is asked for.
//! - **A capture** takes the state as it is: this record is in the same memory as the daemon.
//!
//! One lock holds the count, the record and the freezer's write; nobody waits or dials under it.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::boot::{ENVD_NAME, SDK_PORT};
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until};

/// How long nobody talks to the daemon before it rests.
pub const REST_AFTER: Duration = Duration::from_secs(5);

/// The group of processes that holds the SDK daemon, as a platform gives it to the core. Its
/// calls wait for nothing.
pub trait DaemonGroup: Send + Sync + 'static {
    /// Stops every process of the group.
    fn stop(&self) -> io::Result<()>;

    /// Lets every process of the group go on; one that runs is not touched.
    fn go_on(&self) -> io::Result<()>;

    /// Whether the daemon `pid` is the group's one process and watches no directory.
    fn is_quiet(&self, pid: u32) -> bool;
}

/// What is known of the daemon.
#[derive(Debug)]
struct State {
    /// Its process, while one runs under the daemon's name.
    daemon: Option<u32>,
    /// The forwards to its port that are open.
    talks: usize,
    /// Whether the agent checks its liveness at this moment.
    checked: bool,
    stopped: bool,
    /// The last moment it was in use, or was found to be.
    used: Instant,
    /// Whether the freezer refused: this guest's daemon never rests.
    refused: bool,
}

/// The daemon's rest.
pub struct Rest {
    group: Option<Box<dyn DaemonGroup>>,
    port: u16,
    after: Duration,
    state: Mutex<State>,
    /// Told when the daemon may have come to rest, or its time began anew.
    changed: Notify,
}

impl std::fmt::Debug for Rest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rest")
            .field("group", &self.group.is_some())
            .field("state", &*self.state.lock())
            .finish()
    }
}

/// A forward to the daemon's port: it is awake until this is dropped.
#[derive(Debug)]
pub struct Talk(Arc<Rest>);

impl Drop for Talk {
    fn drop(&mut self) {
        let mut state = self.0.state.lock();
        state.talks = state.talks.saturating_sub(1);
        state.used = Instant::now();
        if state.talks == 0 {
            self.0.changed.notify_one();
        }
    }
}

/// A liveness check of the daemon: it does not come to rest until this is dropped.
#[derive(Debug)]
pub(crate) struct Check<'a>(Option<&'a Rest>);

impl Drop for Check<'_> {
    fn drop(&mut self) {
        if let Some(rest) = self.0 {
            rest.state.lock().checked = false;
        }
    }
}

impl Rest {
    /// The rest of the daemon in `group`; without a group it never rests.
    pub(crate) fn new(group: Option<Box<dyn DaemonGroup>>) -> Rest {
        Rest::with(group, SDK_PORT, REST_AFTER)
    }

    fn with(group: Option<Box<dyn DaemonGroup>>, port: u16, after: Duration) -> Rest {
        Rest {
            group,
            port,
            after,
            state: Mutex::new(State {
                daemon: None,
                talks: 0,
                checked: false,
                stopped: false,
                used: Instant::now(),
                refused: false,
            }),
            changed: Notify::new(),
        }
    }

    /// A forward to `port` begins: where it is the daemon's, the daemon is awake when this
    /// returns and stays so until the answer is dropped.
    pub(crate) fn talk(self: &Arc<Self>, port: u16) -> Option<Talk> {
        if port != self.port || self.group.is_none() {
            return None;
        }
        let mut state = self.state.lock();
        state.talks += 1;
        self.wake(&mut state);
        drop(state);
        Some(Talk(Arc::clone(self)))
    }

    /// Lets a stopped daemon go on; its time begins anew.
    fn wake(&self, state: &mut State) {
        state.used = Instant::now();
        if !state.stopped {
            return;
        }
        if let Some(group) = &self.group {
            // A group that cannot go on is gone with its daemon: the forward's dial tells it.
            let _ = group.go_on();
        }
        state.stopped = false;
        self.changed.notify_one();
    }

    /// A process of `name` is about to start: one that moves itself into a stopped group would
    /// stop there.
    pub(crate) fn starting(&self, name: Option<&str>) {
        if name == Some(ENVD_NAME) {
            self.wake(&mut self.state.lock());
        }
    }

    /// The process `pid` of `name` started.
    pub(crate) fn started(&self, name: &str, pid: u32) {
        if name != ENVD_NAME || self.group.is_none() {
            return;
        }
        let mut state = self.state.lock();
        state.daemon = Some(pid);
        self.wake(&mut state);
        self.changed.notify_one();
    }

    /// The process `pid` ended.
    pub(crate) fn ended(&self, pid: u32) {
        let mut state = self.state.lock();
        if state.daemon == Some(pid) {
            state.daemon = None;
            self.wake(&mut state);
        }
    }

    /// The process `pid` is about to get a signal, which a stopped one would not take.
    pub(crate) fn signalled(&self, pid: u32) {
        let mut state = self.state.lock();
        if state.daemon == Some(pid) {
            self.wake(&mut state);
        }
    }

    /// A liveness check of the process `pid` begins; none while it rests, which is no failure.
    pub(crate) fn check(&self, pid: u32) -> Option<Check<'_>> {
        let mut state = self.state.lock();
        if state.daemon != Some(pid) {
            return Some(Check(None));
        }
        if state.stopped {
            return None;
        }
        state.checked = true;
        Some(Check(Some(self)))
    }

    /// Whether the daemon rests now.
    pub fn is_resting(&self) -> bool {
        self.state.lock().stopped
    }

    /// Stops the daemon whenever nobody talked to it for the time. Runs as long as the agent.
    pub(crate) async fn keep(self: Arc<Self>) {
        if self.group.is_none() {
            return;
        }
        loop {
            let due = {
                let state = self.state.lock();
                let may =
                    state.daemon.is_some() && state.talks == 0 && !state.stopped && !state.refused;
                may.then_some(state.used + self.after)
            };
            match due {
                None => self.changed.notified().await,
                Some(due) if due > Instant::now() => sleep_until(due).await,
                Some(_) => self.look(),
            }
        }
    }

    /// Stops the daemon where nothing keeps it awake.
    fn look(&self) {
        let mut state = self.state.lock();
        let (Some(group), Some(pid)) = (&self.group, state.daemon) else {
            return;
        };
        if state.talks > 0 || state.stopped || state.used + self.after > Instant::now() {
            return;
        }
        // Looked at again after the same time, whatever comes of this.
        state.used = Instant::now();
        if state.checked || !group.is_quiet(pid) {
            return;
        }
        if group.stop().is_err() {
            state.refused = true;
            let _ = group.go_on();
            return;
        }
        state.stopped = true;
        // Something of the guest itself may have asked it for a command in between.
        if !group.is_quiet(pid) {
            self.wake(&mut state);
        }
    }
}

#[cfg(test)]
#[path = "rest.test.rs"]
mod tests;
