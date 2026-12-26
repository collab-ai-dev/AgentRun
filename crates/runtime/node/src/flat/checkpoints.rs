//! Which checkpoints the images of the flat memory catalog are the memory of.
//!
//! An image names the chain it was made of, and placement knows a checkpoint by its artifact. A
//! restore on this node knows both, and leaves the pair here: a node then says of an image it
//! made for a checkpoint another node sealed that it holds that checkpoint's memory. Nothing is
//! kept over a restart: the next restore says it again.

use agentrun_identity::{ArtifactId, ChainIdentity};
use ahash::AHashMap;
use parking_lot::Mutex;

/// The checkpoints remembered. Past it the one restored longest ago goes.
const KEPT: usize = 256;

#[derive(Debug, Default)]
struct State {
    restores: u64,
    chains: AHashMap<ArtifactId, (ChainIdentity, u64)>,
}

/// The memory chains of the checkpoints restored here lately.
#[derive(Debug, Default)]
pub(crate) struct CheckpointChains(Mutex<State>);

impl CheckpointChains {
    /// A restore of `artifact`, whose memory chain is `chain`.
    pub(crate) fn note(&self, artifact: ArtifactId, chain: ChainIdentity) {
        let mut state = self.0.lock();
        state.restores += 1;
        let restored = state.restores;
        state.chains.insert(artifact, (chain, restored));
        if state.chains.len() > KEPT
            && let Some(oldest) = state
                .chains
                .iter()
                .min_by_key(|(_, (_, restored))| *restored)
                .map(|(artifact, _)| *artifact)
        {
            state.chains.remove(&oldest);
        }
    }

    /// The checkpoint with `chain` that was restored last.
    pub(crate) fn restored_of(&self, chain: &ChainIdentity) -> Option<ArtifactId> {
        let state = self.0.lock();
        let of_chain = state.chains.iter().filter(|(_, (of, _))| of == chain);
        of_chain
            .max_by_key(|(_, (_, restored))| *restored)
            .map(|(artifact, _)| *artifact)
    }

    /// The checkpoints and their chains, the one restored last first.
    pub(crate) fn recent(&self) -> Vec<(ArtifactId, ChainIdentity)> {
        let state = self.0.lock();
        let mut chains: Vec<_> = state
            .chains
            .iter()
            .map(|(artifact, (chain, restored))| (*restored, *artifact, *chain))
            .collect();
        chains.sort_unstable_by_key(|(restored, _, _)| std::cmp::Reverse(*restored));
        chains
            .into_iter()
            .map(|(_, artifact, chain)| (artifact, chain))
            .collect()
    }
}

#[cfg(test)]
#[path = "checkpoints.test.rs"]
mod tests;
