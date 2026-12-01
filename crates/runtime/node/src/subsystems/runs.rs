//! The run table of a memory layer chain: which piece of the restored memory file maps from
//! which sealed layer, and which is private anonymous zero; what no run covers maps the base.
//!
//! The table is a function of the layers' maps, so every holder of the maps derives the same
//! one: a maximal range of pages one layer owns is one run from that layer where the layer
//! holds data there, and a zero run where it owns all of it as zero. Layers are numbered newest
//! first, from 1.

use std::path::Path;

use agentrun_chains::DiskChain;
use agentrun_chains::index::maps;
use agentrun_cow::delta::{BLOCK, Ownership, OwnershipMap};
use agentrun_cow::{Run, RunSource, RunTable};

/// What a page maps from: none (the base), or a run's source. A zero is a zero whichever layer
/// owns it, so zero runs of different layers join.
type PageOwner = Option<RunSource>;

/// The newest owner of `block` among `maps` (newest first).
fn owner_of(maps: &[OwnershipMap], block: u64) -> PageOwner {
    maps.iter()
        .enumerate()
        .find_map(|(k, map)| match map.get(block) {
            Some(Ownership::Inherit) | None => None,
            Some(Ownership::Zero) => Some(RunSource::Zero),
            Some(Ownership::Data) => {
                Some(RunSource::Layer(u32::try_from(k + 1).unwrap_or(u32::MAX)))
            }
        })
}

/// Derives the run table of `maps` (newest first) over a memory file of `file_size` bytes,
/// each layer's runs mapping it at `payload_offsets[k - 1] + first`.
pub fn derive(maps: &[OwnershipMap], payload_offsets: &[u64], file_size: u64) -> RunTable {
    let blocks = file_size.div_ceil(BLOCK);
    let mut runs: Vec<Run> = Vec::new();
    let mut block = 0;
    while block < blocks {
        let owner = owner_of(maps, block);
        let mut end = block + 1;
        while end < blocks && owner_of(maps, end) == owner {
            end += 1;
        }
        if let Some(source) = owner {
            let first = block * BLOCK;
            let length = (end - block) * BLOCK;
            let run = match source {
                RunSource::Zero => Run {
                    first,
                    length,
                    source: RunSource::Zero,
                    offset: 0,
                },
                RunSource::Layer(layer) => {
                    let base = payload_offsets
                        .get(usize::try_from(layer - 1).unwrap_or(usize::MAX))
                        .copied()
                        .unwrap_or(0);
                    Run {
                        first,
                        length,
                        source: RunSource::Layer(layer),
                        offset: base + first,
                    }
                }
            };
            runs.push(run);
        }
        block = end;
    }
    RunTable {
        layers: u32::try_from(maps.len()).unwrap_or(u32::MAX),
        file_size,
        runs,
    }
}

/// The run table of the memory chain `head` heads in `dir`, and the names of its layers newest
/// first.
pub fn of_chain(
    dir: &Path,
    head: &str,
) -> agentrun_chains::Result<(RunTable, Vec<String>, DiskChain)> {
    let chain = DiskChain::from_head(dir, head)?;
    let layer_maps = maps(&chain)?;
    let offsets: Vec<u64> = chain
        .sealed()
        .iter()
        .map(|sealed| sealed.header.payload_offset())
        .collect();
    let names = chain.sealed().iter().map(|s| s.name.clone()).collect();
    let table = derive(&layer_maps, &offsets, chain.size());
    Ok((table, names, chain))
}

#[cfg(test)]
#[path = "runs.test.rs"]
mod tests;
