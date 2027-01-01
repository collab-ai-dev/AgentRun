//! The inline network policy of a checkpoint's run, as the checkpoint itself carries it.
//!
//! A run is judged by versions of its tenant's catalog, which its node synchronizes, and by at
//! most one inline document, which nothing but the run names. A restore on a node that never held
//! that document would have to ask the control plane for it, and could not start while the control
//! plane is away, although everything else it needs is in the closure. So the seal writes the
//! document's canonical bytes beside the files, and they are published with them. A restore takes
//! the bytes only under the digest its network names, so the file grants nothing by itself.

use std::io::Read as _;
use std::path::Path;

use agentrun_internal_api::models as internal;
use agentrun_network_policy::MAX_DOCUMENT_BYTES;
use agentrun_node_store::{SandboxEntry, SandboxRole};

use crate::error::{EngineError, Result};
use crate::policies::PolicyCatalog;

/// The file of a checkpoint's directory that holds the inline network policy its run was under.
pub(crate) const NETWORK_POLICY: &str = "network-policy";

/// The digest of the inline policy the run of `entry` is under, as its row states it.
fn inline_digest(entry: &SandboxEntry) -> Option<String> {
    let stated = crate::entry::admit::row_network(entry)?.stated?;
    let network = serde_json::from_value::<internal::NodeEffectiveNetwork>(stated.0).ok()?;
    network.policy.inline_digest
}

/// Writes the inline policy the captured `entry` runs under into the checkpoint `directory`,
/// before its files are listed; nothing where it runs under none. A startup build leaves it out:
/// what starts from it is bound by its own network. A document that `catalog` does not hold is
/// named in the log, and a restore elsewhere then asks the control plane for it.
pub(crate) fn write(
    directory: &Path,
    entry: &SandboxEntry,
    catalog: Option<&PolicyCatalog>,
) -> Result<()> {
    if entry.record.role == Some(SandboxRole::Build) {
        return Ok(());
    }
    let Some(digest) = inline_digest(entry) else {
        return Ok(());
    };
    let Some(policy) = catalog.and_then(|catalog| catalog.content_of(&digest)) else {
        tracing::warn!(
            sandbox = %entry.sandbox_id,
            digest,
            "the inline policy of a captured run is not held here: its checkpoint carries none"
        );
        return Ok(());
    };
    let path = directory.join(NETWORK_POLICY);
    std::fs::write(&path, policy.canonical_bytes().as_bytes()).map_err(|error| EngineError::Io {
        what: "write a checkpoint's network policy",
        path,
        error,
        location: snafu::location!(),
    })
}

/// The canonical bytes of the inline policy the checkpoint `directory` carries; none where it
/// carries none. They are not checked: whoever binds them does, against the digest it was given.
pub(crate) fn read(directory: &Path) -> Result<Option<Vec<u8>>> {
    let path = directory.join(NETWORK_POLICY);
    let failed = |error, path| EngineError::Io {
        what: "read a checkpoint's network policy",
        path,
        error,
        location: snafu::location!(),
    };
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error, path)),
    };
    let mut bytes = Vec::new();
    let most = MAX_DOCUMENT_BYTES as u64 + 1;
    match file.take(most).read_to_end(&mut bytes) {
        Ok(_) if bytes.len() <= MAX_DOCUMENT_BYTES => Ok(Some(bytes)),
        Ok(_) => Err(EngineError::ArtifactUnavailable {
            what: format!("{} is larger than a network policy", path.display()),
            location: snafu::location!(),
        }),
        Err(error) => Err(failed(error, path)),
    }
}

#[cfg(test)]
#[path = "carried_policy.test.rs"]
mod tests;
