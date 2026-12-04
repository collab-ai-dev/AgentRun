//! Memory layers lent to a restore: the run table first, then layers 1..N in the table's order
//! (newest first), as descriptors of one `PUT /memory-layers {layers: N}`. The VMM checks the
//! table from offset 0, maps each piece of the base, each layer run and each zero run in place
//! at the load, and drops the descriptors then; the mappings keep the files.

use std::fs::File;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};

use agentrun_cow::RunTable;
use snafu::ResultExt;

use crate::error::{FirecrackerError, FormatSnafu, Result};

/// The layers one restore lends.
#[derive(Debug)]
pub struct MemoryLayer {
    /// The decoded run table.
    pub table: RunTable,
    table_file: File,
    layers: Vec<(PathBuf, File)>,
}

impl MemoryLayer {
    /// Opens and checks a run table and its layers, newest first: the table must decode, name
    /// exactly as many layers as are lent, and end within the base's size where it is known.
    pub fn open(runs: &Path, layers: &[PathBuf], base_size: Option<u64>) -> Result<Self> {
        let bytes = std::fs::read(runs)
            .map_err(|error| FirecrackerError::host(format!("read {}", runs.display()), error))?;
        let table = RunTable::decode(&bytes).context(FormatSnafu {
            what: format!("the run table {}", runs.display()),
        })?;
        if usize::try_from(table.layers).ok() != Some(layers.len()) {
            return Err(FirecrackerError::refused(format!(
                "the run table names {} layers and {} are lent",
                table.layers,
                layers.len()
            )));
        }
        if let Some(size) = base_size
            && table.file_size != size
        {
            return Err(FirecrackerError::refused(format!(
                "the run table is of a memory file of {} bytes, the base of {size}",
                table.file_size
            )));
        }
        let table_file = File::open(runs)
            .map_err(|error| FirecrackerError::host(format!("open {}", runs.display()), error))?;
        let layers = layers
            .iter()
            .map(|path| {
                File::open(path)
                    .map(|file| (path.clone(), file))
                    .map_err(|error| {
                        FirecrackerError::host(format!("open the layer {}", path.display()), error)
                    })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(MemoryLayer {
            table,
            table_file,
            layers,
        })
    }

    /// The number of layers.
    pub fn count(&self) -> u32 {
        self.table.layers
    }

    /// The descriptors the request lends, the table's first.
    pub fn fds(&self) -> Vec<BorrowedFd<'_>> {
        std::iter::once(self.table_file.as_fd())
            .chain(self.layers.iter().map(|(_, file)| file.as_fd()))
            .collect()
    }

    /// The layers' paths, newest first.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.layers.iter().map(|(path, _)| path.as_path())
    }
}

#[cfg(test)]
#[path = "layers.test.rs"]
mod tests;
