//! Holds the chains a served closure stands on whole in the node's publication store.
//!
//! A guest restored over the remote process's devices writes layers over them, and a capture of
//! it holds only those layers. A peer that takes the checkpoint reads the rest from the node that
//! sends it, so the node holds what the devices served before it sends anything over them: each
//! chain's document, written from the closure's record, and every object a chain names. An object
//! the store lacks is linked from the node's other stores where one holds it whole: a closure
//! imported from a peer lies in the store imports install into, and no copy its grants name need
//! ever have reached the origin. Only what no store of the node holds is fetched from the durable
//! origin, by the copy the closure's grants name.

use std::path::PathBuf;

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument, ObjectName};
use agentrun_identity::{ChainIdentity, ObjectDigest, TenantId, Uuid};
use agentrun_publication::GrantedCopy;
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

/// The most missing objects a refused hold names in the log.
const MAX_NAMED: usize = 8;

/// Holds every chain `closure` serves whole in the node's publication store: what the store lacks
/// is linked from the node's other stores, and what none of them holds is fetched before
/// `deadline_unix_ms`, for `tenant`. A chain the record states wrongly, or an object the node
/// neither holds nor can fetch, refuses: the node cannot send what lies over the closure.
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
    link_held(core, &store, &mut wanted);
    if !wanted.is_empty() {
        fetch_into(core, &store, closure, &wanted, tenant, deadline_unix_ms)?;
    }
    Ok(HeldServed { memory, disks })
}

/// The copies the origin holds of what the checkpoint in `directory` lies over, as the closure
/// it was restored from grants them; none where it lies over no served closure. A peer serves
/// only objects named by their content, so what a handoff sends over such a closure names these
/// for the rest.
pub(crate) fn granted_copies<D: Driver + 'static>(directory: &str) -> Result<Vec<GrantedCopy>> {
    let closure = ServedClosure::read(std::path::Path::new(directory)).map_err(|error| {
        Core::<D>::subsystem("assembly", "read a checkpoint's served record", error)
    })?;
    Ok(closure
        .iter()
        .flat_map(|closure| closure.grants.iter())
        .filter_map(|grant| {
            Some(GrantedCopy {
                name: ObjectName::parse(&grant.blob).ok()?,
                copy: grant.copy,
            })
        })
        .collect())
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

/// Links into the store each of `wanted` another store of the node holds whole, and leaves the
/// rest in `wanted`: an object that went before it was linked is fetched as one never held.
fn link_held<D: Driver + 'static>(
    core: &Core<D>,
    store: &PublicationStore,
    wanted: &mut Vec<StoredObject>,
) {
    if wanted.is_empty() {
        return;
    }
    let dirs = core.chain_object_dirs();
    wanted.retain(|object| {
        let name = object.name.to_string();
        let linked = dirs
            .iter()
            .map(|dir| dir.join(&name))
            .filter(|path| {
                std::fs::symlink_metadata(path)
                    .is_ok_and(|meta| meta.is_file() && meta.len() == object.size)
            })
            .any(|path| {
                store
                    .link_object(&object.name, &path, object.size)
                    .inspect_err(|error| {
                        tracing::debug!(%name, %error, "an object the node holds was not linked");
                    })
                    .is_ok()
            });
        !linked
    });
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
    let bytes = fetched.inspect_err(|_| {
        // Which object: the refusal says only that one is missing.
        let names: Vec<String> = wanted
            .iter()
            .take(MAX_NAMED)
            .map(|object| object.name.to_string())
            .collect();
        tracing::warn!(
            objects = wanted.len(),
            ?names,
            "objects a served closure stands on are in no store of the node and were not fetched"
        );
    })?;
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
