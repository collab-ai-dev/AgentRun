//! The most a kept connection lives. A connection holds what its peer showed at its handshake, so
//! one that never ends would carry a certificate past its end and past the authority that signed
//! it.
//!
//! Each connection has a timer of its own. When it ends, the pool's next request to that peer goes
//! out on the old connection and tells the pool not to give it out again; the request after that
//! opens a new one. What the old connection carries goes on to its end. A request to a peer whose
//! connections are all young costs one load of an atomic.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use http::Request;
use http::uri::Authority;
use hyper_util::client::legacy::connect::capture_connection;
use parking_lot::Mutex;

use crate::metrics::METRICS;

/// The peers of one pool that a connection past its age leads to.
#[derive(Debug)]
pub(crate) struct Ages {
    most: Duration,
    /// Entries of `peers`, read by every request.
    old: AtomicUsize,
    peers: Mutex<Vec<Authority>>,
    drawn: AtomicU64,
    hasher: ahash::RandomState,
}

/// The timer of one connection; it goes with the connection.
#[derive(Debug)]
pub(crate) struct Timer(tokio::task::JoinHandle<()>);

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Ages {
    /// Connections live `most`, give or take a tenth, so that those opened together do not end
    /// together.
    pub(crate) fn new(most: Duration) -> Arc<Self> {
        Arc::new(Self {
            most,
            old: AtomicUsize::new(0),
            peers: Mutex::new(Vec::new()),
            drawn: AtomicU64::new(0),
            hasher: ahash::RandomState::new(),
        })
    }

    /// The age at which the next connection ends.
    fn draw(&self) -> Duration {
        let draw = self
            .hasher
            .hash_one(self.drawn.fetch_add(1, Ordering::Relaxed));
        // 900 to 1,100 thousandths.
        let share = u32::try_from(900 + draw % 201).unwrap_or(1_000);
        self.most.saturating_mul(share) / 1_000
    }

    /// Times a connection that `peer` just answered.
    pub(crate) fn time(self: &Arc<Self>, peer: Authority) -> Timer {
        let age = self.draw();
        let pool = Arc::downgrade(self);
        Timer(tokio::spawn(async move {
            tokio::time::sleep(age).await;
            if let Some(pool) = pool.upgrade() {
                pool.mark(peer);
            }
        }))
    }

    fn mark(&self, peer: Authority) {
        let mut peers = self.peers.lock();
        if !peers.contains(&peer) {
            peers.push(peer);
        }
        self.old.store(peers.len(), Ordering::Relaxed);
    }

    /// Whether `peer` was marked; it no longer is.
    fn take(&self, peer: &Authority) -> bool {
        let mut peers = self.peers.lock();
        let Some(at) = peers.iter().position(|marked| marked == peer) else {
            return false;
        };
        peers.swap_remove(at);
        self.old.store(peers.len(), Ordering::Relaxed);
        true
    }

    /// Before `request` goes to the pool: when its peer has a connection past its age, the
    /// connection that carries the request is not given out again.
    pub(crate) fn watch<B>(self: &Arc<Self>, request: &mut Request<B>) {
        if self.old.load(Ordering::Relaxed) == 0 {
            return;
        }
        let Some(peer) = request.uri().authority().cloned() else {
            return;
        };
        if !self.take(&peer) {
            return;
        }
        let mut carried = capture_connection(request);
        let pool = Arc::clone(self);
        tokio::spawn(async move {
            // The request may end before it has a connection: the next one tries again.
            match carried.wait_for_connection_metadata().await.as_ref() {
                Some(connection) => {
                    connection.poison();
                    METRICS.retired_total.inc();
                }
                None => pool.mark(peer),
            }
        });
    }
}

#[cfg(test)]
#[path = "age.test.rs"]
mod tests;
