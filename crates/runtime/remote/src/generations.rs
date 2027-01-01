//! The generations of the memory chains that the process serves, each decoded once: its bitmaps, their
//! ranks and its frame index, with the frames it keeps.
//!
//! Chains share generations: a whole chain and its parts, the part of a device and the base below
//! it, every checkpoint of one template. So what is shared is the generation and not the chain. Its
//! key is all that a document says of it (its objects' names and sizes, its counts, its codec) and
//! the image's pages. Whoever needs one that another decodes now waits for that; a generation lasts
//! as long as a chain over it is open.

use std::sync::{Arc, OnceLock};

use agentrun_artifact_format::{Generation, MemoryChainDocument};
use agentrun_pager::{DecodedGeneration, WeakGeneration};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;

/// What a decoded generation follows from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    pages: u64,
    generation: Generation,
}

/// A decode that runs, and what it made once it is over; none where it failed.
type Turn = OnceLock<Option<DecodedGeneration>>;

#[derive(Debug)]
enum Slot {
    Decoding(Arc<Turn>),
    Held {
        generation: WeakGeneration,
        /// The bytes of its bitmaps.
        bytes: u64,
    },
}

impl Slot {
    fn of(generation: &DecodedGeneration) -> Self {
        Slot::Held {
            generation: generation.downgrade(),
            bytes: generation.bitmap_bytes(),
        }
    }
}

/// The process's table of decoded generations.
#[derive(Debug, Default)]
pub struct Generations {
    held: Mutex<AHashMap<Key, Slot>>,
}

/// The turns that one open took. However it ends, a panic included, whoever waits for them goes on.
struct Turns<'a> {
    table: &'a Generations,
    taken: Vec<(Key, Arc<Turn>)>,
}

impl Drop for Turns<'_> {
    fn drop(&mut self) {
        let mut held = self.table.held.lock();
        for (key, turn) in &self.taken {
            if turn.set(None).is_ok() {
                held.remove(key);
            }
        }
    }
}

impl Generations {
    /// The generations of `document`, base first. `decode` makes those that nobody has and nobody
    /// makes now, asked for all at once; one that another open failed to make is made here, beside
    /// whoever else does so. Blocking.
    pub fn of(
        &self,
        document: &MemoryChainDocument,
        decode: impl Fn(&[&Generation]) -> Result<Vec<DecodedGeneration>>,
    ) -> Result<Vec<DecodedGeneration>> {
        let pages = document.total_pages();
        let keys = document.generations.iter().map(|generation| Key {
            pages,
            generation: generation.clone(),
        });
        let mut found: Vec<(Key, Option<DecodedGeneration>)> =
            keys.map(|key| (key, None)).collect();
        let mut turns = Turns {
            table: self,
            taken: Vec::new(),
        };
        let mut others: Vec<(usize, Arc<Turn>)> = Vec::new();
        {
            let mut held = self.held.lock();
            for (at, (key, found)) in found.iter_mut().enumerate() {
                match held.get(key) {
                    Some(Slot::Decoding(turn)) => {
                        others.push((at, Arc::clone(turn)));
                        continue;
                    }
                    Some(Slot::Held { generation, .. }) => *found = generation.upgrade(),
                    None => {}
                }
                if found.is_none() {
                    let turn = Arc::new(Turn::new());
                    held.insert(key.clone(), Slot::Decoding(Arc::clone(&turn)));
                    turns.taken.push((key.clone(), turn));
                }
            }
        }
        if !turns.taken.is_empty() {
            let asked: Vec<&Generation> =
                turns.taken.iter().map(|(key, _)| &key.generation).collect();
            let made = Generations::made(decode(&asked)?, asked.len())?;
            self.keep(&turns.taken, &made);
            for ((key, _), made) in turns.taken.iter().zip(made) {
                if let Some((_, found)) = found
                    .iter_mut()
                    .find(|(other, found)| found.is_none() && other == key)
                {
                    *found = Some(made);
                }
            }
        }
        // What this open makes is there for the others before it waits for theirs, so no two wait
        // for each other.
        for (at, turn) in others {
            if let Some((_, found)) = found.get_mut(at) {
                *found = turn.wait().clone();
            }
        }
        let lacking: Vec<&Generation> = found
            .iter()
            .filter(|(_, found)| found.is_none())
            .map(|(key, _)| &key.generation)
            .collect();
        let mut again = Vec::new().into_iter();
        if !lacking.is_empty() {
            again = Generations::made(decode(&lacking)?, lacking.len())?.into_iter();
        }
        let mut all = Vec::with_capacity(found.len());
        for (key, found) in found {
            if let Some(generation) = found {
                all.push(generation);
            } else if let Some(generation) = again.next() {
                let mut held = self.held.lock();
                held.entry(key).or_insert_with(|| Slot::of(&generation));
                all.push(generation);
            }
        }
        Ok(all)
    }

    fn made(made: Vec<DecodedGeneration>, asked: usize) -> Result<Vec<DecodedGeneration>> {
        if made.len() != asked {
            return Err(RemoteError::refused(
                "a chain's generations were answered short",
                true,
            ));
        }
        METRICS.memory_generations_decoded_total.add(asked as u64);
        Ok(made)
    }

    /// Files what was made in `turns` and tells whoever waits.
    fn keep(&self, turns: &[(Key, Arc<Turn>)], made: &[DecodedGeneration]) {
        let mut held = self.held.lock();
        for ((key, turn), made) in turns.iter().zip(made) {
            held.insert(key.clone(), Slot::of(made));
            let _ = turn.set(Some(made.clone()));
        }
        Generations::sweep_held(&mut held);
    }

    /// Lets go of the generations that no chain is over any more, and states what is left.
    pub fn sweep(&self) {
        Generations::sweep_held(&mut self.held.lock());
    }

    fn sweep_held(held: &mut AHashMap<Key, Slot>) {
        let mut bitmaps = 0;
        let mut count = 0;
        held.retain(|_, slot| match slot {
            Slot::Decoding(_) => true,
            Slot::Held { generation, bytes } => {
                let stays = generation.upgrade().is_some();
                if stays {
                    bitmaps += *bytes;
                    count += 1;
                }
                stays
            }
        });
        METRICS.memory_generations.set(count);
        METRICS
            .memory_generation_bitmap_bytes
            .set(i64::try_from(bitmaps).unwrap_or(i64::MAX));
    }

    /// The generations in the table, those being decoded among them.
    pub fn len(&self) -> usize {
        self.held.lock().len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
#[path = "generations.test.rs"]
mod tests;
