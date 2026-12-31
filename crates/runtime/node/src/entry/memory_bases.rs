//! The published chain that each memory base on this node is the image of.
//!
//! A guest restored over a checkpoint's image writes layers over it, and what is published of the
//! guest is one generation more over that image's chain. Every checkpoint over one image then
//! names the same objects beneath its own: an origin stores them once, and a node that holds the
//! image decoded maps it once for all of them.
//!
//! - The chain is the one this node made of the image when it published the checkpoint that owns
//!   it, the one that checkpoint came with, or the one the image was decoded from: a decode leaves
//!   holes for the zero pages that its chain owns, and a seed of it would name other objects.
//!   Otherwise the image is encoded as a seed. Objects are named by their content, so a seed names
//!   the ones that any other encode of the image does.
//! - One image is encoded once. The chain is kept for the publications to come, and the store's
//!   reclaims leave its objects, until nobody asked for it for [`KEPT`]. A chain whose objects are
//!   gone all the same is made again.

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{Region, VmmIdentity};
use agentrun_identity::ChainIdentity;
use agentrun_publication::Compression;
use agentrun_publication::memory::{SeedInput, encode_seed, holds_whole};
use agentrun_publication::store::PublicationStore;
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;

use crate::engine::Core;
use crate::flat::GenerationNames;

/// How long a chain is kept that no publication asks for.
pub(crate) const KEPT: Duration = Duration::from_secs(3_600);

/// A base as its file tells it, and what every chain over it has in common.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Base {
    /// The file: a filesystem gives a freed inode to the next one, which another size or time of
    /// writing tells apart.
    device: u64,
    inode: u64,
    size: u64,
    written: (i64, i64),
    regions: Vec<Region>,
    vmm: VmmIdentity,
    compression: Compression,
}

/// The chain of one base.
#[derive(Debug, Default)]
struct Slot {
    /// Held while the chain is checked, found or made: a second publication waits for it.
    flight: Mutex<()>,
    /// The chain, once known. Read without the flight, which an encode of a large base holds long.
    chain: Mutex<Option<ChainIdentity>>,
}

/// The chains of the bases that were asked for lately.
#[derive(Debug, Default)]
pub(crate) struct MemoryBases {
    kept: Mutex<ahash::AHashMap<Base, (Arc<Slot>, Instant)>>,
}

impl MemoryBases {
    fn slot(&self, base: Base) -> Arc<Slot> {
        let now = Instant::now();
        let mut kept = self.kept.lock();
        let (slot, asked) = kept.entry(base).or_insert_with(|| (Arc::default(), now));
        *asked = now;
        Arc::clone(slot)
    }

    /// The chains kept at `now`; the others are forgotten. One that is still being made is not
    /// among them: the store is not reclaimed while an encoder writes to it.
    pub(crate) fn chains_at(&self, now: Instant) -> Vec<ChainIdentity> {
        let mut kept = self.kept.lock();
        kept.retain(|_, (_, asked)| now.saturating_duration_since(*asked) < KEPT);
        let slots = kept.values();
        slots.filter_map(|(slot, _)| *slot.chain.lock()).collect()
    }
}

/// The chain in `store` that the base `input` names is the image of.
pub(crate) fn chain_of<D: Driver + 'static>(
    core: &Core<D>,
    store: &PublicationStore,
    input: &SeedInput<'_>,
) -> agentrun_publication::Result<ChainIdentity> {
    let file = std::fs::metadata(input.image).ok();
    let slot = match &file {
        Some(file) => core.memory_bases.slot(Base {
            device: file.dev(),
            inode: file.ino(),
            size: file.len(),
            written: (file.mtime(), file.mtime_nsec()),
            regions: input.regions.to_vec(),
            vmm: input.vmm.clone(),
            compression: input.compression,
        }),
        None => Arc::default(),
    };
    let _flight = slot.flight.lock();
    let kept = *slot.chain.lock();
    if let Some(chain) = kept
        && holds_whole(store, chain)?
    {
        return Ok(chain);
    }
    let known = file.and_then(|file| {
        chains_of_file(core, &file)
            .into_iter()
            .find(|chain| holds_whole(store, *chain).unwrap_or(false))
    });
    let chain = match known {
        Some(chain) => chain,
        None => {
            let seed = encode_seed(store, input, &agentrun_publication::Stop::new())?;
            tracing::info!(base = %input.image.display(), chain = %seed.identity(), "a memory base is encoded for the checkpoints over it");
            seed.identity()
        }
    };
    *slot.chain.lock() = Some(chain);
    Ok(chain)
}

/// The chains that `file` is the image of: a checkpoint's own on this node, or one decoded here.
fn chains_of_file<D: Driver + 'static>(
    core: &Core<D>,
    file: &std::fs::Metadata,
) -> Vec<ChainIdentity> {
    let is_it = |image: &Path| {
        std::fs::metadata(image)
            .is_ok_and(|image| (image.dev(), image.ino()) == (file.dev(), file.ino()))
    };
    let own = crate::entry::publish::own_images(core);
    let mut chains: Vec<ChainIdentity> = own
        .into_iter()
        .filter(|(_, image)| is_it(image))
        .map(|(chain, _)| chain)
        .collect();
    for (chain, generations, image) in core.flat.images() {
        // An image of a chain's oldest generations is not the image of the chain: what the others
        // hold is in no page of it.
        if is_it(&image)
            && let Some((_, document)) = core.chain_document(chain)
            && GenerationNames::of_chain(&document) == generations
        {
            chains.push(chain);
        }
    }
    let rows = match core.store.node().read(|view| view.artifacts()) {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "the checkpoints were not read for the chain of a memory base");
            return chains;
        }
    };
    for row in &rows {
        let Ok(record) = crate::entry::create::checkpoint_of_row(row) else {
            continue;
        };
        let directory = Path::new(&record.directory);
        let chain = (record.memory_chain.as_ref()).and_then(crate::entry::encode::identity_of);
        if let Some(chain) = chain
            && let Ok(Some(layout)) = core.driver.memory_image(directory)
            && is_it(&directory.join(layout.image))
        {
            chains.push(chain);
        }
    }
    chains
}

#[cfg(test)]
#[path = "memory_bases.test.rs"]
pub(crate) mod tests;
