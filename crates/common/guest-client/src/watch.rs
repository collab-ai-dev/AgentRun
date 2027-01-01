//! The events of a file watch.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_guest_wire::operations::FileWatchEvent;
use tokio::sync::mpsc;

/// What the task that reads keeps for a watch.
#[derive(Debug)]
pub(crate) struct Watch {
    events: mpsc::Sender<FileWatchEvent>,
    behind: Arc<AtomicBool>,
}

impl Watch {
    /// A watch that holds `most` events for its caller.
    pub(crate) fn new(watch_id: u64, most: usize) -> (Watch, WatchStream) {
        let (events, taken) = mpsc::channel(most.max(1));
        let behind = Arc::new(AtomicBool::new(false));
        let watch = Watch {
            events,
            behind: Arc::clone(&behind),
        };
        let stream = WatchStream {
            watch_id,
            events: taken,
            behind,
        };
        (watch, stream)
    }

    /// Hands `event` over; answers whether the watch goes on.
    pub(crate) fn deliver(&self, event: FileWatchEvent) -> bool {
        match self.events.try_send(event) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.behind.store(true, Ordering::Release);
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }
}

/// A watch's events.
#[derive(Debug)]
pub struct WatchStream {
    watch_id: u64,
    events: mpsc::Receiver<FileWatchEvent>,
    behind: Arc<AtomicBool>,
}

impl WatchStream {
    /// The next event; `None` once the watch or the connection ended, or its caller fell
    /// [`behind`](WatchStream::behind).
    pub async fn next(&mut self) -> Option<FileWatchEvent> {
        self.events.recv().await
    }

    /// Whether events were lost because they came faster than they were taken.
    pub fn behind(&self) -> bool {
        self.behind.load(Ordering::Acquire)
    }

    /// The watch's ID.
    pub fn watch_id(&self) -> u64 {
        self.watch_id
    }
}
