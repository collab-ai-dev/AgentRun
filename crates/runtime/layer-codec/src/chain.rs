//! Reading a disk chain: its layers, merged base first into one view, read through sources.

use std::sync::Arc;

use agentrun_artifact_format::{DiskChainDocument, DiskLayer, Extent, ObjectName};
use snafu::ResultExt;

use crate::decoded::{DecodedBlocks, KeptBlocks};
use crate::error::{Refusal, Result, SourceSnafu, refuse};
use crate::lsmt::{LSMT_SLOT, LsmtLayer, MAPPING_BYTES, SECTOR, SegmentMapping};
use crate::source::{ByteSource, HeldDisk, Window, again, read_at, read_held_at, withdraw_at};
use crate::zfile::{self, ReadScratch, ZFile};

const ZFILE_MAGIC: &[u8; 8] = b"ZFile\0\x01\0";

/// One layer, open: its object's source, where its layer file lies in it, whether that file is
/// stored as a ZFile, and its LSMT index.
#[derive(Debug)]
pub struct OpenLayer<S> {
    source: S,
    payload: Extent,
    zfile: Option<ZFile>,
    lsmt: LsmtLayer,
    /// The decoded blocks this layer's reads keep, for a layer stored as a ZFile.
    kept: Option<KeptBlocks>,
}

impl<S: ByteSource> OpenLayer<S> {
    /// Opens a layer whose object is its layer file.
    pub fn open(source: S) -> Result<Self> {
        let payload = Extent {
            offset: 0,
            length: source.len(),
        };
        OpenLayer::open_payload(source, payload)
    }

    /// Opens a layer whose layer file is `payload` of its object (a tar archive's member):
    /// parses the ZFile's records and jump table where it is one, then the LSMT header,
    /// trailer and index. A layer file refused is parsed once more after the source let go of
    /// its first and last bytes, which decide what it is. A layer file that is its whole object
    /// and checks every byte itself is told to the source ([`ByteSource::format_checked`]).
    pub fn open_payload(source: S, payload: Extent) -> Result<Self> {
        OpenLayer::open_as(source, payload, None)
    }

    /// Opens the layer that a disk's chain document names as `described`: what the object says
    /// of its layer file's size, of its index and of its disk, the document's `virtual_size`,
    /// must be what the document says, which is compared before the index is read. An object may
    /// claim an index of any size; the document's is bounded.
    pub fn open_described(source: S, described: &DiskLayer, virtual_size: u64) -> Result<Self> {
        if source.len() != described.encoded_size {
            return refuse(
                "a disk chain",
                Refusal::Layout,
                "an object of another size than its document names",
            );
        }
        OpenLayer::open_as(source, described.payload, Some((described, virtual_size)))
    }

    fn open_as(source: S, payload: Extent, described: Option<(&DiskLayer, u64)>) -> Result<Self> {
        if payload.end().is_none_or(|end| end > source.len()) {
            return refuse("a layer", Refusal::Layout, "a payload past its object");
        }
        let (zfile, lsmt) = again(
            || OpenLayer::parse(&source, payload, described),
            || {
                let ends = LSMT_SLOT.min(payload.length);
                withdraw_at(&source, payload.offset, ends)?;
                withdraw_at(&source, payload.offset + payload.length - ends, ends)
            },
        )?;
        let whole = payload.offset == 0 && payload.length == source.len();
        if whole && zfile.as_ref().is_some_and(ZFile::checks_itself) {
            source.format_checked();
        }
        Ok(OpenLayer {
            source,
            payload,
            zfile,
            lsmt,
            kept: None,
        })
    }

    /// The ZFile that `payload` of `source` is, if it is one, and its LSMT index: of the layer
    /// and the disk `described` where a document describes it.
    fn parse(
        source: &S,
        payload: Extent,
        described: Option<(&DiskLayer, u64)>,
    ) -> Result<(Option<ZFile>, LsmtLayer)> {
        let window = Window::new(source, payload.offset, payload.length);
        let mut magic = [0u8; 8];
        if payload.length >= 8 {
            read_at(&window, 0, &mut magic)?;
        }
        let zfile = if &magic == ZFILE_MAGIC {
            Some(ZFile::open(&window)?)
        } else {
            None
        };
        let len = zfile.as_ref().map_or(payload.length, ZFile::original_size);
        if len < 2 * LSMT_SLOT {
            return refuse(
                "an LSMT layer",
                Refusal::Layout,
                "shorter than its two records",
            );
        }
        if described.is_some_and(|(described, _)| described.layer_size != len) {
            return refuse(
                "a disk chain",
                Refusal::Layout,
                "a layer of another size than its document names",
            );
        }
        let mut scratch = ReadScratch::new();
        let mut read = |offset: u64, buf: &mut [u8]| {
            read_decoded(source, payload, zfile.as_ref(), offset, buf, &mut scratch)
        };
        let mut header = vec![0u8; LSMT_SLOT as usize];
        read(0, &mut header)?;
        let mut trailer = vec![0u8; LSMT_SLOT as usize];
        read(len - LSMT_SLOT, &mut trailer)?;
        let record = LsmtLayer::check_records(&header, &trailer, len)?;
        if let Some((described, virtual_size)) = described {
            if record.index_offset != described.index.offset
                || record.index_entries != described.index_entries
            {
                return refuse(
                    "a disk chain",
                    Refusal::Index,
                    "a sealed trailer that disagrees with the document's index",
                );
            }
            check_disk(record.virtual_size, virtual_size)?;
        }
        let mut index = vec![0u8; (record.index_entries * MAPPING_BYTES) as usize];
        read(record.index_offset, &mut index)?;
        let lsmt = LsmtLayer::from_index(&record, &index)?;
        Ok((zfile, lsmt))
    }

    /// The layer reading through `cache`, its blocks keyed by `object`, the object its chain
    /// document names. A layer stored whole keeps nothing.
    pub fn with_blocks(mut self, cache: Arc<dyn DecodedBlocks>, object: ObjectName) -> Self {
        if self.zfile.is_some() {
            self.kept = Some(KeptBlocks::new(cache, object, self.payload.offset));
        }
        self
    }

    /// The decoded layer file's size.
    pub fn layer_size(&self) -> u64 {
        match &self.zfile {
            Some(zfile) => zfile.original_size(),
            None => self.payload.length,
        }
    }

    /// The layer's LSMT index.
    pub fn lsmt(&self) -> &LsmtLayer {
        &self.lsmt
    }

    /// The layer's ZFile, where it is stored as one.
    pub fn zfile(&self) -> Option<&ZFile> {
        self.zfile.as_ref()
    }

    /// The object's source.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// The bytes of the object that hold `length` decoded layer-file bytes at `offset`: those
    /// bytes themselves, or the whole frames of a ZFile layer that hold them. `None` past the
    /// layer file.
    pub fn object_range(&self, offset: u64, length: u64) -> Option<std::ops::Range<u64>> {
        let end = offset.checked_add(length)?;
        if length == 0 || end > self.layer_size() {
            return None;
        }
        let (from, to) = match &self.zfile {
            None => (offset, end),
            Some(zfile) => {
                let block = u64::from(zfile.block_size());
                let (from, _) = zfile.frame_extent(offset / block)?;
                let (at, len) = zfile.frame_extent((end - 1) / block)?;
                (from, at.checked_add(u64::from(len))?)
            }
        };
        Some(self.payload.offset.checked_add(from)?..self.payload.offset.checked_add(to)?)
    }

    /// Reads decoded layer-file bytes at `offset`.
    pub fn read_layer(&self, offset: u64, buf: &mut [u8], scratch: &mut ReadScratch) -> Result<()> {
        if let (Some(zfile), Some(kept)) = (&self.zfile, &self.kept) {
            let window = Window::new(&self.source, self.payload.offset, self.payload.length);
            return zfile.read_at_kept(&window, offset, buf, scratch, kept);
        }
        read_decoded(
            &self.source,
            self.payload,
            self.zfile.as_ref(),
            offset,
            buf,
            scratch,
        )
    }

    /// Whether a read of `length` decoded layer-file bytes at `offset` waits on nothing: the
    /// source holds its bytes, or the blocks this layer keeps hold them. Reads no byte.
    pub fn holds_layer(&self, offset: u64, length: u64) -> bool {
        let window = Window::new(&self.source, self.payload.offset, self.payload.length);
        match &self.zfile {
            Some(zfile) => zfile.holds_kept(&window, offset, length, self.kept.as_ref()),
            None => window.holds(offset, length),
        }
    }

    /// The ranges of the object a read of `length` decoded layer-file bytes at `offset` lacks
    /// before it reads from held bytes alone: of a ZFile layer, its frames no kept block holds
    /// and the source does not hold, touching frames joined; of a layer stored whole, its bytes
    /// where the source does not hold them all. Reads no byte.
    pub fn lacking_layer(&self, offset: u64, length: u64) -> Vec<std::ops::Range<u64>> {
        self.lacking_of(offset, length, false)
    }

    /// [`OpenLayer::lacking_layer`] from a thread that may not wait: bytes the source cannot
    /// tell it holds without waiting ([`ByteSource::holds_now`]) are lacking.
    pub fn lacking_layer_now(&self, offset: u64, length: u64) -> Vec<std::ops::Range<u64>> {
        self.lacking_of(offset, length, true)
    }

    fn lacking_of(&self, offset: u64, length: u64, now: bool) -> Vec<std::ops::Range<u64>> {
        let window = Window::new(&self.source, self.payload.offset, self.payload.length);
        let kept = self.kept.as_ref();
        let lacking = match &self.zfile {
            Some(zfile) if now => zfile.lacking_kept_now(&window, offset, length, kept),
            Some(zfile) => zfile.lacking_kept(&window, offset, length, kept),
            None if now && window.holds_now(offset, length) => Vec::new(),
            None if !now && window.holds(offset, length) => Vec::new(),
            None => std::iter::once(offset..offset.saturating_add(length)).collect(),
        };
        let base = self.payload.offset;
        lacking
            .into_iter()
            .map(|range| base.saturating_add(range.start)..base.saturating_add(range.end))
            .collect()
    }

    /// Reads decoded layer-file bytes at `offset` only from bytes the source holds and blocks
    /// this layer keeps; answers whether it did.
    pub fn read_layer_held(
        &self,
        offset: u64,
        buf: &mut [u8],
        scratch: &mut ReadScratch,
    ) -> Result<bool> {
        let window = Window::new(&self.source, self.payload.offset, self.payload.length);
        match &self.zfile {
            Some(zfile) => zfile.read_held_kept(&window, offset, buf, scratch, self.kept.as_ref()),
            None => read_held_at(&window, offset, buf),
        }
    }
}

/// What an open decodes with, beside the indexes themselves: the records and the frames that hold
/// an index's ends.
const OPEN_SCRATCH: u64 = 1 << 20;

/// The most bytes that the open of the chain that `document` describes holds at once, known before
/// a byte of its objects is read: the bootstrap, the jump tables, and the indexes with their
/// merge. A merged view has at most two mappings for each that went into it, since each ends at
/// most one that lay there before and begins its rest again; and the last merge holds the views
/// that it reads beside the one that it makes.
///
/// A compressed layer counts as one of 4 KiB blocks: its document does not name its blocks, and
/// one of smaller blocks takes up to eight times the jump tables' part.
pub fn open_bytes(document: &DiskChainDocument) -> u64 {
    let mut entries = 0u64;
    let (mut held, mut read) = (0u64, 0u64);
    for layer in &document.lowers {
        entries = entries.saturating_add(layer.index_entries);
        // A layer stored whole is as long as its layer file, and has no table.
        if layer.payload.length != layer.layer_size {
            let (kept, most) = zfile::table_bytes(layer.layer_size);
            held = held.saturating_add(kept);
            read = read.max(most);
        }
    }
    let bootstrap =
        (document.bootstrap.iter()).fold(0u64, |sum, one| sum.saturating_add(one.extent.length));
    let mapping = std::mem::size_of::<SegmentMapping>() as u64;
    [
        bootstrap,
        held,
        read,
        entries.saturating_mul(4 * mapping),
        OPEN_SCRATCH,
    ]
    .into_iter()
    .fold(0, u64::saturating_add)
}

/// Refuses a layer of another disk than its chain's: one of a smaller disk would leave the
/// chain's end to whatever lies beneath it.
fn check_disk(layer: u64, chain: u64) -> Result<()> {
    if layer != chain {
        return refuse(
            "a disk chain",
            Refusal::VirtualSize,
            format!("a layer of a disk of {layer} bytes in the chain of one of {chain}"),
        );
    }
    Ok(())
}

fn read_decoded<S: ByteSource>(
    source: &S,
    payload: Extent,
    zfile: Option<&ZFile>,
    offset: u64,
    buf: &mut [u8],
    scratch: &mut ReadScratch,
) -> Result<()> {
    let window = Window::new(source, payload.offset, payload.length);
    match zfile {
        Some(zfile) => zfile.read_at(&window, offset, buf, scratch),
        None => read_at(&window, offset, buf),
    }
}

/// A disk chain open for reads: its layers and their merged view.
///
/// The view is built in memory, base first: a later layer's mapping overwrites what earlier
/// layers map under it, and each merged mapping's tag is its layer's position. A guest read is
/// resolved from the view and fetches only the bytes (or ZFile blocks) that back it; a sector
/// no layer maps reads as zero, or as the disk that the layers lie on where they have one.
#[derive(Debug)]
pub struct ChainReader<S> {
    virtual_size: u64,
    layers: Vec<OpenLayer<S>>,
    view: Vec<SegmentMapping>,
    base: Option<Arc<dyn HeldDisk>>,
}

impl<S: ByteSource> ChainReader<S> {
    /// Opens the chain `document` describes; `sources[i]` holds the object of layer `i`, which
    /// must be the layer the document describes ([`OpenLayer::open_described`]).
    pub fn open(document: &DiskChainDocument, sources: Vec<S>) -> Result<Self> {
        ChainReader::open_over(document, sources, None)
    }

    /// [`ChainReader::open`] of layers that lie on `base`, the disk that the layers below them
    /// assemble to: `document` describes those above it alone, and may describe none.
    pub fn open_over(
        document: &DiskChainDocument,
        sources: Vec<S>,
        base: Option<Arc<dyn HeldDisk>>,
    ) -> Result<Self> {
        if sources.len() != document.lowers.len() {
            return refuse(
                "a disk chain",
                Refusal::Layout,
                format!(
                    "{} sources for {} layers",
                    sources.len(),
                    document.lowers.len()
                ),
            );
        }
        let mut layers = Vec::with_capacity(sources.len());
        for (source, described) in sources.into_iter().zip(&document.lowers) {
            layers.push(OpenLayer::open_described(
                source,
                described,
                document.virtual_size,
            )?);
        }
        ChainReader::assemble(document.virtual_size, layers, base)
    }

    /// [`ChainReader::open`], each ZFile layer keeping its decoded blocks in `cache`, keyed by
    /// the object the document names.
    pub fn open_kept(
        document: &DiskChainDocument,
        sources: Vec<S>,
        cache: Arc<dyn DecodedBlocks>,
    ) -> Result<Self> {
        Ok(ChainReader::open(document, sources)?.keeping(document, &cache))
    }

    /// The chain `document` describes, which it was opened from, each ZFile layer keeping its
    /// decoded blocks in `cache`, keyed by the object the document names.
    pub fn keeping(mut self, document: &DiskChainDocument, cache: &Arc<dyn DecodedBlocks>) -> Self {
        let layers = std::mem::take(&mut self.layers);
        self.layers = layers
            .into_iter()
            .zip(&document.lowers)
            .map(|(layer, described)| layer.with_blocks(Arc::clone(cache), described.name))
            .collect();
        self
    }

    /// Opens a chain of open layers, base first, for a disk of `virtual_size` bytes.
    pub fn from_layers(virtual_size: u64, layers: Vec<OpenLayer<S>>) -> Result<Self> {
        ChainReader::assemble(virtual_size, layers, None)
    }

    fn assemble(
        virtual_size: u64,
        mut layers: Vec<OpenLayer<S>>,
        base: Option<Arc<dyn HeldDisk>>,
    ) -> Result<Self> {
        if layers.is_empty() && base.is_none() || layers.len() > usize::from(u8::MAX) + 1 {
            return refuse("a disk chain", Refusal::Layout, "no layer, or above 256");
        }
        if let Some(base) = &base {
            check_disk(base.size(), virtual_size)?;
        }
        let mut views = Vec::with_capacity(layers.len());
        for (position, layer) in layers.iter_mut().enumerate() {
            check_disk(layer.lsmt().virtual_size(), virtual_size)?;
            let tag = u8::try_from(position).unwrap_or(u8::MAX);
            let mut own = layer.lsmt.take_mappings();
            for mapping in &mut own {
                *mapping = mapping.with_tag(tag);
            }
            views.push(own);
        }
        Ok(ChainReader {
            virtual_size,
            layers,
            view: merged(views),
            base,
        })
    }

    /// Reads what no layer maps.
    fn read_below(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        match &self.base {
            Some(base) => base.read_at(offset, out).context(SourceSnafu),
            None => {
                out.fill(0);
                Ok(())
            }
        }
    }

    /// [`Self::read_below`] where that waits on nothing; answers whether it read.
    fn read_below_now(&self, offset: u64, out: &mut [u8]) -> Result<bool> {
        match &self.base {
            Some(base) => base.read_now(offset, out).context(SourceSnafu),
            None => {
                out.fill(0);
                Ok(true)
            }
        }
    }

    /// The disk's size.
    pub fn virtual_size(&self) -> u64 {
        self.virtual_size
    }

    /// The merged view, in disk order; each mapping's tag is its layer's position.
    pub fn view(&self) -> &[SegmentMapping] {
        &self.view
    }

    /// The bytes that its merged view and its layers' jump tables take.
    pub fn index_bytes(&self) -> usize {
        let tables = self.layers.iter().filter_map(|layer| layer.zfile.as_ref());
        std::mem::size_of_val(self.view.as_slice()) + tables.map(ZFile::index_bytes).sum::<usize>()
    }

    /// The open layers, base first.
    pub fn layers(&self) -> &[OpenLayer<S>] {
        &self.layers
    }

    /// How many of the `length` bytes of the disk at `offset` no layer maps.
    pub fn unmapped(&self, offset: u64, length: u64) -> u64 {
        let end = offset.saturating_add(length).min(self.virtual_size);
        let first = self.view.partition_point(|m| m.end() * SECTOR <= offset);
        let mapped = (self.view.iter().skip(first))
            .take_while(|m| m.offset() * SECTOR < end)
            .map(|m| end.min(m.end() * SECTOR) - offset.max(m.offset() * SECTOR));
        end.saturating_sub(offset).saturating_sub(mapped.sum())
    }

    /// Where the bytes behind `length` bytes of the disk at `offset` lie, in disk order: for
    /// each piece a layer maps as data, the layer's position and the range of its object that
    /// holds it (whole frames of a ZFile layer). A piece no layer maps (one of the disk that the
    /// layers lie on, too), or that reads as zero, lies nowhere. Consecutive pieces of one object
    /// that touch are one range.
    pub fn object_extents(
        &self,
        offset: u64,
        length: u64,
    ) -> Result<Vec<(usize, std::ops::Range<u64>)>> {
        let end = offset
            .checked_add(length)
            .filter(|&end| end <= self.virtual_size);
        let Some(end) = end else {
            return refuse("a disk chain", Refusal::Range, "a range past the disk");
        };
        let mut out: Vec<(usize, std::ops::Range<u64>)> = Vec::new();
        let mut pos = offset;
        let mut i = self.view.partition_point(|m| m.end() * SECTOR <= pos);
        while pos < end {
            let Some(m) = self.view.get(i).filter(|m| m.offset() * SECTOR < end) else {
                break;
            };
            let lo = pos.max(m.offset() * SECTOR);
            let hi = end.min(m.end() * SECTOR);
            if !m.zeroed() {
                let position = usize::from(m.tag());
                let media = m.media_offset() * SECTOR + (lo - m.offset() * SECTOR);
                let range = self
                    .layers
                    .get(position)
                    .and_then(|layer| layer.object_range(media, hi - lo));
                let Some(range) = range else {
                    return refuse("a disk chain", Refusal::Layout, "a mapping past its layer");
                };
                match out.last_mut() {
                    Some((last, prior))
                        if *last == position
                            && range.start <= prior.end
                            && prior.start <= range.end =>
                    {
                        prior.start = prior.start.min(range.start);
                        prior.end = prior.end.max(range.end);
                    }
                    _ => out.push((position, range)),
                }
            }
            pos = hi;
            i += 1;
        }
        Ok(out)
    }

    /// Reads the disk's bytes at `offset` into `buf`.
    pub fn read(&self, offset: u64, buf: &mut [u8], scratch: &mut ReadScratch) -> Result<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&end| end <= self.virtual_size);
        let Some(end) = end else {
            return refuse("a disk chain", Refusal::Range, "a read past the disk");
        };
        let mut pos = offset;
        let mut i = self.view.partition_point(|m| m.end() * SECTOR <= pos);
        while pos < end {
            let at = (pos - offset) as usize;
            match self.view.get(i) {
                Some(m) if m.offset() * SECTOR <= pos => {
                    let stop = end.min(m.end() * SECTOR);
                    let n = (stop - pos) as usize;
                    let out = buf.get_mut(at..at + n).unwrap_or_default();
                    if m.zeroed() {
                        out.fill(0);
                    } else {
                        let media = m.media_offset() * SECTOR + (pos - m.offset() * SECTOR);
                        match self.layers.get(usize::from(m.tag())) {
                            Some(layer) => layer.read_layer(media, out, scratch)?,
                            None => {
                                return refuse(
                                    "a disk chain",
                                    Refusal::Layout,
                                    "a mapping of no layer",
                                );
                            }
                        }
                    }
                    pos = stop;
                    if stop == m.end() * SECTOR {
                        i += 1;
                    }
                }
                next => {
                    let stop = next.map_or(end, |m| end.min(m.offset() * SECTOR));
                    let n = (stop - pos) as usize;
                    self.read_below(pos, buf.get_mut(at..at + n).unwrap_or_default())?;
                    pos = stop;
                }
            }
        }
        Ok(())
    }
}

impl<S: ByteSource> ChainReader<S> {
    /// Whether a read of `length` bytes of the disk at `offset` waits on nothing: every piece
    /// reads as zero, or its layer or the disk below the layers holds it. Reads no byte. A range
    /// past the disk is held: its read fails at once.
    pub fn holds(&self, offset: u64, length: u64) -> bool {
        let Some(end) = offset
            .checked_add(length)
            .filter(|&end| end <= self.virtual_size)
        else {
            return true;
        };
        let mut i = self.view.partition_point(|m| m.end() * SECTOR <= offset);
        while let Some(m) = self.view.get(i).filter(|m| m.offset() * SECTOR < end) {
            let lo = offset.max(m.offset() * SECTOR);
            let hi = end.min(m.end() * SECTOR);
            if !m.zeroed() {
                let media = m.media_offset() * SECTOR + (lo - m.offset() * SECTOR);
                let held = self
                    .layers
                    .get(usize::from(m.tag()))
                    .is_none_or(|layer| layer.holds_layer(media, hi - lo));
                if !held {
                    return false;
                }
            }
            i += 1;
        }
        true
    }

    /// What a read of `length` bytes of the disk at `offset` lacks before it reads from what its
    /// layers hold alone: for each piece a layer maps as data, the layer's position and the
    /// ranges of its object to fetch (whole frames of a ZFile layer, less those whose blocks are
    /// kept or held), touching ranges of one layer joined, in disk order. Empty where the read
    /// waits on nothing. Reads no byte. A range past the disk lacks nothing: its read fails at
    /// once.
    pub fn lacking(&self, offset: u64, length: u64) -> Vec<(u8, std::ops::Range<u64>)> {
        self.lacking_of(offset, length, false)
    }

    /// [`ChainReader::lacking`] from a thread that may not wait (a device's ring thread): it
    /// opens no file and makes no read that may wait, and bytes a layer's source cannot tell it
    /// holds without waiting ([`ByteSource::holds_now`]) are lacking, so the read that fetches
    /// them looks again where it may wait.
    pub fn lacking_now(&self, offset: u64, length: u64) -> Vec<(u8, std::ops::Range<u64>)> {
        self.lacking_of(offset, length, true)
    }

    fn lacking_of(&self, offset: u64, length: u64, now: bool) -> Vec<(u8, std::ops::Range<u64>)> {
        let mut out: Vec<(u8, std::ops::Range<u64>)> = Vec::new();
        let Some(end) = offset
            .checked_add(length)
            .filter(|&end| end <= self.virtual_size)
        else {
            return out;
        };
        let mut i = self.view.partition_point(|m| m.end() * SECTOR <= offset);
        while let Some(m) = self.view.get(i).filter(|m| m.offset() * SECTOR < end) {
            let lo = offset.max(m.offset() * SECTOR);
            let hi = end.min(m.end() * SECTOR);
            if !m.zeroed()
                && let Some(layer) = self.layers.get(usize::from(m.tag()))
            {
                let media = m.media_offset() * SECTOR + (lo - m.offset() * SECTOR);
                for range in layer.lacking_of(media, hi - lo, now) {
                    match out.last_mut() {
                        Some((tag, prior))
                            if *tag == m.tag()
                                && range.start <= prior.end
                                && prior.start <= range.end =>
                        {
                            prior.start = prior.start.min(range.start);
                            prior.end = prior.end.max(range.end);
                        }
                        _ => out.push((m.tag(), range)),
                    }
                }
            }
            i += 1;
        }
        out
    }

    /// Reads the disk's bytes at `offset` only from what its layers and the disk below them hold,
    /// waiting on nothing; answers whether it did. On `false` the bytes of `buf` are unspecified.
    pub fn read_held(
        &self,
        offset: u64,
        buf: &mut [u8],
        scratch: &mut ReadScratch,
    ) -> Result<bool> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&end| end <= self.virtual_size);
        let Some(end) = end else {
            return refuse("a disk chain", Refusal::Range, "a read past the disk");
        };
        let mut pos = offset;
        let mut i = self.view.partition_point(|m| m.end() * SECTOR <= pos);
        while pos < end {
            let at = (pos - offset) as usize;
            match self.view.get(i) {
                Some(m) if m.offset() * SECTOR <= pos => {
                    let stop = end.min(m.end() * SECTOR);
                    let n = (stop - pos) as usize;
                    let out = buf.get_mut(at..at + n).unwrap_or_default();
                    if m.zeroed() {
                        out.fill(0);
                    } else {
                        let media = m.media_offset() * SECTOR + (pos - m.offset() * SECTOR);
                        let Some(layer) = self.layers.get(usize::from(m.tag())) else {
                            return refuse(
                                "a disk chain",
                                Refusal::Layout,
                                "a mapping of no layer",
                            );
                        };
                        if !layer.read_layer_held(media, out, scratch)? {
                            return Ok(false);
                        }
                    }
                    pos = stop;
                    if stop == m.end() * SECTOR {
                        i += 1;
                    }
                }
                next => {
                    let stop = next.map_or(end, |m| end.min(m.offset() * SECTOR));
                    let n = (stop - pos) as usize;
                    if !self.read_below_now(pos, buf.get_mut(at..at + n).unwrap_or_default())? {
                        return Ok(false);
                    }
                    pos = stop;
                }
            }
        }
        Ok(true)
    }
}

/// Lays `views`, each ordered and disjoint, over one another, the first at the bottom. The two
/// neighbours that are smallest together are merged first, so many small layers over a large one
/// go over the large one once and not once each.
///
/// No view takes room for more than two mappings for each that went into it ([`open_bytes`]).
fn merged(views: Vec<Vec<SegmentMapping>>) -> Vec<SegmentMapping> {
    // Beside each view, the mappings of the layers that went into it.
    let mut views: Vec<_> = (views.into_iter().map(|view| (view.len(), view))).collect();
    while views.len() > 1 {
        let together = |at: &usize| {
            let pair = views.iter().skip(*at).take(2);
            pair.map(|(_, view)| view.len()).sum::<usize>()
        };
        let at = (0..views.len() - 1).min_by_key(together).unwrap_or(0);
        let (above, upper) = views.remove(at + 1);
        if let Some((entries, lower)) = views.get_mut(at) {
            *entries += above;
            *lower = overlay(lower, &upper, 2 * *entries);
        }
    }
    let mut view = views.pop().unwrap_or_default().1;
    view.shrink_to_fit();
    view
}

/// Lays `new` (ordered, disjoint) over `old` (ordered, disjoint): at most `most` mappings. Each of
/// `new` splits at most one of `old`, so the room is taken once and never grows.
fn overlay(old: &[SegmentMapping], new: &[SegmentMapping], most: usize) -> Vec<SegmentMapping> {
    let mut out = Vec::with_capacity(most.min(old.len() + 2 * new.len()));
    let mut rest = old.iter().copied();
    let mut current = rest.next();
    for b in new.iter().copied() {
        while let Some(a) = current {
            if a.end() <= b.offset() {
                out.push(a);
                current = rest.next();
            } else if a.offset() < b.offset() {
                out.push(a.front(b.offset()));
                current = Some(a.tail_from(b.offset()));
            } else {
                break;
            }
        }
        out.push(b);
        while let Some(a) = current {
            if a.end() <= b.end() {
                current = rest.next();
            } else if a.offset() < b.end() {
                current = Some(a.tail_from(b.end()));
                break;
            } else {
                break;
            }
        }
    }
    while let Some(a) = current {
        out.push(a);
        current = rest.next();
    }
    out
}

#[cfg(test)]
#[path = "chain.test.rs"]
mod tests;
