//! What a provider serves: an object it holds complete under its own name, a canonical
//! document, a publication root. Each is read from verified, locally pinned bytes: a document
//! and a root are hashed against the digest they are asked by before they are served. An object
//! named by assignment has no digest: its reader checks each frame, as over any other source.

use std::io;
use std::path::PathBuf;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_remote_reads::{CompleteDirectory, CompleteObjects, Naming, ObjectRef};
use sha2::{Digest, Sha256};

use crate::held_dirs::HeldDirs;

/// The most bytes of a document a provider serves.
pub const MAX_DOCUMENT_BYTES: u64 = 16 << 20;

/// The bytes a provider holds.
pub trait HeldBytes: Send + Sync + std::fmt::Debug {
    /// Fills `buf` from `offset` of the object `name` of `size` bytes; `false` where the
    /// node does not hold it complete.
    fn read_object(
        &self,
        name: &ObjectName,
        size: u64,
        offset: u64,
        buf: &mut [u8],
    ) -> io::Result<bool>;

    /// The canonical document `digest`, verified, if the node holds it.
    fn document(&self, digest: &ObjectDigest) -> io::Result<Option<Vec<u8>>>;

    /// The publication root `digest`, verified, if the node holds it.
    fn root(&self, digest: &ObjectDigest) -> io::Result<Option<Vec<u8>>>;
}

/// What this node holds on its own disks: complete objects in its stores (the hydration store,
/// the publication store, a complete-local origin), documents and roots in directories that
/// name each file by its digest.
#[derive(Debug)]
pub struct LocalHeld {
    objects: Vec<CompleteDirectory>,
    documents: Vec<PathBuf>,
    roots: Vec<PathBuf>,
}

/// How long the provider keeps the files it served open: what the store's eviction takes is freed
/// once nobody has it open.
pub const OPEN_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// The files of one directory the provider knows at most, open or absent, between two closes.
const MOST_KNOWN: usize = 1024;

impl LocalHeld {
    /// Closes every file it has open; a read after that opens its own again. May wait on the disk,
    /// where a file was removed meanwhile.
    pub fn close_files(&self) {
        for dir in &self.objects {
            dir.close_all();
        }
    }

    /// What `held` names, each file named by its digest's text.
    pub fn new(held: HeldDirs) -> Self {
        LocalHeld {
            objects: held
                .objects
                .iter()
                .map(|dir| CompleteDirectory::new(dir, Naming::Name))
                .collect(),
            documents: held.documents,
            roots: held.roots,
        }
    }

    fn verified(dirs: &[PathBuf], digest: &ObjectDigest) -> io::Result<Option<Vec<u8>>> {
        for dir in dirs {
            let path = dir.join(digest.to_string());
            let meta = match std::fs::metadata(&path) {
                Ok(meta) => meta,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if !meta.is_file() || meta.len() > MAX_DOCUMENT_BYTES {
                continue;
            }
            let bytes = std::fs::read(&path)?;
            let hashed: [u8; 32] = Sha256::digest(&bytes).into();
            if hashed == *digest.as_bytes() {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }
}

impl HeldBytes for LocalHeld {
    fn read_object(
        &self,
        name: &ObjectName,
        size: u64,
        offset: u64,
        buf: &mut [u8],
    ) -> io::Result<bool> {
        let object = ObjectRef::new(*name, size);
        for dir in &self.objects {
            if dir.known_files() >= MOST_KNOWN {
                dir.close_all();
            }
            if dir.read(&object, offset, buf)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn document(&self, digest: &ObjectDigest) -> io::Result<Option<Vec<u8>>> {
        LocalHeld::verified(&self.documents, digest)
    }

    fn root(&self, digest: &ObjectDigest) -> io::Result<Option<Vec<u8>>> {
        LocalHeld::verified(&self.roots, digest)
    }
}
