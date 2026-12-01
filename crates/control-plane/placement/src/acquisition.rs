//! Acquisition: the pressure of each request shape this replica places, at most
//! [`MAX_TRACKED_SHAPES`] of them, each forgotten after [`SHAPE_IDLE_MS`] idle. An untracked
//! shape is `suspect`, so a restart starts at `suspect`.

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

    fn entry(&mut self, shape: &ResourceVector, now: UnixMs) -> &mut ShapePressure {
        if !self.shapes.contains_key(shape) && self.shapes.len() >= MAX_TRACKED_SHAPES {
            // The shape seen least recently makes room.
            if let Some(oldest) = self
                .shapes
                .iter()
                .min_by_key(|(_, pressure)| pressure.last_seen())
                .map(|(shape, _)| shape.clone())
            {
                self.shapes.remove(&oldest);
            }
        }
        self.shapes
            .entry(shape.clone())
            .or_insert_with(|| ShapePressure::new(now))
    }

    /// Observes a grant's census of `shape`; answers the pressure after it.
    pub fn observe(&mut self, shape: &ResourceVector, census: &Census, now: UnixMs) -> Pressure {
        self.entry(shape, now).observe(census, now)
    }

    /// Feeds the shape's capacity refusal average: 1 at a `capacity_unavailable`, 0 at a
    /// successful placement.
    pub fn feed(&mut self, shape: &ResourceVector, capacity_refused: bool, now: UnixMs) {
        self.entry(shape, now).feed(capacity_refused, now);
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
