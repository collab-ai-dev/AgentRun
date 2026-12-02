// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Memory layers a restore maps over its memory file.
//!
//! A restore that maps a checkpoint's own memory file reads template pages into that file's page
//! cache, so every VM holds its own copy. With the template's file as the base and only the pages
//! written since in layers, every VM over one template shares one page cache.
//!
//! `PUT /memory-layers {"layers": N}`, before a load, lends exactly N + 1 descriptors: a run table
//! first, then layers 1..N in the table's order. The table is read and checked on the API thread
//! from its descriptor's start, and its layer count must equal N. The layers are kept close-on-exec
//! until the next `File` load, which takes them whether it succeeds or not, maps each layer run
//! from its layer and each zero run as anonymous memory, in pieces with the file's own, and drops
//! the descriptors: the mappings keep the files. A second request replaces the first.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::sync::Mutex;

use agentrun_cow::{Run, RunSource, RunTable};

use crate::utils::file_size::backing_size;

/// The longest run table: its header and `MAX_RUNS` entries.
const MAX_TABLE: usize = 32 + 32 * (agentrun_cow::run_table::MAX_RUNS as usize);

static PENDING: Mutex<Option<MemoryLayers>> = Mutex::new(None);

/// Errors of memory layers.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum MemoryLayersError {
    /// {0} layers take {1} descriptors, and the request lent {2}
    Descriptors(u32, usize, usize),
    /// The run table cannot be read: {0}
    ReadTable(io::Error),
    /// The run table does not parse: {0}
    Table(String),
    /// The run table names {0} layers, and the request {1}
    Count(u32, u32),
    /// Layers are mapped over a `File` memory backend only
    NotFile,
    /// The run table covers {0} bytes, fewer than the memory's {1}
    Short(u64, u64),
    /// Run {0} ends past its layer, of {1} bytes
    PastLayer(usize, u64),
    /// The size of layer {0}: {1}
    LayerSize(u32, io::Error),
}

/// A run table and the layers its runs map from.
#[derive(Debug)]
pub struct MemoryLayers {
    /// The run table.
    pub table: RunTable,
    /// Layer k of the table is `files[k - 1]`.
    pub files: Vec<File>,
}

impl PartialEq for MemoryLayers {
    fn eq(&self, other: &Self) -> bool {
        self.table == other.table
            && self.files.len() == other.files.len()
            && self
                .files
                .iter()
                .zip(&other.files)
                .all(|(a, b)| a.as_raw_fd() == b.as_raw_fd())
    }
}

impl Eq for MemoryLayers {}

/// Reads a whole run table from its descriptor's current position (a fresh descriptor's start),
/// with `read` alone.
fn read_table(mut file: &File) -> Result<Vec<u8>, MemoryLayersError> {
    let mut bytes = Vec::new();
    let mut chunk = vec![0u8; 64 << 10];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => return Ok(bytes),
            Ok(n) => {
                if bytes.len() + n > MAX_TABLE {
                    return Err(MemoryLayersError::Table(
                        "longer than a table can be".into(),
                    ));
                }
                bytes.extend_from_slice(&chunk[..n]);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(MemoryLayersError::ReadTable(err)),
        }
    }
}

impl MemoryLayers {
    /// The layers a request lent: `layers` layers, with `files` the table's descriptor then each
    /// layer's, each already kept close-on-exec.
    pub fn from_lent(layers: u32, files: Vec<File>) -> Result<Self, MemoryLayersError> {
        let wanted = layers as usize + 1;
        if files.len() != wanted {
            return Err(MemoryLayersError::Descriptors(layers, wanted, files.len()));
        }
        let mut files = files.into_iter();
        let table_file = files.next().expect("one descriptor at least");
        let bytes = read_table(&table_file)?;
        let table =
            RunTable::decode(&bytes).map_err(|err| MemoryLayersError::Table(err.to_string()))?;
        if table.layers != layers {
            return Err(MemoryLayersError::Count(table.layers, layers));
        }
        Ok(MemoryLayers {
            table,
            files: files.collect(),
        })
    }

    /// Checks the layers against the memory of `memory` bytes they will map over: the table covers
    /// the memory, and no run ends past its layer.
    pub fn check(&self, memory: u64) -> Result<(), MemoryLayersError> {
        if self.table.file_size < memory {
            return Err(MemoryLayersError::Short(self.table.file_size, memory));
        }
        let mut sizes = Vec::with_capacity(self.files.len());
        for (i, file) in self.files.iter().enumerate() {
            let k = u32::try_from(i + 1).unwrap_or(u32::MAX);
            sizes.push(backing_size(file).map_err(|err| MemoryLayersError::LayerSize(k, err))?);
        }
        for (i, run) in self.table.runs.iter().enumerate() {
            if let RunSource::Layer(k) = run.source {
                let size = sizes[k as usize - 1];
                if run
                    .offset
                    .checked_add(run.length)
                    .is_none_or(|end| end > size)
                {
                    return Err(MemoryLayersError::PastLayer(i, size));
                }
            }
        }
        Ok(())
    }

    /// The runs of the table.
    pub fn runs(&self) -> &[Run] {
        &self.table.runs
    }
}

/// `PUT /memory-layers`: the layers the next load maps; a second request replaces the first.
pub fn set_pending(layers: MemoryLayers) {
    *PENDING.lock().expect("Poisoned lock") = Some(layers);
}

/// Takes the layers a load maps: every load takes them, whether it succeeds or not.
pub fn take_pending() -> Option<MemoryLayers> {
    PENDING.lock().expect("Poisoned lock").take()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use agentrun_cow::run_table::MAX_RUNS;
    use vmm_sys_util::tempfile::TempFile;

    use super::*;

    pub(crate) fn table_file(table: &RunTable) -> File {
        let mut file = TempFile::new().unwrap().into_file();
        file.write_all(&table.encode().unwrap()).unwrap();
        // A lent table is read from its descriptor's start.
        std::fs::File::open(format!("/proc/self/fd/{}", file.as_raw_fd())).unwrap()
    }

    fn layer(len: u64) -> File {
        let file = TempFile::new().unwrap().into_file();
        file.set_len(len).unwrap();
        file
    }

    #[test]
    fn test_from_lent_checks_the_count() {
        let table = RunTable {
            layers: 1,
            file_size: 1 << 20,
            runs: vec![Run {
                first: 0,
                length: 4096,
                source: RunSource::Layer(1),
                offset: 8192,
            }],
        };
        assert!(MAX_TABLE > MAX_RUNS as usize);
        MemoryLayers::from_lent(1, vec![table_file(&table), layer(1 << 20)]).unwrap();
        assert!(matches!(
            MemoryLayers::from_lent(2, vec![table_file(&table), layer(1), layer(1)]),
            Err(MemoryLayersError::Count(1, 2))
        ));
        assert!(matches!(
            MemoryLayers::from_lent(1, vec![table_file(&table)]),
            Err(MemoryLayersError::Descriptors(1, 2, 1))
        ));
        assert!(matches!(
            MemoryLayers::from_lent(0, vec![layer(64)]),
            Err(MemoryLayersError::Table(_))
        ));
    }

    #[test]
    fn test_check_refuses_a_run_past_its_layer() {
        let table = RunTable {
            layers: 1,
            file_size: 1 << 20,
            runs: vec![Run {
                first: 0,
                length: 8192,
                source: RunSource::Layer(1),
                offset: 4096,
            }],
        };
        let layers = MemoryLayers::from_lent(1, vec![table_file(&table), layer(8192)]).unwrap();
        assert!(matches!(
            layers.check(1 << 20),
            Err(MemoryLayersError::PastLayer(0, 8192))
        ));
        let layers = MemoryLayers::from_lent(1, vec![table_file(&table), layer(16384)]).unwrap();
        layers.check(1 << 20).unwrap();
        assert!(matches!(
            layers.check(2 << 20),
            Err(MemoryLayersError::Short(..))
        ));
    }

    #[test]
    fn test_pending_is_taken_once() {
        let table = RunTable {
            layers: 0,
            file_size: 4096,
            runs: vec![],
        };
        set_pending(MemoryLayers::from_lent(0, vec![table_file(&table)]).unwrap());
        assert!(take_pending().is_some());
        assert!(take_pending().is_none());
    }
}
