//! Chains opened for serving: a memory chain's generations (bitmaps, frame indexes and data
//! readers) and a disk chain's layers, each object read through a byte source its caller
//! chooses (a broker for a served backing, complete local objects for a flatten).
//!
//! A founding opens its chain in one ask: a memory chain's bitmaps and frame indexes, and a
//! disk chain's bootstrap, are read together rather than one after another, each a round trip
//! a first guest would pay ([`open_memory_with`], [`open_disk_kept_with`]).
//!
//! A disk chain's device read that lacks bytes the node does not hold is a task of the device
//! reads' runtime ([`ChainBacking::waiting`]): it takes room among the buffers every device's
//! waiting reads share, warms what its chain lacks through the broker, then decodes from what
//! is held and the bytes its warms waited for, holding no thread while it waits.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use agentrun_artifact_format::{
    DiskChainDocument, Generation, GenerationData, MemoryChainDocument, ObjectName,
};
use agentrun_error::BoxError;
use agentrun_layer_codec::{ByteSource, ChainReader, HeldDisk, ReadScratch};
use agentrun_pager::{DecodedGeneration, GenerationChain, PageFetch};
use agentrun_remote_reads::{Delivered, ObjectRef, RangeBroker};
use agentrun_ublk::{Detached, Handed};
use snafu::ResultExt;
use tokio::runtime::Handle;

use crate::error::{BackingSnafu, FormatSnafu, LayerSnafu, PagerSnafu, RemoteError, Result};
use crate::generations::Generations;
use crate::indexes::{ChainIndexes, IndexRoom};
use crate::metrics::{HeldBaseOutcome, METRICS, WaitingKind};
use crate::rooms::ReadRooms;

/// The most bytes of a bitmap or a frame index read whole.
pub const MAX_INDEX_BYTES: u64 = 256 << 20;

/// A memory chain opened for reading: its document, its generation chain, and each
/// generation's data reader with the source of its data object.
#[derive(Debug)]
pub struct OpenedMemory<S> {
    pub document: MemoryChainDocument,
    pub chain: GenerationChain,
    pub readers: Vec<(PageFetch, Option<S>)>,
    /// Every generation decoded: who opens another part of the chain next keeps them until then.
    pub decoded: Vec<DecodedGeneration>,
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
/// sources `source` makes, one after another.
pub fn open_memory<S: ByteSource>(
    text: &str,
    source: impl Fn(ObjectRef) -> S,
) -> Result<OpenedMemory<S>> {
    open_memory_with(
        text,
        None,
        |objects| {
            objects
                .iter()
                .map(|object| read_whole(&source(*object)))
                .collect()
        },
        |object| object,
        &source,
    )
}

/// Opens the memory chain whose canonical document is `text`: the owned bitmap, zero bitmap and
/// frame index of every generation that `shared` does not hold read in one ask of `fetch`, which
/// answers each object's bytes whole in the order asked; its data objects named as `bind` names them (under the copy a grant
/// binds each to), and read through the sources `source` makes of the named objects. Every read
/// and warm of a generation's data names its object as `bind` did, whatever reads it.
pub fn open_memory_with<S: ByteSource>(
    text: &str,
    shared: Option<&Generations>,
    fetch: impl Fn(&[ObjectRef]) -> Result<Vec<Vec<u8>>>,
    bind: impl Fn(ObjectRef) -> ObjectRef,
    source: impl Fn(ObjectRef) -> S,
) -> Result<OpenedMemory<S>> {
    let frozen = MemoryChainDocument::decode(text.as_bytes()).context(FormatSnafu)?;
    let document = frozen.document().clone();
    let decode = |generations: &[&Generation]| decode(document.total_pages(), generations, &fetch);
    let decoded = match shared {
        Some(shared) => shared.of(&document, decode)?,
        None => decode(&document.generations.iter().collect::<Vec<_>>())?,
    };
    let bitmaps = decoded.iter().map(|one| Arc::clone(&one.pages)).collect();
    let chain = GenerationChain::new(&document, bitmaps).context(PagerSnafu)?;
    let readers = decoded.iter().map(|one| {
        let fetch = one.fetch.clone().bind(&bind);
        let data = fetch.object().map(|object| source(*object));
        (fetch, data)
    });
    Ok(OpenedMemory {
        readers: readers.collect(),
        document,
        chain,
        decoded,
    })
}

/// Decodes `generations` of an image of `pages` pages from their objects, read in one ask of
/// `fetch`.
fn decode(
    pages: u64,
    generations: &[&Generation],
    fetch: impl Fn(&[ObjectRef]) -> Result<Vec<Vec<u8>>>,
) -> Result<Vec<DecodedGeneration>> {
    let mut asked = Vec::with_capacity(generations.len() * 3);
    for generation in generations {
        asked.push(ObjectRef::new(generation.owned.name, generation.owned.size));
        asked.push(ObjectRef::new(generation.zero.name, generation.zero.size));
        if let GenerationData::Zfile { index, .. } = &generation.data {
            asked.push(ObjectRef::new(index.name, index.size));
        }
    }
    if let Some(object) = asked.iter().find(|object| object.size > MAX_INDEX_BYTES) {
        return Err(RemoteError::refused(
            format!("an index object of {} bytes is over its bound", object.size),
            false,
        ));
    }
    let answered = fetch(&asked)?;
    if answered.len() != asked.len()
        || answered
            .iter()
            .zip(&asked)
            .any(|(bytes, object)| bytes.len() as u64 != object.size)
    {
        return Err(RemoteError::refused(
            "a chain's indexes were answered short",
            true,
        ));
    }
    let mut answered = answered.into_iter();
    let mut next = || answered.next().unwrap_or_default();
    let decoded = generations.iter().map(|generation| {
        let owned = next();
        let zero = next();
        let index = match &generation.data {
            GenerationData::Zfile { .. } => Some(next()),
            GenerationData::Empty | GenerationData::Raw { .. } => None,
        };
        DecodedGeneration::decode(generation, pages, &owned, &zero, index.as_deref())
            .context(PagerSnafu)
    });
    decoded.collect()
}

/// A disk chain that was opened: its document, its reader, and the room that its index has for as
/// long as the reader is kept.
pub type OpenedDisk<S> = (DiskChainDocument, ChainReader<S>, IndexRoom);

/// Opens the disk chain whose canonical document is `text`, reading each layer's object
/// through the sources `source` makes, its index in the room of `indexes`.
pub fn open_disk<S: ByteSource>(
    text: &str,
    indexes: &ChainIndexes,
    source: impl Fn(ObjectRef) -> S,
) -> Result<OpenedDisk<S>> {
    open_disk_kept(text, None, indexes, source)
}

/// Opens the disk chain whose canonical document is `text`, each compressed layer keeping the
/// blocks it decodes in `cache`; without a cache it opens as [`open_disk`] does.
pub fn open_disk_kept<S: ByteSource>(
    text: &str,
    cache: Option<&Arc<dyn agentrun_layer_codec::DecodedBlocks>>,
    indexes: &ChainIndexes,
    source: impl Fn(ObjectRef) -> S,
) -> Result<OpenedDisk<S>> {
    let frozen = DiskChainDocument::decode(text.as_bytes()).context(FormatSnafu)?;
    let document = frozen.document().clone();
    let room = indexes.to_open(&document)?;
    let sources = document
        .lowers
        .iter()
        .map(|layer| source(ObjectRef::new(layer.name, layer.encoded_size)))
        .collect();
    let (reader, room) = open_reader(&document, sources, None, cache, room)?;
    Ok((document, reader, room))
}

/// Opens the reader of `document`, whose layers lie on `base` where there is one; of `room`, which
/// was taken for the open, it keeps what its index takes.
fn open_reader<S: ByteSource>(
    document: &DiskChainDocument,
    sources: Vec<S>,
    base: Option<Arc<dyn HeldDisk>>,
    cache: Option<&Arc<dyn agentrun_layer_codec::DecodedBlocks>>,
    room: IndexRoom,
) -> Result<(ChainReader<S>, IndexRoom)> {
    let opened = ChainReader::open_over(document, sources, base).context(LayerSnafu)?;
    let reader = match cache {
        Some(cache) => opened.keeping(document, cache),
        None => opened,
    };
    let room = room.opened(reader.index_bytes() as u64);
    Ok((reader, room))
}

/// A disk on this node that the lowest layers of a chain assemble to.
#[derive(Clone, Debug)]
pub struct LowestLayers {
    pub disk: Arc<dyn HeldDisk>,
    /// How many layers it stands for.
    pub layers: usize,
}

impl LowestLayers {
    /// Takes the layers that it stands for out of `document`, with what the document says an open
    /// reads of them, and answers the disk that the others lie on. One that is no disk of the
    /// chain's size, or stands for layers that the chain does not have, leaves the document whole.
    fn taken_out_of(self, document: &mut DiskChainDocument) -> Option<Arc<dyn HeldDisk>> {
        let fits = self.layers > 0
            && self.layers <= document.lowers.len()
            && self.disk.size() == document.virtual_size;
        let outcome = match fits {
            true => HeldBaseOutcome::Used,
            false => HeldBaseOutcome::Unfit,
        };
        METRICS.held_bases_total.with(outcome).inc();
        if !fits {
            tracing::warn!(
                disk = ?self.disk,
                layers = self.layers,
                chain_layers = document.lowers.len(),
                chain_bytes = document.virtual_size,
                "a held image is not the disk of its chain's lowest layers: the whole chain is read"
            );
            return None;
        }
        document.lowers.drain(..self.layers);
        let left: HashSet<ObjectName> = document.lowers.iter().map(|layer| layer.name).collect();
        (document.bootstrap).retain(|extent| left.contains(&extent.object));
        Some(self.disk)
    }
}

/// An extent of an object a chain's open reads: the object, the offset and the length.
pub type Wanted = (ObjectRef, u64, usize);

/// Opens the disk chain whose canonical document is `text` over its bootstrap held in memory:
/// the extents the document carries inline, and every other declared extent read in one ask of
/// `fetch`, which answers each extent's bytes in the order asked. Each compressed layer keeps
/// the blocks it decodes in `cache` where one is given. The bootstrap is let go once the chain
/// is open: its reads after go to the sources `source` makes. A chain whose index finds no room
/// in `indexes` is refused before anything is asked of `fetch`.
///
/// Where `lowest` is the disk that the chain's lowest layers assemble to, the others are read over
/// it: nothing is asked of those layers, and the document answered is that of the others.
pub fn open_disk_kept_with<S: ByteSource>(
    text: &str,
    lowest: Option<LowestLayers>,
    cache: Option<&Arc<dyn agentrun_layer_codec::DecodedBlocks>>,
    indexes: &ChainIndexes,
    fetch: impl FnOnce(&[Wanted]) -> Result<Vec<Vec<u8>>>,
    source: impl Fn(ObjectRef) -> S,
) -> Result<OpenedDisk<Bootstrapped<S>>> {
    let frozen = DiskChainDocument::decode(text.as_bytes()).context(FormatSnafu)?;
    let mut document = frozen.into_parts().0;
    let base = lowest.and_then(|lowest| lowest.taken_out_of(&mut document));
    let room = indexes.to_open(&document)?;
    let sizes: HashMap<ObjectName, u64> = document
        .lowers
        .iter()
        .map(|layer| (layer.name, layer.encoded_size))
        .collect();
    let mut held: HeldExtents = HashMap::new();
    let mut asked: Vec<Wanted> = Vec::new();
    for extent in &document.bootstrap {
        // The document names extents of its own layers alone.
        let Some(size) = sizes.get(&extent.object) else {
            continue;
        };
        match &extent.bytes {
            Some(bytes) => held
                .entry(extent.object)
                .or_default()
                .push((extent.extent.offset, bytes.clone())),
            None => {
                let Ok(length) = usize::try_from(extent.extent.length) else {
                    continue;
                };
                asked.push((
                    ObjectRef::new(extent.object, *size),
                    extent.extent.offset,
                    length,
                ));
            }
        }
    }
    let answered = fetch(&asked)?;
    if answered.len() != asked.len() {
        return Err(RemoteError::refused(
            "a chain's bootstrap was answered short",
            true,
        ));
    }
    for ((object, offset, length), bytes) in asked.into_iter().zip(answered) {
        if bytes.len() != length {
            return Err(RemoteError::refused(
                "a chain's bootstrap was answered short",
                true,
            ));
        }
        held.entry(object.name).or_default().push((offset, bytes));
    }
    let bootstrap = Arc::new(HeldBootstrap {
        let_go: AtomicBool::new(false),
        extents: RwLock::new(held),
    });
    let sources = document
        .lowers
        .iter()
        .map(|layer| Bootstrapped {
            source: source(ObjectRef::new(layer.name, layer.encoded_size)),
            object: layer.name,
            bootstrap: Arc::clone(&bootstrap),
        })
        .collect();
    let opened = open_reader(&document, sources, base, cache, room);
    bootstrap.let_go();
    let (reader, room) = opened?;
    Ok((document, reader, room))
}

/// The extents held of each object: each its offset and its bytes.
type HeldExtents = HashMap<ObjectName, Vec<(u64, Vec<u8>)>>;

/// A disk chain's bootstrap, held while its chain opens.
#[derive(Debug)]
pub struct HeldBootstrap {
    let_go: AtomicBool,
    extents: RwLock<HeldExtents>,
}

impl HeldBootstrap {
    /// Lets the bytes go: every read after goes to its source.
    fn let_go(&self) {
        self.let_go.store(true, Ordering::Release);
        if let Ok(mut extents) = self.extents.write() {
            extents.clear();
        }
    }

    /// Copies the bytes at `offset` of `object` into `buf` where one held extent holds them all.
    fn read(&self, object: &ObjectName, offset: u64, buf: &mut [u8]) -> bool {
        if self.let_go.load(Ordering::Acquire) {
            return false;
        }
        let Ok(extents) = self.extents.read() else {
            return false;
        };
        let Some(held) = extents.get(object) else {
            return false;
        };
        let end = offset.saturating_add(buf.len() as u64);
        for (start, bytes) in held {
            if offset >= *start && end <= start.saturating_add(bytes.len() as u64) {
                let from = (offset - start) as usize;
                buf.copy_from_slice(&bytes[from..from + buf.len()]);
                return true;
            }
        }
        false
    }

    /// Lets go of the extents of `object` that meet `length` bytes at `offset`: bytes that
    /// failed their format's check are read from the source again.
    fn withdraw(&self, object: &ObjectName, offset: u64, length: u64) {
        let end = offset.saturating_add(length);
        if let Ok(mut extents) = self.extents.write()
            && let Some(held) = extents.get_mut(object)
        {
            held.retain(|(start, bytes)| end <= *start || offset >= start + bytes.len() as u64);
        }
    }

    fn holds(&self, object: &ObjectName, offset: u64, length: u64) -> bool {
        if self.let_go.load(Ordering::Acquire) {
            return false;
        }
        let Ok(extents) = self.extents.read() else {
            return false;
        };
        let end = offset.saturating_add(length);
        extents.get(object).is_some_and(|held| {
            held.iter()
                .any(|(start, bytes)| offset >= *start && end <= start + bytes.len() as u64)
        })
    }
}

/// A layer's object read over its chain's held bootstrap: a read inside a held extent is
/// answered from memory, any other by the source.
#[derive(Debug)]
pub struct Bootstrapped<S> {
    source: S,
    object: ObjectName,
    bootstrap: Arc<HeldBootstrap>,
}

impl<S: ByteSource> ByteSource for Bootstrapped<S> {
    type Error = S::Error;

    fn len(&self) -> u64 {
        self.source.len()
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error> {
        if self.bootstrap.read(&self.object, offset, buf) {
            return Ok(());
        }
        self.source.read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        self.bootstrap.holds(&self.object, offset, length) || self.source.holds(offset, length)
    }

    fn holds_now(&self, offset: u64, length: u64) -> bool {
        self.bootstrap.holds(&self.object, offset, length) || self.source.holds_now(offset, length)
    }

    fn read_held(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, Self::Error> {
        if self.bootstrap.read(&self.object, offset, buf) {
            return Ok(true);
        }
        self.source.read_held(offset, buf)
    }

    fn withdraw(&self, offset: u64, length: u64) -> std::result::Result<(), Self::Error> {
        self.bootstrap.withdraw(&self.object, offset, length);
        self.source.withdraw(offset, length)
    }

    fn read_again(
        &self,
        offset: u64,
        buf: &mut [u8],
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> std::result::Result<bool, Self::Error> {
        let length = buf.len() as u64;
        self.bootstrap.withdraw(&self.object, offset, length);
        self.source.read_again(offset, buf, check)
    }

    fn format_checked(&self) {
        self.source.format_checked();
    }
}

thread_local! {
    static SCRATCH: RefCell<ReadScratch> = RefCell::new(ReadScratch::new());
}

/// How many times a waiting read warms its chain's lacking bytes again where they went before it
/// read them, before it reads on a blocking thread.
pub(crate) const WARM_AGAIN: usize = 2;

/// What lets a disk chain's device read that waits on a fetch run as a task: the broker its
/// layers' objects are warmed through, and each layer's object (as its reads name it) by its
/// position in the chain; the runtime such reads run on and the room their buffers share with
/// every device's; and the runtime on whose blocking threads a read that must block runs.
#[derive(Clone, Debug)]
pub struct WaitingReads {
    /// The broker the chain's objects are read through.
    pub broker: RangeBroker,
    /// Each layer's object, under the copy its grant names, by its position in the chain.
    pub objects: Vec<ObjectRef>,
    /// The device reads' runtime.
    pub runtime: Handle,
    /// The rooms every device's waiting reads share.
    pub rooms: ReadRooms,
    /// The runtime whose blocking threads run a read that must block.
    pub blocking: Handle,
    /// The kind of device, as the gauge of waiting reads counts it.
    pub kind: WaitingKind,
}

impl WaitingReads {
    /// Warms every range `lacking` names, at once, as a guest's reads; answers the flights whose
    /// bytes they waited for, `None` where a range is of a layer with no object to warm, or the
    /// error of the first warm that failed, the others then stopped.
    async fn warm(
        &self,
        lacking: &[(u8, std::ops::Range<u64>)],
    ) -> std::result::Result<Option<Delivered>, BoxError> {
        if let [(position, range)] = lacking {
            return warm_one(self.broker.clone(), self.object(*position), range.clone()).await;
        }
        let mut warms = tokio::task::JoinSet::new();
        for (position, range) in lacking {
            warms.spawn(warm_one(
                self.broker.clone(),
                self.object(*position),
                range.clone(),
            ));
        }
        let mut delivered = Some(Delivered::default());
        while let Some(warm) = warms.join_next().await {
            match warm {
                Ok(Ok(Some(warmed))) => {
                    if let Some(all) = delivered.as_mut() {
                        all.join(warmed);
                    }
                }
                // No object to warm: the others' bytes are let go at once.
                Ok(Ok(None)) => delivered = None,
                Ok(Err(error)) => return Err(error),
                Err(error) => {
                    return Err(BoxError::new(RemoteError::refused(
                        format!("a device read's warm ended its task: {error}"),
                        true,
                    )));
                }
            }
        }
        Ok(delivered)
    }

    /// The object of the layer at `position`.
    fn object(&self, position: u8) -> Option<ObjectRef> {
        self.objects.get(usize::from(position)).copied()
    }
}

/// Warms `range` of `object` through `broker` as a guest's read; answers the flights whose bytes
/// it waited for, `None` where there is no object to warm, or the warm's error.
async fn warm_one(
    broker: RangeBroker,
    object: Option<ObjectRef>,
    range: std::ops::Range<u64>,
) -> std::result::Result<Option<Delivered>, BoxError> {
    let Some(object) = object else {
        return Ok(None);
    };
    broker
        .warm_guest(&object, range.start, range.end.saturating_sub(range.start))
        .await
        .map(Some)
        .map_err(BoxError::new)
}

/// A disk chain as a read-only block device's backing.
#[derive(Debug)]
pub struct ChainBacking<S> {
    reader: Arc<ChainReader<S>>,
    waiting: Option<Arc<WaitingReads>>,
    _index: IndexRoom,
}

impl<S: ByteSource> ChainBacking<S> {
    /// The backing of `reader`: a read that waits on a fetch blocks the thread that reads it.
    pub fn new(reader: ChainReader<S>, room: IndexRoom) -> Self {
        ChainBacking {
            _index: room,
            reader: Arc::new(reader),
            waiting: None,
        }
    }

    /// The backing of `reader`, whose reads that wait on a fetch run as tasks of `waiting`'s
    /// runtime, holding no thread.
    pub fn waiting(reader: ChainReader<S>, room: IndexRoom, waiting: WaitingReads) -> Self {
        ChainBacking {
            _index: room,
            reader: Arc::new(reader),
            waiting: Some(Arc::new(waiting)),
        }
    }

    /// The chain it reads.
    pub(crate) fn reader(&self) -> &Arc<ChainReader<S>> {
        &self.reader
    }
}

/// One waiting read's mark in the gauge of device reads handed off, taken away as it ends.
pub(crate) struct Waiting(WaitingKind);

impl Waiting {
    /// Marks a read of a device of `kind` handed off.
    pub(crate) fn new(kind: WaitingKind) -> Self {
        METRICS.device_reads_waiting.with(kind).inc();
        METRICS.device_reads_waited_total.with(kind).inc();
        Waiting(kind)
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        METRICS.device_reads_waiting.with(self.0).dec();
    }
}

/// What a read answers that its warm or its wait for a waiting-read permit took past its
/// deadline, counted.
pub(crate) fn past_deadline(what: &'static str) -> BoxError {
    METRICS.device_reads_past_deadline_total.inc();
    BoxError::new(RemoteError::refused(what, true))
}

/// What a read answers that did not get its room by its deadline, counted.
pub(crate) fn out_of_room() -> BoxError {
    METRICS.device_reads_out_of_room_total.inc();
    BoxError::new(RemoteError::refused(
        "a device read waited for room among the waiting reads' buffers until its deadline",
        true,
    ))
}

/// Reads `length` bytes at `offset` of `reader` as a task: the warms of what the chain lacks
/// first, then room for the whole length (at most the whole room), waited for until the read's
/// `deadline` and answered `EIO` past it, then the read from held bytes and the bytes its
/// warms waited for (whether or not their runs are in the sparse cache yet), decoded on this
/// worker into a buffer made only once they are here. Where warmed bytes went before the read
/// took them (a run withdrawn, or written and evicted) it warms again, at most [`WARM_AGAIN`]
/// times, and then fails. A warm that fails fails the read with its reason; the warms and the
/// wait for a permit keep to the read's one deadline. Only a read that lacks nothing and still
/// declines (bytes out of the page cache, a frame that failed its check), or one of a layer
/// with no object to warm, runs as the read that may block, on a blocking thread under a
/// waiting-read permit, in the room of reads that fetch with their buffer. The room goes back once the answer is handed to the ring thread.
async fn read_waiting<S: ByteSource + Send + Sync + 'static>(
    reader: Arc<ChainReader<S>>,
    waiting: Arc<WaitingReads>,
    (offset, length): (u64, usize),
    mut lacking: Vec<(u8, std::ops::Range<u64>)>,
    deadline: tokio::time::Instant,
    done: Detached,
) {
    // The buffer is made, and its room taken, once the bytes are here: a read that waits for the
    // origin holds neither. The room and the read's mark go back as the task returns, after its
    // answer is handed.
    let counted = Waiting::new(waiting.kind);
    let mut tries = 0;
    loop {
        if tries > WARM_AGAIN {
            let error = RemoteError::refused(
                "the bytes a device read warmed went before it read them, each time",
                true,
            );
            done.finish(Vec::new(), Err(BoxError::new(error)));
            return;
        }
        tries += 1;
        let mut delivered = match tokio::time::timeout_at(deadline, waiting.warm(&lacking)).await {
            Ok(Ok(Some(delivered))) => delivered,
            Ok(Ok(None)) => break,
            Ok(Err(error)) => {
                done.finish(Vec::new(), Err(error));
                return;
            }
            Err(_) => {
                let error = past_deadline("a device read's fetch did not end by its deadline");
                done.finish(Vec::new(), Err(error));
                return;
            }
        };
        let Some(_room) = waiting.rooms.to_serve(length, deadline).await else {
            done.finish(Vec::new(), Err(out_of_room()));
            return;
        };
        let mut buf = done.buffer(length);
        let read = delivered.serve(|| {
            SCRATCH.with(|scratch| {
                reader
                    .read_held(offset, &mut buf, &mut scratch.borrow_mut())
                    .map_err(BoxError::new)
            })
        });
        // The runs' bytes are let go once the read has taken what it needs of them.
        drop(delivered);
        match read {
            Ok(true) => {
                done.finish(buf, Ok(()));
                return;
            }
            // Warmed bytes went before the read took them, or a read of them would wait; a read
            // that lacks nothing and still declines (a frame that failed its check, bytes out of
            // the page cache) is the blocking read's. The look waits on nothing: this worker
            // serves other reads.
            Ok(false) => {
                lacking = reader.lacking_now(offset, length as u64);
                if lacking.is_empty() {
                    break;
                }
            }
            Err(error) => {
                done.finish(buf, Err(error));
                return;
            }
        }
    }
    // A layer with no object to warm, or a read that lacks nothing and declines: the read that
    // may block, which also fetches again a frame that failed its check. It is a read the kernel
    // would make wait: a blocking thread under one of the waiting-read permits, the read waiting
    // for its permit as this task until its deadline (a read still waiting then is dropped,
    // which answers `EIO`). Its looks into the sparse cache run on that thread, so it never waits
    // for a second permit.
    let Some(held) = waiting.rooms.to_fetch(length, deadline).await else {
        done.finish(Vec::new(), Err(out_of_room()));
        return;
    };
    let mut buf = done.buffer(length);
    let lane = waiting.broker.engine().waiting_reads().clone();
    let read = lane.run(&waiting.blocking, move || {
        let read = SCRATCH.with(|scratch| {
            reader
                .read(offset, &mut buf, &mut scratch.borrow_mut())
                .map_err(BoxError::new)
        });
        done.finish(buf, read);
        drop(held);
        drop(counted);
    });
    if tokio::time::timeout_at(deadline, read).await.is_err() {
        let _ = past_deadline("a device read waited for a waiting-read permit until its deadline");
    }
}

impl<S: ByteSource + Send + Sync + 'static> agentrun_ublk::BlockBacking for ChainBacking<S> {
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

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        SCRATCH.with(|scratch| {
            self.reader
                .read_held(offset, buf, &mut scratch.borrow_mut())
                .map_err(BoxError::new)
        })
    }

    /// A read whose chain lacks bytes the node does not hold runs as a task of the device
    /// reads' runtime; one that lacks nothing is the caller's to read (it waits on no fetch).
    /// Called on a ring thread: the look opens no file and makes no read that may wait, and
    /// bytes it cannot tell are held without waiting count as lacking, so the task looks again
    /// (its warm finds them held and fetches nothing).
    fn read_detached(&self, offset: u64, length: usize, done: Detached) -> Handed {
        let Some(waiting) = &self.waiting else {
            return Handed::NotStarted(done);
        };
        let lacking = self.reader.lacking_now(offset, length as u64);
        if lacking.is_empty() {
            return Handed::NotStarted(done);
        }
        // One deadline for the whole read, from its hand-off: the guest's read deadline.
        let deadline = tokio::time::Instant::now() + waiting.broker.guest_deadline();
        waiting.runtime.spawn(read_waiting(
            Arc::clone(&self.reader),
            Arc::clone(waiting),
            (offset, length),
            lacking,
            deadline,
            done,
        ));
        Handed::Started
    }
}

#[cfg(test)]
#[path = "chains.test.rs"]
mod tests;
