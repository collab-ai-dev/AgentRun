//! The bytes a guest's warm waited for, handed back to the read that warmed them.
//!
//! A guest's warm answers once its bytes arrive; a task writes its run to the sparse cache after,
//! or, where the write-behind room has no space, the run is never written and its flight goes at
//! once. Either way the read that warmed the bytes takes them from the flights it waited on,
//! which it holds until it has read: a held read made inside [`Delivered::serve`] answers from
//! them, and from the local classes for any part they do not hold, with no fetch and no wait. A
//! run withdrawn before the read copies it is never served; a frame's own check still runs on
//! every byte served.

use std::cell::RefCell;
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;

use crate::flight::Flight;

/// Flights a guest's warm waited on, each with its object, held until the read that warmed them
/// has read. Holds their runs' bytes as long as it lives: a read drops it once it has read.
#[derive(Debug, Default)]
pub struct Delivered {
    flights: Vec<(ObjectName, Arc<Flight>)>,
}

thread_local! {
    /// The flights the held reads of this thread take bytes from: those of the
    /// [`Delivered::serve`] running here.
    static SERVED: RefCell<Vec<(ObjectName, Arc<Flight>)>> = const { RefCell::new(Vec::new()) };
}

/// Hands a served set back to its [`Delivered`] when its read ends, a panic included.
struct Serving<'a> {
    flights: &'a mut Vec<(ObjectName, Arc<Flight>)>,
}

impl Drop for Serving<'_> {
    fn drop(&mut self) {
        SERVED.with(|served| {
            if let Ok(mut served) = served.try_borrow_mut() {
                std::mem::swap(&mut *served, self.flights);
            }
        });
    }
}

impl Delivered {
    /// Whether it holds no flight.
    pub fn is_empty(&self) -> bool {
        self.flights.is_empty()
    }

    /// The flights it holds.
    pub fn len(&self) -> usize {
        self.flights.len()
    }

    /// Takes in `other`'s flights.
    pub fn join(&mut self, other: Delivered) {
        for (name, flight) in other.flights {
            self.push(name, flight);
        }
    }

    /// Runs `read` on this thread with these bytes in reach of every held read of an object
    /// they belong to: a held read inside it that no complete local object answers takes them,
    /// and the cache's for any part they do not hold.
    pub fn serve<R>(&mut self, read: impl FnOnce() -> R) -> R {
        let entered = SERVED.with(|served| match served.try_borrow_mut() {
            Ok(mut served) => {
                std::mem::swap(&mut *served, &mut self.flights);
                true
            }
            Err(_) => false,
        });
        if !entered {
            return read();
        }
        let _serving = Serving {
            flights: &mut self.flights,
        };
        read()
    }

    /// Holds `flight` of object `name`, once.
    pub(crate) fn push(&mut self, name: ObjectName, flight: Arc<Flight>) {
        if !self
            .flights
            .iter()
            .any(|(_, held)| held.id() == flight.id())
        {
            self.flights.push((name, flight));
        }
    }

    /// Whether a flight it holds, not withdrawn, fetches `chunk` of object `name`.
    pub(crate) fn fetches(&self, name: &ObjectName, chunk: u64) -> bool {
        self.flights.iter().any(|(held, flight)| {
            held == name && flight.run().contains(&chunk) && !flight.is_withdrawn()
        })
    }
}

/// Runs `read` over the flights of object `name` this thread serves; `None` where it serves none.
pub(crate) fn served<R>(name: &ObjectName, read: impl FnOnce(&[&Arc<Flight>]) -> R) -> Option<R> {
    SERVED.with(|served| {
        let served = served.try_borrow().ok()?;
        if !served.iter().any(|(held, _)| held == name) {
            return None;
        }
        let flights: Vec<&Arc<Flight>> = served
            .iter()
            .filter(|(held, _)| held == name)
            .map(|(_, flight)| flight)
            .collect();
        Some(read(&flights))
    })
}

#[cfg(test)]
#[path = "delivered.test.rs"]
mod tests;
