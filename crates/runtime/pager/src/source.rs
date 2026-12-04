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
use sha2::{Digest, Sha256};

use crate::chain::{GenerationChain, PageSource};
use crate::error::{PagerError, Result};
use crate::fetch::PageFetch;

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
    /// generations); `readers[g]` reads generation `g`'s data from its object's source.
    pub fn new(
        kind: DeviceKind,
        chain: GenerationChain,
        readers: Vec<(PageFetch, Option<S>)>,
    ) -> Result<Self> {
        let needed = chain.generations().end;
        if readers.len() < needed {
            return Err(PagerError::refused(
                "a memory device",
                format!("{} readers for {needed} generations", readers.len()),
            ));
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
}

#[cfg(test)]
#[path = "source.test.rs"]
mod tests;
