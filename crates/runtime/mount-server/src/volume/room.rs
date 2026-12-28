//! The room of a volume's cache: its bound, and the free space of its disk.

use std::time::{Duration, Instant};

use super::state::State;
use super::{Answer, Status, Volume, WRITE_BACK_LATEST};

/// How long a call waits for room in the cache before the guest is told to ask again.
const ROOM_WAIT: Duration = Duration::from_secs(3);

/// How long a disk may be almost full before a write fails for it.
pub(super) const FULL_AFTER: Duration = Duration::from_secs(300);

/// The free space the node keeps on the cache's disk: a twentieth of it, 10 GiB at most.
const KEPT_FREE_MOST: u64 = 10 << 30;

/// How long a look at the disk's free space holds.
const DISK_LOOK: Duration = Duration::from_millis(200);

/// The free space of the cache's disk.
#[derive(Debug, Default)]
pub(super) struct Disk {
    /// What is kept free; `None` is a twentieth of the disk, [`KEPT_FREE_MOST`] at most.
    pub(super) keep_free: Option<u64>,
    pub(super) looked: Option<Instant>,
    /// Since when it is below what is kept free.
    pub(super) full_since: Option<Instant>,
}

impl Volume {
    /// Drops clean files from the cache, least recently used first, while it holds more than
    /// `most` bytes. An owed file stays, and so does one a call works on, and one larger than a
    /// quarter of the bound that is being written: it would be fetched again for its next write.
    pub(super) fn evict(&self, state: &mut State, most: u64) {
        if state.cached <= most {
            return;
        }
        let mut excess = state.cached - most;
        let mut dropped = Vec::new();
        for id in state.clean.values() {
            let Some(node) = state.nodes.get(id) else {
                continue;
            };
            let growing = most > 0
                && node.held > self.cache_max / 4
                && node
                    .written
                    .is_some_and(|at| at.elapsed() < WRITE_BACK_LATEST);
            if node.pins > 0 || growing {
                continue;
            }
            dropped.push(*id);
            excess = excess.saturating_sub(node.held);
            if excess == 0 {
                break;
            }
        }
        for id in dropped {
            state.drop_blob(id);
        }
        let _ = self.save(state);
    }

    /// Waits until the cache has room for more bytes: the disk has more free space than the node
    /// keeps, and for bytes `owed` to the store, those that are owed are below the bound.
    pub(super) async fn room(&self, owed: bool) -> Answer<()> {
        let until = Instant::now() + ROOM_WAIT;
        loop {
            let progress = self.progress.notified();
            let mut progress = std::pin::pin!(progress);
            progress.as_mut().enable();
            let Some(status) = self.pressure(owed) else {
                return Ok(());
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(status);
            }
            let _ = tokio::time::timeout(left.min(DISK_LOOK), progress).await;
        }
    }

    /// Why the cache takes no more bytes now.
    fn pressure(&self, owed: bool) -> Option<Status> {
        if owed && self.state.lock().owed_bytes >= self.cache_max {
            return Some(Status::Jukebox);
        }
        if !self.disk_is_full(DISK_LOOK) {
            return None;
        }
        self.evict(&mut self.state.lock(), 0);
        if !self.disk_is_full(Duration::ZERO) {
            return None;
        }
        let since = self.disk.lock().full_since;
        Some(match since {
            Some(at) if at.elapsed() >= FULL_AFTER => Status::NoSpc,
            _ => Status::Jukebox,
        })
    }

    /// Whether the last look found the cache's disk almost full.
    pub(super) fn disk_was_full(&self) -> bool {
        self.disk.lock().full_since.is_some()
    }

    /// Whether the cache's disk has less free space than is kept, as a look of at most `age` ago
    /// saw it.
    fn disk_is_full(&self, age: Duration) -> bool {
        let mut disk = self.disk.lock();
        if disk.looked.is_some_and(|at| at.elapsed() < age) {
            return disk.full_since.is_some();
        }
        disk.looked = Some(Instant::now());
        let keep_free = disk.keep_free;
        let full = rustix::fs::statvfs(&self.cache).is_ok_and(|disk| {
            let kept = (disk.f_blocks * disk.f_frsize / 20).min(KEPT_FREE_MOST);
            disk.f_bavail * disk.f_frsize < keep_free.unwrap_or(kept)
        });
        if !full {
            disk.full_since = None;
        } else if disk.full_since.is_none() {
            tracing::warn!(session = %self.session, "the cache's disk is almost full: writes wait");
            disk.full_since = Some(Instant::now());
        }
        full
    }
}
