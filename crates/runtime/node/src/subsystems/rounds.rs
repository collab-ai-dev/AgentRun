//! The orders of a running handoff's rounds, which the remote process encodes into the node's
//! publication store (the `round` and `stop` publication steps), and the checks the control
//! process makes of that store before a round.
//!
//! Each round is one more generation of a memory chain named for the handoff's checkpoint, over
//! the round before. A booted guest's first round is a seed; any other guest's first round lies
//! over the chain its memory stood on when its record of written pages started, which the store
//! must hold whole. The stop's capture is encoded over the last round when its checkpoint is
//! published.

use std::path::{Path, PathBuf};

use agentrun_artifact_format::Region;
use agentrun_error::BoxError;
use agentrun_identity::{ChainIdentity, ContentDigest};
use agentrun_publication::store::PublicationStore;
use agentrun_publication::{Compression, MemoryImage, RoundOrder, StopOrder};

use super::planes::{EncodedRound, RoundEncode, StopEncode};

/// The file a backend writes a round's pages into, at their image offsets, in the round's
/// directory.
pub use agentrun_chains::round_owned::ROUND_MEMORY_FILE as ROUND_MEMORY;

/// The directory of the node's publication store under its artifact root.
const PUBLISHED_DIR: &str = "published";

/// The directory whose filesystem the start probes for holes in place of `dir`: `dir` itself, or,
/// before the node's first capture makes it, its nearest existing ancestor, where that capture
/// will make it.
fn holes_probe_dir(dir: &Path) -> &Path {
    dir.ancestors().find(|path| path.is_dir()).unwrap_or(dir)
}

/// The orders of a running handoff's rounds, into the node's publication store.
#[derive(Clone, Debug)]
pub struct RoundEncoder {
    store: PathBuf,
    memory: Compression,
    disk: Compression,
    producer: String,
}

impl RoundEncoder {
    /// The orders into the publication store under `artifact_root`, storing a round's pages
    /// under `memory` and the root's layers under `disk`.
    pub fn new(artifact_root: &Path, memory: Compression, disk: Compression) -> Self {
        RoundEncoder {
            store: artifact_root.join(PUBLISHED_DIR),
            memory,
            disk,
            producer: format!("agentrun-node {}", env!("CARGO_PKG_VERSION")),
        }
    }

    /// Says at start whether the filesystem of `dir`, where the rounds' files lie, shows a
    /// file's holes page by page. A round whose backend names the pages it copied needs no such
    /// filesystem; one whose backend names none extends the chain only on one.
    pub fn report_holes(dir: &Path) {
        let dir = holes_probe_dir(dir);
        match agentrun_publication::memory::shows_holes(dir) {
            Ok(true) => {
                tracing::debug!(dir = %dir.display(), "the rounds' filesystem shows holes page by page");
            }
            Ok(false) => tracing::info!(
                dir = %dir.display(),
                "the rounds' filesystem shows no holes page by page: a round extends its chain only where its backend names the pages it copied"
            ),
            Err(error) => tracing::warn!(
                dir = %dir.display(),
                %error,
                "the rounds' filesystem could not be probed for holes: a round extends its chain only where its backend names the pages it copied"
            ),
        }
    }

    /// The encoder of the node `settings` describe.
    pub fn of(settings: &crate::settings::EngineSettings) -> Self {
        let root = settings
            .artifact_root
            .clone()
            .unwrap_or_else(|| settings.data_dir.join("artifacts"));
        RoundEncoder::new(
            &root,
            settings.memory_object_compression,
            settings.rootfs.compression,
        )
    }

    /// Whether the store holds `chain` whole, with room for a round and the stop over it: a
    /// guest whose memory stands on it lays its first round over it.
    pub fn holds(&self, chain: ChainIdentity) -> bool {
        let held = PublicationStore::open(&self.store)
            .and_then(|store| agentrun_publication::memory::holds_whole(&store, chain, 2));
        match held {
            Ok(held) => held,
            Err(error) => {
                tracing::debug!(%chain, %error, "a chain's objects could not be counted");
                false
            }
        }
    }

    /// The `round` step of `round`: its pages over its parent, and the root's chain at its cut.
    pub fn order(&self, round: &RoundEncode<'_>) -> RoundOrder {
        RoundOrder {
            artifact_id: round.artifact,
            round: round.round,
            dir: round.dir.to_path_buf(),
            parent: round
                .parent
                .map(|parent| ChainIdentity::from_bytes(*parent.as_bytes())),
            lineage: round.lineage,
            root_cut: round.root_cut.map(|cut| cut.sealed.as_path().to_path_buf()),
            memory_compression: self.memory,
            disk_compression: self.disk,
        }
    }

    /// The `stop` step of `stop`: the capture's diff over the rounds' chain.
    pub fn stop_order(&self, stop: &StopEncode<'_>) -> StopOrder {
        StopOrder {
            artifact_id: stop.artifact,
            dir: stop.dir.to_path_buf(),
            image: MemoryImage {
                image: stop.layout.image.clone(),
                state: stop.layout.state.clone(),
                page_size: stop.layout.page_size,
                regions: stop
                    .layout
                    .regions
                    .iter()
                    .map(|(guest_base, len)| Region {
                        guest_base: *guest_base,
                        len: *len,
                    })
                    .collect(),
                backend: stop.layout.backend.clone(),
                snapshot_format: stop.layout.snapshot_format.clone(),
                cpu_template: stop.cpu_template.to_owned(),
                compression: self.memory,
            },
            parent: stop.parent,
        }
    }

    /// Encodes one round here, as the remote process's `round` step does.
    pub fn encode(&self, round: &RoundEncode<'_>) -> Result<EncodedRound, BoxError> {
        let store = PublicationStore::open(&self.store).map_err(BoxError::new)?;
        let encoded = agentrun_publication::rounds::encode_round(
            &store,
            &self.order(round),
            &self.producer,
            &agentrun_publication::Stop::new(),
        )
        .map_err(BoxError::new)?;
        Ok(EncodedRound {
            memory_chain: ContentDigest::from_bytes(*encoded.memory_chain.as_bytes()),
            rootfs_chain: encoded.rootfs_chain,
        })
    }

    /// Encodes the held capture taken after the rounds here, as the remote process's `stop`
    /// step does; answers the chain.
    pub fn encode_stop(&self, stop: &StopEncode<'_>) -> Result<ChainIdentity, BoxError> {
        let store = PublicationStore::open(&self.store).map_err(BoxError::new)?;
        agentrun_publication::rounds::encode_stop(
            &store,
            &self.stop_order(stop),
            &self.producer,
            &agentrun_publication::Stop::new(),
        )
        .map_err(BoxError::new)
    }
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
