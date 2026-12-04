//! Chains opened for serving: a memory chain's generations (bitmaps, frame indexes and data
//! readers) and a disk chain's layers, each object read through a byte source its caller
//! chooses (a broker for a served backing, complete local objects for a flatten).

use std::cell::RefCell;

use agentrun_artifact_format::{
    DiskChainDocument, GenerationBitmap, GenerationData, MemoryChainDocument,
};
use agentrun_error::BoxError;
use agentrun_layer_codec::{ByteSource, ChainReader, ReadScratch};
use agentrun_pager::{GenerationChain, GenerationPages, PageFetch};
use agentrun_remote_reads::ObjectRef;
use snafu::ResultExt;

use crate::error::{BackingSnafu, FormatSnafu, LayerSnafu, PagerSnafu, RemoteError, Result};

/// The most bytes of a bitmap or a frame index read whole.
pub const MAX_INDEX_BYTES: u64 = 256 << 20;

/// A memory chain opened for reading: its document, its generation chain, and each
/// generation's data reader with the source of its data object.
#[derive(Debug)]
pub struct OpenedMemory<S> {
    pub document: MemoryChainDocument,
    pub chain: GenerationChain,
    pub readers: Vec<(PageFetch, Option<S>)>,
}

/// Reads `source` whole.
pub fn read_whole<S: ByteSource>(source: &S) -> Result<Vec<u8>> {
    let size = source.len();
    if size > MAX_INDEX_BYTES {
        return Err(RemoteError::refused(
            format!("an index object of {size} bytes is over its bound"),
            false,
        ));
    }
    let mut buf = vec![0u8; size as usize];
    source
        .read_exact_at(0, &mut buf)
        .map_err(BoxError::new)
        .context(BackingSnafu)?;
    Ok(buf)
}

/// Opens the memory chain whose canonical document is `text`, reading its objects through the
/// sources `source` makes.
pub fn open_memory<S: ByteSource>(
    text: &str,
    source: impl Fn(ObjectRef) -> S,
) -> Result<OpenedMemory<S>> {
    let frozen = MemoryChainDocument::decode(text.as_bytes()).context(FormatSnafu)?;
    let document = frozen.document().clone();
    let pages = document.total_pages();
    let mut bitmaps = Vec::with_capacity(document.generations.len());
    let mut readers = Vec::with_capacity(document.generations.len());
    for generation in &document.generations {
        let owned = read_whole(&source(ObjectRef::new(
            generation.owned.name,
            generation.owned.size,
        )))?;
        let zero = read_whole(&source(ObjectRef::new(
            generation.zero.name,
            generation.zero.size,
        )))?;
        bitmaps.push(GenerationPages {
            owned: GenerationBitmap::decode(&owned, pages).context(FormatSnafu)?,
            zero: GenerationBitmap::decode(&zero, pages).context(FormatSnafu)?,
        });
        let index = match &generation.data {
            GenerationData::Zfile { index, .. } => {
                Some(read_whole(&source(ObjectRef::new(index.name, index.size)))?)
            }
            GenerationData::Empty | GenerationData::Raw { .. } => None,
        };
        let fetch = PageFetch::open(generation, index.as_deref()).context(PagerSnafu)?;
        let data = fetch.object().map(|object| source(*object));
        readers.push((fetch, data));
    }
    let chain = GenerationChain::new(&document, bitmaps).context(PagerSnafu)?;
    Ok(OpenedMemory {
        document,
        chain,
        readers,
    })
}

/// Opens the disk chain whose canonical document is `text`, reading each layer's object
/// through the sources `source` makes.
pub fn open_disk<S: ByteSource>(
    text: &str,
    source: impl Fn(ObjectRef) -> S,
) -> Result<(DiskChainDocument, ChainReader<S>)> {
    let frozen = DiskChainDocument::decode(text.as_bytes()).context(FormatSnafu)?;
    let document = frozen.document().clone();
    let sources = document
        .lowers
        .iter()
        .map(|layer| source(ObjectRef::new(layer.name, layer.encoded_size)))
        .collect();
    let reader = ChainReader::open(&document, sources).context(LayerSnafu)?;
    Ok((document, reader))
}

thread_local! {
    static SCRATCH: RefCell<ReadScratch> = RefCell::new(ReadScratch::new());
}

/// A disk chain as a read-only block device's backing.
#[derive(Debug)]
pub struct ChainBacking<S> {
    reader: ChainReader<S>,
}

impl<S: ByteSource> ChainBacking<S> {
    /// The backing of `reader`.
    pub fn new(reader: ChainReader<S>) -> Self {
        ChainBacking { reader }
    }
}

impl<S: ByteSource + Send + Sync> agentrun_ublk::BlockBacking for ChainBacking<S> {
    fn size(&self) -> u64 {
        self.reader.virtual_size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        SCRATCH.with(|scratch| {
            self.reader
                .read(offset, buf, &mut scratch.borrow_mut())
                .map_err(BoxError::new)
        })
    }
}

#[cfg(test)]
#[path = "chains.test.rs"]
mod tests;
