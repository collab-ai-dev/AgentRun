//! The file watches of the agent's clients: what a platform's watcher tells goes to the
//! connection that asked for it, and ends with that.

use agentrun_guest_wire::operations::{FileWatchEvent, FileWatchEventFrame, GuestFrame};
use tokio::sync::OwnedSemaphorePermit;

use crate::platform::FileWatcher;
use crate::writer::Outbox;

/// An open watch and its place among the agent's.
pub(crate) struct OpenWatch {
    pub(crate) watch_id: u64,
    pub(crate) watcher: Box<dyn FileWatcher>,
    pub(crate) place: OwnedSemaphorePermit,
}

/// Tells the changes of `watch` until its connection ends; the error that ended it before.
///
/// Each event waits for its place in the connection's queue, so a peer that reads slowly has the
/// system keep the changes, and where that loses some the watcher compares.
pub(crate) async fn tell(watch: OpenWatch, outbox: Outbox) -> std::io::Result<()> {
    let OpenWatch {
        watch_id,
        mut watcher,
        place,
    } = watch;
    let ended = loop {
        let changes = tokio::select! {
            changes = watcher.next() => changes,
            () = outbox.closed() => break Ok(()),
        };
        let changes = match changes {
            Ok(changes) => changes,
            Err(error) => break Err(error),
        };
        let mut is_closed = false;
        for change in changes {
            let frame = GuestFrame::FileWatchEvent(FileWatchEventFrame {
                event: FileWatchEvent {
                    kind: change.kind,
                    path: change.path,
                    watch_id,
                },
            });
            if outbox.send_control(&frame).await.is_err() {
                is_closed = true;
                break;
            }
        }
        if is_closed {
            break Ok(());
        }
    };
    // The system takes the watches of a large tree away for a while, and the place is free after.
    let _ = tokio::task::spawn_blocking(move || {
        drop(watcher);
        drop(place);
    })
    .await;
    ended
}
