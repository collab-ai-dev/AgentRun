//! The open tunnels by the owner they lead to, so that those of a node that was withdrawn from
//! the cell can end. A node somebody controls never ends them itself.

use std::sync::Arc;

use ahash::AHashMap;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

/// The tunnels of every owner.
#[derive(Debug, Default)]
pub struct OwnerStreams {
    owners: Mutex<Owners>,
}

#[derive(Debug, Default)]
struct Owners {
    /// The tunnels so far: no two have the same number, also when an owner left between them.
    opened: u64,
    /// What ends each tunnel, by owner and number.
    tunnels: AHashMap<Arc<str>, AHashMap<u64, CancellationToken>>,
}

impl OwnerStreams {
    /// Notes a tunnel to `origin` that `stop` ends, until the answer drops.
    pub fn open(self: &Arc<Self>, origin: &Arc<str>, stop: CancellationToken) -> OwnerStream {
        let mut owners = self.owners.lock();
        owners.opened += 1;
        let id = owners.opened;
        match owners.tunnels.get_mut(origin) {
            Some(tunnels) => {
                tunnels.insert(id, stop);
            }
            None => {
                owners
                    .tunnels
                    .insert(Arc::clone(origin), AHashMap::from([(id, stop)]));
            }
        }
        OwnerStream {
            streams: Arc::clone(self),
            origin: Arc::clone(origin),
            id,
        }
    }

    /// The owners some tunnel leads to.
    pub fn origins(&self) -> Vec<Arc<str>> {
        self.owners.lock().tunnels.keys().cloned().collect()
    }

    /// Ends every tunnel to `origin` and answers their number.
    pub fn end(&self, origin: &str) -> usize {
        let Some(tunnels) = self.owners.lock().tunnels.remove(origin) else {
            return 0;
        };
        for stop in tunnels.values() {
            stop.cancel();
        }
        tunnels.len()
    }
}

/// One tunnel in [`OwnerStreams`].
#[derive(Debug)]
pub struct OwnerStream {
    streams: Arc<OwnerStreams>,
    origin: Arc<str>,
    id: u64,
}

impl Drop for OwnerStream {
    fn drop(&mut self) {
        let mut owners = self.streams.owners.lock();
        if let Some(tunnels) = owners.tunnels.get_mut(&self.origin) {
            tunnels.remove(&self.id);
            if tunnels.is_empty() {
                owners.tunnels.remove(&self.origin);
            }
        }
    }
}

#[cfg(test)]
#[path = "streams.test.rs"]
mod tests;
