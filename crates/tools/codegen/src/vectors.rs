//! `VectorCopy`: the implementation's copy of the golden vectors against its manifest,
//! `fixtures/vectors/MANIFEST.sha256` (one `<sha256>  <path>` line per file, sorted by path).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use snafu::{ResultExt, ensure};

use crate::error::{ReadSnafu, Result, VectorCopySnafu};
use crate::manifest::GeneratedManifest;

/// The copy of the vectors, relative to the repository root.
pub const VECTORS_DIR: &str = "fixtures/vectors";

/// The copy's manifest, inside [`VECTORS_DIR`].
pub const VECTOR_MANIFEST: &str = "MANIFEST.sha256";

/// The vector copy and what its manifest says of it.
#[derive(Debug)]
pub struct VectorCopy {
    dir: PathBuf,
}

impl VectorCopy {
    /// The copy under the repository root `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            dir: root.join(VECTORS_DIR),
        }
    }

    /// Checks that every file of the copy is listed, every listed file exists, and each hashes
    /// to its line; answers the number of files.
    pub fn verify(&self) -> Result<usize> {
        let manifest_path = self.dir.join(VECTOR_MANIFEST);
        let text = std::fs::read_to_string(&manifest_path).context(ReadSnafu {
            path: &manifest_path,
        })?;
        let manifest = GeneratedManifest::parse(&text)?;
        let mut files = Vec::new();
        list(&self.dir, &self.dir, &mut files)?;
        files.retain(|file| file != VECTOR_MANIFEST);
        files.sort();

        let mut problems = Vec::new();
        for file in &files {
            let path = self.dir.join(file);
            let bytes = std::fs::read(&path).context(ReadSnafu { path: &path })?;
            let digest: [u8; 32] = Sha256::digest(&bytes).into();
            match manifest.digest(file) {
                None => problems.push(format!("{file} is not listed")),
                Some(listed) if *listed != digest => problems.push(format!("{file} differs")),
                Some(_) => {}
            }
        }
        for label in manifest.labels() {
            if files
                .binary_search_by(|file| file.as_str().cmp(label))
                .is_err()
            {
                problems.push(format!("{label} is listed but missing"));
            }
        }
        ensure!(problems.is_empty(), VectorCopySnafu { problems });
        Ok(files.len())
    }
}

/// Every file under `dir`, as a `/`-separated path relative to `base`.
fn list(base: &Path, dir: &Path, files: &mut Vec<String>) -> Result<()> {
    for entry in std::fs::read_dir(dir).context(ReadSnafu { path: dir })? {
        let path = entry.context(ReadSnafu { path: dir })?.path();
        if path.is_dir() {
            list(base, &path, files)?;
        } else if let Ok(relative) = path.strip_prefix(base) {
            let parts: Vec<_> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            files.push(parts.join("/"));
        }
    }
    Ok(())
}
