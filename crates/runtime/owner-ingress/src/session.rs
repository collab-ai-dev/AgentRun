//! Sessions: the connection bounds of the node and of each sandbox, and the binding of a session
//! to the run it reaches.
//!
//! A session belongs to one run. When the route names another run, or goes, the sessions of the
//! old run end at once: each holds the run's [`CancellationToken`], which the route table
//! cancels. A pause ends the run's VM and with it every stream: its sessions have [`LAST_BYTES`]
//! to hand over what they still hold.
//!
//! An idle sandbox that is to pause is asked for once more here, where its sessions open: the
//! answer and the hold of new ones are one step, so a session either is seen by the pause or
//! waits for its end.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::time::Duration;

use agentrun_guest_wire::transport::CLIENT_STREAMS;
use agentrun_identity::Run;
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::desktop::screen::ScreenTurns;
use crate::metrics::METRICS;
use crate::route::{Lifecycle, Meets, Route};
use crate::sdk::SdkGate;

/// How long the sessions of a paused sandbox go on, for the bytes that they hold. No more come:
/// one whose client keeps its side open would else have its places, and keep the resumed sandbox
/// busy, until its silence ends it.
pub(crate) const LAST_BYTES: Duration = Duration::from_secs(1);

/// How long new sessions wait for the pause of an idle sandbox whose route says nothing of it.
pub(crate) const PAUSE_COMES: Duration = Duration::from_secs(5);

/// The hold of a sandbox's new sessions, which wait for the end of its pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hold {
    /// Until when at most; none once the route says that the sandbox pauses.
    pub(crate) until: Option<Instant>,
}

/// Why a session did not bind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotBound {
    /// The sandbox is to pause: a new session waits for the end of that.
    Held,
    /// The route names another run by now, or went.
    Moved,
}

/// The run a sandbox's sessions are bound to, and the token that ends them.
#[derive(Debug)]
struct Binding {
    run: Option<Run>,
    ended: CancellationToken,
    /// Whether the route went: nothing binds here any more, since nothing would end it.
    gone: bool,
    hold: Option<Hold>,
}

/// The sessions of one sandbox: their count, the run they are bound to, their activity and the
/// SDK route's gate.
#[derive(Debug)]
pub(crate) struct SandboxSessions {
    open: AtomicU32,
    /// The open ones that keep the sandbox busy.
    busy: AtomicU32,
    /// The open ones that are streams of the guest's agent.
    agents: AtomicU32,
    /// Ends the sessions of every sandbox; each binding's token is a child of it.
    stop: CancellationToken,
    binding: Mutex<Binding>,
    /// Whether the binding has a hold: a request that finds none takes no lock for it.
    is_held: AtomicBool,
    /// Whether a session opened since the process started.
    had_session: AtomicBool,
    /// When the last session closed, or a desktop request that opens none was last served, Unix
    /// seconds.
    last_closed: AtomicI64,
    /// The reads of the sandbox's screen.
    pub(crate) screen: ScreenTurns,
    /// Whether a pointer request runs.
    is_pointed: AtomicBool,
    /// The turn of the desktop helper: what one request presses is there for the next to read.
    pub(crate) helper: tokio::sync::Mutex<()>,
    /// The way to the sandbox's SDK daemon.
    pub(crate) sdk: Arc<SdkGate>,
}

impl SandboxSessions {
    /// The sessions of a sandbox whose route names `run`; `stop` ends them too.
    pub(crate) fn new(run: Option<Run>, stop: &CancellationToken) -> Self {
        SandboxSessions {
            open: AtomicU32::new(0),
            busy: AtomicU32::new(0),
            agents: AtomicU32::new(0),
            stop: stop.clone(),
            binding: Mutex::new(Binding {
                run,
                ended: stop.child_token(),
                gone: false,
                hold: None,
            }),
            is_held: AtomicBool::new(false),
            had_session: AtomicBool::new(false),
            last_closed: AtomicI64::new(0),
            screen: ScreenTurns::default(),
            is_pointed: AtomicBool::new(false),
            helper: tokio::sync::Mutex::new(()),
            sdk: Arc::default(),
        }
    }

    /// Follows the route to `run`: a different run ends the sessions of the old one. Answers
    /// whether it ended any binding.
    pub(crate) fn follow(&self, run: Option<Run>) -> bool {
        let mut binding = self.binding.lock();
        if binding.run == run {
            return false;
        }
        binding.ended.cancel();
        *binding = Binding {
            run,
            ended: self.stop.child_token(),
            gone: false,
            hold: None,
        };
        true
    }

    /// The sandbox's activity, and where it is idle new sessions wait from here on: for the pause
    /// that the control process asks this for, [`PAUSE_COMES`] at most until the route names it.
    pub(crate) fn hold_if_idle(&self) -> Option<Result<(), i64>> {
        let mut binding = self.binding.lock();
        // A session counts before it binds, and it binds under this lock: either it is read here,
        // or it finds the hold.
        let activity = self.activity();
        if activity != Some(Ok(())) {
            binding.hold = Some(Hold {
                until: Some(Instant::now() + PAUSE_COMES),
            });
            self.is_held.store(true, Ordering::Release);
        }
        activity
    }

    /// The hold of new sessions, if there is one.
    pub(crate) fn hold(&self) -> Option<Hold> {
        if !self.is_held.load(Ordering::Acquire) {
            return None;
        }
        self.held(&mut self.binding.lock())
    }

    /// The hold of `binding`, which ends here where its time is over.
    fn held(&self, binding: &mut Binding) -> Option<Hold> {
        let is_over = |hold: &Hold| hold.until.is_some_and(|until| until <= Instant::now());
        if binding.hold.as_ref().is_some_and(is_over) {
            binding.hold = None;
            self.is_held.store(false, Ordering::Release);
        }
        binding.hold
    }

    /// Takes what `route` says of the pause that new sessions wait for: that it runs, or that
    /// there is none, or none any more.
    pub(crate) fn hold_as(&self, route: &Route) {
        if !self.is_held.load(Ordering::Acquire) {
            return;
        }
        let mut binding = self.binding.lock();
        // A guest that runs on from a pause that failed is the control process's for a moment.
        let runs = route.state == Lifecycle::Pausing || route.meets() == Meets::Held;
        binding.hold = (binding.hold.is_some() && runs).then_some(Hold { until: None });
        self.is_held
            .store(binding.hold.is_some(), Ordering::Release);
    }

    /// Ends the sessions of a sandbox whose VM is gone with its pause, once they had
    /// [`LAST_BYTES`]. Called on a runtime.
    pub(crate) fn pause(&self) {
        if self.open.load(Ordering::Acquire) == 0 {
            return;
        }
        let ended = {
            let mut binding = self.binding.lock();
            std::mem::replace(&mut binding.ended, self.stop.child_token())
        };
        tokio::spawn(async move {
            tokio::time::sleep(LAST_BYTES).await;
            ended.cancel();
        });
    }

    /// Ends every session: the route went, and these are the sessions of no sandbox any more.
    pub(crate) fn end(&self) {
        {
            let mut binding = self.binding.lock();
            binding.ended.cancel();
            binding.gone = true;
        }
        self.sdk.state(None);
    }

    /// The token of `run`'s sessions; none where the route names another run by now, or went:
    /// only the route moves a sandbox to a run, and a request that read an older one does not.
    /// None either while new sessions wait for a pause.
    pub(crate) fn bind(&self, run: Option<Run>) -> Result<CancellationToken, NotBound> {
        let mut binding = self.binding.lock();
        if binding.gone || binding.run != run {
            return Err(NotBound::Moved);
        }
        match self.held(&mut binding) {
            Some(_) => Err(NotBound::Held),
            None => Ok(binding.ended.clone()),
        }
    }

    /// Marks the sandbox in use at `now_secs`, by a request that opens no session.
    pub(crate) fn mark_active(&self, now_secs: i64) {
        self.last_closed.fetch_max(now_secs, Ordering::AcqRel);
        self.had_session.store(true, Ordering::Release);
    }

    /// The sandbox's one place for a pointer request; none while another has it. Two at once
    /// would make drags of each other's clicks.
    pub(crate) fn point(self: &Arc<Self>) -> Option<PointerTurn> {
        let was = self.is_pointed.swap(true, Ordering::AcqRel);
        (!was).then(|| PointerTurn {
            sessions: Arc::clone(self),
        })
    }

    /// The sessions open now.
    #[cfg(test)]
    pub(crate) fn open(&self) -> u32 {
        self.open.load(Ordering::Acquire)
    }

    /// The sandbox's activity: `None` if no session that counts as one opened since the process
    /// started, else busy (`Ok`) or idle since a Unix time (`Err`).
    pub(crate) fn activity(&self) -> Option<Result<(), i64>> {
        if !self.had_session.load(Ordering::Acquire) {
            return None;
        }
        if self.busy.load(Ordering::Acquire) > 0 {
            return Some(Ok(()));
        }
        Some(Err(self.last_closed.load(Ordering::Acquire)))
    }
}

/// The place of a pointer request, given back when it drops.
#[derive(Debug)]
pub(crate) struct PointerTurn {
    sessions: Arc<SandboxSessions>,
}

impl SandboxSessions {
    /// Takes the lock that a session of the sandbox takes.
    pub(crate) fn probe(&self) {
        drop(self.binding.lock());
    }
}

impl PointerTurn {
    /// The sessions of its sandbox.
    pub(crate) fn sessions(&self) -> &SandboxSessions {
        &self.sessions
    }
}

impl Drop for PointerTurn {
    fn drop(&mut self) {
        self.sessions.is_pointed.store(false, Ordering::Release);
    }
}

/// The connection bounds: of the node, and of each sandbox.
#[derive(Debug)]
pub struct SessionLimits {
    node_open: AtomicU32,
    max_node: u32,
    max_sandbox: u32,
    /// Told when the last open session closed.
    none_open: Notify,
}

/// What a session says of its sandbox, beside the place it takes in both bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Counts {
    /// The sandbox is in use.
    Activity,
    /// Nothing: a question about the sandbox does not keep it running.
    Nothing,
}

/// Which bound refused a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LimitHit {
    /// `max_node_connections`.
    Node,
    /// `max_sandbox_connections`.
    Sandbox,
}

impl SessionLimits {
    /// Bounds of `max_node` sessions on the node and `max_sandbox` on each sandbox.
    pub fn new(max_node: u32, max_sandbox: u32) -> Self {
        SessionLimits {
            node_open: AtomicU32::new(0),
            max_node,
            max_sandbox,
            none_open: Notify::new(),
        }
    }

    /// Waits until no session is open.
    pub(crate) async fn all_closed(&self) {
        loop {
            let closed = self.none_open.notified();
            tokio::pin!(closed);
            // Registered before the count is read, so the close between the two is not missed.
            closed.as_mut().enable();
            if self.open() == 0 {
                return;
            }
            closed.await;
        }
    }

    fn release(&self) {
        if self.node_open.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.none_open.notify_waiters();
        }
    }

    /// The sessions open on the node.
    pub fn open(&self) -> u32 {
        self.node_open.load(Ordering::Acquire)
    }

    /// Reserves a session of `sandbox` within both bounds, or names the bound that refuses it.
    pub(crate) fn reserve(
        self: &Arc<Self>,
        sandbox: &Arc<SandboxSessions>,
        now_secs: i64,
        counts: Counts,
    ) -> Result<SessionPermit, LimitHit> {
        if !take(&self.node_open, self.max_node) {
            return Err(LimitHit::Node);
        }
        if !take(&sandbox.open, self.max_sandbox) {
            self.release();
            return Err(LimitHit::Sandbox);
        }
        if counts == Counts::Activity {
            sandbox.busy.fetch_add(1, Ordering::AcqRel);
            sandbox.had_session.store(true, Ordering::Release);
        }
        METRICS.sessions_open.inc();
        Ok(SessionPermit {
            limits: Arc::clone(self),
            sandbox: Arc::clone(sandbox),
            ended: None,
            opened_at: now_secs,
            counts,
            agent: false,
        })
    }
}

/// Takes one of `bound` places of `counter`.
fn take(counter: &AtomicU32, bound: u32) -> bool {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |open| {
            (open < bound).then_some(open + 1)
        })
        .is_ok()
}

/// One reserved session: its places in both bounds, released when it drops, and once bound the
/// token that ends it with its run.
#[derive(Debug)]
pub struct SessionPermit {
    limits: Arc<SessionLimits>,
    sandbox: Arc<SandboxSessions>,
    ended: Option<CancellationToken>,
    opened_at: i64,
    counts: Counts,
    /// Whether it has one of the sandbox's places for agent streams.
    agent: bool,
}

impl SessionPermit {
    /// Takes one of the sandbox's places for agent streams: fewer than the agent has, so that the
    /// next client is refused here, where it hears why.
    #[must_use]
    pub(crate) fn take_agent(&mut self) -> bool {
        self.agent = self.agent || take(&self.sandbox.agents, CLIENT_STREAMS);
        self.agent
    }

    /// Binds the session to `run`, where the route still names it and nothing holds the sandbox's
    /// new sessions.
    pub(crate) fn bind(&mut self, run: Option<Run>) -> Result<(), NotBound> {
        self.ended = Some(self.sandbox.bind(run)?);
        Ok(())
    }

    /// The token that ends the session with its run; a session not yet bound has its own,
    /// which nothing cancels.
    pub fn ended(&self) -> CancellationToken {
        self.ended.clone().unwrap_or_default()
    }

    /// When the session opened, Unix seconds.
    pub fn opened_at(&self) -> i64 {
        self.opened_at
    }
}

impl Drop for SessionPermit {
    fn drop(&mut self) {
        if self.counts == Counts::Activity {
            self.sandbox.last_closed.store(
                crate::clock::unix_secs().max(self.opened_at),
                Ordering::Release,
            );
            self.sandbox.busy.fetch_sub(1, Ordering::AcqRel);
        }
        if self.agent {
            self.sandbox.agents.fetch_sub(1, Ordering::AcqRel);
        }
        self.sandbox.open.fetch_sub(1, Ordering::AcqRel);
        METRICS.sessions_open.dec();
        self.limits.release();
    }
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
