//! The memory of a publication: a full image encoded as a seed, a layered checkpoint's memory
//! encoded as one generation over its lineage, or a chain the control process encoded, checked.
//!
//! A seed starts with the **empty generation** of its length: every page owned as zero, one
//! bitmap object serving as both its bitmaps (the same for every chain of that length), and no
//! data. Where the image holds data, one generation over it owns the pages of the image's data
//! extents: its zero bitmap names those that read as zero, and its data packs every other page in
//! page order, raw or as a ZFile of 64 KiB LZ4 frames with a separate frame index (the ZFile's
//! header, jump table and trailer). A seed of the empty base itself is the empty generation
//! alone. A consumer maps the empty generation as the node's empty base of that length, with no
//! device, and only the data generation through one. Objects are named by their content, so an
//! encode retried after a crash names the same ones.

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;

use agentrun_artifact_format::{
    CHAIN_MAJOR, ChainObject, FRAME_BYTES, FrameCodec, Frozen, Generation, GenerationBitmap,
    GenerationData, MAX_FRAMES, MemoryChainDocument, ObjectName, PAGE_SIZE, PageRun, Region,
    VmmIdentity,
};
use agentrun_block_sys::{DataExtents, FileMapping};
use agentrun_chains::{ChainReader, DiskChain};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest};
use agentrun_layer_codec::{ByteSource as _, ReadScratch, ZFILE_RECORD_BYTES, ZFile, ZFileEncoder};
use snafu::ResultExt;

use crate::disk::hash_file;
use crate::error::{
    ChainSnafu, ExtentsSnafu, FormatSnafu, GoneSnafu, IoSnafu, LayerSnafu, PublicationError,
    Result, TooLargeSnafu, VerifySnafu, refused,
};
use crate::fold::{FOLDED, Tail};
use crate::record::{AnyCompressor, Compression, GrantedCopy};
use crate::stop::Stop;
use crate::store::{FileSource, Hashed, PublicationStore, StoredObject};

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
    /// Every object the document names and the store holds: bitmaps, data, frame indexes and the
    /// VMM state.
    pub objects: Vec<StoredObject>,
    /// The data objects it names that only the durable origin is asked for.
    pub referenced: Vec<StoredObject>,
}

impl EncodedMemory {
    /// The chain's identity.
    pub fn identity(&self) -> ChainIdentity {
        self.document.identity()
    }

    /// Every bitmap and frame index of the chain, newest generation last: what a restore reads
    /// before its guest runs.
    pub fn bitmaps_and_indexes(&self) -> Vec<StoredObject> {
        bitmaps_and_indexes(&self.document)
    }
}

/// Every bitmap and frame index `document` names, each once, newest generation last.
pub fn bitmaps_and_indexes(document: &MemoryChainDocument) -> Vec<StoredObject> {
    let mut out: Vec<StoredObject> = Vec::new();
    // Each once: the empty generation's one bitmap serves as both of its bitmaps.
    let mut push = |object: &ChainObject| {
        if !out.iter().any(|o| o.name == object.name) {
            out.push(stored(object));
        }
    };
    for generation in &document.generations {
        push(&generation.owned);
        push(&generation.zero);
        if let GenerationData::Zfile { index, .. } = &generation.data {
            push(index);
        }
    }
    out
}

/// The data objects of `document`'s generations, each once.
pub fn data_objects(document: &MemoryChainDocument) -> Vec<StoredObject> {
    let mut out: Vec<StoredObject> = Vec::new();
    for generation in &document.generations {
        let (GenerationData::Raw { object } | GenerationData::Zfile { object, .. }) =
            &generation.data
        else {
            continue;
        };
        if !out.iter().any(|o| o.name == object.name) {
            out.push(stored(object));
        }
    }
    out
}

/// Whether one more generation over the chain of `document` leaves it as it is, and so reads none
/// of its data: a chain at its deepest has its newest generation taken in.
pub fn stays_whole_below(document: &MemoryChainDocument) -> bool {
    let depth = document.generations.len();
    kept_beneath(depth, 0).is_ok_and(|kept| kept == depth)
}

fn stored(object: &ChainObject) -> StoredObject {
    StoredObject {
        name: object.name,
        size: object.size,
        media_type: object.media_type.clone(),
    }
}

/// Every object `document` names, each once: what a store must hold to hold the chain whole.
pub fn document_objects(document: &MemoryChainDocument) -> Vec<StoredObject> {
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
    /// A file of pages at their image offsets, perhaps shorter than the image: its holes and
    /// what lies past its end are not read.
    File(&'a File),
    /// A file of pages at their image offsets, of which only the runs named are read.
    Named {
        file: &'a File,
        runs: &'a [std::ops::Range<u64>],
    },
    /// The chain's view over its base: only the runs the base holds data in or a layer owns
    /// are read, each page from the layer that holds it.
    Chain {
        reader: &'a ChainReader,
        runs: Vec<std::ops::Range<u64>>,
    },
    /// The pages of `top` over the newest generations of the chain they extend, which the
    /// generation made of them takes in: each page `owned` names is read from `top`, every
    /// other page of `runs` from `tail`.
    Over {
        top: &'a Pages<'a>,
        owned: Vec<u64>,
        tail: RefCell<Tail>,
        runs: Vec<std::ops::Range<u64>>,
    },
}

/// The runs of an image that an encode reads, in bytes, ascending.
type Runs<'a> = Box<dyn Iterator<Item = Result<std::ops::Range<u64>>> + 'a>;

impl Pages<'_> {
    /// The runs worth reading of an image of `size` bytes; `path` names the source in an error.
    fn runs<'b>(&'b self, size: u64, path: &'b Path) -> Runs<'b> {
        match self {
            // A guest writes its pages at random: tens of thousands of runs of one page.
            Pages::Image(image) | Pages::File(image) => {
                match FileMapping::data(image, 0..size).context(ExtentsSnafu { path }) {
                    Ok(runs) => Box::new(runs.into_iter().map(Ok)),
                    Err(error) => Box::new(std::iter::once(Err(error))),
                }
            }
            Pages::Named { runs, .. } => Box::new(runs.iter().cloned().map(Ok)),
            Pages::Chain { runs, .. } | Pages::Over { runs, .. } => {
                Box::new(runs.iter().cloned().map(Ok))
            }
        }
    }

    /// Reads whole pages from page `first` on into `piece`.
    fn read(&self, first: u64, piece: &mut [u8], path: &Path) -> Result<()> {
        let at = first * PAGE_SIZE;
        match self {
            Pages::Image(image) => image
                .read_exact_at(piece, at)
                .context(IoSnafu { op: "read", path }),
            Pages::File(file) | Pages::Named { file, .. } => {
                read_full(file, piece, at).context(IoSnafu { op: "read", path })
            }
            Pages::Chain { reader, .. } => reader.read(at, piece).context(ChainSnafu),
            Pages::Over {
                top, owned, tail, ..
            } => {
                let mut tail = tail.borrow_mut();
                for (page, bytes) in (first..).zip(piece.chunks_exact_mut(PAGE_SIZE as usize)) {
                    match is_set(owned, page) {
                        true => top.read(page, bytes, path)?,
                        false => tail.read(page, bytes)?,
                    }
                }
                Ok(())
            }
        }
    }
}

/// How many of a chain's `depth` generations stay beneath one more that leaves room for
/// `reserve`: all, or, of a chain with no such room, all but the newest, which the one added
/// takes in.
fn kept_beneath(depth: usize, reserve: usize) -> Result<usize> {
    let most = usize::from(MAX_GENERATION_DEPTH);
    if depth + 1 + reserve <= most {
        return Ok(depth);
    }
    match depth.checked_sub(FOLDED) {
        Some(kept) if kept + 1 + reserve <= most => Ok(kept),
        _ => TooLargeSnafu {
            reason: "a memory chain at its deepest",
        }
        .fail(),
    }
}

/// The pages of `top` over the generations of `parent` from its `kept`th on.
fn over_the_newest<'a>(
    store: &PublicationStore,
    parent: &MemoryChainDocument,
    kept: usize,
    top: &'a Pages<'a>,
    path: &Path,
    stop: &Stop,
) -> Result<Pages<'a>> {
    let pages = parent.total_pages();
    let mut owned = vec![0u64; pages.div_ceil(64) as usize];
    for run in top.runs(pages * PAGE_SIZE, path) {
        let run = run?;
        (run.start / PAGE_SIZE..run.end.div_ceil(PAGE_SIZE).min(pages))
            .for_each(|page| set(&mut owned, page));
    }
    let tail = Tail::open(store, parent, kept, stop)?;
    let mut every = owned.clone();
    tail.owned(|page| set(&mut every, page));
    tracing::info!(
        subject = %parent.subject,
        generations = parent.generations.len(),
        kept,
        "a memory chain at its deepest: its newest generations are folded into the one added"
    );
    Ok(Pages::Over {
        top,
        owned,
        tail: RefCell::new(tail),
        runs: page_runs(&every, pages),
    })
}

/// Sets the bit of `page` in `words`; one past their end is ignored.
fn set(words: &mut [u64], page: u64) {
    if let Some(word) = words.get_mut((page / 64) as usize) {
        *word |= 1 << (page % 64);
    }
}

/// Whether the bit of `page` in `words` is set.
fn is_set(words: &[u64], page: u64) -> bool {
    words
        .get((page / 64) as usize)
        .is_some_and(|word| word & (1 << (page % 64)) != 0)
}

/// The data of a generation in the making.
enum DataSink {
    Raw(BufWriter<Hashed<File>>),
    Frames(ZFileEncoder<BufWriter<Hashed<File>>, AnyCompressor>),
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

/// Encodes the full image `input` names as a seed into the store: the empty generation, then
/// one generation owning the pages of the image's data extents.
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

/// Encodes a layered checkpoint's memory as a seed of its lineage's view: the empty generation,
/// then one generation owning the pages the base holds data in or a layer owns, each read from
/// the layer that holds it and each a layer owns as zero stored as zero. A chain that stands on
/// a remote part, whose pages only its device serves, is refused.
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
    let mut mark = |page: u64| set(&mut read, page);
    let data = FileMapping::data(&base, 0..pages * PAGE_SIZE);
    for run in data.context(ExtentsSnafu { path: seed.image })? {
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

/// What the chains of a running handoff's rounds name of the VMM until the stop's capture names
/// its own.
pub const ROUNDS_VMM: &str = "rounds";

/// One more generation of a running handoff's chain: a round's pages, or the stop's.
#[derive(Clone, Debug)]
pub struct GenerationOver<'a> {
    /// The pages, at their image offsets: each page the file holds data in is owned, and a
    /// hole is not; what lies past its end is a hole.
    pub file: &'a Path,
    /// The chain it is one more generation of; none for a booted guest's first round, whose
    /// memory holds no page but those the round copied: a seed, every page it does not hold
    /// zero.
    pub parent: Option<ChainIdentity>,
    /// The guest's regions; none keeps the parent's, or makes a first round's one region of
    /// the file's length.
    pub regions: Option<&'a [Region]>,
    /// The VMM; none keeps the parent's, or names [`ROUNDS_VMM`].
    pub vmm: Option<VmmIdentity>,
    /// The VMM state file; none keeps the parent's, or names an empty state.
    pub state: Option<&'a Path>,
    /// How the data is stored.
    pub compression: Compression,
    /// The artifact the chain realizes.
    pub subject: ArtifactId,
    /// The producer build the document names.
    pub producer: &'a str,
    /// The generations that must stay free beside this one (a round leaves one for the stop).
    pub reserve: usize,
    /// The byte runs of the pages it owns, where the caller names them; none takes the file's
    /// data runs, on a filesystem that shows holes page by page.
    pub owned: Option<&'a [std::ops::Range<u64>]>,
    /// The parent is the chain the guest's memory stood on before its first round, another
    /// checkpoint's: whose subject the parent's need not be, nor of its tenant. The guest was
    /// restored from it, so its tenant may read it, and the origin's store judges by the same rule
    /// what an artifact may name.
    pub lineage: bool,
}

/// Encodes one more generation of a running handoff's chain: a round's or the stop's pages,
/// over the round before. It compares nothing: each page the file holds is stored, a zero page
/// as zero.
pub fn encode_over(
    store: &PublicationStore,
    input: &GenerationOver<'_>,
    stop: &Stop,
) -> Result<EncodedMemory> {
    let file = File::open(input.file).context(IoSnafu {
        op: "open",
        path: input.file,
    })?;
    let len = file
        .metadata()
        .context(IoSnafu {
            op: "stat",
            path: input.file,
        })?
        .len();
    let parent = input
        .parent
        .map(|chain| stored_document(store, chain))
        .transpose()?;
    if let Some(parent) = &parent
        && parent.subject != input.subject
        && !input.lineage
    {
        return refused(format!(
            "a parent chain whose subject is {}",
            parent.subject
        ));
    }
    let image = [Region {
        guest_base: 0,
        len: len.div_ceil(PAGE_SIZE) * PAGE_SIZE,
    }];
    let regions: Vec<Region> = match (input.regions, &parent) {
        (Some(regions), _) => regions.to_vec(),
        (None, Some(parent)) => parent.regions.clone(),
        (None, None) => image.to_vec(),
    };
    let pages = regions
        .iter()
        .map(|r| r.len / PAGE_SIZE)
        .fold(0u64, u64::saturating_add);
    if pages == 0
        || len > pages * PAGE_SIZE
        || parent
            .as_ref()
            .is_some_and(|parent| parent.total_pages() != pages)
    {
        return refused(format!(
            "a generation of {len} bytes over regions of {pages} pages"
        ));
    }
    let depth = parent.as_ref().map_or(0, |parent| parent.generations.len());
    let kept = kept_beneath(depth, input.reserve)?;
    if input.compression != Compression::None
        && (pages * PAGE_SIZE).div_ceil(FRAME_BYTES) > MAX_FRAMES
    {
        return TooLargeSnafu {
            reason: "compressed memory above 1 TiB",
        }
        .fail();
    }
    // An extension owns the pages its file holds data in: a filesystem that shows no holes
    // would make it own every page, each hole as zero over the round before.
    if parent.is_some()
        && input.owned.is_none()
        && !shows_holes(input.file.parent().unwrap_or(Path::new(".")))?
    {
        return refused("a generation over a filesystem that shows no holes");
    }
    let (staged, out) = store.create_staged("generation")?;
    let named;
    let source = match input.owned {
        Some(runs) => {
            named = runs.to_vec();
            Pages::Named {
                file: &file,
                runs: &named,
            }
        }
        None => Pages::File(&file),
    };
    let encode = |source: &Pages<'_>, out: File| {
        encode_generation(
            store,
            &GenerationInput {
                source,
                path: input.file,
                pages,
                compression: input.compression,
                owned_only: parent.is_some(),
            },
            &staged,
            out,
            stop,
        )
    };
    let generation = match &parent {
        Some(parent) if kept < depth => {
            over_the_newest(store, parent, kept, &source, input.file, stop)
                .and_then(|folded| encode(&folded, out))
        }
        _ => encode(&source, out),
    };
    let _ = std::fs::remove_file(&staged);
    let generation = generation?;
    let state = match (input.state, &parent) {
        (Some(path), _) => link_state(store, path)?,
        (None, Some(parent)) => parent.state.clone(),
        (None, None) => put_content(store, &[], DATA_MEDIA_TYPE)?.chain_object(),
    };
    let rounds = || VmmIdentity {
        backend: ROUNDS_VMM.to_owned(),
        snapshot_format: ROUNDS_VMM.to_owned(),
        cpu_template: ROUNDS_VMM.to_owned(),
    };
    let vmm = match (&input.vmm, &parent) {
        (Some(vmm), _) => vmm.clone(),
        (None, Some(parent)) => parent.vmm.clone(),
        (None, None) => rounds(),
    };
    let mut generations = parent
        .as_ref()
        .map(|parent| parent.generations.clone())
        .unwrap_or_default();
    generations.truncate(kept);
    generations.push(generation);
    // A round carries the recorded order of the chain it extends: its restore reads first what
    // the parent's did.
    let prefetch = parent
        .as_ref()
        .map(|parent| parent.prefetch.clone())
        .unwrap_or_default();
    let document = MemoryChainDocument {
        minimum_reader_major: CHAIN_MAJOR,
        subject: input.subject,
        regions,
        vmm,
        generations,
        state,
        max_generation_depth: MAX_GENERATION_DEPTH,
        producer: input.producer.to_owned(),
        prefetch,
    }
    .freeze()
    .context(FormatSnafu {
        what: "a memory chain document",
    })?;
    finish(store, document)
}

/// A layered checkpoint's memory over a served chain: the layers its hold keeps over the
/// memory device, encoded as one generation over the chain the device served.
#[derive(Clone, Debug)]
pub struct LayersOver<'a> {
    /// The chain the device served; the store holds its document.
    pub parent: ChainIdentity,
    /// The directory of the layers.
    pub dir: &'a Path,
    /// The newest layer's name.
    pub head: &'a str,
    /// A file of the chain's size in place of the device the layers stood on: only the pages a
    /// layer owns are read, never this.
    pub base: &'a Path,
    /// The guest's regions, whose pages the parent's must number.
    pub regions: &'a [Region],
    /// The VMM.
    pub vmm: VmmIdentity,
    /// The VMM state file.
    pub state: &'a Path,
    /// How the data is stored.
    pub compression: Compression,
    /// The artifact the chain realizes. The parent's may be another tenant's: a guest often starts
    /// from a template that its tenant may read and does not own.
    pub subject: ArtifactId,
    /// The producer build the document names.
    pub producer: &'a str,
}

/// Encodes the layers `input` names as one more generation of the chain the guest's memory
/// device served: the generation owns each page a layer owns, read from the newest layer that
/// holds it, a page a layer owns as zero stored as zero. Nothing of the parent is read. Layers
/// over a remote part of the parent stop at the part: the part is the parent's newest
/// generations, and only the layers above it are encoded.
pub fn encode_layers_over(
    store: &PublicationStore,
    input: &LayersOver<'_>,
    stop: &Stop,
) -> Result<EncodedMemory> {
    let parent = stored_document(store, input.parent)?;
    let pages = input
        .regions
        .iter()
        .map(|r| r.len / PAGE_SIZE)
        .fold(0u64, u64::saturating_add);
    let chain = DiskChain::from_head(input.dir, input.head).context(ChainSnafu)?;
    if pages == 0 || parent.total_pages() != pages || chain.size() != pages * PAGE_SIZE {
        return refused(format!(
            "layers of {} bytes over a chain of {} pages for regions of {pages} pages",
            chain.size(),
            parent.total_pages()
        ));
    }
    let kept = kept_beneath(parent.generations.len(), 0)?;
    if input.compression != Compression::None
        && (pages * PAGE_SIZE).div_ceil(FRAME_BYTES) > MAX_FRAMES
    {
        return TooLargeSnafu {
            reason: "compressed memory above 1 TiB",
        }
        .fail();
    }
    // The layers above a remote part, which must be the parent's newest generations.
    let part = chain.sealed().iter().position(|sealed| {
        sealed.header.part_kind == agentrun_cow::delta::PartKind::RemoteDescriptor
    });
    if let Some(at) = part {
        let names_parent = chain.sealed()[at]
            .header
            .remote
            .as_ref()
            .is_some_and(|remote| {
                remote.digest == *input.parent.as_bytes()
                    && usize::try_from(remote.last).ok() == parent.generations.len().checked_sub(1)
            });
        if !names_parent {
            return refused(format!(
                "layers over a remote part that is not the newest of {}",
                input.parent
            ));
        }
    }
    let above = part.map_or(usize::MAX, |at| at + usize::from(chain.writer().is_some()));
    let reader = ChainReader::open(&chain, input.base).context(ChainSnafu)?;
    let mut owned = vec![0u64; pages.div_ceil(64) as usize];
    let mut position = 0;
    while let Some(map) = reader.map(position).filter(|_| position < above) {
        stop.check()?;
        for (block, _) in map.owned() {
            set(&mut owned, block);
        }
        position += 1;
    }
    let mut source = Pages::Chain {
        reader: &reader,
        runs: page_runs(&owned, pages),
    };
    let layers;
    if kept < parent.generations.len() {
        layers = source;
        source = over_the_newest(store, &parent, kept, &layers, input.dir, stop)?;
    }
    let (staged, out) = store.create_staged("generation")?;
    let generation = encode_generation(
        store,
        &GenerationInput {
            source: &source,
            path: input.dir,
            pages,
            compression: input.compression,
            owned_only: true,
        },
        &staged,
        out,
        stop,
    );
    let _ = std::fs::remove_file(&staged);
    let generation = generation?;
    let mut generations = parent.generations.clone();
    generations.truncate(kept);
    generations.push(generation);
    let document = MemoryChainDocument {
        minimum_reader_major: CHAIN_MAJOR,
        subject: input.subject,
        regions: input.regions.to_vec(),
        vmm: input.vmm.clone(),
        generations,
        state: link_state(store, input.state)?,
        max_generation_depth: MAX_GENERATION_DEPTH,
        producer: input.producer.to_owned(),
        // The recorded first reads of the chain extended, as a round over a chain carries them:
        // a read record the node kept replaces them.
        prefetch: parent.prefetch.clone(),
    }
    .freeze()
    .context(FormatSnafu {
        what: "a memory chain document",
    })?;
    finish(store, document)
}

/// Whether the store holds `chain` whole: its document and every object it names, each at its
/// size. Any chain it holds whole takes a generation more: one at its deepest folds.
pub fn holds_whole(store: &PublicationStore, chain: ChainIdentity) -> Result<bool> {
    let document = match stored_document(store, chain) {
        Ok(document) => document,
        Err(PublicationError::Gone { .. }) => return Ok(false),
        Err(error) => return Err(error),
    };
    Ok(document_objects(&document)
        .iter()
        .all(|object| store.holds(&object.name, object.size)))
}

/// Whether the filesystem of `dir` shows a file's holes page by page: a probe of 16 pages whose
/// second page alone is written must read as data there and nowhere else.
pub fn shows_holes(dir: &Path) -> Result<bool> {
    // Elsewhere (APFS) a file's holes come and go with how it was written.
    if !cfg!(target_os = "linux") {
        return Ok(false);
    }
    let probe = dir.join(format!(".hole-probe-{}", std::process::id()));
    let outcome = (|| -> std::io::Result<bool> {
        let file = File::create(&probe)?;
        file.set_len(16 * PAGE_SIZE)?;
        file.write_all_at(&[1u8; PAGE_SIZE as usize], PAGE_SIZE)?;
        let runs = DataExtents::collect(&file, 0..16 * PAGE_SIZE).map_err(std::io::Error::other)?;
        Ok(matches!(runs.as_slice(), [only] if *only == (PAGE_SIZE..2 * PAGE_SIZE)))
    })();
    let _ = std::fs::remove_file(&probe);
    outcome.context(IoSnafu {
        op: "probe the holes of",
        path: dir,
    })
}

/// The byte runs of the pages a bitmap of `pages` pages sets, in order.
fn page_runs(words: &[u64], pages: u64) -> Vec<std::ops::Range<u64>> {
    let mut runs: Vec<std::ops::Range<u64>> = Vec::new();
    for page in 0..pages {
        if !is_set(words, page) {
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

/// The empty generation of `pages` pages: its one bitmap of every page stored once, serving as
/// both its bitmaps.
fn empty_generation(store: &PublicationStore, pages: u64) -> Result<Generation> {
    let bitmap = put_content(
        store,
        &GenerationBitmap::every_page(pages).encode(),
        BITMAP_MEDIA_TYPE,
    )?
    .chain_object();
    Ok(Generation {
        owned: bitmap.clone(),
        zero: bitmap,
        data: GenerationData::Empty,
        owned_pages: pages,
        zero_pages: pages,
    })
}

/// Whether `source` names any run of pages: an image with no data extent is the empty base.
fn holds_runs(source: &Pages<'_>, size: u64, path: &Path) -> Result<bool> {
    Ok(source.runs(size, path).next().transpose()?.is_some())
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
    let mut generations = vec![empty_generation(store, pages)?];
    if holds_runs(source, pages * PAGE_SIZE, input.image)? {
        generations.push(encode_generation(
            store,
            &GenerationInput {
                source,
                path: input.image,
                pages,
                compression: input.compression,
                owned_only: true,
            },
            staged,
            file,
            stop,
        )?);
    }
    let state = link_state(store, input.state)?;
    let document = MemoryChainDocument {
        minimum_reader_major: CHAIN_MAJOR,
        subject: input.subject,
        regions: input.regions.to_vec(),
        vmm: input.vmm.clone(),
        generations,
        state,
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

/// Stores the VMM state file at `path` by its content; answers the object.
fn link_state(store: &PublicationStore, path: &Path) -> Result<ChainObject> {
    let digest = hash_file(path)?;
    let name = ObjectName::Content(digest);
    let size = std::fs::metadata(path)
        .context(IoSnafu { op: "stat", path })?
        .len();
    store.link_object(&name, path, size)?;
    Ok(ChainObject {
        media_type: DATA_MEDIA_TYPE.to_owned(),
        name,
        size,
    })
}

/// What one generation is encoded from.
struct GenerationInput<'a, 'b> {
    source: &'a Pages<'b>,
    /// The file the pages are read from, for errors.
    path: &'a Path,
    /// The guest's pages.
    pages: u64,
    compression: Compression,
    /// Whether the generation owns only the pages the source's runs cover (an extension), or
    /// every page, the rest as zero (a seed).
    owned_only: bool,
}

/// Encodes one generation into the store: its owned and zero bitmaps and its data, the data
/// pages in page order.
fn encode_generation(
    store: &PublicationStore,
    input: &GenerationInput<'_, '_>,
    staged: &Path,
    file: File,
    stop: &Stop,
) -> Result<Generation> {
    let pages = input.pages;
    let source = input.source;
    let mut zero_words = vec![0u64; pages.div_ceil(64) as usize];
    let mut owned_words = vec![0u64; pages.div_ceil(64) as usize];
    let codec = match input.compression {
        Compression::Zstd(_) => FrameCodec::Zstd,
        Compression::Lz4 | Compression::None => FrameCodec::Lz4,
    };
    let file = BufWriter::with_capacity(1 << 20, Hashed::new(file));
    let mut sink = match input.compression.compressor()? {
        None => DataSink::Raw(file),
        Some(compressor) => {
            DataSink::Frames(store.zfile(file, FRAME_BYTES as u32, compressor).context(
                LayerSnafu {
                    what: "a generation's frames",
                },
            )?)
        }
    };
    let mut packed = 0u32;
    let mut data_pages = 0u64;
    let mut owned_pages = 0u64;
    let mut buf = vec![0u8; (PIECE_PAGES * PAGE_SIZE) as usize];
    let mut next = 0u64;
    for run in source.runs(pages * PAGE_SIZE, input.path) {
        let run = run?;
        let first = (run.start / PAGE_SIZE).max(next);
        let end = run.end.div_ceil(PAGE_SIZE).min(pages);
        if !input.owned_only {
            for page in next..first {
                set(&mut zero_words, page);
            }
        }
        let mut page = first;
        while page < end {
            stop.check()?;
            let count = (end - page).min(PIECE_PAGES);
            let piece = &mut buf[..(count * PAGE_SIZE) as usize];
            source.read(page, piece, input.path)?;
            for (i, bytes) in piece.chunks_exact(PAGE_SIZE as usize).enumerate() {
                let at = page + i as u64;
                set(&mut owned_words, at);
                owned_pages += 1;
                if bytes.iter().all(|&b| b == 0) {
                    set(&mut zero_words, at);
                } else {
                    sink.push(bytes, staged)?;
                    packed = agentrun_artifact_format::crc32c_append(packed, bytes);
                    data_pages += 1;
                }
            }
            page += count;
        }
        next = next.max(end);
    }
    if !input.owned_only {
        for page in next..pages {
            set(&mut zero_words, page);
        }
        owned_words.fill(u64::MAX);
        if let Some(last) = owned_words.last_mut()
            && !pages.is_multiple_of(64)
        {
            *last = (1u64 << (pages % 64)) - 1;
        }
        owned_pages = pages;
    }
    let owned = put_bitmap(store, &owned_words, pages)?;
    let zero = put_bitmap(store, &zero_words, pages)?;
    let zero_pages = owned_pages - data_pages;

    let data = match sink {
        _ if data_pages == 0 => GenerationData::Empty,
        DataSink::Raw(sink) => {
            let (digest, size) = written(sink, staged)?;
            let file = opened(staged)?;
            verify_packed(data_pages, packed, &mut |at, out| {
                file.read_exact_at(out, at).context(IoSnafu {
                    op: "read back",
                    path: staged,
                })
            })?;
            let object = commit_content(store, staged, digest, size, DATA_MEDIA_TYPE)?;
            GenerationData::Raw {
                object: object.chain_object(),
            }
        }
        DataSink::Frames(sink) => {
            let (sink, summary) = sink.finish().context(LayerSnafu {
                what: "a generation's frames",
            })?;
            let (digest, size) = written(sink, staged)?;
            let index = frame_index(staged)?;
            verify_frames(staged, &index, summary.encoded_len, data_pages, packed)?;
            let object = commit_content(store, staged, digest, size, DATA_MEDIA_TYPE)?;
            let index = put_content(store, &index, FRAME_INDEX_MEDIA_TYPE)?;
            GenerationData::Zfile {
                codec,
                object: object.chain_object(),
                index: index.chain_object(),
            }
        }
    };
    Ok(Generation {
        owned: owned.chain_object(),
        zero: zero.chain_object(),
        data,
        owned_pages,
        zero_pages,
    })
}

/// Reads all of `buf` at `offset`; past the file's end reads as zero.
fn read_full(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        let n = match file.read_at(&mut buf[done..], offset + done as u64) {
            Ok(n) => n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if n == 0 {
            buf[done..].fill(0);
            break;
        }
        done += n;
    }
    Ok(())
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
        referenced: Vec::new(),
    })
}

/// Encodes a bitmap of `pages` pages from its words, checks it decodes, and stores it.
fn put_bitmap(store: &PublicationStore, words: &[u64], pages: u64) -> Result<StoredObject> {
    let mut bytes = Vec::with_capacity(words.len() * 8 + 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let crc = agentrun_artifact_format::crc32c(&bytes);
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

fn opened(path: &Path) -> Result<File> {
    File::open(path).context(IoSnafu { op: "open", path })
}

/// Ends what was written into the staged file; answers its SHA-256 and its size.
fn written(sink: BufWriter<Hashed<File>>, staged: &Path) -> Result<(ObjectDigest, u64)> {
    let hashed = (sink.into_inner())
        .map_err(|error| error.into_error())
        .context(IoSnafu {
            op: "write the generation's data",
            path: staged,
        })?;
    Ok(hashed.finish())
}

/// Stores the staged file, `size` bytes that hash to `digest`, by its content.
fn commit_content(
    store: &PublicationStore,
    staged: &Path,
    digest: ObjectDigest,
    size: u64,
    media_type: &str,
) -> Result<StoredObject> {
    let name = ObjectName::Content(digest);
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
    let source = FileSource::open(path)?;
    let zfile = ZFile::open(&source).context(LayerSnafu {
        what: "a generation's frames",
    })?;
    let table = zfile.record().index_offset;
    let header = ZFILE_RECORD_BYTES as usize;
    let mut index = vec![0u8; header + source.len().saturating_sub(table) as usize];
    let (first, rest) = index.split_at_mut(header);
    let file = opened(path)?;
    (file.read_exact_at(first, 0))
        .and_then(|()| file.read_exact_at(rest, table))
        .context(IoSnafu {
            op: "read the frame index of",
            path,
        })?;
    Ok(index)
}

/// Reads the frames back through the frame index: they must decode to the packed pages.
fn verify_frames(
    path: &Path,
    index: &[u8],
    encoded: u64,
    data_pages: u64,
    packed: u32,
) -> Result<()> {
    let what = "a generation's frames read back";
    let zfile = ZFile::from_frame_index(index, encoded).context(LayerSnafu { what })?;
    if zfile.original_size() != data_pages * PAGE_SIZE {
        return VerifySnafu {
            what: "the generation's frame index",
        }
        .fail();
    }
    let source = FileSource::open(path)?;
    let mut scratch = ReadScratch::new();
    verify_packed(data_pages, packed, &mut |at, out| {
        zfile
            .read_at(&source, at, out, &mut scratch)
            .context(LayerSnafu { what })
    })
}

/// Reads the packed pages back by `read`: their CRC32C must be `packed`, that of the pages given.
fn verify_packed(
    data_pages: u64,
    packed: u32,
    read: &mut dyn FnMut(u64, &mut [u8]) -> Result<()>,
) -> Result<()> {
    let size = data_pages * PAGE_SIZE;
    let mut buf = vec![0u8; (PIECE_PAGES * PAGE_SIZE) as usize];
    let (mut at, mut back) = (0u64, 0u32);
    while at < size {
        let n = (size - at).min(buf.len() as u64) as usize;
        read(at, &mut buf[..n])?;
        back = agentrun_artifact_format::crc32c_append(back, &buf[..n]);
        at += n as u64;
    }
    if back != packed {
        return VerifySnafu {
            what: "the generation's data",
        }
        .fail();
    }
    Ok(())
}

/// The document of the chain `chain` the store holds, checked against its identity.
fn stored_document(
    store: &PublicationStore,
    chain: ChainIdentity,
) -> Result<Frozen<MemoryChainDocument>> {
    let name = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()));
    let path = store.object_path(&name);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return GoneSnafu {
                what: format!("the memory chain {chain}"),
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
        what: "a stored memory chain document",
    })?;
    if document.identity() != chain {
        return VerifySnafu {
            what: format!("the stored document of {chain}"),
        }
        .fail();
    }
    Ok(document)
}

/// The chain of `chain`'s objects whose document names `prefetch` as its recorded order: a
/// document of its own, stored beside `chain`'s, over the same objects. The runs are checked as
/// every document's are: inside the image, none overlapping, at most 16,384.
pub fn with_prefetch(
    store: &PublicationStore,
    chain: ChainIdentity,
    prefetch: Vec<PageRun>,
) -> Result<EncodedMemory> {
    let mut document = stored_document(store, chain)?.document().clone();
    document.prefetch = prefetch;
    let document = document.freeze().context(FormatSnafu {
        what: "a memory chain document with its recorded order",
    })?;
    finish(store, document)
}

/// The chain the control process encoded into the store: its document checked against its
/// identity and the artifact, and every object it names held at its size.
pub fn sealed_chain(
    store: &PublicationStore,
    chain: ChainIdentity,
    subject: ArtifactId,
) -> Result<EncodedMemory> {
    extended_chain(store, chain, subject, &[])
}

/// [`sealed_chain`] of a chain that references the data objects of `referenced`, which the store
/// need not hold. What a restore reads before its guest runs is held whatever the list says.
pub fn extended_chain(
    store: &PublicationStore,
    chain: ChainIdentity,
    subject: ArtifactId,
    referenced: &[GrantedCopy],
) -> Result<EncodedMemory> {
    let document = stored_document(store, chain)?;
    if document.subject != subject {
        return refused(format!(
            "a sealed chain whose subject is {}",
            document.subject
        ));
    }
    let mut encoded = finish(store, document)?;
    let mut data = data_objects(&encoded.document);
    data.retain(|object| referenced.iter().any(|copy| copy.name == object.name));
    let is_data = |object: &StoredObject| data.iter().any(|of| of.name == object.name);
    encoded.objects.retain(|object| !is_data(object));
    encoded.referenced = data;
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
