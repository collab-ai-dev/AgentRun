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
//! one; any other flow is cut. A `CLOSE` of a transfer the worker never published gives each
//! retagged socket its previous mark back. A descriptor of each socket is held for this, the
//! registry's one cost: two descriptors a proxied flow.

use std::net::IpAddr;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_network_policy::{DomainName, FlowTransport};
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::judge::Judge;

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
    sockets: Vec<OwnedFd>,
    proof: Proof,
    cut: CancellationToken,
    /// The mark the flow's sockets had before a prepared transfer retagged them.
    previous_mark: Option<u32>,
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
        if let Some(flow) = self.sockets.flows.lock().get_mut(&self.id) {
            flow.proof = proof;
            flow.sockets.extend(upstream);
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
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.flows.lock().insert(
            id,
            LiveFlow {
                sockets: client.into_iter().collect(),
                proof: Proof::Unproven,
                cut: cut.clone(),
                previous_mark: None,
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
    pub fn prepare(
        &self,
        previous_mark: u32,
        next_mark: u32,
        judge: &Judge,
        tag: Tagger<'_>,
    ) -> Retagged {
        let mut outcome = Retagged::default();
        let mut flows = self.flows.lock();
        for flow in flows.values_mut() {
            let tagged = flow.proof.passes(judge)
                && flow
                    .sockets
                    .iter()
                    .all(|socket| tag(socket, next_mark).is_ok());
            if tagged {
                flow.previous_mark.get_or_insert(previous_mark);
                outcome.kept += 1;
            } else {
                flow.cut.cancel();
                outcome.cut += 1;
            }
        }
        outcome
    }

    /// Gives each socket a prepared transfer retagged its previous mark back: the transfer was
    /// abandoned before the worker published it.
    pub fn restore(&self, tag: Tagger<'_>) -> usize {
        let mut restored = 0;
        let mut flows = self.flows.lock();
        for flow in flows.values_mut() {
            if let Some(previous) = flow.previous_mark.take() {
                if flow
                    .sockets
                    .iter()
                    .all(|socket| tag(socket, previous).is_ok())
                {
                    restored += 1;
                } else {
                    flow.cut.cancel();
                }
            }
        }
        restored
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
