//! The memory of a publication: a full image encoded as a seed, a layered checkpoint's memory
//! encoded as one generation over its lineage, or a chain the control process encoded, checked.
//!
//! A seed is one generation whose base owns every page: its zero bitmap names the pages that
//! read as zero, and its data packs every other page in page order, raw or as a ZFile of 64 KiB
//! LZ4 frames with a separate frame index (the ZFile's header, jump table and trailer). Its
//! objects are named by their content, so an encode retried after a crash names the same ones.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;

use agentrun_artifact_format::{
    CHAIN_MAJOR, ChainObject, FRAME_BYTES, FrameCodec, Frozen, Generation, GenerationBitmap,
    GenerationData, MAX_FRAMES, MemoryChainDocument, ObjectName, PAGE_SIZE, Region, VmmIdentity,
};
use agentrun_block_sys::DataExtents;
use agentrun_chains::{ChainReader, DiskChain};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest};
use agentrun_layer_codec::{ReadScratch, ZFILE_RECORD_BYTES, ZFile, ZFileEncoder};
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::disk::hash_file;
use crate::error::{
    ChainSnafu, ExtentsSnafu, FormatSnafu, GoneSnafu, IoSnafu, LayerSnafu, Result, TooLargeSnafu,
    VerifySnafu, refused,
};
use crate::record::{AnyCompressor, Compression};
use crate::stop::Stop;
use crate::store::{PublicationStore, StoredObject};

/// The media type of a generation bitmap.
pub const BITMAP_MEDIA_TYPE: &str = "application/vnd.agentrun.bitmap.v1";
/// The media type of a generation's data and of the VMM state.
pub const DATA_MEDIA_TYPE: &str = "application/octet-stream";
/// The media type of a compressed generation's frame index.
pub const FRAME_INDEX_MEDIA_TYPE: &str = "application/vnd.agentrun.frame-index.v1";
/// The media type of a memory chain document.
pub const MEMORY_CHAIN_MEDIA_TYPE: &str = "application/vnd.agentrun.memory-chain.v2+json";
/// The deepest chain this producer qualifies.
const MAX_GENERATION_DEPTH: u16 = 64;
/// The pages an encode reads at once.
const PIECE_PAGES: u64 = 256;

/// A memory chain the store holds.
#[derive(Clone, Debug)]
pub struct EncodedMemory {
    /// The chain document.
    pub document: Frozen<MemoryChainDocument>,
    /// The document as an object, named by the chain's identity.
    pub document_object: StoredObject,
    /// Every object the document names: bitmaps, data, frame indexes and the VMM state.
    pub objects: Vec<StoredObject>,
}

impl EncodedMemory {
    /// The chain's identity.
    pub fn identity(&self) -> ChainIdentity {
        self.document.identity()
    }

    /// Every bitmap and frame index of the chain, newest generation last: what a restore reads
    /// before its guest runs.
    pub fn bitmaps_and_indexes(&self) -> Vec<StoredObject> {
        let mut out = Vec::new();
        for generation in &self.document.generations {
            out.push(stored(&generation.owned));
            out.push(stored(&generation.zero));
            if let GenerationData::Zfile { index, .. } = &generation.data {
                out.push(stored(index));
            }
        }
        out
    }
}

fn stored(object: &ChainObject) -> StoredObject {
    StoredObject {
        name: object.name,
        size: object.size,
        media_type: object.media_type.clone(),
    }
}

/// Every object `document` names, each once.
fn document_objects(document: &MemoryChainDocument) -> Vec<StoredObject> {
    let mut out: Vec<StoredObject> = Vec::new();
    let mut push = |object: &ChainObject| {
        if !out.iter().any(|o| o.name == object.name) {
            out.push(stored(object));
        }
    };
    for generation in &document.generations {
        push(&generation.owned);
        push(&generation.zero);
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object } => push(object),
            GenerationData::Zfile { object, index, .. } => {
                push(object);
                push(index);
            }
        }
    }
    push(&document.state);
    out
}

/// What a seed is encoded from.
#[derive(Clone, Debug)]
pub struct SeedInput<'a> {
    /// The image: the regions' pages back to back.
    pub image: &'a Path,
    /// The VMM state file.
    pub state: &'a Path,
    /// The guest's memory regions.
    pub regions: &'a [Region],
    /// What the restore needs of the VMM.
    pub vmm: VmmIdentity,
    /// How the data is stored.
    pub compression: Compression,
    /// The artifact the chain realizes.
    pub subject: ArtifactId,
    /// The producer build the document names.
    pub producer: &'a str,
}

/// What a layered checkpoint's memory is encoded from: the layers a hold keeps over the base
/// the checkpoint keeps.
#[derive(Clone, Debug)]
pub struct LineageInput<'a> {
    /// The seed's input, its `image` the base the oldest layer stands on.
    pub seed: SeedInput<'a>,
    /// The directory of the layers.
    pub dir: &'a Path,
    /// The newest layer's name in it.
    pub head: &'a str,
}

/// Where an encode reads the guest's pages.
enum Pages<'a> {
    /// A full image: its holes read as zero and are not read.
    Image(&'a File),
    /// The chain's view over its base: only the runs the base holds data in or a layer owns
    /// are read, each page from the layer that holds it.
    Chain {
        reader: &'a ChainReader,
        runs: Vec<std::ops::Range<u64>>,
    },
}

/// The data of a generation in the making.
enum DataSink {
    Raw(BufWriter<File>),
    Frames(ZFileEncoder<BufWriter<File>, AnyCompressor>),
}

impl DataSink {
    fn push(&mut self, page: &[u8], path: &Path) -> Result<()> {
        match self {
            DataSink::Raw(sink) => sink.write_all(page).context(IoSnafu {
                op: "write the generation's data",
                path,
            }),
            DataSink::Frames(sink) => sink.push(page).context(LayerSnafu {
                what: "a generation's frames",
            }),
        }
    }
}

/// Encodes the full image `input` names as a seed into the store.
pub fn encode_seed(
    store: &PublicationStore,
    input: &SeedInput<'_>,
    stop: &Stop,
) -> Result<EncodedMemory> {
    let pages = input
        .regions
        .iter()
        .map(|r| r.len / PAGE_SIZE)
        .fold(0u64, u64::saturating_add);
    let image = File::open(input.image).context(IoSnafu {
        op: "open",
        path: input.image,
    })?;
    let size = image
        .metadata()
        .context(IoSnafu {
            op: "stat",
            path: input.image,
        })?
        .len();
    if pages == 0 || size != pages * PAGE_SIZE {
        return refused(format!(
            "a memory image of {size} bytes for regions of {pages} pages"
        ));
    }
    if input.compression != Compression::None
        && (pages * PAGE_SIZE).div_ceil(FRAME_BYTES) > MAX_FRAMES
    {
        return TooLargeSnafu {
            reason: "compressed memory above 1 TiB",
        }
        .fail();
    }
    let (staged, file) = store.create_staged("generation")?;
    let outcome = encode_pages(
        store,
        input,
        &Pages::Image(&image),
        pages,
        &staged,
        file,
        stop,
    );
    let _ = std::fs::remove_file(&staged);
    outcome
}

/// Encodes a layered checkpoint's memory as one generation over its lineage: the chain of the
/// layers `input` names over its base, read as the guest's memory and stored as a seed, each
/// page read from the layer that holds it and each page a layer owns as zero stored as zero. A
/// chain that stands on a remote part, whose pages only its device serves, is refused.
pub fn encode_lineage(
    store: &PublicationStore,
    input: &LineageInput<'_>,
    stop: &Stop,
) -> Result<EncodedMemory> {
    let seed = &input.seed;
    let pages = seed
        .regions
        .iter()
        .map(|r| r.len / PAGE_SIZE)
        .fold(0u64, u64::saturating_add);
    let chain = DiskChain::from_head(input.dir, input.head).context(ChainSnafu)?;
    if pages == 0 || chain.size() != pages * PAGE_SIZE {
        return refused(format!(
            "a memory chain of {} bytes for regions of {pages} pages",
            chain.size()
        ));
    }
    if seed.compression != Compression::None
        && (pages * PAGE_SIZE).div_ceil(FRAME_BYTES) > MAX_FRAMES
    {
        return TooLargeSnafu {
            reason: "compressed memory above 1 TiB",
        }
        .fail();
    }
    let reader = ChainReader::open(&chain, seed.image).context(ChainSnafu)?;
    let base = File::open(seed.image).context(IoSnafu {
        op: "open",
        path: seed.image,
    })?;
    // The pages worth reading: the base's data and every page a layer owns.
    let mut read = vec![0u64; pages.div_ceil(64) as usize];
    let mut mark = |page: u64| {
        if let Some(word) = read.get_mut((page / 64) as usize) {
            *word |= 1 << (page % 64);
        }
    };
    for run in DataExtents::new(&base, 0..pages * PAGE_SIZE) {
        let run = run.context(ExtentsSnafu { path: seed.image })?;
        (run.start / PAGE_SIZE..run.end.div_ceil(PAGE_SIZE).min(pages)).for_each(&mut mark);
    }
    let mut position = 0;
    while let Some(map) = reader.map(position) {
        stop.check()?;
        map.owned().for_each(|(block, _)| mark(block));
        position += 1;
    }
    let runs = page_runs(&read, pages);
    let (staged, file) = store.create_staged("generation")?;
    let outcome = encode_pages(
        store,
        seed,
        &Pages::Chain {
            reader: &reader,
            runs,
        },
        pages,
        &staged,
        file,
        stop,
    );
    let _ = std::fs::remove_file(&staged);
    outcome
}

/// The byte runs of the pages a bitmap of `pages` pages sets, in order.
fn page_runs(words: &[u64], pages: u64) -> Vec<std::ops::Range<u64>> {
    let mut runs: Vec<std::ops::Range<u64>> = Vec::new();
    for page in 0..pages {
        let set = words
            .get((page / 64) as usize)
            .is_some_and(|word| word & (1 << (page % 64)) != 0);
        if !set {
            continue;
        }
        let at = page * PAGE_SIZE;
        match runs.last_mut() {
            Some(last) if last.end == at => last.end = at + PAGE_SIZE,
            _ => runs.push(at..at + PAGE_SIZE),
        }
    }
    runs
}

fn encode_pages(
    store: &PublicationStore,
    input: &SeedInput<'_>,
    source: &Pages<'_>,
    pages: u64,
    staged: &Path,
    file: File,
    stop: &Stop,
) -> Result<EncodedMemory> {
    let mut zero_words = vec![0u64; pages.div_ceil(64) as usize];
    let mut set_zero = |page: u64| {
        if let Some(word) = zero_words.get_mut((page / 64) as usize) {
            *word |= 1 << (page % 64);
        }
    };
    let codec = match input.compression {
        Compression::Zstd(_) => FrameCodec::Zstd,
        Compression::Lz4 | Compression::None => FrameCodec::Lz4,
    };
    let mut sink = match input.compression.compressor()? {
        None => DataSink::Raw(BufWriter::with_capacity(1 << 20, file)),
        Some(compressor) => DataSink::Frames(
            ZFileEncoder::with_compressor(
                BufWriter::with_capacity(1 << 20, file),
                FRAME_BYTES as u32,
                compressor,
                u64::MAX,
            )
            .context(LayerSnafu {
                what: "a generation's frames",
            })?,
        ),
    };
    let mut packed = Sha256::new();
    let mut data_pages = 0u64;
    let mut buf = vec![0u8; (PIECE_PAGES * PAGE_SIZE) as usize];
    let mut next = 0u64;
    let size = pages * PAGE_SIZE;
    let runs: Box<dyn Iterator<Item = Result<std::ops::Range<u64>>> + '_> = match source {
        Pages::Image(image) => Box::new(
            DataExtents::new(image, 0..size)
                .map(|run| run.context(ExtentsSnafu { path: input.image })),
        ),
        Pages::Chain { runs, .. } => Box::new(runs.iter().cloned().map(Ok)),
    };
    for run in runs {
        let run = run?;
        let first = (run.start / PAGE_SIZE).max(next);
        let end = run.end.div_ceil(PAGE_SIZE).min(pages);
        (next..first).for_each(&mut set_zero);
        let mut page = first;
        while page < end {
            stop.check()?;
            let count = (end - page).min(PIECE_PAGES);
            let piece = &mut buf[..(count * PAGE_SIZE) as usize];
            match source {
                Pages::Image(image) => {
                    image
                        .read_exact_at(piece, page * PAGE_SIZE)
                        .context(IoSnafu {
                            op: "read",
                            path: input.image,
                        })?
                }
                Pages::Chain { reader, .. } => {
                    reader.read(page * PAGE_SIZE, piece).context(ChainSnafu)?
                }
            }
            for (i, bytes) in piece.chunks_exact(PAGE_SIZE as usize).enumerate() {
                if bytes.iter().all(|&b| b == 0) {
                    set_zero(page + i as u64);
                } else {
                    sink.push(bytes, staged)?;
                    packed.update(bytes);
                    data_pages += 1;
                }
            }
            page += count;
        }
        next = next.max(end);
    }
    (next..pages).for_each(&mut set_zero);
    let packed: [u8; 32] = packed.finalize().into();

    let mut owned_words = vec![u64::MAX; pages.div_ceil(64) as usize];
    if let Some(last) = owned_words.last_mut()
        && !pages.is_multiple_of(64)
    {
        *last = (1u64 << (pages % 64)) - 1;
    }
    let owned = put_bitmap(store, &owned_words, pages)?;
    let zero = put_bitmap(store, &zero_words, pages)?;
    let zero_pages = pages - data_pages;

    let data = match sink {
        _ if data_pages == 0 => GenerationData::Empty,
        DataSink::Raw(sink) => {
            sink.into_inner()
                .map_err(|e| e.into_error())
                .context(IoSnafu {
                    op: "write the generation's data",
                    path: staged,
                })?;
            let object = commit_content(store, staged, DATA_MEDIA_TYPE)?;
            if object.name.content().map(|d| *d.as_bytes()) != Some(packed) {
                return VerifySnafu {
                    what: "the generation's raw data",
                }
                .fail();
            }
            GenerationData::Raw {
                object: object.chain_object(),
            }
        }
        DataSink::Frames(sink) => {
            let (sink, summary) = sink.finish().context(LayerSnafu {
                what: "a generation's frames",
            })?;
            sink.into_inner()
                .map_err(|e| e.into_error())
                .context(IoSnafu {
                    op: "write the generation's data",
                    path: staged,
                })?;
            let index = frame_index(staged)?;
            verify_frames(staged, &index, summary.encoded_len, data_pages, &packed)?;
            let object = commit_content(store, staged, DATA_MEDIA_TYPE)?;
            let index = put_content(store, &index, FRAME_INDEX_MEDIA_TYPE)?;
            GenerationData::Zfile {
                codec,
                object: object.chain_object(),
                index: index.chain_object(),
            }
        }
    };
    let state_digest = hash_file(input.state)?;
    let state_name = ObjectName::Content(state_digest);
    let state_size = std::fs::metadata(input.state)
        .context(IoSnafu {
            op: "stat",
            path: input.state,
        })?
        .len();
    store.link_object(&state_name, input.state, state_size)?;
    let document = MemoryChainDocument {
        minimum_reader_major: CHAIN_MAJOR,
        subject: input.subject,
        regions: input.regions.to_vec(),
        vmm: input.vmm.clone(),
        generations: vec![Generation {
            owned: owned.chain_object(),
            zero: zero.chain_object(),
            data,
            owned_pages: pages,
            zero_pages,
        }],
        state: ChainObject {
            media_type: DATA_MEDIA_TYPE.to_owned(),
            name: state_name,
            size: state_size,
        },
        max_generation_depth: MAX_GENERATION_DEPTH,
        producer: input.producer.to_owned(),
        prefetch: Vec::new(),
    }
    .freeze()
    .context(FormatSnafu {
        what: "a memory chain document",
    })?;
    finish(store, document)
}

fn finish(
    store: &PublicationStore,
    document: Frozen<MemoryChainDocument>,
) -> Result<EncodedMemory> {
    let name = ObjectName::Content(ObjectDigest::from_bytes(*document.identity().as_bytes()));
    store.write_object(&name, document.bytes())?;
    let document_object = StoredObject {
        name,
        size: document.bytes().len() as u64,
        media_type: MEMORY_CHAIN_MEDIA_TYPE.to_owned(),
    };
    let objects = document_objects(&document);
    Ok(EncodedMemory {
        document,
        document_object,
        objects,
    })
}

/// Encodes a bitmap of `pages` pages from its words, checks it decodes, and stores it.
fn put_bitmap(store: &PublicationStore, words: &[u64], pages: u64) -> Result<StoredObject> {
    let mut bytes = Vec::with_capacity(words.len() * 8 + 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let crc = crc32c::crc32c(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    GenerationBitmap::decode(&bytes, pages).context(FormatSnafu {
        what: "a generation bitmap",
    })?;
    put_content(store, &bytes, BITMAP_MEDIA_TYPE)
}

fn put_content(store: &PublicationStore, bytes: &[u8], media_type: &str) -> Result<StoredObject> {
    let name = ObjectName::Content(ObjectDigest::of_bytes(bytes));
    store.write_object(&name, bytes)?;
    Ok(StoredObject {
        name,
        size: bytes.len() as u64,
        media_type: media_type.to_owned(),
    })
}

fn commit_content(
    store: &PublicationStore,
    staged: &Path,
    media_type: &str,
) -> Result<StoredObject> {
    let name = ObjectName::Content(hash_file(staged)?);
    let size = std::fs::metadata(staged)
        .context(IoSnafu {
            op: "stat",
            path: staged,
        })?
        .len();
    // The staged file stays for the caller to remove; the store holds a link of it.
    let copy = staged.with_extension("named");
    std::fs::hard_link(staged, &copy).context(IoSnafu {
        op: "link",
        path: &copy,
    })?;
    store.commit(&copy, &name, size)?;
    Ok(StoredObject {
        name,
        size,
        media_type: media_type.to_owned(),
    })
}

/// A ZFile's frame index: its header, jump table and trailer back to back.
fn frame_index(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path).context(IoSnafu { op: "read", path })?;
    let zfile = ZFile::open(bytes.as_slice()).context(LayerSnafu {
        what: "a generation's frames",
    })?;
    let table = zfile.record().index_offset as usize;
    let mut index = Vec::with_capacity(ZFILE_RECORD_BYTES as usize + bytes.len() - table);
    index.extend_from_slice(bytes.get(..ZFILE_RECORD_BYTES as usize).unwrap_or_default());
    index.extend_from_slice(bytes.get(table..).unwrap_or_default());
    Ok(index)
}

/// Reads the frames back through the frame index: they must decode to the packed pages.
fn verify_frames(
    path: &Path,
    index: &[u8],
    encoded: u64,
    data_pages: u64,
    packed: &[u8; 32],
) -> Result<()> {
    let what = "a generation's frames read back";
    let zfile = ZFile::from_frame_index(index, encoded).context(LayerSnafu { what })?;
    if zfile.original_size() != data_pages * PAGE_SIZE {
        return VerifySnafu {
            what: "the generation's frame index",
        }
        .fail();
    }
    let source = crate::store::FileSource::open(path)?;
    let mut scratch = ReadScratch::new();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; (PIECE_PAGES * PAGE_SIZE) as usize];
    let mut at = 0u64;
    while at < zfile.original_size() {
        let n = (zfile.original_size() - at).min(buf.len() as u64) as usize;
        zfile
            .read_at(&source, at, &mut buf[..n], &mut scratch)
            .context(LayerSnafu { what })?;
        hasher.update(&buf[..n]);
        at += n as u64;
    }
    let back: [u8; 32] = hasher.finalize().into();
    if &back != packed {
        return VerifySnafu {
            what: "the generation's frames",
        }
        .fail();
    }
    Ok(())
}

/// The chain the control process encoded into the store: its document checked against its
/// identity and the artifact, and every object it names held at its size.
pub fn sealed_chain(
    store: &PublicationStore,
    chain: ChainIdentity,
    subject: ArtifactId,
) -> Result<EncodedMemory> {
    let name = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()));
    let path = store.object_path(&name);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return GoneSnafu {
                what: format!("the sealed memory chain {chain}"),
            }
            .fail();
        }
        Err(error) => {
            return Err(error).context(IoSnafu {
                op: "read",
                path: &path,
            });
        }
    };
    let document = MemoryChainDocument::decode(&bytes).context(FormatSnafu {
        what: "a sealed memory chain document",
    })?;
    if document.identity() != chain {
        return VerifySnafu {
            what: format!("the stored document of {chain}"),
        }
        .fail();
    }
    if document.subject != subject {
        return refused(format!(
            "a sealed chain whose subject is {}",
            document.subject
        ));
    }
    let encoded = finish(store, document)?;
    if let Some(missing) = encoded
        .objects
        .iter()
        .find(|o| !store.holds(&o.name, o.size))
    {
        return GoneSnafu {
            what: format!("{} of the sealed memory chain", missing.name),
        }
        .fail();
    }
    Ok(encoded)
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
