//! The signal that something the node reports moved: room held or offered, warm stock, tickets,
//! host pressure, the drain. The placement actor offers freed room on it, and the publisher
//! states the node again; both read what moved themselves, so any number of moves between two
//! looks is one.

use std::sync::Arc;

use tokio::sync::watch;

/// The node's signal of moves; every copy is the same signal.
#[derive(Clone, Debug)]
pub struct Moves {
    count: Arc<watch::Sender<u64>>,
}

impl Default for Moves {
    fn default() -> Self {
        Moves {
            count: Arc::new(watch::Sender::new(0)),
        }
    }
}

impl Moves {
    /// Something moved. It never waits, so it may be called under a lock.
    pub fn note(&self) {
        self.count
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// A receiver that sees every move from now on, those before it as one.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.count.subscribe()
    }
}
