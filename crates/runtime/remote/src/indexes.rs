//! The room of the indexes of the disk chains that the process holds open.
//!
//! The index of a chain is as large as the runs of its layers are many, and one process holds
//! those of every disk and image that its node serves. An open takes room for the most that it may
//! hold at once, which its chain's document says, before it asks for a byte of the chain
//! ([`open_bytes`]). The open chain keeps what its index takes, until its backing goes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_layer_codec::open_bytes;
use parking_lot::{Condvar, Mutex};

use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;

/// How long an open waits for the opens before it, which hold more than they keep.
const WAIT: Duration = Duration::from_secs(5);

/// The room, shared by every chain of the process.
#[derive(Clone, Debug)]
pub struct ChainIndexes(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    most: u64,
    wait: Duration,
    taken: Mutex<Taken>,
    given_back: Condvar,
}

#[derive(Debug, Default)]
struct Taken {
    /// What the open chains keep.
    open: u64,
    /// The most that the opens which run may hold.
    opening: u64,
}

impl Default for ChainIndexes {
    fn default() -> Self {
        ChainIndexes::of(crate::bound::BoundSettings::default().chain_index_bytes())
    }
}

impl ChainIndexes {
    /// A room of `most` bytes.
    pub fn of(most: u64) -> Self {
        ChainIndexes::waiting(most, WAIT)
    }

    fn waiting(most: u64, wait: Duration) -> Self {
        ChainIndexes(Arc::new(Shared {
            most,
            wait,
            taken: Mutex::default(),
            given_back: Condvar::new(),
        }))
    }

    /// Room to open the chain of `document`. A chain that the whole room cannot hold is refused
    /// for good. One that finds the room taken waits where opens that run may give enough of it
    /// back, and is refused for now where the chains that stay open hold too much. Blocking.
    pub(crate) fn to_open(&self, document: &DiskChainDocument) -> Result<IndexRoom> {
        let (shared, wanted) = (&*self.0, open_bytes(document));
        let refused = |why: String, retryable| {
            METRICS.disk_chains_refused_total.inc();
            let layers = document.lowers.len();
            Err(RemoteError::refused(
                format!(
                    "opening the index of a disk chain of {layers} layers may take {wanted} \
                     bytes, {why}"
                ),
                retryable,
            ))
        };
        if wanted > shared.most {
            let why = format!(
                "above the {} that `remote.chain_index_mib` gives all chains together",
                shared.most
            );
            return refused(why, false);
        }
        let until = Instant::now() + shared.wait;
        let mut taken = shared.taken.lock();
        loop {
            let free = shared.most.saturating_sub(taken.open);
            if taken.opening.saturating_add(wanted) <= free {
                taken.opening += wanted;
                drop(taken);
                return Ok(IndexRoom {
                    indexes: self.clone(),
                    bytes: wanted,
                    is_open: false,
                });
            }
            if wanted > free || Instant::now() >= until {
                let (open, opening) = (taken.open, taken.opening);
                drop(taken);
                let why = format!(
                    "and of the {} that `remote.chain_index_mib` gives, open chains hold {open} \
                     and opens that run {opening}",
                    shared.most
                );
                return refused(why, true);
            }
            shared.given_back.wait_until(&mut taken, until);
        }
    }
}

/// The room that one chain's index has, given back with this.
#[derive(Debug)]
pub struct IndexRoom {
    indexes: ChainIndexes,
    bytes: u64,
    is_open: bool,
}

impl IndexRoom {
    /// The chain is open, and its index takes `bytes`: the rest goes back.
    pub(crate) fn opened(mut self, bytes: u64) -> Self {
        let shared = &*self.indexes.0;
        {
            let mut taken = shared.taken.lock();
            taken.opening = taken.opening.saturating_sub(self.bytes);
            taken.open = taken.open.saturating_add(bytes);
        }
        shared.given_back.notify_all();
        METRICS.disk_chain_index_bytes.add(signed(bytes));
        self.bytes = bytes;
        self.is_open = true;
        self
    }
}

impl Drop for IndexRoom {
    fn drop(&mut self) {
        let shared = &*self.indexes.0;
        {
            let mut taken = shared.taken.lock();
            let of = match self.is_open {
                true => &mut taken.open,
                false => &mut taken.opening,
            };
            *of = of.saturating_sub(self.bytes);
        }
        shared.given_back.notify_all();
        if self.is_open {
            METRICS.disk_chain_index_bytes.add(-signed(self.bytes));
        }
    }
}

fn signed(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "indexes.test.rs"]
mod tests;
