//! The live sockets of an admission, which a live policy update retags.
//!
//! Every flow an admission serves registers its guest-side socket at its accept, and its
//! upstream socket once it connects, with what the flow proved: the node's own server (a
//! forward or the export server), its destination, or its destination and the name it verified.
//! A flow that proves nothing (still being recognized, an HTTP flow judged request by request, a
//! DNS flow) stays unproven.
//!
//! At `PREPARE` each proven flow is judged again under the replacement's policy, by what it
//! proved and with no lookup: one that passes has each of its sockets given the replacement's
//! mark, so it keeps passing the gates once the commit opens that mark and closes the previous
//! one; any other flow is cut. A transfer that is given up before the worker published it gives
//! each retagged socket its previous mark back. A descriptor of each socket is held for this,
//! the registry's one cost: two descriptors a proxied flow.
//!
//! The admission's listeners are among the sockets, and go first both ways: a listener on a mark
//! no gate passes answers no guest, so one that does not take its mark fails the whole step, where
//! a flow's socket costs that flow alone.
//!
//! The end of a flow is here too ([`LiveFlowGuard::close`]): a socket closed with bytes that its
//! peer did not take lives on in the kernel for minutes, charged to the worker, where no count of
//! flows sees it. So a flow stays registered, and holds its place, until its peers have taken all.

use std::net::IpAddr;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_network_policy::{DomainName, FlowTransport};
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::judge::Judge;
use crate::sys;

/// What a flow proved of where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// Nothing yet, or nothing a connection keeps: cut at a live update.
    Unproven,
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
        /// The name.
        name: DomainName,
    },
}

impl Proof {
    /// Whether the flow passes under `judge`.
    pub fn passes(&self, judge: &Judge) -> bool {
        match self {
            Proof::Unproven => false,
            Proof::Node => true,
            Proof::Address {
                transport,
                destination,
            } => judge.established(*transport, *destination, None).is_ok(),
            Proof::Named {
                transport,
                destination,
                name,
            } => judge
                .established(*transport, *destination, Some(name))
                .is_ok(),
        }
    }
}

struct LiveFlow {
    /// The guest's side (a listener's one socket), and the upstream's.
    sockets: [Option<OwnedFd>; 2],
    proof: Proof,
    cut: CancellationToken,
    /// The mark the flow's sockets had before a prepared transfer retagged them.
    previous_mark: Option<u32>,
    /// A listener of the admission and no flow.
    listener: bool,
}

impl LiveFlow {
    fn sockets(&self) -> impl Iterator<Item = &OwnedFd> {
        self.sockets.iter().flatten()
    }

    fn tag(&self, mark: u32, tag: Tagger<'_>) -> std::io::Result<()> {
        self.sockets().try_for_each(|socket| tag(socket, mark))
    }
}

/// Gives a socket a mark.
pub type Tagger<'a> = &'a dyn Fn(&OwnedFd, u32) -> std::io::Result<()>;

/// What a `PREPARE` did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Retagged {
    /// Flows that survive, their sockets given the replacement's mark.
    pub kept: usize,
    /// Flows cut: unproven, denied, or a socket that would not take the mark.
    pub cut: usize,
}

/// A listener did not take a mark, and why: no guest would be answered.
#[derive(Debug)]
pub struct ListenerUnmarked(pub std::io::Error);

impl std::fmt::Display for ListenerUnmarked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a listener did not take its mark: {}", self.0)
    }
}

/// The live flows of one admission (and of the replacements a transfer gives it).
#[derive(Default)]
pub struct LiveSockets {
    next: AtomicU64,
    flows: Mutex<AHashMap<u64, LiveFlow>>,
}

impl std::fmt::Debug for LiveSockets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveSockets")
            .field("flows", &self.flows.lock().len())
            .finish()
    }
}

/// A flow's place in the registry: dropped at the flow's end, which forgets its sockets.
#[derive(Debug)]
pub struct LiveFlowGuard {
    sockets: Arc<LiveSockets>,
    id: u64,
    cut: CancellationToken,
}

impl LiveFlowGuard {
    /// Cancelled when the flow is cut: its admission retired, or a live update denied it.
    pub fn cut(&self) -> &CancellationToken {
        &self.cut
    }

    /// Records what the flow proved and the upstream socket it connected, if any.
    pub fn prove(&self, proof: Proof, upstream: Option<OwnedFd>) {
        self.hold(upstream);
        self.with(|flow| flow.proof = proof);
    }

    /// Records the upstream socket the flow connected, in place of the one it had.
    pub fn hold(&self, upstream: Option<OwnedFd>) {
        if upstream.is_none() {
            return;
        }
        self.with(|flow| {
            let [_, held] = &mut flow.sockets;
            if let Some(earlier) = std::mem::replace(held, upstream)
                && sys::unacknowledged(&earlier) > 0
            {
                sys::reset_at_close(&earlier);
            }
        });
    }

    /// Whether the guest's connection is over, by a reset: one it only closed its side of is not.
    pub fn guest_is_gone(&self) -> bool {
        let gone = self.with(|flow| {
            let [guest, _] = &flow.sockets;
            guest.as_ref().is_some_and(sys::is_over)
        });
        gone.unwrap_or(false)
    }

    fn with<R>(&self, look: impl FnOnce(&mut LiveFlow) -> R) -> Option<R> {
        self.sockets.flows.lock().get_mut(&self.id).map(look)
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
        self.sockets.flows.lock().remove(&self.id);
    }
}

impl LiveSockets {
    /// An empty registry.
    pub fn new() -> Arc<Self> {
        Arc::new(LiveSockets::default())
    }

    /// The flows registered.
    pub fn len(&self) -> usize {
        self.flows.lock().len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Registers a flow accepted on `client` (a descriptor of its guest-side socket), cut by
    /// `cut`; unproven until it proves something.
    pub fn register(
        self: &Arc<Self>,
        client: Option<OwnedFd>,
        cut: CancellationToken,
    ) -> LiveFlowGuard {
        self.insert(client, Proof::Unproven, cut, false)
    }

    /// Registers a listener of the admission, cut by `cut`.
    pub fn register_listener(
        self: &Arc<Self>,
        listener: OwnedFd,
        cut: CancellationToken,
    ) -> LiveFlowGuard {
        self.insert(Some(listener), Proof::Node, cut, true)
    }

    fn insert(
        self: &Arc<Self>,
        socket: Option<OwnedFd>,
        proof: Proof,
        cut: CancellationToken,
        listener: bool,
    ) -> LiveFlowGuard {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.flows.lock().insert(
            id,
            LiveFlow {
                sockets: [socket, None],
                proof,
                cut: cut.clone(),
                previous_mark: None,
                listener,
            },
        );
        LiveFlowGuard {
            sockets: Arc::clone(self),
            id,
            cut,
        }
    }

    /// Prepares a transfer to `next_mark` under `judge`, the replacement's: each flow that
    /// passes has its sockets retagged (remembering `previous_mark`), every other one is cut.
    /// Prepared again, it takes the flows that came in between. Where a listener does not take
    /// the mark, the listeners go back and no flow is touched.
    pub fn prepare(
        &self,
        previous_mark: u32,
        next_mark: u32,
        judge: &Judge,
        tag: Tagger<'_>,
    ) -> Result<Retagged, ListenerUnmarked> {
        let mut flows = self.flows.lock();
        for listener in flows.values_mut().filter(|flow| flow.listener) {
            // Before it is tried: a listener of two sockets may have one of them retagged.
            listener.previous_mark.get_or_insert(previous_mark);
            if let Err(error) = listener.tag(next_mark, tag) {
                let _ = Self::restore_listeners(&mut flows, tag);
                return Err(ListenerUnmarked(error));
            }
        }
        let mut outcome = Retagged::default();
        for flow in flows.values_mut().filter(|flow| !flow.listener) {
            if flow.proof.passes(judge) && flow.tag(next_mark, tag).is_ok() {
                flow.previous_mark.get_or_insert(previous_mark);
                outcome.kept += 1;
            } else {
                flow.cut.cancel();
                outcome.cut += 1;
            }
        }
        Ok(outcome)
    }

    /// Gives each socket a prepared transfer retagged its previous mark back: the transfer was
    /// given up before the worker published it. A flow whose socket does not take it is cut. A
    /// listener that does not is an error, once all the others have theirs, and is tried again
    /// at the next call.
    pub fn restore(&self, tag: Tagger<'_>) -> Result<usize, ListenerUnmarked> {
        let mut flows = self.flows.lock();
        let listeners = Self::restore_listeners(&mut flows, tag);
        let mut restored = 0;
        for flow in flows.values_mut().filter(|flow| !flow.listener) {
            if let Some(previous) = flow.previous_mark.take() {
                if flow.tag(previous, tag).is_ok() {
                    restored += 1;
                } else {
                    flow.cut.cancel();
                }
            }
        }
        listeners.map(|()| restored)
    }

    fn restore_listeners(
        flows: &mut AHashMap<u64, LiveFlow>,
        tag: Tagger<'_>,
    ) -> Result<(), ListenerUnmarked> {
        let mut outcome = Ok(());
        for listener in flows.values_mut().filter(|flow| flow.listener) {
            if let Some(previous) = listener.previous_mark {
                match listener.tag(previous, tag) {
                    Ok(()) => listener.previous_mark = None,
                    Err(error) => outcome = Err(ListenerUnmarked(error)),
                }
            }
        }
        outcome
    }

    /// Forgets the previous marks once a transfer is published: the replacement stands.
    pub fn settle(&self) {
        for flow in self.flows.lock().values_mut() {
            flow.previous_mark = None;
        }
    }
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
