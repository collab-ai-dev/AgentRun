//! The chain that a pager serves a restore here, where the checkpoint keeps memory layers over the
//! chain that its own run stood on.
//!
//! A pager gives its guest the pages of one chain and nothing else: no layer lies over it in the
//! VMM, as over a device. So the layers that the checkpoint's hold keeps are first encoded as one
//! more generation of the chain, as the checkpoint's publication does, into the node's publication
//! store. The remote process reads that generation there, and the ones below it from wherever they
//! are. Its objects go with the store's other ones that nobody names, once no run and no checkpoint
//! stands on the chain.

use std::path::Path;

use agentrun_artifact_format::{MemoryChainDocument, ObjectName};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest};
use agentrun_publication::store::PublicationStore;
use agentrun_vmm_driver::Driver;

use crate::engine::Core;
use crate::entry::maintenance::{publication_store, record_cache_candidates};
use crate::entry::publish::{layers_over_served, published_memory_chain};
use crate::entry::served_hold::{Beneath, hold_served, served_by};
use crate::error::{EngineError, Result};
use crate::subsystems::{ServedChain, ServedClosure};

/// The chain of the checkpoint `artifact` in `directory` with its layers as the newest generation;
/// none where no pager serves a restore laid out now, and where the chain that the checkpoint's
/// record names is its whole memory.
pub(crate) fn chain_over_layers<D: Driver + 'static>(
    core: &Core<D>,
    directory: &Path,
    artifact: &ArtifactId,
) -> Result<Option<ServedChain>> {
    if !core.assembly.pages_memory() || crate::entry::remote::is_fetched_closure(directory) {
        return Ok(None);
    }
    let record = crate::entry::create::load_checkpoint(core, artifact)?;
    let Some(closure) = served_by::<D>(&record.directory)?.filter(|c| c.memory.is_some()) else {
        return Ok(None);
    };
    let store = publication_store(&core.settings)?;
    // What the checkpoint's publication encoded is the same chain.
    if let Some(chain) = published_memory_chain(core, artifact)
        && let Ok(Some(chain)) = stored(&store, chain)
    {
        return Ok(Some(chain));
    }
    let memory = ServedClosure {
        disks: Vec::new(),
        images: Vec::new(),
        ..closure
    };
    let held = hold_served(core, &memory, Beneath::Named, artifact.tenant(), u64::MAX)?;
    let Some(parent) = held.memory.map(|memory| memory.chain) else {
        return Ok(None);
    };
    let Some(chain) = layers_over_served(core, &record, *artifact, parent)? else {
        return Ok(None);
    };
    let Some(served) = stored(&store, chain)? else {
        return Err(unavailable(format!(
            "the chain {chain} went as it was encoded"
        )));
    };
    let names = newest_objects(&served)?;
    // Nobody owns them but a run that is not laid out yet: a candidate stays for longer than that.
    record_cache_candidates(core, names)?;
    Ok(Some(served))
}

fn unavailable(what: String) -> EngineError {
    EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    }
}

/// The document of `chain` as the store holds it; none where it holds none.
fn stored(store: &PublicationStore, chain: ChainIdentity) -> Result<Option<ServedChain>> {
    let document = ObjectDigest::from_bytes(*chain.as_bytes());
    let path = store.object_path(&ObjectName::Content(document));
    match std::fs::read_to_string(&path) {
        Ok(manifest) => Ok(Some(ServedChain { manifest, document })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(EngineError::Io {
            what: "read a memory chain's document",
            path,
            error,
            location: snafu::location!(),
        }),
    }
}

/// The objects of the newest generation of `chain`, and its document.
fn newest_objects(chain: &ServedChain) -> Result<std::collections::BTreeSet<String>> {
    let mut document = MemoryChainDocument::decode(chain.manifest.as_bytes())
        .map_err(|error| {
            unavailable(format!(
                "the chain {} does not decode: {error}",
                chain.document
            ))
        })?
        .into_parts()
        .0;
    let below = document.generations.len().saturating_sub(1);
    document.generations.drain(..below);
    let objects = agentrun_publication::memory::document_objects(&document);
    let mut names: std::collections::BTreeSet<String> = objects
        .iter()
        .map(|object| object.name.to_string())
        .collect();
    names.insert(ObjectName::Content(chain.document).to_string());
    Ok(names)
}

#[cfg(test)]
#[path = "paged.test.rs"]
mod tests;
