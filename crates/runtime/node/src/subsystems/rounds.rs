//! The encode of a running handoff's rounds into the node's publication store.
//!
//! Each round is one more generation of a memory chain named for the handoff's checkpoint, over
//! the round before. A guest's first round holds every page it wrote since it booted, so it is a
//! seed: each page it did not copy reads as zero. A round owns the runs its backend names beside
//! its file; a backend that names none owns the file's data runs, which only a filesystem that
//! shows holes page by page can say. The root's chain at the round's cut is encoded
//! beside it, each sealed delta once. The stop's capture is encoded over the last round when its
//! checkpoint is published.

use std::path::{Path, PathBuf};

use agentrun_chains::DiskChain;
use agentrun_cow::delta::ParentKind;
use agentrun_error::BoxError;
use agentrun_identity::{ChainIdentity, ContentDigest};
use agentrun_publication::Compression;
use agentrun_publication::disk::{DiskEncoder, LocalBase};
use agentrun_publication::memory::{GenerationOver, encode_over};
use agentrun_publication::store::PublicationStore;

use agentrun_artifact_format::{Region, VmmIdentity};

use super::planes::{EncodedRound, RoundEncode, StopEncode};

/// The file a backend writes a round's pages into, at their image offsets, in the round's
/// directory.
pub use agentrun_vmm_driver::round_owned::ROUND_MEMORY_FILE as ROUND_MEMORY;

/// The directory of the node's publication store under its artifact root.
const PUBLISHED_DIR: &str = "published";

/// Encodes a running handoff's rounds into the node's publication store.
#[derive(Clone, Debug)]
pub struct RoundEncoder {
    store: PathBuf,
    memory: Compression,
    disk: Compression,
    producer: String,
}

impl RoundEncoder {
    /// An encoder into the publication store under `artifact_root`, storing a round's pages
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

    /// Encodes one round: its pages as one more generation over the round before (a seed at
    /// the first), leaving a generation for the stop; and the root's chain at the round's cut.
    pub fn encode(&self, round: &RoundEncode<'_>) -> Result<EncodedRound, BoxError> {
        let store = PublicationStore::open(&self.store).map_err(BoxError::new)?;
        let stop = agentrun_publication::Stop::new();
        let owned = agentrun_vmm_driver::round_owned::read_owned(round.dir).map_err(|error| {
            BoxError::new(crate::error::EngineError::Io {
                what: "read a round's owned runs",
                path: round.dir.to_path_buf(),
                error,
                location: snafu::location!(),
            })
        })?;
        let memory = encode_over(
            &store,
            &GenerationOver {
                file: &round.dir.join(ROUND_MEMORY),
                parent: round
                    .parent
                    .map(|parent| ChainIdentity::from_bytes(*parent.as_bytes())),
                regions: None,
                vmm: None,
                state: None,
                compression: self.memory,
                subject: round.artifact,
                producer: &self.producer,
                reserve: 1,
                owned: owned.as_deref(),
            },
            &stop,
        )
        .map_err(BoxError::new)?;
        // A root the round cannot encode is fetched whole at the stop: the round's memory
        // stands all the same.
        let rootfs_chain = match round.root_cut {
            Some(cut) => self
                .encode_root(&store, round, cut.sealed.as_path(), &stop)
                .unwrap_or_else(|error| {
                    tracing::warn!(sandbox = %round.sandbox, round = round.round, %error, "a round's root chain was not encoded");
                    None
                }),
            None => None,
        };
        Ok(EncodedRound {
            memory_chain: ContentDigest::from_bytes(*memory.identity().as_bytes()),
            rootfs_chain,
        })
    }

    /// Encodes the held capture taken after the rounds: its diff as the last generation of the
    /// rounds' chain, naming the capture's regions, VMM and state; answers the chain.
    pub fn encode_stop(&self, stop: &StopEncode<'_>) -> Result<ChainIdentity, BoxError> {
        let store = PublicationStore::open(&self.store).map_err(BoxError::new)?;
        let regions: Vec<Region> = stop
            .layout
            .regions
            .iter()
            .map(|(guest_base, len)| Region {
                guest_base: *guest_base,
                len: *len,
            })
            .collect();
        let encoded = encode_over(
            &store,
            &GenerationOver {
                file: &stop.dir.join(&stop.layout.image),
                parent: Some(stop.parent),
                regions: Some(&regions),
                vmm: Some(VmmIdentity {
                    backend: stop.layout.backend.clone(),
                    snapshot_format: stop.layout.snapshot_format.clone(),
                    cpu_template: stop.cpu_template.to_owned(),
                }),
                state: Some(&stop.dir.join(&stop.layout.state)),
                compression: self.memory,
                subject: stop.artifact,
                producer: &self.producer,
                reserve: 0,
                owned: None,
            },
            &agentrun_publication::Stop::new(),
        )
        .map_err(BoxError::new)?;
        Ok(encoded.identity())
    }

    /// The root's chain at a round's cut, whose newest sealed delta is `sealed`: each delta
    /// encoded once over the base file the chain stands on. A chain over any other base is not
    /// encoded: the target fetches its disk at the stop.
    fn encode_root(
        &self,
        store: &PublicationStore,
        round: &RoundEncode<'_>,
        sealed: &Path,
        stop: &agentrun_publication::Stop,
    ) -> Result<Option<ContentDigest>, BoxError> {
        let (Some(dir), Some(name)) = (sealed.parent(), sealed.file_name()) else {
            return Ok(None);
        };
        let chain = DiskChain::from_head(dir, &name.to_string_lossy()).map_err(BoxError::new)?;
        let base = match chain.base() {
            (ParentKind::RawFile, base) => dir.join(base),
            (kind, _) => {
                tracing::debug!(sandbox = %round.sandbox, ?kind, "a round's root chain stands on no base file; it is not encoded");
                return Ok(None);
            }
        };
        let deltas: Vec<PathBuf> = chain.sealed().iter().map(|s| dir.join(&s.name)).collect();
        let disk = DiskEncoder {
            store,
            compression: self.disk,
            tenant: round.artifact.tenant(),
            producer: &self.producer,
            stop,
        }
        .local(LocalBase::Image(&base), &deltas)
        .map_err(BoxError::new)?;
        Ok(Some(ContentDigest::from_bytes(
            *disk.document.identity().as_bytes(),
        )))
    }
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
