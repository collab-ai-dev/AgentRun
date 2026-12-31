//! A compressed generation's kept frames: its last decoded frames, oldest out first, shared by
//! every reader of the generation. A lookup or an insert holds the lock for that alone, never
//! across a fetch or a decode.
//!
//! Guests of one restore fault the same pages in the same order, so several readers come to have
//! the bytes of one frame at a time. One of them decodes it ([`GenerationFrames::decoded_once`]);
//! the others wait for that, which takes no longer than a decode of their own.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use agentrun_layer_codec::{BlockKey, Decoded, DecodedBlocks};
use parking_lot::Mutex;

/// The decoded frames each compressed generation keeps.
pub const DECODED_FRAMES_PER_GENERATION: usize = 8;

/// A decode that runs, and its frame once it is over; none where it failed.
type Turn = OnceLock<Option<Arc<Decoded>>>;

/// A generation's last decoded frames.
pub struct GenerationFrames {
    capacity: usize,
    frames: RwLock<VecDeque<(BlockKey, Arc<Decoded>)>>,
    /// The frames being decoded: as many as readers decode at once.
    turns: Mutex<Vec<(BlockKey, Arc<Turn>)>>,
}

/// Ends a turn however its decode ended, a panic included: whoever waits goes on.
struct Over<'a> {
    frames: &'a GenerationFrames,
    turn: &'a Arc<Turn>,
}

impl Drop for Over<'_> {
    fn drop(&mut self) {
        let _ = self.turn.set(None);
        let mut turns = self.frames.turns.lock();
        turns.retain(|(_, turn)| !Arc::ptr_eq(turn, self.turn));
    }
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
            turns: Mutex::new(Vec::new()),
        }
    }

    /// The frame `key`, which `decode` makes where nobody has it and nobody else makes it now, and
    /// whether this call decoded it. A reader that `waits` waits for another's decode; one that
    /// does not, and one whose wait ended with that decode's failure, decodes for itself.
    pub fn decoded_once<E>(
        &self,
        key: &BlockKey,
        waits: bool,
        decode: impl Fn() -> Result<Arc<Decoded>, E>,
    ) -> Result<(Arc<Decoded>, bool), E> {
        let (turn, is_mine) = {
            let mut turns = self.turns.lock();
            // A turn ends after its frame is kept, so a frame is never missed between the two.
            if let Some(kept) = self.get(key) {
                return Ok((kept, false));
            }
            match turns.iter().find(|(running, _)| running == key) {
                Some((_, turn)) => (Arc::clone(turn), false),
                None => {
                    let turn = Arc::new(Turn::new());
                    turns.push((*key, Arc::clone(&turn)));
                    (turn, true)
                }
            }
        };
        let _over = is_mine.then(|| Over {
            frames: self,
            turn: &turn,
        });
        if !is_mine
            && waits
            && let Some(frame) = turn.wait()
        {
            return Ok((Arc::clone(frame), false));
        }
        let frame = decode()?;
        self.insert(key, &frame);
        if is_mine {
            let _ = turn.set(Some(Arc::clone(&frame)));
        }
        Ok((frame, true))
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
