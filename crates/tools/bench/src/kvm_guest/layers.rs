//! A memory layer of a given number of runs, for a restore that maps it over the memory file.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_bench::levels::error::{NodeSnafu, Result};
use agentrun_cow::{Run, RunSource, RunTable};
use snafu::ensure;

const PAGE: u64 = 4_096;

/// The files of a layer.
#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub(crate) table: PathBuf,
    pub(crate) pages: PathBuf,
}

/// Writes a layer of `runs` runs over the memory file `memory` into `dir`: each run is one page,
/// a copy of the page it covers, and they lie as far apart as the memory allows, so that no two
/// are one mapping. The guest that is restored over it is the same guest.
pub(crate) fn build(memory: &Path, dir: &Path, runs: u64) -> Result<Layer> {
    let failed = |reason: String| {
        NodeSnafu {
            what: format!("a layer of {runs} runs"),
            reason,
        }
        .build()
    };
    let io = |error: std::io::Error| failed(error.to_string());
    let memory = File::open(memory).map_err(io)?;
    let file_size = memory.metadata().map_err(io)?.len();
    let step = file_size / PAGE / runs.max(1);
    ensure!(
        runs > 0 && step > 1,
        NodeSnafu {
            what: format!("a layer of {runs} runs"),
            reason: format!("a memory of {file_size} bytes has no room for them"),
        }
    );
    let layer = Layer {
        table: dir.join("layer.runs"),
        pages: dir.join("layer.pages"),
    };
    let pages = File::create(&layer.pages).map_err(io)?;
    let mut page = vec![0; PAGE as usize];
    let mut table = RunTable {
        layers: 1,
        file_size,
        runs: Vec::new(),
    };
    for run in 0..runs {
        let (first, offset) = (run * step * PAGE, run * PAGE);
        memory.read_exact_at(&mut page, first).map_err(io)?;
        pages.write_all_at(&page, offset).map_err(io)?;
        table.runs.push(Run {
            first,
            length: PAGE,
            source: RunSource::Layer(1),
            offset,
        });
    }
    let bytes = table.encode().map_err(|error| failed(error.to_string()))?;
    std::fs::write(&layer.table, bytes).map_err(io)?;
    Ok(layer)
}

#[cfg(test)]
#[path = "layers.test.rs"]
mod tests;
