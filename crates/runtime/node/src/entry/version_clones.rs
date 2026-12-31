//! The first durable version of a disk that began as another version. The origin has most of its
//! content already, where the version it began as, or one under that, is durable: the upload
//! goes over that chain and sends what the clone wrote, in place of a whole disk.
//!
//! It is found when the first upload of the clone has its turn and not when the clone starts: a
//! start has nothing to wait for then, and a clone that never makes a version durable claims
//! nothing at the origin. Where the chain is not found any more, or anything fails, the upload
//! begins anew. That costs bandwidth and nothing else.

use std::path::Path;

use agentrun_artifact_format::{DiskChainDocument, ObjectName};
use agentrun_identity::{ObjectDigest, SandboxId, Uuid};
use agentrun_publication::version::WHOLE_LEVEL;
use agentrun_vmm_driver::Driver;

use agentrun_chains::versions::UPLOAD_DIR;

use crate::engine::{Core, Engine, ObjectRead};
use crate::entry::disk_versions::store_error;
use crate::entry::versioned::section_of;
use crate::error::{EngineError, Result};
use crate::subsystems::{FetchPurpose, RemoteFile};
use crate::versions::imports::origin_head;
use crate::versions::record::{DurableChain, DurableLayer, document_name};
use crate::versions::{Shared, Uploaded};

/// How long the read of one document may take: the upload that waits for it is of the whole
/// disk without it.
const DOCUMENT_BOUND_MS: u64 = 30_000;

/// What the document `bytes`, named `name`, reads at the origin: itself and its layers. An error
/// where it is another document, or none.
fn reads_of(name: &str, bytes: &[u8]) -> std::result::Result<(Vec<ObjectRead>, usize), String> {
    if ObjectDigest::of_bytes(bytes).to_string() != name {
        return Err("it is another document than its name says".to_owned());
    }
    let document = DiskChainDocument::decode(bytes).map_err(|error| error.to_string())?;
    let layers = (document.lowers.iter()).map(|layer| layer.name.to_string());
    let reads = std::iter::once(name.to_owned())
        .chain(layers)
        .map(|name| ObjectRead { name, copy: None })
        .collect();
    Ok((reads, document.lowers.len()))
}

fn unusable(document: &str, why: impl std::fmt::Display) -> EngineError {
    EngineError::ArtifactUnavailable {
        what: format!("the chain document {document} of the disk that a clone began as: {why}"),
        location: snafu::location!(),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Lets the first upload of `store`, which is of `sandbox`, go over what the origin has of
    /// the disk that the sandbox began as.
    pub(crate) fn go_over_what_it_began_as(&self, sandbox: SandboxId, store: &Shared) {
        match self.core.begun_at_the_origin(sandbox, store) {
            Ok(true) => {
                tracing::info!(%sandbox, "the first durable version of a clone goes over the chain that its disk began as");
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%sandbox, %error, "what the origin has of the disk that a clone began as is not used: the whole disk is sent");
            }
        }
    }
}

impl<D: Driver + 'static> Core<D> {
    fn begun_at_the_origin(&self, sandbox: SandboxId, store: &Shared) -> Result<bool> {
        let names = (store.lock().first_to_go_over())
            .map_err(|error| store_error("walk the chain of an upload", error))?;
        if names.is_empty() {
            return Ok(false);
        }
        let Some(entry) = self.row_any(&sandbox)? else {
            return Ok(false);
        };
        let Some(disk) = section_of(&entry.record)?.and_then(|kept| kept.data) else {
            return Ok(false);
        };
        let Some(version) = disk.origin.filter(|version| version.sandbox() != sandbox) else {
            return Ok(false);
        };
        if let Some(source) = self.store_of(version.sandbox())?
            && self.over_a_version_here(&names, &source, store)?
        {
            return Ok(true);
        }
        match (&disk.origin_document, disk.origin_document_bytes) {
            (Some(document), Some(bytes)) if names.contains(&origin_head(document)) => {
                self.over_an_import(document, bytes, store)
            }
            _ => Ok(false),
        }
    }

    /// Goes over the newest durable version of `source` whose newest file is one of `names`. The
    /// name of a sealed file stands for one content in every store.
    fn over_a_version_here(
        &self,
        names: &[String],
        source: &Shared,
        store: &Shared,
    ) -> Result<bool> {
        // Its document and block sets go with the version: a drop of it waits for this lock.
        // This is the one place where two stores are locked, the source always first.
        let source = source.lock();
        let Some(found) = source.durable_under(names) else {
            return Ok(false);
        };
        let from = source.dir().path();
        let name = &found.chain.document;
        let path = from.join(document_name(name));
        let bytes = std::fs::read(&path).map_err(|error| unusable(name, error))?;
        let (reads, _) = reads_of(name, &bytes).map_err(|why| unusable(name, why))?;
        // The collector asks this node what it needs, and the answer reads one store after the
        // other: on the way between two of them the document could be missed in both.
        let _claimed = self.reads.admit(reads)?;
        take_over(store, found, from)
    }

    /// Goes over the chain `document`, of `bytes` bytes, which the clone's disk was brought here
    /// from. Nobody here knows which of its layers has which block: no layer is joined with a
    /// later one.
    fn over_an_import(&self, document: &str, bytes: u64, store: &Shared) -> Result<bool> {
        let digest = ObjectDigest::parse(document).map_err(|error| unusable(document, error))?;
        let name = ObjectName::Content(digest);
        let copies = (self.version_cell.present(&[name]))
            .map_err(|error| Self::subsystem("cell", "find the copy of a document", error))?;
        let Some(copy) = copies.into_iter().next().flatten() else {
            return Ok(false);
        };
        let key = format!("objects/{name}.{copy}");
        let _asked = self.reads.admit(vec![ObjectRead::of_key(&key)])?;
        let staging = {
            let store = store.lock();
            store
                .dir()
                .file(UPLOAD_DIR)
                .join(Uuid::now_v7().to_string())
        };
        // The next encode of the store removes what is left here.
        std::fs::create_dir(&staging).map_err(|error| unusable(document, error))?;
        let file = RemoteFile {
            digest: key,
            size: bytes,
            name: document_name(document),
            source: None,
        };
        let deadline_ms = self.wall_ms().saturating_add(DOCUMENT_BOUND_MS);
        let tenant = store.lock().sandbox().tenant();
        (self.remote)
            .fetch(
                std::slice::from_ref(&file),
                &staging,
                deadline_ms,
                Some(tenant),
                &FetchPurpose::start_waits(),
            )
            .map_err(|error| Self::subsystem("remote process", "fetch a document", error))?;
        let bytes =
            std::fs::read(staging.join(&file.name)).map_err(|error| unusable(document, error))?;
        let (reads, depth) = reads_of(document, &bytes).map_err(|why| unusable(document, why))?;
        let _claimed = self.reads.admit(reads)?;
        let layer = DurableLayer {
            level: WHOLE_LEVEL,
            blocks: None,
        };
        let found = Uploaded {
            head: Some(origin_head(document)),
            chain: DurableChain {
                document: document.to_owned(),
                layers: vec![layer; depth],
            },
        };
        take_over(store, found, &staging)
    }
}

fn take_over(store: &Shared, found: Uploaded, from: &Path) -> Result<bool> {
    (store.lock().go_over(found, from))
        .map_err(|error| store_error("take over what a clone began as", error))
}

#[cfg(test)]
#[path = "version_clones.test.rs"]
mod tests;
