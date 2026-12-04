//! The population of a run: how many samples each cell takes.

use serde::Serialize;

/// The samples a run takes in each cell. A cell is one measured configuration of a case (one
/// operation over one buffer size, for example); its samples are timed one by one after its
/// unmeasured warmup rounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Population {
    /// Measured samples in each cell; at least 1.
    pub(crate) samples: u32,
    /// Unmeasured rounds before each cell's samples.
    pub(crate) warmup: u32,
}
