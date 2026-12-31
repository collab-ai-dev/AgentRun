//! The disk encode: sealed deltas and images as portable layers, and their chain document.
//!
//! A layer object is a one-member tar archive of an LSMT layer file, stored as a ZFile of LZ4
//! blocks or as it is. A layer of a sealed delta is read from the delta's own map: each owned
//! data block a mapping into the layer's data, each owned zero a `zeroed` mapping; nothing is
//! compared. Before a layer is named, it is read back against its input: each data run is
//! hashed, each owned zero checked by its mapping alone. A sealed delta's layer has an assigned
//! name, or its content's where a peer serves it by digest; an image's is named by its content. Each layer encoded from an immutable file is kept in
//! an index under the file's descriptor key, so a later publication reuses it.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentrun_artifact_format::{
    BootstrapExtent, CHAIN_MAJOR, Compression, DiskChainDocument, DiskLayer, Extent,
    FilesystemProfile, Frozen, MAX_DISK_PREFETCH, MAX_INLINE_BOOTSTRAP_BYTES, MAX_LAYERS,
    ObjectName, RootRole, is_zero,
};
use agentrun_block_sys::FileMapping;
use agentrun_chains::DiskChain;
use agentrun_cow::PositionalIo;
use agentrun_cow::delta::{BLOCK, DeltaHeader, Ownership, OwnershipMap, ParentKind};
use agentrun_cow::file::{check_length, load_sealed_map, read_header};
use agentrun_identity::{AssignedName, ObjectDigest, TenantId};
use agentrun_layer_codec::{
    ChainReader, LSMT_SLOT, LayerEncoder, LayerSummary, OpenLayer, PassBlocks, ReadScratch, SECTOR,
    SegmentMapping, TAR_BLOCK, Window, ZFile, tar_headers, tar_trailer,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::error::{
    ChainSnafu, DeltaSnafu, ExtentsSnafu, FormatSnafu, IoSnafu, LayerSnafu, Result, TooLargeSnafu,
    VerifySnafu, refused,
};
use crate::metrics::METRICS;
use crate::record::compressor_of;
use crate::stop::Stop;
use crate::store::{FileSource, PublicationStore, StoredObject, file_key};

/// The media type of a layer object.
pub const LAYER_MEDIA_TYPE: &str = "application/vnd.oci.image.layer.v1.tar";
/// The media type of a disk chain document.
pub const DISK_CHAIN_MEDIA_TYPE: &str = "application/vnd.agentrun.disk-chain.v2+json";
/// The layer file's name inside its archive, as upstream names a committed layer.
const LAYER_MEMBER: &str = "overlaybd.commit";
/// The ZFile block of a disk layer.
const ZFILE_BLOCK: u32 = 16 << 10;
/// The piece an encode reads at once.
pub(crate) const PIECE: u64 = 1 << 20;
/// The deepest chain this producer qualifies.
pub(crate) const MAX_LAYER_DEPTH: u16 = 64;
/// The encoder build, part of the index key of encoded deltas.
const ENCODER_BUILD: &str = env!("CARGO_PKG_VERSION");
/// The directory of the index of encoded deltas, under the objects.
const DELTA_LAYERS: &str = ".delta-layers";
/// The directory of the index of folded tails, under the objects.
const DISK_FOLDS: &str = ".disk-folds";
/// How old the time of an index entry grows before a use of the entry renews it.
const RENEW_AFTER: Duration = Duration::from_secs(300);

/// A byte range of a layer object, as the index of encoded deltas keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    /// The first byte.
    pub offset: u64,
    /// The number of bytes.
    pub length: u64,
}

impl From<Extent> for Span {
    fn from(extent: Extent) -> Self {
        Span {
            offset: extent.offset,
            length: extent.length,
        }
    }
}

impl From<Span> for Extent {
    fn from(span: Span) -> Self {
        Extent {
            offset: span.offset,
            length: span.length,
        }
    }
}

/// One layer the store holds: what a chain document names of it, and its bootstrap extents.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodedLayer {
    /// The layer object's name.
    #[serde(with = "crate::record::object_name_text")]
    pub name: ObjectName,
    /// The object's size.
    pub encoded_size: u64,
    /// The layer file's extent in the object.
    pub payload: Span,
    /// The decoded layer file's size.
    pub layer_size: u64,
    /// The index's extent in the decoded layer file.
    pub index: Span,
    /// The index's mappings.
    pub index_entries: u64,
    /// The extents of the object a node holds before a guest's first read.
    pub bootstrap: Vec<Span>,
    /// The disk's size.
    pub virtual_size: u64,
}

impl EncodedLayer {
    /// The layer as a chain document names it.
    pub fn disk_layer(&self) -> DiskLayer {
        DiskLayer {
            media_type: LAYER_MEDIA_TYPE.to_owned(),
            name: self.name,
            encoded_size: self.encoded_size,
            payload: self.payload.into(),
            layer_size: self.layer_size,
            index: self.index.into(),
            index_entries: self.index_entries,
        }
    }

    /// The layer as the store holds it.
    pub fn object(&self) -> StoredObject {
        StoredObject {
            name: self.name,
            size: self.encoded_size,
            media_type: LAYER_MEDIA_TYPE.to_owned(),
        }
    }
}

/// What a layer is written from: runs in disk order.
pub(crate) trait RunSink {
    /// `bytes` (whole sectors) are the disk's data at `offset`.
    fn data(&mut self, offset: u64, bytes: &[u8]) -> Result<()>;
    /// `length` bytes at `offset` read as zero.
    fn zero(&mut self, offset: u64, length: u64) -> Result<()>;
}

/// A run a verify reads back, in disk order. What lies between two runs is absent: the layer
/// must own nothing there.
#[derive(Clone, Copy, Debug)]
struct Checked {
    offset: u64,
    length: u64,
    /// The CRC32C of the run's data; none where the run is owned zero.
    data: Option<u32>,
}

struct Recorder<'a, W: Write> {
    encoder: &'a mut LayerEncoder<W>,
    checks: &'a mut Vec<Checked>,
}

impl<W: Write> RunSink for Recorder<'_, W> {
    fn data(&mut self, offset: u64, bytes: &[u8]) -> Result<()> {
        self.encoder
            .data(offset, bytes)
            .context(LayerSnafu { what: "a layer" })?;
        self.checks.push(Checked {
            offset,
            length: bytes.len() as u64,
            data: Some(agentrun_artifact_format::crc32c(bytes)),
        });
        Ok(())
    }

    fn zero(&mut self, offset: u64, length: u64) -> Result<()> {
        self.encoder
            .zero(offset, length)
            .context(LayerSnafu { what: "a layer" })?;
        match self.checks.last_mut() {
            Some(last) if last.data.is_none() && last.offset + last.length == offset => {
                last.length += length;
            }
            _ => self.checks.push(Checked {
                offset,
                length,
                data: None,
            }),
        }
        Ok(())
    }
}

/// Writes forward into a file from a fixed offset.
struct OffsetWriter<'a> {
    file: &'a File,
    at: u64,
}

impl Write for OffsetWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write_all_at(buf, self.at)?;
        self.at += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How a layer is named.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Naming {
    /// By the SHA-256 of the object.
    Content,
    /// By a fresh assigned name of the tenant.
    Assigned(TenantId),
}

/// Writes one layer object into the node's store as [`write_layer`] does, with a note of it that
/// stands until something names the layer ([`PublicationStore::new_layers`]).
fn write_noted_layer(
    store: &PublicationStore,
    virtual_size: u64,
    compression: Compression,
    naming: Naming,
    feed: &mut dyn FnMut(&mut dyn RunSink) -> Result<()>,
) -> Result<EncodedLayer> {
    let note = |name: &ObjectName| store.note_new_layer(name);
    write_layer_as(store, virtual_size, compression, naming, &note, feed)
}

/// Writes one layer object into the store: the layer file encoded from what `feed` gives,
/// wrapped in its archive, read back, named and committed.
pub(crate) fn write_layer(
    store: &PublicationStore,
    virtual_size: u64,
    compression: Compression,
    naming: Naming,
    feed: &mut dyn FnMut(&mut dyn RunSink) -> Result<()>,
) -> Result<EncodedLayer> {
    write_layer_as(store, virtual_size, compression, naming, &|_| Ok(()), feed)
}

/// Writes one layer object into the store; `named` is told its name before the store has it.
fn write_layer_as(
    store: &PublicationStore,
    virtual_size: u64,
    compression: Compression,
    naming: Naming,
    named: &dyn Fn(&ObjectName) -> Result<()>,
    feed: &mut dyn FnMut(&mut dyn RunSink) -> Result<()>,
) -> Result<EncodedLayer> {
    let (staged, file) = store.create_staged("layer")?;
    let outcome = write_staged(store, &staged, &file, virtual_size, compression, feed);
    drop(file);
    let written = match outcome {
        Ok(written) => written,
        Err(error) => {
            let _ = std::fs::remove_file(&staged);
            return Err(error);
        }
    };
    let finish = || -> Result<EncodedLayer> {
        let (path, size, payload, summary, checks) = wrap(store, &staged, written)?;
        let bootstrap = bootstrap_extents(&path, payload, &summary, compression)?;
        verify_layer(&path, payload, virtual_size, &checks)?;
        let name = match naming {
            Naming::Content => ObjectName::Content(hash_file(&path)?),
            Naming::Assigned(tenant) => ObjectName::Assigned(AssignedName::new_v7(tenant)),
        };
        named(&name)?;
        store.commit(&path, &name, size)?;
        METRICS.layers_encoded_total.inc();
        Ok(EncodedLayer {
            name,
            encoded_size: size,
            payload: payload.into(),
            layer_size: summary.layer_size,
            index: summary.index.into(),
            index_entries: summary.index_entries,
            bootstrap: bootstrap.into_iter().map(Span::from).collect(),
            virtual_size,
        })
    };
    let outcome = finish();
    let _ = std::fs::remove_file(&staged);
    outcome
}

/// A layer file written at offset 512 of its staged object.
struct Written {
    summary: LayerSummary,
    payload_len: u64,
    checks: Vec<Checked>,
}

fn write_staged(
    store: &PublicationStore,
    staged: &Path,
    file: &File,
    virtual_size: u64,
    compression: Compression,
    feed: &mut dyn FnMut(&mut dyn RunSink) -> Result<()>,
) -> Result<Written> {
    let sink = BufWriter::with_capacity(
        PIECE as usize,
        OffsetWriter {
            file,
            at: TAR_BLOCK,
        },
    );
    let mut checks = Vec::new();
    let what = "a layer";
    let (summary, payload_len) = match compression {
        Compression::None => {
            let mut encoder = LayerEncoder::new(sink, virtual_size).context(LayerSnafu { what })?;
            feed(&mut Recorder {
                encoder: &mut encoder,
                checks: &mut checks,
            })?;
            let (sink, summary) = encoder.finish().context(LayerSnafu { what })?;
            finish_sink(sink, staged)?;
            (summary, summary.layer_size)
        }
        Compression::Lz4 | Compression::Zstd(_) => {
            let Some(compressor) = compressor_of(compression)? else {
                return refused("a compressed layer of no compressor");
            };
            let zfile = store
                .zfile(sink, ZFILE_BLOCK, compressor)
                .context(LayerSnafu { what })?;
            let mut encoder =
                LayerEncoder::new(zfile, virtual_size).context(LayerSnafu { what })?;
            feed(&mut Recorder {
                encoder: &mut encoder,
                checks: &mut checks,
            })?;
            let (zfile, summary) = encoder.finish().context(LayerSnafu { what })?;
            let (sink, zsummary) = zfile.finish().context(LayerSnafu { what })?;
            finish_sink(sink, staged)?;
            (summary, zsummary.encoded_len)
        }
    };
    Ok(Written {
        summary,
        payload_len,
        checks,
    })
}

fn finish_sink(sink: BufWriter<OffsetWriter<'_>>, path: &Path) -> Result<()> {
    sink.into_inner()
        .map(drop)
        .map_err(|error| error.into_error())
        .context(IoSnafu {
            op: "write the layer",
            path,
        })
}

type Wrapped = (PathBuf, u64, Extent, LayerSummary, Vec<Checked>);

/// Puts the archive's headers before the layer file and its trailer after; a member of 8 GiB or
/// more takes a PAX header, so its file is copied behind the longer headers.
fn wrap(store: &PublicationStore, staged: &Path, written: Written) -> Result<Wrapped> {
    let Written {
        summary,
        payload_len,
        checks,
    } = written;
    let headers = tar_headers(LAYER_MEMBER, payload_len).context(LayerSnafu {
        what: "a layer's archive",
    })?;
    let trailer = tar_trailer(payload_len);
    let file = File::options()
        .read(true)
        .write(true)
        .open(staged)
        .context(IoSnafu {
            op: "open",
            path: staged,
        })?;
    if headers.len() as u64 == TAR_BLOCK {
        file.write_all_at(&headers, 0).context(IoSnafu {
            op: "write",
            path: staged,
        })?;
        file.write_all_at(&trailer, TAR_BLOCK + payload_len)
            .context(IoSnafu {
                op: "write",
                path: staged,
            })?;
        let size = TAR_BLOCK + payload_len + trailer.len() as u64;
        let payload = Extent {
            offset: TAR_BLOCK,
            length: payload_len,
        };
        return Ok((staged.to_path_buf(), size, payload, summary, checks));
    }
    let (wide, target) = store.create_staged("layer")?;
    let copy = || -> Result<u64> {
        let at = headers.len() as u64;
        target.write_all_at(&headers, 0).context(IoSnafu {
            op: "write",
            path: &wide,
        })?;
        let mut buf = vec![0u8; PIECE as usize];
        let mut done = 0u64;
        while done < payload_len {
            let n = (payload_len - done).min(PIECE) as usize;
            file.read_exact_at(&mut buf[..n], TAR_BLOCK + done)
                .context(IoSnafu {
                    op: "read",
                    path: staged,
                })?;
            target.write_all_at(&buf[..n], at + done).context(IoSnafu {
                op: "write",
                path: &wide,
            })?;
            done += n as u64;
        }
        target
            .write_all_at(&trailer, at + payload_len)
            .context(IoSnafu {
                op: "write",
                path: &wide,
            })?;
        Ok(at)
    };
    match copy() {
        Ok(at) => {
            let size = at + payload_len + trailer.len() as u64;
            let payload = Extent {
                offset: at,
                length: payload_len,
            };
            Ok((wide, size, payload, summary, checks))
        }
        Err(error) => {
            let _ = std::fs::remove_file(&wide);
            Err(error)
        }
    }
}

/// The SHA-256 of the file at `path`.
pub(crate) fn hash_file(path: &Path) -> Result<ObjectDigest> {
    let file = File::open(path).context(IoSnafu { op: "open", path })?;
    let size = file.metadata().context(IoSnafu { op: "stat", path })?.len();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; PIECE as usize];
    let mut at = 0u64;
    while at < size {
        let n = (size - at).min(PIECE) as usize;
        file.read_exact_at(&mut buf[..n], at)
            .context(IoSnafu { op: "read", path })?;
        hasher.update(&buf[..n]);
        at += n as u64;
    }
    Ok(ObjectDigest::from_bytes(hasher.finalize().into()))
}

/// Reads the layer back through a chain reader: each data run must be mapped and read as it was
/// given, each owned zero must be a `zeroed` mapping, and the layer must map nothing else: a block
/// it owned too much would hide the data of the layers beneath it.
fn verify_layer(path: &Path, payload: Extent, virtual_size: u64, checks: &[Checked]) -> Result<()> {
    let what = "a layer read back";
    let layer =
        OpenLayer::open_payload(FileSource::open(path)?, payload).context(LayerSnafu { what })?;
    let reader =
        ChainReader::from_layers(virtual_size, vec![layer]).context(LayerSnafu { what })?;
    let differs = |what: &str, offset: u64| {
        VerifySnafu {
            what: format!("the layer's {what} at {offset}"),
        }
        .fail()
    };
    let mut scratch = ReadScratch::new();
    let mut buf = Vec::new();
    let mut end = 0u64;
    for check in checks {
        let Checked {
            offset,
            length,
            data,
        } = *check;
        if maps_any(reader.view(), end / SECTOR, offset / SECTOR) {
            return differs("absent range", end);
        }
        end = offset + length;
        let mapped = maps_all(reader.view(), offset / SECTOR, end / SECTOR, data.is_none());
        let Some(crc) = data else {
            if !mapped {
                return differs("zero", offset);
            }
            continue;
        };
        buf.resize(length as usize, 0);
        reader
            .read(offset, &mut buf, &mut scratch)
            .context(LayerSnafu { what })?;
        if !mapped || agentrun_artifact_format::crc32c(&buf) != crc {
            return differs("data", offset);
        }
    }
    if maps_any(reader.view(), end / SECTOR, virtual_size.div_ceil(SECTOR)) {
        return differs("absent range", end);
    }
    Ok(())
}

/// Whether the view maps every sector of `first..end`, each as zeroed or each as data.
fn maps_all(view: &[SegmentMapping], first: u64, end: u64, zeroed: bool) -> bool {
    let mut at = first;
    let start = view.partition_point(|m| m.end() <= first);
    for m in view.iter().skip(start) {
        if at >= end {
            break;
        }
        if m.offset() > at || m.zeroed() != zeroed {
            return false;
        }
        at = m.end();
    }
    at >= end
}

/// Whether the view maps a sector of `first..end`.
fn maps_any(view: &[SegmentMapping], first: u64, end: u64) -> bool {
    let start = view.partition_point(|m| m.end() <= first);
    first < end && view.get(start).is_some_and(|m| m.offset() < end)
}

/// The extents of the layer object a node holds before a guest's first read: the archive's
/// headers, the ZFile's records and jump table, and what holds the LSMT header, index and
/// trailer. Sorted and merged.
fn bootstrap_extents(
    path: &Path,
    payload: Extent,
    summary: &LayerSummary,
    compression: Compression,
) -> Result<Vec<Extent>> {
    let base = payload.offset;
    let tail = summary.index.offset;
    let mut extents = vec![Extent {
        offset: 0,
        length: base,
    }];
    match compression {
        Compression::None => {
            extents.push(Extent {
                offset: base,
                length: LSMT_SLOT,
            });
            extents.push(Extent {
                offset: base + tail,
                length: summary.layer_size - tail,
            });
        }
        Compression::Lz4 | Compression::Zstd(_) => {
            let source = FileSource::open(path)?;
            let window = Window::new(&source, payload.offset, payload.length);
            let zfile = ZFile::open(&window).context(LayerSnafu {
                what: "a layer's ZFile",
            })?;
            let block = u64::from(zfile.block_size());
            extents.push(Extent {
                offset: base,
                length: zfile.data_start(),
            });
            let mut frames = vec![0u64];
            frames.extend(tail / block..=(summary.layer_size - 1) / block);
            for index in frames {
                if let Some((offset, length)) = zfile.frame_extent(index) {
                    extents.push(Extent {
                        offset: base + offset,
                        length: u64::from(length),
                    });
                }
            }
            let table = zfile.record().index_offset;
            extents.push(Extent {
                offset: base + table,
                length: payload.length - table,
            });
        }
    }
    extents.sort_by_key(|e| e.offset);
    let mut merged: Vec<Extent> = Vec::with_capacity(extents.len());
    for extent in extents.into_iter().filter(|e| e.length > 0) {
        match merged.last_mut() {
            Some(last) if extent.offset <= last.offset + last.length => {
                let end = (extent.offset + extent.length).max(last.offset + last.length);
                last.length = end - last.offset;
            }
            _ => merged.push(extent),
        }
    }
    Ok(merged)
}

/// Feeds the image `file` (`size` bytes) where it holds data, leaving out every block that
/// reads as zero.
fn feed_image(
    file: &File,
    path: &Path,
    size: u64,
    stop: &Stop,
    sink: &mut dyn RunSink,
) -> Result<()> {
    let mut buf = vec![0u8; PIECE as usize];
    let mut next = 0u64;
    for run in FileMapping::data(file, 0..size).context(ExtentsSnafu { path })? {
        let start = (run.start / BLOCK * BLOCK).max(next);
        let end = run.end.next_multiple_of(BLOCK).min(size);
        let mut at = start;
        while at < end {
            stop.check()?;
            let n = (end - at).min(PIECE) as usize;
            let piece = &mut buf[..n];
            file.read_exact_at(piece, at)
                .context(IoSnafu { op: "read", path })?;
            let mut i = 0usize;
            while i < n {
                let block = (BLOCK as usize).min(n - i);
                if is_zero(&piece[i..i + block]) {
                    i += block;
                    continue;
                }
                let first = i;
                while i < n {
                    let block = (BLOCK as usize).min(n - i);
                    if is_zero(&piece[i..i + block]) {
                        break;
                    }
                    i += block;
                }
                sink.data(at + first as u64, &piece[first..i])?;
            }
            at += n as u64;
        }
        next = end;
    }
    Ok(())
}

/// A sealed delta open for its layer.
struct OpenedDelta {
    path: PathBuf,
    file: File,
    header: DeltaHeader,
    map: OwnershipMap,
}

impl OpenedDelta {
    /// The sealed delta that `file`, opened at `path`, is.
    fn of(file: File, path: &Path) -> Result<Self> {
        let io = PositionalIo::new(file.try_clone().context(IoSnafu {
            op: "duplicate a descriptor of",
            path,
        })?);
        let header = read_header(&io).context(DeltaSnafu { path })?;
        if !header.sealed {
            return refused(format!(
                "{} is a writer, not a sealed delta",
                path.display()
            ));
        }
        check_length(&file, &header).context(DeltaSnafu { path })?;
        let map = load_sealed_map(&file, &io, &header).context(DeltaSnafu { path })?;
        Ok(OpenedDelta {
            path: path.to_path_buf(),
            file,
            header,
            map,
        })
    }

    /// Feeds the delta's owned blocks in order: data from its payload, zeros as zeros.
    fn feed(&self, stop: &Stop, sink: &mut dyn RunSink) -> Result<()> {
        let mut buf = vec![0u8; PIECE as usize];
        let mut run: Option<(u64, u64, Ownership)> = None;
        let mut flush = |run: (u64, u64, Ownership), buf: &mut Vec<u8>| -> Result<()> {
            let (first, blocks, ownership) = run;
            let offset = first * BLOCK;
            let length = blocks * BLOCK;
            if ownership == Ownership::Zero {
                return sink.zero(offset, length);
            }
            let bytes = &mut buf[..length as usize];
            self.file
                .read_exact_at(bytes, self.header.payload_offset() + offset)
                .context(IoSnafu {
                    op: "read",
                    path: &self.path,
                })?;
            sink.data(offset, bytes)
        };
        for (block, ownership) in self.map.owned() {
            match &mut run {
                Some((first, blocks, kind))
                    if *kind == ownership
                        && *first + *blocks == block
                        && (ownership == Ownership::Zero || (*blocks + 1) * BLOCK <= PIECE) =>
                {
                    *blocks += 1;
                }
                _ => {
                    if let Some(done) = run.take() {
                        stop.check()?;
                        flush(done, &mut buf)?;
                    }
                    run = Some((block, 1, ownership));
                }
            }
        }
        if let Some(done) = run {
            flush(done, &mut buf)?;
        }
        Ok(())
    }
}

fn index_path(
    store: &PublicationStore,
    index: &str,
    compression: Compression,
    key: &str,
) -> PathBuf {
    store
        .objects()
        .join(index)
        .join(format!("lsmt-{}-{ENCODER_BUILD}", compression))
        .join(key)
}

/// The layer the index names at `path`, where the store still holds its object. The entry lives
/// on from this use.
fn indexed(store: &PublicationStore, path: &Path) -> Option<EncodedLayer> {
    match PublicationStore::read_record::<EncodedLayer>(path) {
        Ok(Some(layer)) if store.holds(&layer.name, layer.encoded_size) => {
            if let Err(error) = renew(path) {
                tracing::debug!(path = %path.display(), %error, "an index entry keeps its age");
            }
            Some(layer)
        }
        Ok(_) => None,
        Err(error) => {
            // A lost or damaged entry costs one encode again.
            tracing::warn!(path = %path.display(), %error, "an index entry of encoded deltas is unreadable");
            None
        }
    }
}

/// Renews the time of the index entry at `path`, where it is old enough to be worth a write.
fn renew(path: &Path) -> io::Result<()> {
    let entry = File::open(path)?;
    let now = SystemTime::now();
    let written = entry.metadata()?.modified()?;
    match now.duration_since(written) {
        Ok(age) if age >= RENEW_AFTER => entry.set_modified(now),
        _ => Ok(()),
    }
}

/// One entry of the store's encode cache: where it is, the object it names (none where it does
/// not read: a lost entry costs one encode again) and when it was last used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    /// The entry's file.
    pub path: PathBuf,
    /// The layer object it names.
    pub name: Option<ObjectName>,
    /// Whether the store holds the object whole: an entry whose object is gone serves nobody.
    pub held: bool,
    /// When it was written, or used since to within [`RENEW_AFTER`].
    pub used: SystemTime,
}

/// Every entry of the store's encode cache (the layers of deltas and images, and the folded
/// tails), of every compression and encoder build. A store with no cache has none.
pub fn cache_entries(store: &PublicationStore) -> Result<Vec<CacheEntry>> {
    let mut entries = Vec::new();
    for index in [DELTA_LAYERS, DISK_FOLDS] {
        index_entries(store, &store.objects().join(index), &mut entries)?;
    }
    Ok(entries)
}

/// Adds every entry of the index at `root` to `entries`.
fn index_entries(
    store: &PublicationStore,
    root: &Path,
    entries: &mut Vec<CacheEntry>,
) -> Result<()> {
    let builds = match std::fs::read_dir(root) {
        Ok(builds) => builds,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).context(IoSnafu {
                op: "list",
                path: root,
            });
        }
    };
    for build in builds {
        let build = build.context(IoSnafu {
            op: "list",
            path: root,
        })?;
        let dir = build.path();
        if !dir.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&dir).context(IoSnafu {
            op: "list",
            path: &dir,
        })? {
            let entry = entry.context(IoSnafu {
                op: "list",
                path: &dir,
            })?;
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let layer = PublicationStore::read_record::<EncodedLayer>(&path);
            let layer = layer.ok().flatten();
            let is_held = |layer: &EncodedLayer| store.holds(&layer.name, layer.encoded_size);
            entries.push(CacheEntry {
                path,
                name: layer.as_ref().map(|layer| layer.name),
                held: layer.as_ref().is_some_and(is_held),
                used: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    Ok(())
}

/// Writes the index entry at `path` that names `layer`, whose note goes then.
fn remember(store: &PublicationStore, path: &Path, layer: &EncodedLayer) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context(IoSnafu {
            op: "make the directory",
            path: parent,
        })?;
    }
    PublicationStore::write_record(path, layer)?;
    store.forget_new_layer(&layer.name)
}

/// Refuses an encode of the file at `path`, whose key was `key`, where the file was written
/// since: the layer holds bytes of two states.
fn check_unchanged(file: &File, path: &Path, key: &str) -> Result<()> {
    if file_key(file, path)? == key {
        return Ok(());
    }
    refused(format!(
        "{} was written while it was encoded",
        path.display()
    ))
}

/// The layer of the image at `path`, named by its content: from the index where an earlier
/// publication encoded the same file, else encoded now.
pub fn image_layer(
    store: &PublicationStore,
    path: &Path,
    compression: Compression,
    stop: &Stop,
) -> Result<EncodedLayer> {
    let file = File::open(path).context(IoSnafu { op: "open", path })?;
    let key = file_key(&file, path)?;
    let index = index_path(store, DELTA_LAYERS, compression, &key);
    if let Some(layer) = indexed(store, &index) {
        METRICS.layers_reused_total.inc();
        return Ok(layer);
    }
    let size = file.metadata().context(IoSnafu { op: "stat", path })?.len();
    if size == 0 || !size.is_multiple_of(SECTOR) {
        return refused(format!("an image of {size} bytes, not whole sectors"));
    }
    let layer = write_noted_layer(store, size, compression, Naming::Content, &mut |sink| {
        feed_image(&file, path, size, stop, sink)?;
        check_unchanged(&file, path, &key)
    })?;
    remember(store, &index, &layer)?;
    Ok(layer)
}

/// The layer of the sealed delta at `path`, under an assigned name of `tenant`: from the index
/// where an earlier publication encoded the same delta, else encoded now.
pub fn delta_layer(
    store: &PublicationStore,
    path: &Path,
    compression: Compression,
    tenant: TenantId,
    stop: &Stop,
) -> Result<EncodedLayer> {
    named_delta_layer(store, path, compression, Naming::Assigned(tenant), stop)
}

/// The layer of the sealed delta at `path` under `naming`, each naming indexed apart.
fn named_delta_layer(
    store: &PublicationStore,
    path: &Path,
    compression: Compression,
    naming: Naming,
    stop: &Stop,
) -> Result<EncodedLayer> {
    let file = File::open(path).context(IoSnafu { op: "open", path })?;
    let state = file_key(&file, path)?;
    let key = match naming {
        Naming::Assigned(_) => state.clone(),
        Naming::Content => format!("{state}.content"),
    };
    let index = index_path(store, DELTA_LAYERS, compression, &key);
    if let Some(layer) = indexed(store, &index) {
        METRICS.layers_reused_total.inc();
        return Ok(layer);
    }
    let delta = OpenedDelta::of(file, path)?;
    let size = delta.header.size;
    let layer = write_noted_layer(store, size, compression, naming, &mut |sink| {
        delta.feed(stop, sink)?;
        check_unchanged(&delta.file, path, &state)
    })?;
    remember(store, &index, &layer)?;
    Ok(layer)
}

/// The deepest chain this producer publishes: the portable ceiling, or a document's own bound
/// where it is lower.
pub fn depth_ceiling(max_layer_depth: u16) -> usize {
    usize::from(max_layer_depth.min(MAX_LAYER_DEPTH)).min(MAX_LAYERS)
}

/// The copy buffer of a fold.
const FOLD_PIECE: u64 = 256 << 10;

/// A layer object the store holds, open for a fold's reads.
fn open_held(store: &PublicationStore, layer: &DiskLayer) -> Result<OpenLayer<FileSource>> {
    if !store.holds(&layer.name, layer.encoded_size) {
        return refused(format!(
            "a fold reads layer {}, which the publication store does not hold whole",
            layer.name
        ));
    }
    let path = store.object_path(&layer.name);
    OpenLayer::open_payload(FileSource::open(&path)?, layer.payload).context(LayerSnafu {
        what: "a layer a fold reads",
    })
}

/// Rewrites `layers` (base first, each an object the store holds whole) into one layer under
/// `naming`: each sector from the newest layer that maps it, absences kept
/// absent and explicit zeros kept as zeros, so the layer stands in their place over the same
/// layers below.
fn fold_layers(
    store: &PublicationStore,
    layers: &[DiskLayer],
    virtual_size: u64,
    compression: Compression,
    naming: Naming,
    stop: &Stop,
) -> Result<EncodedLayer> {
    if layers.is_empty() {
        return refused("a fold of no layer");
    }
    let blocks = PassBlocks::for_a_pass();
    let opened = layers
        .iter()
        .map(|layer| {
            let opened = open_held(store, layer)?;
            Ok(opened.with_blocks(Arc::clone(&blocks), layer.name))
        })
        .collect::<Result<Vec<_>>>()?;
    let reader = ChainReader::from_layers(virtual_size, opened).context(LayerSnafu {
        what: "the layers a fold reads",
    })?;
    write_noted_layer(store, virtual_size, compression, naming, &mut |sink| {
        feed_view(&reader, stop, sink)
    })
}

/// The key of the fold of `tail` (base first) under `naming`: a digest of the layers' names, in
/// their order, and of who the fold is named for.
fn fold_key(tail: &[DiskLayer], naming: Naming) -> String {
    let mut names = String::new();
    for layer in tail {
        names.push_str(&layer.name.to_string());
        names.push('\n');
    }
    let named_for = match naming {
        Naming::Assigned(tenant) => tenant.to_string(),
        Naming::Content => "content".to_owned(),
    };
    let digest = ObjectDigest::of_bytes(names.as_bytes());
    let digest = digest.to_string();
    let hex = digest.rsplit(':').next().unwrap_or(&digest);
    format!("{hex}.{named_for}")
}

/// Feeds what the merged view of `reader` maps, in disk order: data read through the view in
/// pieces of [`FOLD_PIECE`], zeros as zeros.
fn feed_view(reader: &ChainReader<FileSource>, stop: &Stop, sink: &mut dyn RunSink) -> Result<()> {
    let mut scratch = ReadScratch::new();
    let mut buf = vec![0u8; FOLD_PIECE as usize];
    for mapping in reader.view() {
        let start = mapping.offset() * SECTOR;
        let end = mapping.end() * SECTOR;
        if mapping.zeroed() {
            sink.zero(start, end - start)?;
            continue;
        }
        let mut at = start;
        while at < end {
            stop.check()?;
            let n = (end - at).min(FOLD_PIECE) as usize;
            reader
                .read(at, &mut buf[..n], &mut scratch)
                .context(LayerSnafu {
                    what: "the layers a fold reads",
                })?;
            sink.data(at, &buf[..n])?;
            at += n as u64;
        }
    }
    Ok(())
}

/// A disk chain the store holds: its document, and the objects the publication stores for it.
#[derive(Clone, Debug)]
pub struct EncodedDisk {
    /// The chain document.
    pub document: Frozen<DiskChainDocument>,
    /// The document as an object, named by the chain's identity.
    pub document_object: StoredObject,
    /// The layers the closure carries, base first: a held base's too; a referenced registered
    /// layer is left out.
    pub layers: Vec<StoredObject>,
    /// The layers the document names that the closure does not carry, base first.
    pub referenced: Vec<StoredObject>,
}

/// Whether a chain over `document` may reference every one of its layers, however many are added
/// above: one near its depth ceiling folds its tail, which takes in layers of the base and needs
/// their bytes.
pub fn stays_whole_below(document: &DiskChainDocument) -> bool {
    document.lowers.len() + 2 <= depth_ceiling(document.max_layer_depth)
}

fn layer_object(layer: &DiskLayer) -> StoredObject {
    StoredObject {
        name: layer.name,
        size: layer.encoded_size,
        media_type: layer.media_type.clone(),
    }
}

/// The base of a local chain.
#[derive(Clone, Copy, Debug)]
pub enum LocalBase<'a> {
    /// A registered immutable base: its document's layers are referenced.
    Chain(&'a Frozen<DiskChainDocument>),
    /// A base the store holds whole, which no registration names: its document's layers are the
    /// closure's to carry. They may have come from a peer and never have reached an origin.
    Held(&'a Frozen<DiskChainDocument>),
    /// A raw image, encoded as the chain's first layer.
    Image(&'a Path),
    /// A raw image that is the realization of a known chain, encoded as [`LocalBase::Image`] is:
    /// the disk keeps the filesystem, the role and the block size of the chain's document, and
    /// no superblock is read. A guest that owns its whole disk has none to read.
    Realized(&'a Path, &'a Frozen<DiskChainDocument>),
}

impl<'a> LocalBase<'a> {
    /// The raw image to encode, where the base is one.
    fn image(&self) -> Option<&'a Path> {
        match *self {
            LocalBase::Image(image) | LocalBase::Realized(image, _) => Some(image),
            LocalBase::Chain(_) | LocalBase::Held(_) => None,
        }
    }
}

/// What a chain that references no other says of its disk.
struct Kind {
    filesystem: FilesystemProfile,
    root: RootRole,
    subject: ObjectDigest,
    /// The logical block size; none takes the largest the disk's size allows.
    block: Option<u32>,
}

impl Kind {
    /// What `document` says, for a disk derived from its chain.
    fn of(document: &Frozen<DiskChainDocument>) -> Kind {
        Kind {
            filesystem: document.filesystem,
            root: document.root.clone(),
            subject: ObjectDigest::from_bytes(*document.identity().as_bytes()),
            block: Some(document.logical_block_size),
        }
    }
}

/// A backing's recorded first reads of a disk as `document`'s prefetch list: each extent widened
/// to whole logical blocks and clipped to the disk, empty ones left out, in their order, at most
/// [`MAX_DISK_PREFETCH`].
pub fn recorded_prefetch(document: &DiskChainDocument, recorded: &[Extent]) -> Vec<Extent> {
    let block = u64::from(document.logical_block_size.max(1));
    recorded
        .iter()
        .filter_map(|extent| {
            let start = extent.offset / block * block;
            let end = extent
                .offset
                .saturating_add(extent.length)
                .div_ceil(block)
                .saturating_mul(block)
                .min(document.virtual_size);
            (extent.length > 0 && start < end).then(|| Extent {
                offset: start,
                length: end - start,
            })
        })
        .take(MAX_DISK_PREFETCH)
        .collect()
}

/// Reads and checks the chain document at `path`.
pub fn read_document(path: &Path) -> Result<Frozen<DiskChainDocument>> {
    let bytes = std::fs::read(path).context(IoSnafu { op: "read", path })?;
    DiskChainDocument::decode(&bytes).context(FormatSnafu {
        what: "a base's disk chain document",
    })
}

/// The ext4 profile of the image at `path`, read from its superblock.
pub fn ext4_profile(path: &Path) -> Result<FilesystemProfile> {
    let file = File::open(path).context(IoSnafu { op: "open", path })?;
    let mut sb = [0u8; 1024];
    if file.read_exact_at(&mut sb, 1024).is_err() {
        return refused(format!("{} holds no superblock", path.display()));
    }
    ext4_of(&sb, path)
}

/// The ext4 profile of the disk the sealed `deltas` (newest first) make over the raw `image`:
/// its superblock read through the chain, so a filesystem the guest made over a base of holes
/// is the disk's. Without deltas, the image's own.
pub fn chain_ext4_profile(image: &Path, deltas: &[PathBuf]) -> Result<FilesystemProfile> {
    let Some(head) = deltas.first() else {
        return ext4_profile(image);
    };
    let (Some(dir), Some(name)) = (head.parent(), head.file_name()) else {
        return refused("a delta path with no directory or name");
    };
    let chain = DiskChain::from_head(dir, &name.to_string_lossy()).context(ChainSnafu)?;
    let reader = agentrun_chains::chain::ChainReader::open(&chain, image).context(ChainSnafu)?;
    let mut block = vec![0u8; 4096];
    reader.read(0, &mut block).context(ChainSnafu)?;
    ext4_of(&block[1024..2048], head)
}

/// What the first mount reads of the filesystem on the disk of `size` bytes that the sealed
/// `deltas` (newest first) make over the raw `image`. None where that cannot be said: it is a hint.
fn mount_reads(image: &Path, deltas: &[PathBuf], size: u64) -> Option<Vec<Extent>> {
    let ranges = match deltas.first() {
        None => File::open(image)
            .context(IoSnafu {
                op: "open",
                path: image,
            })
            .and_then(|file| {
                let read = |offset: u64, buf: &mut [u8]| {
                    file.read_exact_at(buf, offset).context(IoSnafu {
                        op: "read",
                        path: image,
                    })
                };
                crate::mount_reads::of_ext4(read, size)
            }),
        Some(head) => {
            let dir = head.parent()?;
            let name = head.file_name()?.to_string_lossy();
            DiskChain::from_head(dir, &name)
                .and_then(|chain| agentrun_chains::chain::ChainReader::open(&chain, image))
                .context(ChainSnafu)
                .and_then(|reader| {
                    let read =
                        |offset: u64, buf: &mut [u8]| reader.read(offset, buf).context(ChainSnafu);
                    crate::mount_reads::of_ext4(read, size)
                })
        }
    };
    match ranges {
        Ok(ranges) => ranges,
        Err(error) => {
            tracing::debug!(image = %image.display(), %error, "what a first mount reads of a disk was not found out");
            None
        }
    }
}

/// The ext4 profile a superblock `sb` (its first 1024 bytes) states; `path` names the disk.
fn ext4_of(sb: &[u8], path: &Path) -> Result<FilesystemProfile> {
    if sb.len() < 1024 {
        return refused(format!("{} holds no superblock", path.display()));
    }
    let u32_at = |at: usize| u32::from_le_bytes([sb[at], sb[at + 1], sb[at + 2], sb[at + 3]]);
    if u16::from_le_bytes([sb[0x38], sb[0x39]]) != 0xEF53 {
        return refused(format!(
            "{} is not an ext4 filesystem: name the chain document it derives from",
            path.display()
        ));
    }
    let log = u32_at(0x18);
    if log > 6 {
        return refused(format!("an ext4 block size of 1 KiB << {log}"));
    }
    Ok(FilesystemProfile::Ext4 {
        block_size: 1024 << log,
        incompat_features: u32_at(0x60),
        ro_compat_features: u32_at(0x64),
    })
}

/// Encodes disks into one publication store.
#[derive(Clone, Copy, Debug)]
pub struct DiskEncoder<'a> {
    /// The store.
    pub store: &'a PublicationStore,
    /// How layers are stored.
    pub compression: Compression,
    /// The tenant whose guest wrote the deltas.
    pub tenant: TenantId,
    /// The producer build the document names.
    pub producer: &'a str,
    /// The step's stop.
    pub stop: &'a Stop,
    /// The layers that a later encode is to add to the chain: it keeps as many places below its
    /// ceiling, so that the later one, which may keep a guest waiting, folds nothing.
    pub reserve: usize,
}

impl DiskEncoder<'_> {
    /// The chain of the flat image `image`, one layer; a `base` document lends its filesystem,
    /// role and lineage.
    pub fn flat(
        &self,
        image: &Path,
        base: Option<&Frozen<DiskChainDocument>>,
    ) -> Result<EncodedDisk> {
        let layer = image_layer(self.store, image, self.compression, self.stop)?;
        let kind = match base {
            Some(base) => Kind::of(base),
            None => Kind {
                filesystem: ext4_profile(image)?,
                root: RootRole::Disk,
                subject: content_of(&layer)?,
                block: None,
            },
        };
        let mounts = match base {
            Some(base) => Some(base.prefetch.clone()),
            None => mount_reads(image, &[], layer.virtual_size),
        };
        self.standalone(vec![layer], kind, mounts.as_deref())
    }

    /// The chain of the sealed `deltas` (newest first, each in the directory of the first) over
    /// `base`.
    pub fn local(&self, base: LocalBase<'_>, deltas: &[PathBuf]) -> Result<EncodedDisk> {
        self.local_named(base, deltas, false)
    }

    /// [`DiskEncoder::local`] that names each delta's layer by its content where
    /// `content_names` asks, as a layer a peer serves by digest must be.
    pub fn local_named(
        &self,
        base: LocalBase<'_>,
        deltas: &[PathBuf],
        content_names: bool,
    ) -> Result<EncodedDisk> {
        self.local_recorded(base, deltas, content_names, None)
    }

    /// [`DiskEncoder::local_named`] whose document names `recorded` as its prefetch list, where
    /// given: the first reads a backing recorded of the disk, normalized as
    /// [`recorded_prefetch`] normalizes them. None keeps the base's hint; a disk over a plain image,
    /// which has none, gets what a first mount reads of its filesystem.
    pub fn local_recorded(
        &self,
        base: LocalBase<'_>,
        deltas: &[PathBuf],
        content_names: bool,
        recorded: Option<&[Extent]>,
    ) -> Result<EncodedDisk> {
        let naming = if content_names {
            Naming::Content
        } else {
            Naming::Assigned(self.tenant)
        };
        let size = check_chain(deltas, &base)?;
        let mut layers = Vec::with_capacity(deltas.len() + 1);
        let mut derived = None;
        if let Some(image) = base.image() {
            let layer = image_layer(self.store, image, self.compression, self.stop)?;
            if layer.virtual_size != size {
                return refused("a base image of another size than its deltas");
            }
            derived = Some(content_of(&layer)?);
            // A base of holes, as a disk laid out whole in its delta stands on, is no layer: the
            // chain still derives from it.
            if layer.index_entries > 0 {
                layers.push(layer);
            }
        }
        for delta in deltas.iter().rev() {
            self.stop.check()?;
            let layer = named_delta_layer(self.store, delta, self.compression, naming, self.stop)?;
            // A delta the guest wrote nothing to changes no block: it is no layer.
            if layer.index_entries > 0 {
                layers.push(layer);
            }
        }
        match base {
            LocalBase::Chain(document) => self.over(document, layers, recorded, false, naming),
            LocalBase::Held(document) => self.over(document, layers, recorded, true, naming),
            LocalBase::Image(image) => {
                let Some(subject) = derived else {
                    return refused("a chain with no layer");
                };
                let kind = Kind {
                    filesystem: chain_ext4_profile(image, deltas)?,
                    root: RootRole::Disk,
                    subject,
                    block: None,
                };
                let mounts = match recorded {
                    Some(_) => None,
                    None => mount_reads(image, deltas, size),
                };
                self.standalone(layers, kind, recorded.or(mounts.as_deref()))
            }
            LocalBase::Realized(_, document) => {
                if document.virtual_size != size {
                    return refused("a base of another size than the disk of its deltas");
                }
                let recorded = recorded.or(Some(&document.prefetch));
                self.standalone(layers, Kind::of(document), recorded)
            }
        }
    }

    fn standalone(
        &self,
        layers: Vec<EncodedLayer>,
        kind: Kind,
        recorded: Option<&[Extent]>,
    ) -> Result<EncodedDisk> {
        let Some(virtual_size) = layers.first().map(|l| l.virtual_size) else {
            return refused("a chain with no layer");
        };
        let Kind {
            filesystem,
            root,
            subject,
            block,
        } = kind;
        let largest = if virtual_size.is_multiple_of(4096) {
            4096
        } else {
            512
        };
        let block = block.unwrap_or(largest);
        let bootstrap = self.bootstrap(&[], &layers, inline_allowed(&root))?;
        let document = DiskChainDocument {
            minimum_reader_major: CHAIN_MAJOR,
            subject,
            logical_block_size: block,
            virtual_size,
            filesystem,
            root,
            lowers: layers.iter().map(EncodedLayer::disk_layer).collect(),
            writable_upper_alignment: block.max(4096),
            max_layer_depth: MAX_LAYER_DEPTH,
            producer: self.producer.to_owned(),
            bootstrap,
            prefetch: Vec::new(),
        };
        let document = match recorded {
            Some(recorded) => DiskChainDocument {
                prefetch: recorded_prefetch(&document, recorded),
                ..document
            },
            None => document,
        };
        self.finish(document, Vec::new(), &layers)
    }

    fn over(
        &self,
        base: &Frozen<DiskChainDocument>,
        layers: Vec<EncodedLayer>,
        recorded: Option<&[Extent]>,
        carried: bool,
        naming: Naming,
    ) -> Result<EncodedDisk> {
        if layers.iter().any(|l| l.virtual_size != base.virtual_size) {
            return refused("a delta of another size than its base's disk");
        }
        let ceiling = depth_ceiling(base.max_layer_depth);
        let (kept, layers) = self.fold_tail(base, layers, ceiling, naming)?;
        let mut lowers = base.lowers[..kept].to_vec();
        let below = if carried {
            self.held_layers(&lowers)?
        } else {
            Vec::new()
        };
        lowers.extend(layers.iter().map(EncodedLayer::disk_layer));
        let inherited: Vec<BootstrapExtent> = base
            .bootstrap
            .iter()
            .filter(|extent| lowers.iter().any(|lower| lower.name == extent.object))
            .cloned()
            .collect();
        let bootstrap = self.bootstrap(&inherited, &layers, inline_allowed(&base.root))?;
        let document = DiskChainDocument {
            minimum_reader_major: CHAIN_MAJOR,
            subject: ObjectDigest::from_bytes(*base.identity().as_bytes()),
            logical_block_size: base.logical_block_size,
            virtual_size: base.virtual_size,
            filesystem: base.filesystem,
            root: base.root.clone(),
            lowers,
            writable_upper_alignment: base.writable_upper_alignment,
            max_layer_depth: base.max_layer_depth,
            producer: self.producer.to_owned(),
            bootstrap,
            prefetch: base.prefetch.clone(),
        };
        // A recorded first read replaces the parent's hint; with none, the hint stays.
        let document = match recorded {
            Some(recorded) => DiskChainDocument {
                prefetch: recorded_prefetch(&document, recorded),
                ..document
            },
            None => document,
        };
        self.finish(document, below, &layers)
    }

    /// `lowers` as the objects the store holds whole; one it does not hold is refused, for the
    /// closure would name a layer nothing sends.
    fn held_layers(&self, lowers: &[DiskLayer]) -> Result<Vec<StoredObject>> {
        let missing = lowers
            .iter()
            .find(|layer| !self.store.holds(&layer.name, layer.encoded_size));
        if let Some(layer) = missing {
            return refused(format!(
                "layer {} of a held base is not whole in the publication store",
                layer.name
            ));
        }
        Ok(lowers.iter().map(layer_object).collect())
    }

    /// Folds the tail of a chain that would pass `ceiling`: the layers from position
    /// `ceiling - 2` to the end (the base's lowers then `layers`) are rewritten into one, so the
    /// chain is `ceiling - 1` deep and keeps one slot. Answers how many of the base's lowers stay
    /// and the layers that stand above them. The lowers below the fold never change. A fold is
    /// remembered by the names of what it folded, and one of all but the newest layer serves too:
    /// the slot that it kept is the newest one's.
    fn fold_tail(
        &self,
        base: &Frozen<DiskChainDocument>,
        layers: Vec<EncodedLayer>,
        ceiling: usize,
        naming: Naming,
    ) -> Result<(usize, Vec<EncodedLayer>)> {
        let total = base.lowers.len() + layers.len();
        if total + self.reserve <= ceiling {
            return Ok((base.lowers.len(), layers));
        }
        if ceiling < 2 {
            return TooLargeSnafu {
                reason: format!("{total} layers over a base qualified to {ceiling}"),
            }
            .fail();
        }
        let from = ceiling - 2;
        let kept = from.min(base.lowers.len());
        let mut tail: Vec<DiskLayer> = base.lowers[kept..].to_vec();
        let stay = from.saturating_sub(base.lowers.len());
        tail.extend(layers[stay..].iter().map(EncodedLayer::disk_layer));
        let index = |tail: &[DiskLayer]| {
            let key = fold_key(tail, naming);
            index_path(self.store, DISK_FOLDS, self.compression, &key)
        };
        let whole = index(&tail);
        let mut newest = None;
        let mut found = indexed(self.store, &whole);
        if found.is_none()
            && self.reserve == 0
            && let ([below @ .., _], Some(last)) = (&tail[..], layers.last())
            && below.len() > 1
        {
            found = indexed(self.store, &index(below));
            newest = found.is_some().then(|| last.clone());
        }
        let folded = match found {
            Some(folded) => {
                METRICS.tail_folds_reused_total.inc();
                folded
            }
            None => {
                let folded = fold_layers(
                    self.store,
                    &tail,
                    base.virtual_size,
                    self.compression,
                    naming,
                    self.stop,
                )?;
                remember(self.store, &whole, &folded)?;
                METRICS.tail_folds_total.inc();
                METRICS.tail_folded_bytes_total.add(folded.encoded_size);
                tracing::info!(
                    folded = tail.len(),
                    ceiling,
                    "a publication at its depth ceiling folded its tail"
                );
                folded
            }
        };
        let mut above: Vec<EncodedLayer> = layers.into_iter().take(stay).collect();
        above.push(folded);
        above.extend(newest);
        Ok((kept, above))
    }

    /// Compacts the chain `document` describes: the lowers of `window` (each held whole in the
    /// store) rewritten into one layer, spliced between the lowers below and above, which stay the
    /// exact objects. The replaced layers' bootstrap extents go and the new layer's come in.
    /// Answers the new chain, whose `layers` is the new layer alone.
    pub fn compact(
        &self,
        document: &Frozen<DiskChainDocument>,
        window: std::ops::Range<usize>,
    ) -> Result<EncodedDisk> {
        if window.len() < 2 || window.end > document.lowers.len() {
            return refused("a compaction window of fewer than two of the chain's layers");
        }
        let folded = fold_layers(
            self.store,
            &document.lowers[window.clone()],
            document.virtual_size,
            self.compression,
            Naming::Assigned(self.tenant),
            self.stop,
        )?;
        let mut lowers = document.lowers[..window.start].to_vec();
        lowers.push(folded.disk_layer());
        lowers.extend(document.lowers[window.end..].iter().cloned());
        let replaced: Vec<ObjectName> = document.lowers[window]
            .iter()
            .map(|lower| lower.name)
            .collect();
        let kept: Vec<BootstrapExtent> = document
            .bootstrap
            .iter()
            .filter(|extent| !replaced.contains(&extent.object))
            .cloned()
            .collect();
        let layers = vec![folded];
        let bootstrap = self.bootstrap(&kept, &layers, inline_allowed(&document.root))?;
        let compacted = DiskChainDocument {
            minimum_reader_major: CHAIN_MAJOR,
            subject: document.subject,
            logical_block_size: document.logical_block_size,
            virtual_size: document.virtual_size,
            filesystem: document.filesystem,
            root: document.root.clone(),
            lowers,
            writable_upper_alignment: document.writable_upper_alignment,
            max_layer_depth: document.max_layer_depth,
            producer: self.producer.to_owned(),
            bootstrap,
            prefetch: document.prefetch.clone(),
        };
        self.finish(compacted, Vec::new(), &layers)
    }

    /// The base's bootstrap extents and each new layer's; carried inline for all of them or for
    /// none: inline only where the base carries all of its and the total fits.
    pub(crate) fn bootstrap(
        &self,
        base: &[BootstrapExtent],
        layers: &[EncodedLayer],
        allowed: bool,
    ) -> Result<Vec<BootstrapExtent>> {
        let total: u64 = base.iter().map(|b| b.extent.length).sum::<u64>()
            + layers
                .iter()
                .flat_map(|l| l.bootstrap.iter())
                .map(|s| s.length)
                .sum::<u64>();
        let inline = allowed
            && base.iter().all(|b| b.bytes.is_some())
            && total <= MAX_INLINE_BOOTSTRAP_BYTES;
        let mut out: Vec<BootstrapExtent> = base
            .iter()
            .map(|b| BootstrapExtent {
                object: b.object,
                extent: b.extent,
                bytes: if inline { b.bytes.clone() } else { None },
            })
            .collect();
        for layer in layers {
            let path = self.store.object_path(&layer.name);
            let file = if inline {
                Some(File::open(&path).context(IoSnafu {
                    op: "open",
                    path: &path,
                })?)
            } else {
                None
            };
            for span in &layer.bootstrap {
                let bytes = match &file {
                    Some(file) => {
                        let mut bytes = vec![0u8; span.length as usize];
                        file.read_exact_at(&mut bytes, span.offset)
                            .context(IoSnafu {
                                op: "read",
                                path: &path,
                            })?;
                        Some(bytes)
                    }
                    None => None,
                };
                out.push(BootstrapExtent {
                    object: layer.name,
                    extent: (*span).into(),
                    bytes,
                });
            }
        }
        Ok(out)
    }

    /// The document stored under its name, with what the closure carries of it: `below`, the
    /// base's layers, then `layers`.
    fn finish(
        &self,
        document: DiskChainDocument,
        below: Vec<StoredObject>,
        layers: &[EncodedLayer],
    ) -> Result<EncodedDisk> {
        let document = document.freeze().context(FormatSnafu {
            what: "a disk chain document",
        })?;
        let name = ObjectName::Content(ObjectDigest::from_bytes(*document.identity().as_bytes()));
        self.store.write_object(&name, document.bytes())?;
        let document_object = StoredObject {
            name,
            size: document.bytes().len() as u64,
            media_type: DISK_CHAIN_MEDIA_TYPE.to_owned(),
        };
        let layers: Vec<StoredObject> = below
            .into_iter()
            .chain(layers.iter().map(EncodedLayer::object))
            .collect();
        let referenced = (document.lowers.iter())
            .filter(|lower| !layers.iter().any(|carried| carried.name == lower.name))
            .map(layer_object)
            .collect();
        Ok(EncodedDisk {
            document,
            document_object,
            layers,
            referenced,
        })
    }
}

fn inline_allowed(root: &RootRole) -> bool {
    !matches!(
        root,
        RootRole::OverlayLower | RootRole::OverlayMetadata { .. }
    )
}

fn content_of(layer: &EncodedLayer) -> Result<ObjectDigest> {
    match layer.name.content() {
        Some(digest) => Ok(digest),
        None => refused("an image layer that is not named by its content"),
    }
}

/// Checks that `deltas` (newest first) are the chain their head walks by its parent names, over
/// a base of the kind `base` is; answers the chain's size.
fn check_chain(deltas: &[PathBuf], base: &LocalBase<'_>) -> Result<u64> {
    let Some(head) = deltas.first() else {
        return refused("a local disk plan with no delta");
    };
    let (Some(dir), Some(name)) = (head.parent(), head.file_name()) else {
        return refused("a delta path with no directory or name");
    };
    let chain = DiskChain::from_head(dir, &name.to_string_lossy()).context(ChainSnafu)?;
    let walked: Vec<PathBuf> = chain.sealed().iter().map(|s| dir.join(&s.name)).collect();
    if walked != deltas {
        return refused("the plan's deltas are not the chain its head walks");
    }
    let (kind, _) = chain.base();
    if base.image().is_some() && kind != ParentKind::RawFile {
        return refused("an image base under deltas whose base is not a raw file");
    }
    Ok(chain.size())
}

#[cfg(test)]
#[path = "disk.test.rs"]
mod tests;
