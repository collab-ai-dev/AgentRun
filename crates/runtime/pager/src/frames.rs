//! A compressed generation's kept frames: its last decoded frames, oldest out first, shared by
//! every reader of the generation. A lookup or an insert holds the lock for that alone, never
//! across a fetch or a decode.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use agentrun_layer_codec::{BlockKey, Decoded, DecodedBlocks};

/// The decoded frames each compressed generation keeps.
pub const DECODED_FRAMES_PER_GENERATION: usize = 8;

/// A generation's last decoded frames.
pub struct GenerationFrames {
    capacity: usize,
    frames: RwLock<VecDeque<(BlockKey, Arc<Decoded>)>>,
}

impl GenerationFrames {
    /// Frames that keep [`DECODED_FRAMES_PER_GENERATION`].
    pub fn new() -> Self {
        GenerationFrames::keeping(DECODED_FRAMES_PER_GENERATION)
    }

    /// Frames that keep `capacity` (a test's, or a one-pass reader's).
    pub fn keeping(capacity: usize) -> Self {
        GenerationFrames {
            capacity,
            frames: RwLock::new(VecDeque::with_capacity(capacity)),
        }
    }

    /// The frames kept now.
    pub fn len(&self) -> usize {
        self.frames
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether no frame is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for GenerationFrames {
    fn default() -> Self {
        GenerationFrames::new()
    }
}

impl fmt::Debug for GenerationFrames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GenerationFrames")
            .field("capacity", &self.capacity)
            .field("kept", &self.len())
            .finish()
    }
}

impl DecodedBlocks for GenerationFrames {
    fn get(&self, key: &BlockKey) -> Option<Arc<Decoded>> {
        let frames = self.frames.read().unwrap_or_else(PoisonError::into_inner);
        frames
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, block)| Arc::clone(block))
    }

    fn insert(&self, key: &BlockKey, block: &Arc<Decoded>) {
        if self.capacity == 0 {
            return;
        }
        let evicted = {
            let mut frames = self.frames.write().unwrap_or_else(PoisonError::into_inner);
            if frames.iter().any(|(k, _)| k == key) {
                return;
            }
            // One insert past the capacity lets one frame go: no allocation for it.
            let evicted = (frames.len() >= self.capacity)
                .then(|| frames.pop_front())
                .flatten();
            frames.push_back((*key, Arc::clone(block)));
            evicted
        };
        // Blocks go back to the pool outside the lock.
        drop(evicted);
    }

    fn contains(&self, key: &BlockKey) -> bool {
        let frames = self.frames.read().unwrap_or_else(PoisonError::into_inner);
        frames.iter().any(|(k, _)| k == key)
    }
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
