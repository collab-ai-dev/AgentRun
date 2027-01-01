//! The documents of the memory chains that this process read last.
//!
//! The plan of one restore reads the document of its chain several times, and that of every template
//! the cell pushed here. A document is named by what it says, so one that was decoded and checked once
//! stays right. Whether the node holds it still is asked of its file each time.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use agentrun_artifact_format::{MemoryChainDocument, ObjectName};
use agentrun_identity::{ChainIdentity, ObjectDigest};
use ahash::AHashMap;
use parking_lot::Mutex;

/// The documents kept at most, and the bytes of their texts: the oldest go first.
const MOST: usize = 256;
const MOST_BYTES: usize = 16 << 20;

/// A memory chain's document: its canonical text and what it says.
#[derive(Debug)]
pub(crate) struct ChainDocument {
    pub(crate) manifest: String,
    pub(crate) document: MemoryChainDocument,
}

#[derive(Debug, Default)]
struct Kept {
    chains: AHashMap<ChainIdentity, Arc<ChainDocument>>,
    order: VecDeque<ChainIdentity>,
    bytes: usize,
}

/// The documents kept.
#[derive(Debug, Default)]
pub(crate) struct KeptChains(Mutex<Kept>);

impl KeptChains {
    /// The document of `chain`, where one of the directories `dirs` holds it whole.
    pub(crate) fn read(
        &self,
        dirs: &[PathBuf],
        chain: ChainIdentity,
    ) -> Option<Arc<ChainDocument>> {
        let name = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes())).to_string();
        let kept = self.0.lock().chains.get(&chain).map(Arc::clone);
        if let Some(kept) = kept {
            let length = u64::try_from(kept.manifest.len()).ok()?;
            let is_held = |dir: &PathBuf| {
                std::fs::metadata(dir.join(&name)).is_ok_and(|meta| meta.len() == length)
            };
            return dirs.iter().any(is_held).then_some(kept);
        }
        let bytes = (dirs.iter()).find_map(|dir| std::fs::read(dir.join(&name)).ok())?;
        let frozen = MemoryChainDocument::decode(&bytes).ok()?;
        if frozen.identity() != chain {
            return None;
        }
        let (document, _) = frozen.into_parts();
        let read = Arc::new(ChainDocument {
            manifest: String::from_utf8(bytes).ok()?,
            document,
        });
        self.keep(chain, &read);
        Some(read)
    }

    fn keep(&self, chain: ChainIdentity, read: &Arc<ChainDocument>) {
        let mut kept = self.0.lock();
        if kept.chains.insert(chain, Arc::clone(read)).is_some() {
            return;
        }
        kept.order.push_back(chain);
        kept.bytes += read.manifest.len();
        while (kept.order.len() > MOST || kept.bytes > MOST_BYTES)
            && let Some(oldest) = kept.order.pop_front()
        {
            if let Some(gone) = kept.chains.remove(&oldest) {
                kept.bytes = kept.bytes.saturating_sub(gone.manifest.len());
            }
        }
    }
}

#[cfg(test)]
#[path = "kept_chains.test.rs"]
mod tests;
