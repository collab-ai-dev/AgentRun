//! The disk chains the node was told: a map from a chain's assembly digest to its document,
//! one file of the document's canonical text per assembly under `chain-documents/` of the data
//! directory.
//!
//! The node records a chain when it decodes one it pulled from the durable origin into the
//! decoded store, and when a restore stands a disk on a device the remote process serves. A
//! capture over such a chain reads its document back to reference the chain's layers by name
//! instead of encoding them again. Only a chain whose layers the durable origin holds is
//! recorded: a template the node registers from a local directory is not.
//!
//! An entry is written once, under a staged name renamed in place, and never rewritten: every
//! document of one assembly names the same layers. A read checks that the document decodes and is
//! of the assembly it is filed under. Nothing syncs: an entry a crash loses costs a capture its
//! reference, never its correctness.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::{DiskChainDocument, Frozen};
use agentrun_identity::ObjectDigest;

use crate::error::{EngineError, Result};

/// The directory of the map under a data directory.
pub const CHAIN_DOCUMENTS: &str = "chain-documents";

/// The extension of a decoded image, named by its assembly.
const DECODED_EXTENSION: &str = ".img";

/// Distinguishes the staged entries of one process.
static STAGED: AtomicU64 = AtomicU64::new(0);

/// The text of an assembly digest's 32 bytes: `sha256:` and 64 hexadecimal digits.
pub fn assembly_text(assembly: &[u8; 32]) -> String {
    ObjectDigest::from_bytes(*assembly).to_string()
}

/// The 32 bytes of an assembly digest's text.
pub fn assembly_bytes(text: &str) -> Option<[u8; 32]> {
    ObjectDigest::parse(text)
        .ok()
        .map(|digest| *digest.as_bytes())
}

/// Where the map files the chain of `assembly` under `data_dir`.
pub fn entry_path(data_dir: &Path, assembly: &[u8; 32]) -> PathBuf {
    data_dir.join(CHAIN_DOCUMENTS).join(format!(
        "{}.json",
        assembly_text(assembly).replace(':', "-")
    ))
}

/// Where the decoded store of `data_dir` holds the realization of the chain of `assembly`: a
/// flat file named by the assembly.
pub fn decoded_image(data_dir: &Path, assembly: &[u8; 32]) -> PathBuf {
    data_dir.join("decoded").join(format!(
        "{}{DECODED_EXTENSION}",
        assembly_text(assembly).replace(':', "-")
    ))
}

/// The assembly a file of the decoded store is the realization of, read from its name; none for
/// a file that is not one.
pub fn decoded_assembly(path: &Path) -> Option<[u8; 32]> {
    let in_store = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|dir| dir == "decoded");
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(DECODED_EXTENSION)?;
    let hex = stem.strip_prefix("sha256-")?;
    if !in_store {
        return None;
    }
    assembly_bytes(&format!("sha256:{hex}"))
}

/// Records the chain document `bytes` under its assembly in the map of `data_dir`, where the map
/// does not hold that assembly yet; answers the assembly.
pub fn record(data_dir: &Path, bytes: &[u8]) -> Result<[u8; 32]> {
    let document = DiskChainDocument::decode(bytes).map_err(|error| {
        EngineError::invalid(format!("a chain document does not decode: {error}"))
    })?;
    let assembly = *document.assembly_digest().as_bytes();
    let path = entry_path(data_dir, &assembly);
    if fs::symlink_metadata(&path).is_ok() {
        return Ok(assembly);
    }
    let io = |what: &'static str, at: &Path| {
        let at = at.to_path_buf();
        move |error: std::io::Error| EngineError::Io {
            what,
            path: at,
            error,
            location: snafu::location!(),
        }
    };
    let dir = data_dir.join(CHAIN_DOCUMENTS);
    fs::create_dir_all(&dir).map_err(io("create the map of chain documents", &dir))?;
    let staged = dir.join(format!(
        ".{}.{}.tmp",
        std::process::id(),
        STAGED.fetch_add(1, Ordering::Relaxed)
    ));
    let written = fs::write(&staged, document.bytes()).and_then(|()| fs::rename(&staged, &path));
    if let Err(error) = written {
        let _ = fs::remove_file(&staged);
        return Err(io("record a chain document", &path)(error));
    }
    Ok(assembly)
}

/// Records `bytes` as [`record`] does; a failure is a warning only: a capture over the chain
/// then encodes what it would have referenced, or refuses a served root.
pub fn record_or_warn(data_dir: &Path, bytes: &[u8]) {
    if let Err(error) = record(data_dir, bytes) {
        tracing::warn!(%error, "a chain document the node was told is not recorded");
    }
}

/// The document of the chain of `assembly` the map of `data_dir` holds, checked: none where the
/// map holds none, or holds one that does not decode or is of another assembly.
pub fn told(data_dir: &Path, assembly: &[u8; 32]) -> Option<Frozen<DiskChainDocument>> {
    let path = entry_path(data_dir, assembly);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "a recorded chain document is unreadable");
            return None;
        }
    };
    match DiskChainDocument::decode(&bytes) {
        Ok(document) if document.assembly_digest().as_bytes() == assembly => Some(document),
        Ok(_) => {
            tracing::warn!(path = %path.display(), "a recorded chain document is of another assembly");
            None
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "a recorded chain document does not decode");
            None
        }
    }
}

/// The document the map of `data_dir` holds whose identity (the SHA-256 of its canonical text)
/// is `identity`; none where it holds none. Each entry is read: an image's chain is looked up by
/// identity only when a startup checkpoint is laid out.
pub fn told_identity(
    data_dir: &Path,
    identity: &agentrun_identity::ChainIdentity,
) -> Option<Frozen<DiskChainDocument>> {
    let entries = fs::read_dir(data_dir.join(CHAIN_DOCUMENTS)).ok()?;
    entries.flatten().find_map(|entry| {
        let name = entry.file_name();
        let name = name.to_str()?;
        if name.starts_with('.') || !name.ends_with(".json") {
            return None;
        }
        let bytes = fs::read(entry.path()).ok()?;
        if ObjectDigest::of_bytes(&bytes).as_bytes() != identity.as_bytes() {
            return None;
        }
        let document = DiskChainDocument::decode(&bytes).ok()?;
        let assembly = *document.assembly_digest().as_bytes();
        (entry.path() == entry_path(data_dir, &assembly)).then_some(document)
    })
}

#[cfg(test)]
#[path = "chain_documents.test.rs"]
mod tests;
