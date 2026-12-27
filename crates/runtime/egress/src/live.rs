//! What an admission's flows run under, and their live sockets, which a live update moves.
//!
//! An admission outlives its policy: a live update gives it another [`Binding`], with an identity
//! of its own and the mark its sockets carry from then on. The binding is here, beside the flows
//! that run under it, so that one lock keeps the two together. Every flow registers its guest-side
//! socket at its accept, what it proved at its verdict (the node's own server, its destination, or
//! its destination and the name it verified), and its upstream socket before that connects.
//!
//! An update has three steps, and the kernel's gates change between the first and the last:
//!
//! - **Prepare** judges each flow again under the replacement's policy, by what it proved and with
//!   no lookup, and gives the sockets of those that pass the replacement's mark. Nothing ends, so
//!   an update that fails, or is given up, puts every mark back and has changed nothing.
//! - Until the end of the update a flow that has no verdict yet waits for one ([`LiveSockets::ready`]):
//!   it is judged by the policy that stands then. A flow that began before keeps on, and what it
//!   sends in between is dropped by the gate and sent again.
//! - **Publish** puts the replacement in place and cuts the flows it denies.
//!
//! A flow that has proved nothing yet is not cut: nothing of its guest went upstream. The
//! connection it may hold already ([`Proof::Reached`]) goes over where its address alone passes,
//! and is closed where it does not.
//!
//! The admission's listeners are among the sockets, and go first both ways: a listener on a mark
//! no gate passes answers no guest, so one that does not take its mark fails the whole step.
//!
//! The end of a flow is here too ([`LiveFlowGuard::close`]): a socket closed with bytes that its
//! peer did not take lives on in the kernel for minutes, charged to the worker, where no count of
//! flows sees it. So a flow stays registered, and holds its place, until its peers have taken all.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::ops::Deref;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_network_policy::{FORWARD_SOURCE, FlowTransport};
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::admission::Binding;
use crate::judge::{Judge, VerifiedName};
use crate::sys;

/// What a flow proved of where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// Nothing yet.
    Unproven,
    /// Nothing yet, or nothing at the moment (an HTTP connection between two requests), and it has
    /// an upstream connection to its destination on which nothing of the guest is under way.
    Reached {
        /// Its transport and port.
        transport: FlowTransport,
        /// Its destination.
        destination: IpAddr,
    },
    /// A server the node chose (a live mount's forward, the export server): past every policy.
    Node,
    /// Its original destination.
    Address {
        /// Its transport and port.
        transport: FlowTransport,
        /// Its destination.
        destination: IpAddr,
    },
    /// Its destination and the name it verified resolves there.
    Named {
        /// Its transport and port.
        transport: FlowTransport,
        /// Its destination.
        destination: IpAddr,
        /// The name, with the aliases it went through.
        name: VerifiedName,
    },
}

/// What a live update does with a flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// It goes on.
    GoesOn,
    /// It goes on without its upstream connection.
    GoesOnAlone,
    /// It is cut.
    Ends,
}

impl Proof {
    fn fate(&self, judge: &Judge) -> Fate {
        let (transport, destination, name) = match self {
            Proof::Unproven | Proof::Node => return Fate::GoesOn,
            Proof::Reached {
                transport,
                destination,
            }
            | Proof::Address {
                transport,
                destination,
            } => (*transport, *destination, None),
            Proof::Named {
                transport,
                destination,
                name,
            } => (*transport, *destination, Some(name)),
        };
        match (judge.established(transport, destination, name), self) {
            (Ok(()), _) => Fate::GoesOn,
            (Err(_), Proof::Reached { .. }) => Fate::GoesOnAlone,
            (Err(_), _) => Fate::Ends,
        }
    }
}

/// A socket and the mark it has.
#[derive(Debug)]
pub struct Marked {
    socket: OwnedFd,
    mark: u32,
}

impl Marked {
    /// `socket`, made with `mark`.
    pub fn new(socket: OwnedFd, mark: u32) -> Self {
        Marked { socket, mark }
    }

    fn take(&mut self, mark: u32, tagger: &SocketTagger) -> io::Result<()> {
        if self.mark != mark {
            tagger(&self.socket, mark)?;
            self.mark = mark;
        }
        Ok(())
    }
}

struct LiveFlow {
    /// The guest's side (a listener's one socket).
    guest: Option<Marked>,
    upstream: Option<Marked>,
    proof: Proof,
    cut: CancellationToken,
    /// Its upstream connection was closed by a live update, and it has no other yet.
    left_behind: bool,
    /// A listener of the admission and no flow.
    listener: bool,
}

impl LiveFlow {
    fn sockets(&self) -> impl Iterator<Item = &OwnedFd> {
        let held = [self.guest.as_ref(), self.upstream.as_ref()];
        held.into_iter().flatten().map(|held| &held.socket)
    }

    /// Gives the sockets their marks: `guest` and `upstream`.
    fn mark(&mut self, guest: u32, upstream: u32, tagger: &SocketTagger) -> io::Result<()> {
        if let Some(held) = &mut self.guest {
            held.take(guest, tagger)?;
        }
        if let Some(held) = &mut self.upstream {
            held.take(upstream, tagger)?;
        }
        Ok(())
    }

    /// Gives the sockets the marks they have between the steps of an update to `next`, or under
    /// `standing` alone.
    fn place(
        &mut self,
        standing: u32,
        next: Option<&Binding>,
        tagger: &SocketTagger,
    ) -> io::Result<Fate> {
        let Some(next) = next else {
            self.mark(standing, standing, tagger)?;
            return Ok(Fate::GoesOn);
        };
        let fate = self.proof.fate(&next.judge);
        let mark = next.identity.mark;
        match fate {
            Fate::GoesOn => self.mark(mark, mark, tagger)?,
            Fate::GoesOnAlone => self.mark(mark, standing, tagger)?,
            Fate::Ends => self.mark(standing, standing, tagger)?,
        }
        Ok(fate)
    }

    /// Lets the upstream connection go: its mark passes no gate any more.
    fn leave_behind(&mut self) {
        if let Some(held) = self.upstream.take() {
            sys::reset_at_close(&held.socket);
            let _ = rustix::net::shutdown(&held.socket, rustix::net::Shutdown::Both);
            self.left_behind = true;
        }
    }
}

/// Gives a socket a mark.
pub type SocketTagger = dyn Fn(&OwnedFd, u32) -> io::Result<()> + Send + Sync;

/// What an update does with the flows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Judged {
    /// Flows that go on.
    pub kept: usize,
    /// Flows that the replacement's policy denies, or whose socket does not take its mark: cut at
    /// the publication.
    pub denied: usize,
}

/// A socket did not take a mark, and why.
#[derive(Debug)]
pub struct Unmarked {
    listener: bool,
    error: io::Error,
}

impl std::fmt::Display for Unmarked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let which = if self.listener { "listener" } else { "flow" };
        write!(f, "a {which} did not take its mark: {}", self.error)
    }
}

/// What an admission's flows run under, and the flows.
struct State {
    binding: Arc<Binding>,
    /// The replacement of a live update that is prepared and not over.
    next: Option<Arc<Binding>>,
    flows: AHashMap<u64, LiveFlow>,
}

impl State {
    fn place(&mut self, id: u64, tagger: &SocketTagger) {
        let Some(flow) = self.flows.get_mut(&id) else {
            return;
        };
        let standing = self.binding.identity.mark;
        if let Err(error) = flow.place(standing, self.next.as_deref(), tagger) {
            tracing::warn!(%error, "a flow's socket did not take its mark: the flow ends");
            flow.cut.cancel();
        }
    }

    /// Gives every socket the mark of the binding that stands. A flow whose socket does not take
    /// it is cut; a listener that does not is an error, once all the others have theirs.
    fn put_back(&mut self, tagger: &SocketTagger) -> Result<(), Unmarked> {
        self.next = None;
        let standing = self.binding.identity.mark;
        let mut outcome = Ok(());
        for flow in self.flows.values_mut() {
            if let Err(error) = flow.mark(standing, standing, tagger) {
                if flow.listener {
                    outcome = Err(Unmarked {
                        listener: true,
                        error,
                    });
                } else {
                    flow.cut.cancel();
                }
            }
        }
        outcome
    }
}

/// What the flows of one admission run under, and the flows.
pub struct LiveSockets {
    next: AtomicU64,
    tagger: Arc<SocketTagger>,
    state: Mutex<State>,
    /// Told at the end of a live update.
    over: Notify,
}

impl std::fmt::Debug for LiveSockets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveSockets")
            .field("flows", &self.len())
            .finish()
    }
}

/// One flow of the registry, for as long as it is there.
#[derive(Clone, Debug)]
pub struct LiveFlowRef {
    sockets: Arc<LiveSockets>,
    id: u64,
}

impl LiveFlowRef {
    /// Records what the flow proved.
    pub fn prove(&self, proof: Proof) {
        self.change(|flow| flow.proof = proof);
    }

    /// Records the guest-side socket, where it was made after the flow was registered.
    pub fn hold_guest(&self, socket: Marked) {
        self.change(|flow| flow.guest = Some(socket));
    }

    /// Records the upstream socket, in place of the one it had.
    pub fn hold_upstream(&self, socket: Marked) {
        self.change(|flow| {
            flow.left_behind = false;
            if let Some(earlier) = flow.upstream.replace(socket)
                && sys::unacknowledged(&earlier.socket) > 0
            {
                sys::reset_at_close(&earlier.socket);
            }
        });
    }

    /// Whether a live update closed the flow's upstream connection, which another has to replace.
    pub fn is_left_behind(&self) -> bool {
        self.with(|flow| flow.left_behind).unwrap_or(false)
    }

    /// Whether the guest's connection is over, by a reset: one it only closed its side of is not.
    pub fn guest_is_gone(&self) -> bool {
        let gone = self.with(|flow| {
            let guest = flow.guest.as_ref();
            guest.is_some_and(|held| sys::is_over(&held.socket))
        });
        gone.unwrap_or(false)
    }

    fn with<R>(&self, look: impl FnOnce(&mut LiveFlow) -> R) -> Option<R> {
        self.sockets.state.lock().flows.get_mut(&self.id).map(look)
    }

    /// Changes the flow, and gives its sockets the marks that follow.
    fn change(&self, change: impl FnOnce(&mut LiveFlow)) {
        let mut state = self.sockets.state.lock();
        if let Some(flow) = state.flows.get_mut(&self.id) {
            change(flow);
            state.place(self.id, &*self.sockets.tagger);
        }
    }
}

/// With what an upstream socket is made: the mark it has, and the flow it belongs to, which holds
/// it before it connects. A live update that comes while it connects finds it there.
#[derive(Clone, Debug)]
pub struct Dial {
    mark: u32,
    flow: Option<LiveFlowRef>,
    to_own_server: bool,
}

impl Dial {
    /// A socket of no registered flow, with `mark`.
    pub fn alone(mark: u32) -> Self {
        Dial {
            mark,
            flow: None,
            to_own_server: false,
        }
    }

    /// To a server of the node's own on its loopback, a live mount's: no flow that a policy
    /// judges dials so.
    pub fn to_own_server(self) -> Self {
        Dial {
            to_own_server: true,
            ..self
        }
    }

    /// The source address the socket has to have, if any.
    pub fn source(&self) -> Option<Ipv4Addr> {
        self.to_own_server.then_some(FORWARD_SOURCE)
    }

    /// The mark the socket is made with.
    pub fn mark(&self) -> u32 {
        match &self.flow {
            Some(flow) => flow.sockets.binding().identity.mark,
            None => self.mark,
        }
    }

    /// Gives the flow `socket`, made with `mark`, before it connects. The flow lets go of it with
    /// what this answers, unless it connected: one that nobody waits for any more would go on
    /// connecting.
    pub fn hold(&self, socket: Option<OwnedFd>, mark: u32) -> Dialing {
        let flow = self.flow.clone().zip(socket).map(|(flow, socket)| {
            flow.hold_upstream(Marked::new(socket, mark));
            flow
        });
        Dialing(flow)
    }
}

/// A socket that connects for a flow.
#[derive(Debug)]
pub struct Dialing(Option<LiveFlowRef>);

impl Dialing {
    /// It connected: the flow keeps it.
    pub fn connected(mut self) {
        self.0 = None;
    }
}

impl Drop for Dialing {
    fn drop(&mut self) {
        if let Some(flow) = &self.0 {
            flow.with(|flow| flow.upstream = None);
        }
    }
}

/// A flow's place in the registry: dropped at the flow's end, which forgets its sockets.
#[derive(Debug)]
pub struct LiveFlowGuard {
    flow: LiveFlowRef,
    cut: CancellationToken,
}

impl Deref for LiveFlowGuard {
    type Target = LiveFlowRef;

    fn deref(&self) -> &LiveFlowRef {
        &self.flow
    }
}

impl LiveFlowGuard {
    /// Cancelled when the flow is cut: its admission retired, or a live update denied it.
    pub fn cut(&self) -> &CancellationToken {
        &self.cut
    }

    /// With what the flow's upstream sockets are made.
    pub fn dial(&self) -> Dial {
        Dial {
            mark: 0,
            flow: Some(self.flow.clone()),
            to_own_server: false,
        }
    }

    /// Ends the flow's connections, whose streams its caller let go: waits until each peer has
    /// taken what it was sent, or no byte moved for `still`. A flow that ended as it should
    /// (`whole`) ends with the end of its streams; one that did not, or whose peer stopped, with a
    /// reset, which tells the peer that something is missing. A cut waits for nobody.
    pub async fn close(self, whole: bool, still: Duration) {
        let taken = tokio::select! {
            biased;
            () = self.cut.cancelled() => false,
            taken = self.taken(whole, still) => taken,
        };
        if !(whole && taken) {
            self.with(|flow| flow.sockets().for_each(sys::reset_at_close));
        }
    }

    async fn taken(&self, whole: bool, still: Duration) -> bool {
        if whole {
            self.with(|flow| {
                for socket in flow.sockets() {
                    let _ = rustix::net::shutdown(socket, rustix::net::Shutdown::Write);
                }
            });
        }
        let (mut least, mut moved) = (usize::MAX, Instant::now());
        let mut wait = Duration::from_millis(1);
        loop {
            let left = self.with(|flow| flow.sockets().map(sys::unacknowledged).sum());
            let left: usize = left.unwrap_or(0);
            if left < least {
                (least, moved) = (left, Instant::now());
            }
            if left == 0 || moved.elapsed() >= still {
                return left == 0;
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(Duration::from_millis(200));
        }
    }
}

impl Drop for LiveFlowGuard {
    fn drop(&mut self) {
        self.flow.sockets.state.lock().flows.remove(&self.flow.id);
    }
}

impl LiveSockets {
    /// A registry of no flow under `binding`, whose sockets `tagger` gives their marks.
    pub fn new(binding: Binding, tagger: Arc<SocketTagger>) -> Arc<Self> {
        Arc::new(LiveSockets {
            next: AtomicU64::new(0),
            tagger,
            state: Mutex::new(State {
                binding: Arc::new(binding),
                next: None,
                flows: AHashMap::new(),
            }),
            over: Notify::new(),
        })
    }

    /// What the flows run under now.
    pub fn binding(&self) -> Arc<Binding> {
        Arc::clone(&self.state.lock().binding)
    }

    /// The flows registered.
    pub fn len(&self) -> usize {
        self.state.lock().flows.len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Registers a flow accepted on `guest` (a descriptor of its guest-side socket), cut by `cut`.
    pub fn register(
        self: &Arc<Self>,
        guest: Option<Marked>,
        cut: CancellationToken,
    ) -> LiveFlowGuard {
        self.insert(guest, Proof::Unproven, cut, false)
    }

    /// Registers a listener of the admission, cut by `cut`.
    pub fn register_listener(
        self: &Arc<Self>,
        listener: Marked,
        cut: CancellationToken,
    ) -> LiveFlowGuard {
        self.insert(Some(listener), Proof::Node, cut, true)
    }

    fn insert(
        self: &Arc<Self>,
        guest: Option<Marked>,
        proof: Proof,
        cut: CancellationToken,
        listener: bool,
    ) -> LiveFlowGuard {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let flow = LiveFlow {
            guest,
            upstream: None,
            proof,
            cut: cut.clone(),
            left_behind: false,
            listener,
        };
        let mut state = self.state.lock();
        state.flows.insert(id, flow);
        // One accepted before a step of an update has the mark its listener had then.
        state.place(id, &*self.tagger);
        drop(state);
        LiveFlowGuard {
            flow: LiveFlowRef {
                sockets: Arc::clone(self),
                id,
            },
            cut,
        }
    }

    /// Waits while a live update is under way, for at most `within`: a verdict given now would be
    /// that of a policy about to go. An update whose end does not come (the control process
    /// started again) holds nobody for longer: what goes on is judged at its end.
    pub async fn ready(&self, within: Duration) {
        let under_way = || self.state.lock().next.is_some();
        if !under_way() {
            return;
        }
        let over = async {
            loop {
                let told = self.over.notified();
                tokio::pin!(told);
                told.as_mut().enable();
                if !under_way() {
                    return;
                }
                told.await;
            }
        };
        let _ = tokio::time::timeout(within, over).await;
    }

    /// Prepares a live update to `next`: each socket that goes over has its mark. Prepared
    /// again, it takes what came in between. Where a socket does not take the mark, every one
    /// goes back and the update is not prepared.
    pub fn prepare(&self, next: Arc<Binding>) -> Result<Judged, Unmarked> {
        let mut state = self.state.lock();
        let state = &mut *state;
        let standing = state.binding.identity.mark;
        state.next = Some(Arc::clone(&next));
        let mut judged = Judged::default();
        let mut failed = None;
        // The listeners first.
        for listeners in [true, false] {
            let flows = state.flows.values_mut();
            for flow in flows.filter(|flow| flow.listener == listeners) {
                match flow.place(standing, Some(&next), &*self.tagger) {
                    Ok(Fate::Ends) => judged.denied += 1,
                    Ok(_) => judged.kept += usize::from(!listeners),
                    Err(error) => {
                        failed = Some(Unmarked {
                            listener: listeners,
                            error,
                        });
                        break;
                    }
                }
            }
            if failed.is_some() {
                break;
            }
        }
        let Some(error) = failed else {
            return Ok(judged);
        };
        let _ = state.put_back(&*self.tagger);
        self.over.notify_waiters();
        Err(error)
    }

    /// Gives up the update that is prepared, if any: every socket has the mark that stands. An
    /// error where a listener does not take it, which is tried again at the next call.
    pub fn put_back(&self) -> Result<(), Unmarked> {
        let outcome = self.state.lock().put_back(&*self.tagger);
        self.over.notify_waiters();
        outcome
    }

    /// Publishes the update that is prepared: its replacement stands, and the flows it denies are
    /// cut. `None` where none is prepared.
    pub fn publish(&self) -> Option<Judged> {
        let mut state = self.state.lock();
        let state = &mut *state;
        let next = state.next.take()?;
        let standing = state.binding.identity.mark;
        let mut judged = Judged::default();
        for flow in state.flows.values_mut() {
            let placed = flow.place(standing, Some(&next), &*self.tagger);
            if flow.listener {
                continue;
            }
            match placed {
                Ok(Fate::GoesOn) => judged.kept += 1,
                Ok(Fate::GoesOnAlone) => {
                    flow.leave_behind();
                    judged.kept += 1;
                }
                Ok(Fate::Ends) | Err(_) => {
                    flow.cut.cancel();
                    judged.denied += 1;
                }
            }
        }
        state.binding = next;
        self.over.notify_waiters();
        Some(judged)
    }
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
