//! The memory device as a source: which bytes a memory device serves, and its key.
//!
//! A whole device presents the image as it is. A part device presents its part's **packed
//! ranges**: each maximal range of pages the part's generations own, data or zero, that holds a
//! page of data, one after another in page order. So a device is a function of its chain and its
//! part, and serves every restore on the node that maps that part.

use std::cell::RefCell;
use std::ops::Range;

use agentrun_artifact_format::{ChainObject, GenerationData, MemoryChainDocument, PAGE_SIZE};
use agentrun_layer_codec::{ByteSource, ReadScratch};
use agentrun_remote_reads::{Delivered, ReadKind};
use futures_util::{StreamExt, TryStreamExt};
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::chain::{GenerationChain, PageSource};
use crate::error::{PagerError, Result};
use crate::fetch::{DataReader, PageFetch};

/// What a memory device presents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    /// Generations `first` to `last` of a chain, packed.
    Part,
    /// Every generation: the whole image.
    Whole,
}

/// The queues of the device a key names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyShape {
    pub queues: u32,
    pub queue_depth: u32,
    pub max_io_bytes: u32,
}

/// A memory device's key: the first 16 bytes, in lowercase hex, of a SHA-256 over `part` or
/// `whole`; the chain's geometry as JSON; for each generation the device presents, each of its
/// objects' digest bytes and size (u64 little-endian); then the device's queue count, queue
/// depth and largest request (each u32 little-endian). Two checkpoints whose chains hold the
/// same generations map one device, whatever chain, checkpoint or tenant names them.
pub fn memory_device_key(
    kind: DeviceKind,
    document: &MemoryChainDocument,
    generations: Range<usize>,
    shape: KeyShape,
) -> Result<String> {
    let presented = document
        .generations
        .get(generations.clone())
        .filter(|g| !g.is_empty())
        .ok_or_else(|| {
            PagerError::refused(
                "a memory device key",
                format!(
                    "generations {generations:?} of {}",
                    document.generations.len()
                ),
            )
        })?;
    let mut hash = Sha256::new();
    hash.update(match kind {
        DeviceKind::Part => b"part".as_slice(),
        DeviceKind::Whole => b"whole".as_slice(),
    });
    let regions: Vec<String> = document
        .regions
        .iter()
        .map(|r| format!(r#"{{"guest_base":{},"len":{}}}"#, r.guest_base, r.len))
        .collect();
    hash.update(format!(
        r#"{{"page_size":{PAGE_SIZE},"regions":[{}]}}"#,
        regions.join(",")
    ));
    let object = |hash: &mut Sha256, object: &ChainObject| {
        match object.name.content() {
            Some(digest) => hash.update(digest.as_bytes()),
            None => hash.update(object.name.to_string().as_bytes()),
        }
        hash.update(object.size.to_le_bytes());
    };
    for generation in presented {
        object(&mut hash, &generation.owned);
        object(&mut hash, &generation.zero);
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object: data } => object(&mut hash, data),
            GenerationData::Zfile {
                object: data,
                index,
                ..
            } => {
                object(&mut hash, data);
                object(&mut hash, index);
            }
        }
    }
    hash.update(shape.queues.to_le_bytes());
    hash.update(shape.queue_depth.to_le_bytes());
    hash.update(shape.max_io_bytes.to_le_bytes());
    let digest = hash.finalize();
    Ok(digest[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// A part's packed ranges: image page ranges, and where each starts on the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedRanges {
    ranges: Vec<Range<u64>>,
    starts: Vec<u64>,
    pages: u64,
}

impl PackedRanges {
    /// The packed ranges of `part`, a chain seen through the part's generations.
    pub fn of(part: &GenerationChain) -> Self {
        let mut ranges: Vec<Range<u64>> = Vec::new();
        let mut current: Option<(Range<u64>, bool)> = None;
        let mut close = |current: &mut Option<(Range<u64>, bool)>| {
            if let Some((range, true)) = current.take() {
                ranges.push(range);
            }
        };
        let mut page = 0;
        while page < part.pages() {
            let (source, n) = part.run_from(page, u64::MAX);
            match source {
                PageSource::Unowned => close(&mut current),
                owned => {
                    let data = matches!(owned, PageSource::Data { .. });
                    match current.as_mut() {
                        Some((range, has_data)) if range.end == page => {
                            range.end = page + n;
                            *has_data |= data;
                        }
                        _ => {
                            close(&mut current);
                            current = Some((page..page + n, data));
                        }
                    }
                }
            }
            page += n;
        }
        close(&mut current);
        let mut starts = Vec::with_capacity(ranges.len());
        let mut pages = 0;
        for r in &ranges {
            starts.push(pages);
            pages += r.end - r.start;
        }
        PackedRanges {
            ranges,
            starts,
            pages,
        }
    }

    /// The image page ranges, in page order.
    pub fn ranges(&self) -> &[Range<u64>] {
        &self.ranges
    }

    /// The device's pages.
    pub fn pages(&self) -> u64 {
        self.pages
    }

    /// The image page of device page `device_page`, and the pages left in its range.
    pub fn image_page(&self, device_page: u64) -> Option<(u64, u64)> {
        let i = self
            .starts
            .partition_point(|&s| s <= device_page)
            .checked_sub(1)?;
        let (range, start) = (self.ranges.get(i)?, self.starts.get(i)?);
        let within = device_page - start;
        let len = range.end - range.start;
        (within < len).then(|| (range.start + within, len - within))
    }

    /// The device pages of the image pages `pages`, those that the part holds, a run for each of
    /// its ranges.
    pub fn device_runs<'a>(
        &'a self,
        pages: &'a Range<u64>,
    ) -> impl Iterator<Item = Range<u64>> + 'a {
        let from = self.ranges.partition_point(|r| r.end <= pages.start);
        (self.ranges.iter().zip(&self.starts).skip(from))
            .take_while(|(range, _)| range.start < pages.end)
            .map(|(range, start)| {
                let first = range.start.max(pages.start) - range.start;
                let end = range.end.min(pages.end) - range.start;
                start + first..start + end
            })
    }

    /// The device page of image page `page`, where the part holds it.
    pub fn device_page(&self, page: u64) -> Option<u64> {
        let i = self
            .ranges
            .partition_point(|r| r.start <= page)
            .checked_sub(1)?;
        let range = self.ranges.get(i)?;
        range
            .contains(&page)
            .then(|| self.starts.get(i).map(|s| s + (page - range.start)))
            .flatten()
    }
}

thread_local! {
    static SCRATCH: RefCell<ReadScratch> = RefCell::new(ReadScratch::new());
}

/// The bytes a memory device serves, read from its generations' data objects.
#[derive(Debug)]
pub struct DeviceSource<S> {
    chain: GenerationChain,
    packed: Option<PackedRanges>,
    readers: Vec<(PageFetch, Option<S>)>,
}

impl<S: ByteSource> DeviceSource<S> {
    /// The source of a device of `kind` over `chain` (for a part, seen through the part's
    /// generations); `readers[g]` reads generation `g`'s data from its object's source. The readers
    /// of generations outside the part are let go.
    pub fn new(
        kind: DeviceKind,
        chain: GenerationChain,
        mut readers: Vec<(PageFetch, Option<S>)>,
    ) -> Result<Self> {
        let needed = chain.generations().end;
        if readers.len() < needed {
            return Err(PagerError::refused(
                "a memory device",
                format!("{} readers for {needed} generations", readers.len()),
            ));
        }
        readers.truncate(needed);
        for below in readers.iter_mut().take(chain.generations().start) {
            *below = (PageFetch::Empty, None);
        }
        let packed = match kind {
            DeviceKind::Part => Some(PackedRanges::of(&chain)),
            DeviceKind::Whole => None,
        };
        Ok(DeviceSource {
            chain,
            packed,
            readers,
        })
    }

    /// The data objects of the generations the device presents.
    pub fn objects(&self) -> Vec<agentrun_artifact_format::ObjectName> {
        self.readers
            .get(self.chain.generations())
            .unwrap_or_default()
            .iter()
            .filter_map(|(fetch, _)| fetch.object().map(|object| object.name))
            .collect()
    }

    /// The size of generation `generation`'s data object; 0 for one with none.
    pub fn object_size(&self, generation: usize) -> u64 {
        let reader = self.readers.get(generation);
        reader
            .and_then(|(fetch, _)| fetch.object())
            .map_or(0, |object| object.size)
    }

    /// The device's packed ranges (a part's).
    pub fn packed(&self) -> Option<&PackedRanges> {
        self.packed.as_ref()
    }

    fn device_pages(&self) -> u64 {
        self.packed
            .as_ref()
            .map_or(self.chain.pages(), PackedRanges::pages)
    }

    /// Fills whole pages from device page `device_page`.
    fn read_pages(&self, mut device_page: u64, mut out: &mut [u8]) -> Result<()> {
        while !out.is_empty() {
            let (page, left) = match &self.packed {
                Some(packed) => packed.image_page(device_page).ok_or_else(past)?,
                None => (device_page, self.chain.pages().saturating_sub(device_page)),
            };
            let want = (out.len() as u64 / PAGE_SIZE).min(left);
            let (source, n) = self.chain.run_from(page, want);
            let (here, rest) = std::mem::take(&mut out).split_at_mut((n * PAGE_SIZE) as usize);
            match source {
                PageSource::Unowned | PageSource::Zero { .. } => here.fill(0),
                PageSource::Data {
                    generation,
                    data_page,
                } => {
                    let (reader, object) = self.readers.get(generation).ok_or_else(past)?;
                    let object = object.as_ref().ok_or_else(|| {
                        PagerError::refused("a memory device", "a data generation with no object")
                    })?;
                    SCRATCH.with(|scratch| {
                        reader.read_blocking(
                            generation,
                            object,
                            data_page,
                            here,
                            &mut scratch.borrow_mut(),
                        )
                    })?;
                }
            }
            out = rest;
            device_page += n;
        }
        Ok(())
    }
}

impl<S: ByteSource> DeviceSource<S> {
    /// The image page of device page `device_page` and the pages left in its range.
    fn place(&self, device_page: u64) -> Result<(u64, u64)> {
        match &self.packed {
            Some(packed) => packed.image_page(device_page).ok_or_else(past),
            None => Ok((device_page, self.chain.pages().saturating_sub(device_page))),
        }
    }

    /// Whether every page from `device_page` for `pages` reads without waiting: a zero page,
    /// or a data page whose bytes its object's source holds or whose frames its generation
    /// keeps.
    fn holds_pages(&self, mut device_page: u64, mut pages: u64) -> bool {
        while pages > 0 {
            let Ok((page, left)) = self.place(device_page) else {
                return true;
            };
            let (source, n) = self.chain.run_from(page, pages.min(left));
            if n == 0 {
                return true;
            }
            if let PageSource::Data {
                generation,
                data_page,
            } = source
            {
                let Some((reader, Some(object))) = self.readers.get(generation) else {
                    return true;
                };
                let held = reader.frames_kept(data_page, n)
                    || reader
                        .object_range(data_page, n)
                        .is_some_and(|range| object.holds(range.start, range.end - range.start));
                if !held {
                    return false;
                }
            }
            pages -= n;
            device_page += n;
        }
        true
    }

    /// Fills whole pages from device page `device_page` only from bytes held; answers whether
    /// it did.
    fn read_pages_held(&self, mut device_page: u64, mut out: &mut [u8]) -> Result<bool> {
        while !out.is_empty() {
            let (page, left) = self.place(device_page)?;
            let want = (out.len() as u64 / PAGE_SIZE).min(left);
            let (source, n) = self.chain.run_from(page, want);
            let (here, rest) = std::mem::take(&mut out).split_at_mut((n * PAGE_SIZE) as usize);
            match source {
                PageSource::Unowned | PageSource::Zero { .. } => here.fill(0),
                PageSource::Data {
                    generation,
                    data_page,
                } => {
                    let (reader, object) = self.readers.get(generation).ok_or_else(past)?;
                    let object = object.as_ref().ok_or_else(|| {
                        PagerError::refused("a memory device", "a data generation with no object")
                    })?;
                    if !reader.read_held(generation, object, data_page, here)? {
                        return Ok(false);
                    }
                }
            }
            out = rest;
            device_page += n;
        }
        Ok(true)
    }
}

/// The runs of one device request that are read at once.
const RUNS_AT_ONCE: usize = 8;

/// Fills `out` with the packed pages from `data_page` of `generation`.
async fn run_waiting(
    fetch: &PageFetch,
    generation: usize,
    data_page: u64,
    out: &mut [u8],
    reader: &dyn DataReader,
    kind: ReadKind,
) -> Result<()> {
    // A raw generation's packed pages are the device's pages: they are read in place, with no
    // buffer between.
    if let PageFetch::Raw { object } = fetch {
        return (reader.read(object, data_page * PAGE_SIZE, out, kind))
            .await
            .context(crate::error::ReadSnafu { generation });
    }
    let pages = out.len() as u64 / PAGE_SIZE;
    let mut filled = 0u64;
    let read = fetch
        .fetch(generation, reader, data_page, pages, kind, |at, piece| {
            let at = (at * PAGE_SIZE) as usize;
            match out.get_mut(at..at + piece.len()) {
                Some(place) => {
                    place.copy_from_slice(piece);
                    filled += piece.len() as u64 / PAGE_SIZE;
                    true
                }
                None => false,
            }
        })
        .await?;
    if read < pages || filled < pages {
        return Err(past());
    }
    Ok(())
}

impl<S: ByteSource> DeviceSource<S> {
    /// Fills whole pages from device page `device_page` through `reader`, holding no thread
    /// while a byte is fetched. A request over several generations asks for their runs together,
    /// [`RUNS_AT_ONCE`] at a time: it takes as long as its slowest one and not as all of them.
    async fn pages_waiting(
        &self,
        mut device_page: u64,
        mut out: &mut [u8],
        reader: &dyn DataReader,
        kind: ReadKind,
    ) -> Result<()> {
        let mut runs = Vec::new();
        while !out.is_empty() {
            let (page, left) = self.place(device_page)?;
            let want = (out.len() as u64 / PAGE_SIZE).min(left);
            let (source, n) = self.chain.run_from(page, want);
            let (here, rest) = std::mem::take(&mut out).split_at_mut((n * PAGE_SIZE) as usize);
            match source {
                PageSource::Unowned | PageSource::Zero { .. } => here.fill(0),
                PageSource::Data {
                    generation,
                    data_page,
                } => {
                    let (fetch, _) = self.readers.get(generation).ok_or_else(past)?;
                    runs.push(run_waiting(
                        fetch, generation, data_page, here, reader, kind,
                    ));
                }
            }
            out = rest;
            device_page += n;
        }
        if runs.len() == 1 {
            // The usual one: a page, or a run of one generation.
            return match runs.pop() {
                Some(run) => run.await,
                None => Ok(()),
            };
        }
        futures_util::stream::iter(runs)
            .buffer_unordered(RUNS_AT_ONCE)
            .try_collect()
            .await
    }

    /// Names the object bytes of `length` device bytes at `offset` by generation, in device
    /// order: a raw run's pages, a ZFile's whole frames; nothing for zero or unowned pages.
    /// Consecutive runs of one generation whose bytes touch (or share a frame) are one range.
    pub fn object_ranges(&self, offset: u64, length: u64) -> Vec<(usize, Range<u64>)> {
        self.ranges_of(offset, length, |_, _, _| true)
    }

    /// Whether some page of `length` device bytes at `offset` holds data; a page past the device
    /// holds none.
    pub fn has_data(&self, offset: u64, length: u64) -> bool {
        let last = offset.saturating_add(length).min(self.len());
        let mut device_page = offset / PAGE_SIZE;
        while device_page < last.div_ceil(PAGE_SIZE) {
            let Ok((page, left)) = self.place(device_page) else {
                return false;
            };
            let limit = (last.div_ceil(PAGE_SIZE) - device_page).min(left);
            match self.chain.run_from(page, limit) {
                (PageSource::Data { .. }, _) => return true,
                (_, 0) => return false,
                (_, n) => device_page += n,
            }
        }
        false
    }

    /// [`DeviceSource::object_ranges`] of the runs that `counts` counts, of a generation's reader,
    /// a run's first data page and its pages.
    fn ranges_of(
        &self,
        offset: u64,
        length: u64,
        counts: impl Fn(&PageFetch, u64, u64) -> bool,
    ) -> Vec<(usize, Range<u64>)> {
        let mut named: Vec<(usize, Range<u64>)> = Vec::new();
        let Some(end) = offset
            .checked_add(length)
            .filter(|&end| end <= self.len() && length > 0)
        else {
            return named;
        };
        let mut device_page = offset / PAGE_SIZE;
        let last = end.div_ceil(PAGE_SIZE);
        while device_page < last {
            let Ok((page, left)) = self.place(device_page) else {
                break;
            };
            let (source, n) = self.chain.run_from(page, (last - device_page).min(left));
            if n == 0 {
                break;
            }
            if let PageSource::Data {
                generation,
                data_page,
            } = source
                && let Some(range) = self
                    .readers
                    .get(generation)
                    .filter(|(reader, _)| counts(reader, data_page, n))
                    .and_then(|(reader, _)| reader.object_range(data_page, n))
            {
                match named.last_mut() {
                    Some((g, prior))
                        if *g == generation
                            && range.start <= prior.end
                            && range.end >= prior.start =>
                    {
                        prior.start = prior.start.min(range.start);
                        prior.end = prior.end.max(range.end);
                    }
                    _ => named.push((generation, range)),
                }
            }
            device_page += n;
        }
        named
    }

    /// Warms `range` of generation `generation`'s data object through `reader`, copying
    /// nothing out.
    pub async fn warm_object(
        &self,
        generation: usize,
        range: Range<u64>,
        reader: &dyn DataReader,
    ) -> Result<()> {
        let object = self
            .readers
            .get(generation)
            .and_then(|(fetch, _)| fetch.object())
            .ok_or_else(|| PagerError::refused("a warm", "a generation with no data object"))?;
        if range.is_empty() {
            return Ok(());
        }
        if range.end > object.size {
            return Err(PagerError::refused(
                "a warm",
                "a range past the generation's data object",
            ));
        }
        reader
            .warm(object, range.start, range.end - range.start)
            .await
            .context(crate::error::ReadSnafu { generation })
    }

    /// Warms the object bytes of `length` device bytes at `offset`: a raw run's pages, a
    /// ZFile's whole frames, nothing for zero or unowned pages.
    pub async fn warm(&self, offset: u64, length: u64, reader: &dyn DataReader) -> Result<()> {
        // A range past the device is refused rather than warmed as nothing.
        offset
            .checked_add(length)
            .filter(|&end| end <= self.len())
            .ok_or_else(past)?;
        for (generation, range) in self.object_ranges(offset, length) {
            self.warm_object(generation, range, reader).await?;
        }
        Ok(())
    }

    /// Fetches what a guest's read of `length` device bytes at `offset` lacks, copying nothing
    /// out, and hands back the runs it waited for: a held read inside [`Delivered::serve`] takes
    /// their bytes. Its ranges are asked for together, [`RUNS_AT_ONCE`] at a time; frames that a
    /// generation keeps are not asked for.
    pub async fn warm_guest(
        &self,
        offset: u64,
        length: u64,
        reader: &dyn DataReader,
    ) -> Result<Delivered> {
        offset
            .checked_add(length)
            .filter(|&end| end <= self.len())
            .ok_or_else(past)?;
        let lacks = |fetch: &PageFetch, page, pages| !fetch.frames_kept(page, pages);
        let warms = (self.ranges_of(offset, length, lacks).into_iter()).map(
            |(generation, range)| async move {
                let object = (self.readers.get(generation))
                    .and_then(|(fetch, _)| fetch.object())
                    .ok_or_else(past)?;
                (reader.warm_guest(object, range.start, range.end - range.start))
                    .await
                    .context(crate::error::ReadSnafu { generation })
            },
        );
        let mut warms = futures_util::stream::iter(warms).buffer_unordered(RUNS_AT_ONCE);
        let mut all = Delivered::default();
        while let Some(warmed) = warms.try_next().await? {
            all.join(warmed);
        }
        Ok(all)
    }

    /// Fills `buf` with the bytes at `offset`, each data run fetched through `reader` as
    /// `kind`, holding no thread while it waits.
    pub async fn read_waiting(
        &self,
        offset: u64,
        buf: &mut [u8],
        reader: &dyn DataReader,
        kind: ReadKind,
    ) -> Result<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&end| end <= self.len())
            .ok_or_else(past)?;
        let first = offset / PAGE_SIZE;
        let last = end.div_ceil(PAGE_SIZE);
        if offset.is_multiple_of(PAGE_SIZE) && end.is_multiple_of(PAGE_SIZE) {
            return self.pages_waiting(first, buf, reader, kind).await;
        }
        let mut whole = vec![0u8; ((last - first) * PAGE_SIZE) as usize];
        self.pages_waiting(first, &mut whole, reader, kind).await?;
        let at = (offset - first * PAGE_SIZE) as usize;
        buf.copy_from_slice(&whole[at..at + buf.len()]);
        Ok(())
    }
}

/// A memory device's source as a read that waits sees it: the device's bytes, the reader its
/// fetches go through, and the kind they are read as.
pub struct WaitingSource<S> {
    source: std::sync::Arc<DeviceSource<S>>,
    reader: std::sync::Arc<dyn DataReader>,
    kind: ReadKind,
}

impl<S> std::fmt::Debug for WaitingSource<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaitingSource")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl<S: ByteSource> WaitingSource<S> {
    /// Reads `source`'s bytes as `kind`, fetching what it lacks through `reader`.
    pub fn new(
        source: std::sync::Arc<DeviceSource<S>>,
        reader: std::sync::Arc<dyn DataReader>,
        kind: ReadKind,
    ) -> Self {
        WaitingSource {
            source,
            reader,
            kind,
        }
    }

    /// The device's bytes.
    pub fn source(&self) -> &DeviceSource<S> {
        &self.source
    }

    /// Fetches what a read of `length` bytes at `offset` lacks, as
    /// [`DeviceSource::warm_guest`] does.
    pub async fn warm(&self, offset: u64, length: u64) -> Result<Delivered> {
        self.source
            .warm_guest(offset, length, self.reader.as_ref())
            .await
    }

    /// Fills `buf` with the bytes at `offset`, holding no thread while it waits.
    pub async fn read(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.source
            .read_waiting(offset, buf, self.reader.as_ref(), self.kind)
            .await
    }
}

fn past() -> PagerError {
    PagerError::refused("a memory device read", "past the device")
}

impl<S: ByteSource> ByteSource for DeviceSource<S> {
    type Error = PagerError;

    fn len(&self) -> u64 {
        self.device_pages() * PAGE_SIZE
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&end| end <= self.len())
            .ok_or_else(past)?;
        let first = offset / PAGE_SIZE;
        let last = end.div_ceil(PAGE_SIZE);
        if offset.is_multiple_of(PAGE_SIZE) && end.is_multiple_of(PAGE_SIZE) {
            return self.read_pages(first, buf);
        }
        let mut whole = vec![0u8; ((last - first) * PAGE_SIZE) as usize];
        self.read_pages(first, &mut whole)?;
        let at = (offset - first * PAGE_SIZE) as usize;
        buf.copy_from_slice(&whole[at..at + buf.len()]);
        Ok(())
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        let Some(end) = offset
            .checked_add(length)
            .filter(|&end| end <= self.len() && length > 0)
        else {
            return true;
        };
        let first = offset / PAGE_SIZE;
        self.holds_pages(first, end.div_ceil(PAGE_SIZE) - first)
    }

    fn read_held(&self, offset: u64, buf: &mut [u8]) -> Result<bool> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&end| end <= self.len())
            .ok_or_else(past)?;
        let first = offset / PAGE_SIZE;
        let last = end.div_ceil(PAGE_SIZE);
        if offset.is_multiple_of(PAGE_SIZE) && end.is_multiple_of(PAGE_SIZE) {
            return self.read_pages_held(first, buf);
        }
        let mut whole = vec![0u8; ((last - first) * PAGE_SIZE) as usize];
        if !self.read_pages_held(first, &mut whole)? {
            return Ok(false);
        }
        let at = (offset - first * PAGE_SIZE) as usize;
        buf.copy_from_slice(&whole[at..at + buf.len()]);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "source.test.rs"]
mod tests;
