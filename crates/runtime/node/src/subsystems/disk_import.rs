//! The whole content of a disk as one sealed file: read through the layers of a published chain,
//! or through a chain of this node, and written once for each block, from the newest that has it.
//!
//! The file stands on the image of holes, so no byte of any base is seen through it: what nobody
//! wrote reads as zero.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_chains::index::{build_owners, write_index};
use agentrun_chains::{ChainContent, DiskChain, Writer, WriterOptions};
use agentrun_cow::delta::BLOCK;
use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_error::BoxError;
use agentrun_layer_codec::{ByteSource, ChainReader, PassBlocks, ReadScratch, SECTOR};
use agentrun_publication::store::FileSource;
use parking_lot::Mutex;

use crate::error::EngineError;
use crate::subsystems::shared_work::{CHUNK, Stretch, THREADS, batches, share_out};

/// What a file is made from.
#[derive(Clone, Copy, Debug)]
pub enum DiskContent<'a> {
    /// The chain that `document` describes, which stands on nothing: `layers` are its objects as
    /// local files, the oldest first.
    Layers {
        /// The document.
        document: &'a DiskChainDocument,
        /// A file for each layer it names.
        layers: &'a [PathBuf],
    },
    /// The chain that `head` heads in `dir`, over the file `base`.
    Chain {
        /// Its directory.
        dir: &'a Path,
        /// Its newest file.
        head: &'a str,
        /// What it stands on.
        base: &'a Path,
    },
}

/// Asks for room for the bytes a file is about to have, before one of them is written.
pub type AskRoom<'a> = dyn FnMut(u64) -> Result<(), BoxError> + 'a;

fn failed<E: agentrun_error::ErrorExt + Send + Sync + 'static>(
    what: &'static str,
) -> impl FnOnce(E) -> EngineError {
    move |error| EngineError::Subsystem {
        subsystem: "disk import",
        what,
        error: BoxError::new(error),
        location: snafu::location!(),
    }
}

fn io_failed<'a>(
    what: &'static str,
    path: &'a Path,
) -> impl FnOnce(std::io::Error) -> BoxError + 'a {
    move |error| {
        BoxError::new(EngineError::Io {
            what,
            path: path.to_path_buf(),
            error,
            location: snafu::location!(),
        })
    }
}

fn of<E: agentrun_error::ErrorExt + Send + Sync + 'static>(
    what: &'static str,
) -> impl FnOnce(E) -> BoxError {
    move |error| BoxError::new(failed(what)(error))
}

/// Writes `stretches` of a disk, those marked as zeroed as owned zeros and the others as what `read`
/// reads there, to the file that `engine` writes: by several threads where there is work for them
/// and the node has places, each with an engine of its own over the file.
fn copy_stretches(
    stretches: impl Iterator<Item = Stretch<bool>>,
    engine: &mut CowEngine,
    read: impl Fn(u64, &mut [u8], &mut ReadScratch) -> Result<(), EngineError> + Sync,
) -> Result<(), BoxError> {
    let first = Mutex::new(engine);
    let copied = share_out(&batches(stretches), |own| {
        let attached = first.lock().attach();
        let mut engine = attached.map_err(failed("open its file once more"))?;
        let mut scratch = ReadScratch::new();
        let mut buffer = vec![0u8; usize::try_from(CHUNK).unwrap_or(1 << 20)];
        for (piece, zeroed) in own.flatten() {
            let length = piece.end - piece.start;
            if *zeroed {
                (engine.discard(piece.start, length)).map_err(failed("zero a run"))?;
                continue;
            }
            let bytes = buffer
                .get_mut(..usize::try_from(length).unwrap_or(0))
                .unwrap_or_default();
            read(piece.start, bytes, &mut scratch)?;
            (engine.write(piece.start, bytes)).map_err(failed("write a run"))?;
        }
        Ok(())
    });
    copied.map_err(BoxError::new)
}

/// Writes what `reader` maps of a disk of `size` bytes to `engine`: a data run as data and a
/// zeroed run as an owned zero. A run past the disk's end is no byte of it.
pub(crate) fn copy_layers<S: ByteSource + Sync>(
    reader: &ChainReader<S>,
    engine: &mut CowEngine,
    size: u64,
) -> Result<(), BoxError> {
    let mapped = (reader.view().iter()).map(|mapping| {
        let end = mapping.end().saturating_mul(SECTOR).min(size);
        let run = mapping.offset().saturating_mul(SECTOR)..end;
        (run, mapping.zeroed())
    });
    copy_stretches(mapped, engine, |at, bytes, scratch| {
        (reader.read(at, bytes, scratch)).map_err(failed("read a layer"))
    })
}

/// The bytes of data that `reader` maps of a disk of `size` bytes.
fn mapped_bytes<S: ByteSource>(reader: &ChainReader<S>, size: u64) -> u64 {
    (reader.view().iter())
        .filter(|mapping| !mapping.zeroed())
        .map(|mapping| {
            let end = mapping.end().saturating_mul(SECTOR).min(size);
            end.saturating_sub(mapping.offset().saturating_mul(SECTOR))
        })
        .fold(0, u64::saturating_add)
}

/// Writes `runs` of blocks of `content` to `engine`.
fn copy_chain(
    content: &ChainContent,
    runs: &[Range<u64>],
    engine: &mut CowEngine,
) -> Result<(), BoxError> {
    let held = (runs.iter()).map(|run| (run.start * BLOCK..run.end * BLOCK, false));
    copy_stretches(held, engine, |at, bytes, _| {
        (content.read(at, bytes)).map_err(failed("read a chain"))
    })
}

/// Writes `content` as the sealed file `name` in the directory `dir`, over the image of holes
/// `holes`, with its index beside it. `room` is asked once, before the first byte.
pub(crate) fn write_disk(
    dir: &Path,
    name: &str,
    holes: &Path,
    content: DiskContent<'_>,
    options: WriterOptions,
    room: &mut AskRoom<'_>,
) -> Result<(), BoxError> {
    // The name every disk that keeps versions has its base by, in every VM.
    let base_name = agentrun_chains::names::VERSIONED_BASE;
    let base = dir.join(base_name);
    std::os::unix::fs::symlink(holes, &base).map_err(io_failed("name an import's base", &base))?;
    let begin = |size: u64| -> Result<CowEngine, BoxError> {
        let writer = Writer::create_import(dir, name, base_name, size, options)
            .map_err(of("create its file"))?;
        CowEngine::open(&writer.path, EngineOptions::default()).map_err(of("open its file"))
    };
    let mut engine = match content {
        DiskContent::Layers { document, layers } => {
            let sources = layers
                .iter()
                .map(|path| FileSource::open(path))
                .collect::<Result<Vec<_>, _>>()
                .map_err(of("open a layer"))?;
            let reader =
                ChainReader::open_kept(document, sources, PassBlocks::for_a_pass_of(THREADS))
                    .map_err(of("open a chain"))?;
            let size = document.virtual_size;
            room(mapped_bytes(&reader, size))?;
            let mut engine = begin(size)?;
            copy_layers(&reader, &mut engine, size)?;
            engine
        }
        DiskContent::Chain { dir, head, base } => {
            let chain = DiskChain::from_head(dir, head).map_err(of("walk a chain"))?;
            let content = ChainContent::open(&chain, base).map_err(of("open a chain"))?;
            let runs = content.held_blocks(base).map_err(of("read a chain"))?;
            let blocks = runs.iter().map(|run| run.end - run.start).sum::<u64>();
            room(blocks.saturating_mul(BLOCK))?;
            let mut engine = begin(content.size())?;
            copy_chain(&content, &runs, &mut engine)?;
            engine
        }
    };
    engine
        .flush()
        .and_then(|()| engine.seal())
        .map_err(of("seal its file"))?;
    drop(engine);
    let path = dir.join(name);
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o440);
    fs::set_permissions(&path, mode).map_err(io_failed("set an import's mode", &path))?;
    let chain = DiskChain::from_head(dir, name).map_err(of("read its file"))?;
    let owners = build_owners(&chain, dir).map_err(of("index its file"))?;
    write_index(dir, name, chain.size(), &chain.inodes(), &owners)
        .map_err(of("write its index"))?;
    Ok(())
}

#[cfg(test)]
#[path = "disk_import.test.rs"]
mod tests;
