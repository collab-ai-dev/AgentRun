//! The disk chains the node was told: a map from a chain's assembly digest to its document,
//! one file of the document's canonical text per assembly under `chain-documents/` of the data
//! directory.
//!
//! The node records a chain when it decodes one it pulled from the durable origin into the
//! decoded store, and when a restore stands a disk on a device the remote process serves. A
//! capture over such a chain reads its document back to reference the chain's layers by name
//! instead of encoding them again. A template that the node registers from a local directory is
//! recorded only where the node serves it and has no durable origin, which would lack its layers.
//!
//! The origin holds an object under copies, and a reader asks for one of them. So beside a
//! document stands, for each origin that the node was told it from, the copy of each of its
//! layers: `<assembly>.copies`. A capture references the layers of a chain only where it can name
//! their copies too: another node reads them by nothing else.
//!
//! An entry is written once, under a staged name renamed in place, and never rewritten: every
//! document of one assembly names the same layers. A read checks that the document decodes and is
//! of the assembly it is filed under. Nothing syncs: an entry a crash loses costs a capture its
//! reference, never its correctness.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{BootstrapExtent, DiskChainDocument, Frozen};
use agentrun_chains::names::temporary_name;
use agentrun_identity::{CopyId, ObjectDigest};
use agentrun_publication::{ChainBase, GrantedCopy};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::error::{EngineError, Result};
use crate::subsystems::ServedChain;

/// The directory of the map under a data directory.
pub const CHAIN_DOCUMENTS: &str = "chain-documents";

/// The extension of a decoded image, named by its assembly.
const DECODED_EXTENSION: &str = ".img";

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

/// The name of the realization of the chain of `assembly` in a decoded store.
pub fn decoded_name(assembly: &[u8; 32]) -> String {
    format!(
        "{}{DECODED_EXTENSION}",
        assembly_text(assembly).replace(':', "-")
    )
}

/// Where the decoded store of `data_dir` holds the realization of the chain of `assembly`: a
/// flat file named by the assembly.
pub fn decoded_image(data_dir: &Path, assembly: &[u8; 32]) -> PathBuf {
    data_dir.join("decoded").join(decoded_name(assembly))
}

/// The realization of the chain of `assembly`, where one of the data directories `data_dirs`
/// holds it: a template is decoded in its home, which may be any of them.
pub fn held_image(data_dirs: &[PathBuf], assembly: &[u8; 32]) -> Option<PathBuf> {
    (data_dirs.iter())
        .map(|dir| decoded_image(dir, assembly))
        .find(|path| path.is_file())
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

/// The origin that holds a told chain's layers, and the copy of each object there by its name.
#[derive(Clone, Copy, Debug)]
pub struct HeldAt<'a> {
    /// The origin's id.
    pub origin: &'a str,
    /// The copy of each object of the origin that is known.
    pub copies: &'a BTreeMap<String, String>,
}

/// Records the chain document `bytes` under its assembly in the map of `data_dir`, where the map
/// does not hold that assembly yet, and the copies that `held` names of its layers; answers the
/// assembly. Copies that are not recorded are a warning only: a capture over the chain then
/// encodes what it would have referenced.
pub fn tell(data_dir: &Path, bytes: &[u8], held: HeldAt<'_>) -> Result<[u8; 32]> {
    let (assembly, document) = record_document(data_dir, bytes)?;
    if let Err(error) = record_copies(data_dir, &assembly, &document, held) {
        tracing::warn!(assembly = %assembly_text(&assembly), %error, "the copies of a told chain's layers are not recorded");
    }
    Ok(assembly)
}

/// Tells the node a chain as [`tell`] does; a failure is a warning only: a capture over the chain
/// then encodes what it would have referenced.
pub fn tell_or_warn(data_dir: &Path, bytes: &[u8], held: HeldAt<'_>) {
    if let Err(error) = tell(data_dir, bytes, held) {
        tracing::warn!(%error, "a chain document the node was told is not recorded");
    }
}

/// The most documents that [`Recorded`] remembers.
const REMEMBERED: usize = 4_096;

/// The documents that this process recorded, by their digests, each with its entry of the map: the
/// starts over one served disk after the first find it there and decode nothing.
#[derive(Debug, Default)]
pub struct Recorded(Mutex<AHashMap<ObjectDigest, PathBuf>>);

impl Recorded {
    /// Records the document of `chain` alone in the map of `data_dir`, as [`tell`] does; a failure
    /// is a warning only: a capture over the chain then refuses a served root.
    pub fn record_or_warn(&self, data_dir: &Path, chain: &ServedChain) {
        let entry = self.0.lock().get(&chain.document).cloned();
        if entry.is_some_and(|entry| fs::symlink_metadata(entry).is_ok()) {
            return;
        }
        match record_document(data_dir, chain.manifest.as_bytes()) {
            Ok((assembly, _)) => {
                let mut recorded = self.0.lock();
                if recorded.len() >= REMEMBERED {
                    recorded.clear();
                }
                recorded.insert(chain.document, entry_path(data_dir, &assembly));
            }
            Err(error) => {
                tracing::warn!(%error, "a chain document the node was told is not recorded");
            }
        }
    }
}

/// Records the chain document `bytes` alone; answers its assembly.
#[cfg(test)]
pub(crate) fn record(data_dir: &Path, bytes: &[u8]) -> Result<[u8; 32]> {
    record_document(data_dir, bytes).map(|(assembly, _)| assembly)
}

/// The producer that a document names which the node derived from a longer chain's.
const DERIVED: &str = "agentrun: the lowest layers of a chain";

/// Tells the node the chain that the lowest layers of `document` are, which the checkpoint's root
/// names as `base`, and the copies that `held` names of them: a capture of its guest references
/// them, and its root names them again. The template's own document is not known from it. Where the
/// node was told a chain of that assembly its document stays, and one that it is told later takes
/// the place of this one. A failure is a warning only, as in [`tell_or_warn`].
pub fn tell_base(
    data_dir: &Path,
    document: &DiskChainDocument,
    base: &ChainBase,
    held: HeldAt<'_>,
) {
    let recorded = (|| -> Result<()> {
        let assembly = *base.image.as_bytes();
        let path = entry_path(data_dir, &assembly);
        let mut lowest = document.clone();
        lowest
            .lowers
            .truncate(usize::try_from(base.layers).unwrap_or(usize::MAX));
        if fs::symlink_metadata(&path).is_err() {
            let of_these = |extent: &BootstrapExtent| {
                (lowest.lowers.iter()).any(|layer| layer.name == extent.object)
            };
            lowest.bootstrap = (document.bootstrap.iter())
                .filter(|extent| of_these(extent))
                .cloned()
                .collect();
            lowest.prefetch = Vec::new();
            lowest.producer = DERIVED.to_owned();
            let derived = lowest.clone().freeze().map_err(|error| {
                EngineError::invalid(format!("the lowest layers are no chain: {error}"))
            })?;
            place(data_dir, &path, derived.bytes())?;
        }
        record_copies(data_dir, &assembly, &lowest, held)
    })();
    if let Err(error) = recorded {
        tracing::warn!(base = %base.image, %error, "the chain of a checkpoint's template is not recorded");
    }
}

/// The lowest layers of `document` that other chains stand on too: the fewest of them that are a
/// chain the node was told an origin's copies of, which it is told of templates alone.
pub fn shared_base(data_dir: &Path, document: &DiskChainDocument) -> Option<ChainBase> {
    (1..=document.lowers.len()).find_map(|layers| {
        let base = ChainBase::of(document, layers)?;
        copies_path(data_dir, base.image.as_bytes())
            .is_file()
            .then_some(base)
    })
}

/// Whether the map holds at `path` a document that the node derived from a longer chain's.
fn is_derived(path: &Path) -> bool {
    fs::read(path)
        .ok()
        .and_then(|bytes| DiskChainDocument::decode(&bytes).ok())
        .is_some_and(|document| document.producer == DERIVED)
}

fn record_document(data_dir: &Path, bytes: &[u8]) -> Result<([u8; 32], Frozen<DiskChainDocument>)> {
    let document = DiskChainDocument::decode(bytes).map_err(|error| {
        EngineError::invalid(format!("a chain document does not decode: {error}"))
    })?;
    let assembly = *document.assembly_digest().as_bytes();
    let path = entry_path(data_dir, &assembly);
    if fs::symlink_metadata(&path).is_err() || is_derived(&path) {
        place(data_dir, &path, document.bytes())?;
    }
    Ok((assembly, document))
}

/// Writes `bytes` at `path` of the map of `data_dir`, staged and renamed.
fn place(data_dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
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
    let staged = dir.join(temporary_name("document", "told"));
    let written = fs::write(&staged, bytes).and_then(|()| fs::rename(&staged, path));
    if let Err(error) = written {
        let _ = fs::remove_file(&staged);
        return Err(io("record a chain document", path)(error));
    }
    Ok(())
}

/// The copies of a chain's layers, by the origin that holds them.
type ToldCopies = BTreeMap<String, Vec<GrantedCopy>>;

/// Where the map files the copies of the chain of `assembly` under `data_dir`.
fn copies_path(data_dir: &Path, assembly: &[u8; 32]) -> PathBuf {
    entry_path(data_dir, assembly).with_extension("copies")
}

/// Records the copies that `held` names of the layers of `document`, where it names one of each
/// and the record says otherwise: an origin's newest copies replace the ones it was told of
/// before, and other origins' stay.
fn record_copies(
    data_dir: &Path,
    assembly: &[u8; 32],
    document: &DiskChainDocument,
    held: HeldAt<'_>,
) -> Result<()> {
    let copies: Option<Vec<GrantedCopy>> = (document.lowers.iter())
        .map(|layer| {
            let copy = held.copies.get(&layer.name.to_string())?;
            Some(GrantedCopy {
                name: layer.name,
                copy: CopyId::parse(copy).ok()?,
            })
        })
        .collect();
    let Some(copies) = copies.filter(|copies| !copies.is_empty()) else {
        return Ok(());
    };
    let mut told = read_copies(data_dir, assembly);
    if told.get(held.origin) == Some(&copies) {
        return Ok(());
    }
    told.insert(held.origin.to_owned(), copies);
    let bytes = serde_json::to_vec(&told).map_err(|error| EngineError::Record {
        what: "the copies of a told chain",
        error,
        location: snafu::location!(),
    })?;
    place(data_dir, &copies_path(data_dir, assembly), &bytes)
}

/// The copies on record of the chain of `assembly`; none where no record stands or reads.
fn read_copies(data_dir: &Path, assembly: &[u8; 32]) -> ToldCopies {
    let path = copies_path(data_dir, assembly);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %path.display(), %error, "the copies of a told chain are unreadable");
            }
            return ToldCopies::new();
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        tracing::warn!(path = %path.display(), %error, "the copies of a told chain do not decode");
        ToldCopies::new()
    })
}

/// What the node knows of the copies of a told chain's layers at one origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerCopies {
    /// The copy of every layer.
    Known(Vec<GrantedCopy>),
    /// None there, and those of another origin.
    Elsewhere,
    /// None.
    Unknown,
}

/// The copies the durable origin `origin` holds of the layers of `document`, the told chain of
/// `assembly`.
pub fn layer_copies(
    data_dir: &Path,
    assembly: &[u8; 32],
    document: &DiskChainDocument,
    origin: &str,
) -> LayerCopies {
    let mut told = read_copies(data_dir, assembly);
    match told.remove(origin) {
        Some(copies) => {
            let whole = (document.lowers.iter())
                .all(|layer| copies.iter().any(|copy| copy.name == layer.name));
            if whole {
                LayerCopies::Known(copies)
            } else {
                LayerCopies::Unknown
            }
        }
        None if told.is_empty() => LayerCopies::Unknown,
        None => LayerCopies::Elsewhere,
    }
}

/// The decoded image that the lowest layers of `document` assemble to, and how many of them it
/// stands for: the one of the most layers, in any of `data_dirs`. A chain over a registered
/// template begins with the template's layers, so a node that holds the template decoded finds it
/// by the document alone.
pub fn template_base<P: AsRef<Path>>(
    data_dirs: &[P],
    document: &DiskChainDocument,
) -> Option<(PathBuf, usize)> {
    let whole = |path: &Path| {
        fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == document.virtual_size)
    };
    let assemblies = document.lowest_assemblies();
    (assemblies.iter().enumerate())
        .rev()
        .find_map(|(below, assembly)| {
            let path = (data_dirs.iter())
                .map(|dir| decoded_image(dir.as_ref(), assembly.as_bytes()))
                .find(|path| whole(path))?;
            // Told of before the look that counts: the disk guard takes it no more.
            crate::entry::image_uses::uses(&path);
            whole(&path).then_some((path, below + 1))
        })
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
            tracing::warn!(path = %path.display(), %error, "a recorded chain document does not decode: it is removed");
            let _ = fs::remove_file(&path);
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
