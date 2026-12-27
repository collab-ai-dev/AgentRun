//! The work on a toolkit image, one at a time: its fetch, or the proof of a file that the host's
//! last boot left.
//!
//! The first who needs an image that is not there does the work. The others wait for its end, each
//! no longer than its own deadline, and take its outcome: a failure ends all of them, so a fetch
//! that cannot succeed is not tried again by each in turn. One that gave up at its own deadline
//! says nothing of the image, and the next of them begins.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};

/// How the work on an image ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ended {
    /// The image is held.
    Held,
    /// It is not, and who waited is told why.
    Failed {
        /// The reason.
        reason: String,
        /// Whether another try may succeed.
        retryable: bool,
    },
    /// Its worker ran out of its own time, or did not end it.
    GaveUp,
}

#[derive(Debug, Default)]
struct Flight {
    ended: Mutex<Option<Ended>>,
    told: Condvar,
}

/// The turn of who asked for an image.
pub(super) enum Turn {
    /// The caller does the work.
    Works(Work),
    /// Another did it.
    Ended(Ended),
    /// Another still does it at the caller's deadline.
    TooLate,
}

/// The work on one image, which nobody else does until it ends.
pub(super) struct Work {
    path: PathBuf,
    flight: Arc<Flight>,
}

impl Work {
    /// Ends the work and tells who waits.
    pub(super) fn end(self, ended: Ended) {
        *self.flight.ended.lock() = Some(ended);
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        flights().lock().remove(&self.path);
        self.flight.ended.lock().get_or_insert(Ended::GaveUp);
        self.flight.told.notify_all();
    }
}

/// Takes the turn of the image `path`, waiting for another's work until `until`.
pub(super) fn join(path: &Path, until: Instant) -> Turn {
    let flight = {
        let mut flights = flights().lock();
        match flights.get(path) {
            Some(flight) => Arc::clone(flight),
            None => {
                let flight = Arc::new(Flight::default());
                flights.insert(path.to_owned(), Arc::clone(&flight));
                return Turn::Works(Work {
                    path: path.to_owned(),
                    flight,
                });
            }
        }
    };
    let mut ended = flight.ended.lock();
    loop {
        if let Some(ended) = &*ended {
            return Turn::Ended(ended.clone());
        }
        if flight.told.wait_until(&mut ended, until).timed_out() && ended.is_none() {
            return Turn::TooLate;
        }
    }
}

/// Whether work on the image `path` runs.
#[cfg(test)]
pub(super) fn is_flying(path: &Path) -> bool {
    flights().lock().contains_key(path)
}

fn flights() -> &'static Mutex<AHashMap<PathBuf, Arc<Flight>>> {
    static FLIGHTS: OnceLock<Mutex<AHashMap<PathBuf, Arc<Flight>>>> = OnceLock::new();
    FLIGHTS.get_or_init(|| Mutex::new(AHashMap::new()))
}

/// Images an earlier boot of the host left, whose bytes nobody has read since. An image is
/// renamed into place with no flush, so after a crash of the host its file may have its length
/// and not its bytes.
fn doubted() -> &'static Mutex<AHashSet<PathBuf>> {
    static DOUBTED: OnceLock<Mutex<AHashSet<PathBuf>>> = OnceLock::new();
    DOUBTED.get_or_init(|| Mutex::new(AHashSet::new()))
}

/// The bytes of the images `paths` are read before their next use.
pub(super) fn doubt(paths: impl IntoIterator<Item = PathBuf>) {
    doubted().lock().extend(paths);
}

/// Whether the bytes of the image `path` are still to be read.
pub(super) fn is_doubted(path: &Path) -> bool {
    doubted().lock().contains(path)
}

/// The file at `path` is the image it is named by, or there is none.
pub(super) fn settle(path: &Path) {
    doubted().lock().remove(path);
}

#[cfg(test)]
#[path = "toolkit_flights.test.rs"]
mod tests;
