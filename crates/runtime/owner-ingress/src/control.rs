//! The way back to the control process: the current management connection's outbound queue.
//!
//! A newer management connection replaces the older one; what was queued on the older one is
//! dropped with it. A message sent while no connection is open is not sent.

use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_node_channel::ContractVersion;
use agentrun_node_channel::net::v1 as wire;
use parking_lot::Mutex;
use tokio::sync::mpsc;

use crate::metrics::METRICS;

/// The bound of a connection's outbound queue.
pub const OUTBOUND_QUEUE: usize = 4_096;

/// The current management connection's outbound queue.
#[derive(Debug, Default)]
pub struct ControlLink {
    current: Mutex<Option<(u64, mpsc::Sender<wire::FromNet>)>>,
    withholds_drains: AtomicBool,
}

impl ControlLink {
    /// A link with no connection.
    pub fn new() -> Self {
        ControlLink::default()
    }

    /// Makes `sender` the current connection's queue, replacing the older one.
    pub(crate) fn attach(&self, connection: u64, sender: mpsc::Sender<wire::FromNet>) {
        let mut current = self.current.lock();
        *current = Some((connection, sender));
        METRICS.control_connected.set(1);
    }

    /// Forgets the queue of `connection`, if it is still the current one. Answers whether it
    /// was.
    pub(crate) fn detach(&self, connection: u64) -> bool {
        let mut current = self.current.lock();
        if current.as_ref().is_some_and(|(id, _)| *id == connection) {
            *current = None;
            METRICS.control_connected.set(0);
            return true;
        }
        false
    }

    /// While another process of a hot upgrade may hold calls of a sandbox's SDK route, this one
    /// does not say that the route is drained: it cannot know.
    pub(crate) fn withhold_drains(&self, withhold: bool) {
        self.withholds_drains.store(withhold, Ordering::Release);
    }

    pub(crate) fn withholds_drains(&self) -> bool {
        self.withholds_drains.load(Ordering::Acquire)
    }

    /// Whether a management connection is open.
    pub fn is_connected(&self) -> bool {
        self.current.lock().is_some()
    }

    /// Queues `message` on the current connection. Answers whether it was queued: not when no
    /// connection is open or its queue is full.
    pub fn send(&self, message: wire::from_net::Message) -> bool {
        let sender = match &*self.current.lock() {
            Some((_, sender)) => sender.clone(),
            None => return false,
        };
        sender.try_send(envelope(message)).is_ok()
    }
}

/// A message from this process, with the channel's version.
pub(crate) fn envelope(message: wire::from_net::Message) -> wire::FromNet {
    wire::FromNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(message),
    }
}
