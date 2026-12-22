//! Acquisition: the pressure of each request shape this replica places, at most
//! [`MAX_TRACKED_SHAPES`] of them, each forgotten after [`SHAPE_IDLE_MS`] idle. An untracked
//! shape is `suspect`, so a restart starts at `suspect`, and so does a new shape while the table
//! is full.

use agentrun_scheduling::{
    Census, MAX_TRACKED_SHAPES, Pressure, ResourceVector, SHAPE_IDLE_MS, ShapePressure, UnixMs,
};
use ahash::AHashMap;

/// The pressure of every tracked shape.
#[derive(Clone, Debug, Default)]
pub struct Acquisition {
    shapes: AHashMap<ResourceVector, ShapePressure>,
}

impl Acquisition {
    /// No shape tracked.
    pub fn new() -> Self {
        Acquisition::default()
    }

    /// How many shapes are tracked.
    pub fn len(&self) -> usize {
        self.shapes.len()
    }

    /// Whether no shape is tracked.
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    /// The pressure of `shape`; `suspect` when untracked.
    pub fn pressure(&self, shape: &ResourceVector) -> Pressure {
        self.shapes
            .get(shape)
            .map_or(Pressure::Suspect, ShapePressure::pressure)
    }

    /// Whether nothing says that room for `shape` is scarce; an untracked shape is not known to be
    /// calm.
    pub fn is_calm(&self, shape: &ResourceVector) -> bool {
        self.shapes.get(shape).is_some_and(ShapePressure::is_calm)
    }

    /// The state of `shape`; none for a new shape while the table is full. No tracked shape makes
    /// room for it: the one that would go may be the one under pressure.
    fn entry(&mut self, shape: &ResourceVector, now: UnixMs) -> Option<&mut ShapePressure> {
        if !self.shapes.contains_key(shape) {
            if self.shapes.len() >= MAX_TRACKED_SHAPES {
                return None;
            }
            self.shapes.insert(shape.clone(), ShapePressure::new(now));
        }
        self.shapes.get_mut(shape)
    }

    /// Observes a grant's census of `shape`; answers the pressure after it.
    pub fn observe(&mut self, shape: &ResourceVector, census: &Census, now: UnixMs) -> Pressure {
        self.entry(shape, now)
            .map_or(Pressure::Suspect, |state| state.observe(census, now))
    }

    /// Feeds the shape's capacity refusal average: 1 at a `capacity_unavailable`, 0 at a
    /// successful placement.
    pub fn feed(&mut self, shape: &ResourceVector, capacity_refused: bool, now: UnixMs) {
        if let Some(state) = self.entry(shape, now) {
            state.feed(capacity_refused, now);
        }
    }

    /// How many tracked shapes stand at each pressure.
    pub fn census(&self) -> [(Pressure, i64); 3] {
        let mut census = [
            (Pressure::Low, 0),
            (Pressure::Suspect, 0),
            (Pressure::High, 0),
        ];
        for state in self.shapes.values() {
            for (pressure, shapes) in &mut census {
                *shapes += i64::from(*pressure == state.pressure());
            }
        }
        census
    }

    /// Forgets shapes idle for [`SHAPE_IDLE_MS`].
    pub fn prune(&mut self, now: UnixMs) {
        self.shapes
            .retain(|_, pressure| now.since(pressure.last_seen()) < SHAPE_IDLE_MS);
    }
}

#[cfg(test)]
#[path = "acquisition.test.rs"]
mod tests;
