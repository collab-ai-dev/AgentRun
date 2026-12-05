//! Holds the chains a served closure stands on whole in the node's publication store.
//!
//! A guest restored over the remote process's devices writes layers over them, and a capture of
//! it holds only those layers. A peer that takes the checkpoint reads the rest from the node that
//! sends it, so the node holds what the devices served before it sends anything over them: each
//! chain's document, written from the closure's record, and every object a chain names, fetched
//! from the durable origin by the copy the closure's grants name where the store lacks it.

use std::path::PathBuf;

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument, ObjectName};
use agentrun_identity::{ChainIdentity, ObjectDigest, TenantId, Uuid};
use agentrun_publication::store::{PublicationStore, StoredObject};
use agentrun_vmm_driver::Driver;

use crate::engine::Core;
use crate::entry::maintenance::{publication, publication_store};
use crate::error::{EngineError, Result};
use crate::subsystems::{RemoteFile, ServedChain, ServedClosure};

/// The chains of a served closure the store holds whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldServed {
    /// The memory chain the closure's memory device served.
    pub memory: Option<ChainIdentity>,
    /// Each served disk's chain document as the store holds it, by drive.
    pub disks: Vec<(u32, PathBuf)>,
}

impl HeldServed {
    /// The document of the chain the disk of `drive` stood on.
    pub fn disk(&self, drive: u32) -> Option<&PathBuf> {
        self.disks
            .iter()
            .find(|(held, _)| *held == drive)
            .map(|(_, path)| path)
    }
}

/// The directory of the store's root under which a hold's fetches land before they are linked.
const FETCHING: &str = "served-fetch";

/// Holds every chain `closure` serves whole in the node's publication store, fetching what the
/// store lacks before `deadline_unix_ms`, for `tenant`. A chain the record states wrongly, or an
/// object that cannot be fetched, refuses: the node cannot send what lies over the closure.
pub(crate) fn hold_served<D: Driver + 'static>(
    core: &Core<D>,
    closure: &ServedClosure,
    tenant: TenantId,
    deadline_unix_ms: u64,
) -> Result<HeldServed> {
    let store = publication_store(&core.settings)?;
    let mut wanted: Vec<StoredObject> = Vec::new();
    let mut want = |objects: Vec<StoredObject>| {
        for object in objects {
            if !store.holds(&object.name, object.size)
                && !wanted.iter().any(|held| held.name == object.name)
            {
                wanted.push(object);
            }
        }
    };
    let memory = match &closure.memory {
        Some(chain) => {
            let (identity, objects) = memory_document(&store, chain)?;
            want(objects);
            Some(identity)
        }
        None => None,
    };
    let mut disks = Vec::with_capacity(closure.disks.len());
    for disk in &closure.disks {
        let (path, objects) = disk_document(&store, &disk.chain)?;
        want(objects);
        disks.push((disk.drive, path));
    }
    if !wanted.is_empty() {
        fetch_into(core, &store, closure, &wanted, tenant, deadline_unix_ms)?;
    }
    Ok(HeldServed { memory, disks })
}

/// Writes the memory chain's document into the store from the record; answers its identity and
/// every object it names.
fn memory_document(
    store: &PublicationStore,
    chain: &ServedChain,
) -> Result<(ChainIdentity, Vec<StoredObject>)> {
    let document = MemoryChainDocument::decode(chain.manifest.as_bytes()).map_err(|error| {
        unavailable(format!(
            "the served memory chain {} does not decode: {error}",
            chain.document
        ))
    })?;
    let identity = document.identity();
    if *identity.as_bytes() != *chain.document.as_bytes() {
        return Err(unavailable(format!(
            "the served memory chain's record names {} and holds another document",
            chain.document
        )));
    }
    store
        .write_object(
            &ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes())),
            document.bytes(),
        )
        .map_err(publication("write a served memory chain's document"))?;
    let objects = agentrun_publication::memory::document_objects(document.document());
    Ok((identity, objects))
}

/// Writes a disk chain's document into the store from the record; answers where the store
/// holds it and each layer it names.
fn disk_document(
    store: &PublicationStore,
    chain: &ServedChain,
) -> Result<(PathBuf, Vec<StoredObject>)> {
    let document = DiskChainDocument::decode(chain.manifest.as_bytes()).map_err(|error| {
        unavailable(format!(
            "the served disk chain {} does not decode: {error}",
            chain.document
        ))
    })?;
    let name = ObjectName::Content(ObjectDigest::from_bytes(*document.identity().as_bytes()));
    store
        .write_object(&name, document.bytes())
        .map_err(publication("write a served disk chain's document"))?;
    let objects = document
        .document()
        .lowers
        .iter()
        .map(|layer| StoredObject {
            name: layer.name,
            size: layer.encoded_size,
            media_type: layer.media_type.clone(),
        })
        .collect();
    Ok((store.object_path(&name), objects))
}

/// Fetches `wanted` from the durable origin into the store, each by the copy the closure grants
/// it, and links each into place.
fn fetch_into<D: Driver + 'static>(
    core: &Core<D>,
    store: &PublicationStore,
    closure: &ServedClosure,
    wanted: &[StoredObject],
    tenant: TenantId,
    deadline_unix_ms: u64,
) -> Result<()> {
    let dir = store.root().join(FETCHING).join(Uuid::now_v7().to_string());
    std::fs::create_dir_all(&dir).map_err(|error| EngineError::Io {
        what: "make a served closure's fetch directory",
        path: dir.clone(),
        error,
        location: snafu::location!(),
    })?;
    let files: Vec<RemoteFile> = wanted
        .iter()
        .map(|object| RemoteFile {
            digest: crate::entry::remote::granted_key(&closure.grants, object.name),
            size: object.size,
            name: object.name.to_string(),
        })
        .collect();
    let fetched = core
        .remote
        .fetch(&files, &dir, deadline_unix_ms, Some(tenant))
        .map_err(|error| {
            Core::<D>::subsystem(
                "remote process",
                "fetch the objects a served closure stands on",
                error,
            )
        })
        .and_then(|bytes| {
            for object in wanted {
                store
                    .link_object(
                        &object.name,
                        &dir.join(object.name.to_string()),
                        object.size,
                    )
                    .map_err(publication("link a served closure's object"))?;
            }
            Ok(bytes)
        });
    let _ = std::fs::remove_dir_all(&dir);
    let bytes = fetched?;
    tracing::info!(
        objects = wanted.len(),
        bytes,
        "the chains a served closure stands on are held whole"
    );
    Ok(())
}

fn unavailable(what: String) -> EngineError {
    EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    }
}

#[cfg(test)]
#[path = "served_hold.test.rs"]
mod tests;
