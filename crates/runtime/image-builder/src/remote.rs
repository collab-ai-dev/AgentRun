//! The remote image encode: an image file as one disk layer over an all-zero base.
//!
//! The encode reads only where the image holds data (`SEEK_DATA`, `SEEK_HOLE`), leaves out
//! every 4,096-byte block that reads as zero, and carries every other block in an LSMT layer
//! file, stored as a ZFile of LZ4 or zstd blocks (or raw), wrapped in a one-member tar archive: the
//! layer object, written in place and named by its SHA-256. Before the object is named, the layer
//! is read back through a chain reader: each block it carries must be the image's, and it must
//! carry no other. So the cost of an encode follows the image's data and not its size: a writable
//! disk is a large file with little in it. The disk chain document names the layer,
//! the image's filesystem profile and role, the extents a node holds before a guest's first
//! read, and the image's metadata as prefetch hints; the manifest names the document and the
//! layer. Every object lands in the output directory under its name, so the directory is a
//! complete-local origin.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Seek, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::{
    ArtifactKind, Blob, BootstrapExtent, CHAIN_MAJOR, DiskChainDocument, DiskLayer, Extent,
    FilesystemProfile, Frozen, MAX_INLINE_BOOTSTRAP_BYTES, Manifest, ObjectName, RootRole, crc32c,
};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_layer_codec::{
    BlockCompressor, ChainReader, LayerEncoder, LayerSummary, OpenLayer, ReadScratch, TAR_BLOCK,
    Window, ZFile, ZFileEncoder, ZstdCompressor, tar_headers, tar_trailer,
};
use rustix::fs::SeekFrom;
use sha2::{Digest, Sha256};
use snafu::{IntoError, ResultExt};

use crate::erofs::FileSource;
use crate::error::{BuildError, FormatSnafu, IoSnafu, LayerSnafu, Result, bad_input, refuse};

/// The media type of a layer object.
pub const LAYER_MEDIA_TYPE: &str = "application/vnd.oci.image.layer.v1.tar";
/// The media type of a disk chain document.
pub const DISK_CHAIN_MEDIA_TYPE: &str = "application/vnd.agentrun.disk-chain.v2+json";
/// The name of the layer file inside its tar archive, as upstream names a committed layer.
const LAYER_MEMBER: &str = "overlaybd.commit";
/// The logical block size of a template's disks.
const LOGICAL_BLOCK: u64 = 4096;
/// The deepest chain this producer qualifies: the portable ceiling.
const MAX_LAYER_DEPTH: u16 = 64;
/// The most prefetch ranges a document records.
const MAX_PREFETCH_RANGES: usize = 1024;
/// The most prefetch bytes a document records.
const MAX_PREFETCH_BYTES: u64 = 64 << 20;
/// The piece an encode reads at once.
const PIECE: usize = 1 << 20;
/// The unit a layer's index maps in.
const SECTOR: u64 = 512;

/// How a layer file is stored in its object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectCompression {
    /// The LSMT file as it is.
    None,
    /// A ZFile of LZ4 blocks of `block_kib` KiB, each with its CRC32C.
    Lz4 { block_kib: u32 },
    /// A ZFile of zstd blocks at `level` (1 to 22) of `block_kib` KiB, each with its CRC32C.
    Zstd { level: u8, block_kib: u32 },
}

impl ObjectCompression {
    /// Parses `--object-compression`: `lz4`, `zstd:N` (N from 1 to 22) or `none`.
    pub fn parse(text: &str, block_kib: u32) -> Result<Self> {
        let check_block = || {
            let block = u64::from(block_kib) * 1024;
            if !block.is_power_of_two() || !(512..=65_536).contains(&block) {
                return bad_input(format!(
                    "a ZFile block of {block_kib} KiB: a power of two up to 64"
                ));
            }
            Ok(())
        };
        match text {
            "lz4" => {
                check_block()?;
                Ok(ObjectCompression::Lz4 { block_kib })
            }
            "none" => Ok(ObjectCompression::None),
            other => match other.strip_prefix("zstd:").map(str::parse::<u8>) {
                Some(Ok(level)) if (1..=22).contains(&level) => {
                    check_block()?;
                    Ok(ObjectCompression::Zstd { level, block_kib })
                }
                Some(_) => bad_input(format!(
                    "object compression `{other}`: a zstd level from 1 to 22"
                )),
                None => bad_input(format!(
                    "object compression `{other}`: `lz4`, `zstd:N` or `none`"
                )),
            },
        }
    }
}

/// What an encode needs besides its image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// How the layer file is stored.
    pub compression: ObjectCompression,
    /// The producer build the document names.
    pub producer: String,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        EncodeOptions {
            compression: ObjectCompression::Lz4 { block_kib: 16 },
            producer: crate::recipe::PRODUCER.to_owned(),
        }
    }
}

/// An object written to the output directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    /// Its name.
    pub name: ObjectName,
    /// Its size.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
    /// Where it is.
    pub path: PathBuf,
}

/// One encoded image.
#[derive(Clone, Debug)]
pub struct EncodedImage {
    /// Its manifest.
    pub manifest: Frozen<Manifest>,
    /// Its disk chain document.
    pub document: Frozen<DiskChainDocument>,
    /// The layer object.
    pub layer: StoredObject,
    /// The document as an object.
    pub chain: StoredObject,
}

/// The remote image encode.
#[derive(Clone, Copy, Debug, Default)]
pub struct RemoteImage;

static TEMPORARY: AtomicU64 = AtomicU64::new(0);

fn temporary(out: &Path, what: &str) -> PathBuf {
    let n = TEMPORARY.fetch_add(1, Ordering::Relaxed);
    out.join(format!(".{what}.{}.{n}.partial", std::process::id()))
}

/// A run of the image's data as the encoder got it: at most [`PIECE`] bytes.
struct Run {
    offset: u64,
    length: usize,
    crc: u32,
}

/// What a chain of the one layer `layer` over an image of `size` bytes derives from: the image,
/// which the layer's bytes and its size are all of. No reader compares it.
fn subject_of(size: u64, layer: &ObjectDigest) -> ObjectDigest {
    let mut hasher = Sha256::new();
    hasher.update(b"disk image\0");
    hasher.update(size.to_le_bytes());
    hasher.update(layer.as_bytes());
    ObjectDigest::from_bytes(hasher.finalize().into())
}

/// Writes forward into a file from a fixed offset.
struct OffsetWriter<'a> {
    file: &'a File,
    at: u64,
}

impl Write for OffsetWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.file.write_all_at(buf, self.at)?;
        self.at += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl RemoteImage {
    /// Encodes the image at `image` as `role` over `filesystem` (its superblock's profile)
    /// into `out` (an existing directory): the layer object, the disk chain document and the
    /// manifest of `artifact`. `metadata` names the image's metadata extents for the
    /// prefetch hints; without it, the image's data runs stand for them.
    pub fn encode(
        image: &Path,
        role: RootRole,
        filesystem: FilesystemProfile,
        metadata: Option<Vec<(u64, u64)>>,
        artifact: ArtifactId,
        out: &Path,
        options: &EncodeOptions,
    ) -> Result<EncodedImage> {
        role.check_filesystem(&filesystem).context(FormatSnafu)?;
        let file = File::open(image).context(IoSnafu {
            action: "open the image",
            path: image,
        })?;
        let size = file
            .metadata()
            .context(IoSnafu {
                action: "stat the image",
                path: image,
            })?
            .len();
        if size == 0 || !size.is_multiple_of(LOGICAL_BLOCK) {
            return refuse(
                "an image",
                format!("{size} bytes, not whole 4,096-byte blocks"),
            );
        }

        // The layer file, at its place in the layer object.
        let staged = temporary(out, "layer");
        let object = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&staged)
            .context(IoSnafu {
                action: "create",
                path: &staged,
            })?;
        let writer = OffsetWriter {
            file: &object,
            at: TAR_BLOCK,
        };
        let sink = BufWriter::with_capacity(PIECE, writer);
        let outcome = encode_payload(&file, image, size, sink, options.compression);
        let (runs, summary) = match outcome {
            Ok(done) => done,
            Err(error) => {
                let _ = fs::remove_file(&staged);
                return Err(error);
            }
        };
        let finish = || -> Result<EncodedImage> {
            let payload_extent = wrap(&object, &staged)?;
            verify_payload(&staged, payload_extent, size, &runs)?;
            let bootstrap =
                bootstrap_extents(&staged, payload_extent, &summary, options.compression)?;
            let digest = hash_object(&object, &staged)?;
            let layer = name_object(out, LAYER_MEDIA_TYPE, &staged, digest)?;
            let inline = !matches!(
                role,
                RootRole::OverlayLower | RootRole::OverlayMetadata { .. }
            ) && bootstrap.iter().map(|e| e.length).sum::<u64>()
                <= MAX_INLINE_BOOTSTRAP_BYTES;
            let object_file = File::open(&layer.path).context(IoSnafu {
                action: "open",
                path: &layer.path,
            })?;
            let mut bootstrap_entries = Vec::with_capacity(bootstrap.len());
            for extent in bootstrap {
                let bytes = if inline {
                    let mut bytes = vec![0u8; extent.length as usize];
                    object_file
                        .read_exact_at(&mut bytes, extent.offset)
                        .context(IoSnafu {
                            action: "read",
                            path: &layer.path,
                        })?;
                    Some(bytes)
                } else {
                    None
                };
                bootstrap_entries.push(BootstrapExtent {
                    object: layer.name,
                    extent,
                    bytes,
                });
            }
            let hints = match &metadata {
                Some(extents) => extents.clone(),
                None => (runs.iter())
                    .map(|run| (run.offset, run.length as u64))
                    .collect(),
            };
            let prefetch = cap_prefetch(hints, size);
            let document = DiskChainDocument {
                minimum_reader_major: CHAIN_MAJOR,
                subject: subject_of(size, &digest),
                logical_block_size: LOGICAL_BLOCK as u32,
                virtual_size: size,
                filesystem,
                root: role.clone(),
                lowers: vec![DiskLayer {
                    media_type: LAYER_MEDIA_TYPE.to_owned(),
                    name: layer.name,
                    encoded_size: layer.size,
                    payload: payload_extent,
                    layer_size: summary.layer_size,
                    index: summary.index,
                    index_entries: summary.index_entries,
                }],
                writable_upper_alignment: LOGICAL_BLOCK as u32,
                max_layer_depth: MAX_LAYER_DEPTH,
                producer: options.producer.clone(),
                bootstrap: bootstrap_entries,
                prefetch,
            }
            .freeze()
            .context(FormatSnafu)?;
            let document_bytes = document.bytes().to_vec();
            let chain = store_object(out, DISK_CHAIN_MEDIA_TYPE, &mut |sink| {
                sink.write_all(&document_bytes)
            })?;
            let manifest = Manifest {
                artifact_id: artifact,
                kind: ArtifactKind::Rootfs,
                parent: None,
                blobs: vec![
                    Blob {
                        name: "chain".to_owned(),
                        digest: content_digest(&chain.name)?,
                        size: chain.size,
                        media_type: DISK_CHAIN_MEDIA_TYPE.to_owned(),
                    },
                    Blob {
                        name: "layers/0".to_owned(),
                        digest: content_digest(&layer.name)?,
                        size: layer.size,
                        media_type: LAYER_MEDIA_TYPE.to_owned(),
                    },
                ],
            }
            .freeze()
            .context(FormatSnafu)?;
            Ok(EncodedImage {
                manifest,
                document,
                layer,
                chain,
            })
        };
        let outcome = finish();
        let _ = fs::remove_file(&staged);
        outcome
    }
}

/// Makes the layer object of the file `object` at `path`, whose payload lies after one tar
/// block: its headers and its trailer. Answers where its payload lies. A payload whose size
/// takes more headers is moved behind them.
fn wrap(object: &File, path: &Path) -> Result<Extent> {
    let written = |error: std::io::Error| -> BuildError {
        IoSnafu {
            action: "write the layer's archive",
            path,
        }
        .into_error(error)
    };
    let length = (object.metadata().map_err(written)?.len()).saturating_sub(TAR_BLOCK);
    let headers = tar_headers(LAYER_MEMBER, length).context(LayerSnafu)?;
    let offset = headers.len() as u64;
    move_up(object, TAR_BLOCK, offset, length).map_err(written)?;
    object.write_all_at(&headers, 0).map_err(written)?;
    object
        .write_all_at(&tar_trailer(length), offset + length)
        .map_err(written)?;
    Ok(Extent { offset, length })
}

/// Moves the `length` bytes at `from` of `object` up to `to`, from their end: no byte is written
/// over before it was moved.
fn move_up(object: &File, from: u64, to: u64, length: u64) -> std::io::Result<()> {
    if from == to {
        return Ok(());
    }
    let mut buf = vec![0u8; PIECE];
    let mut left = length;
    while left > 0 {
        let n = left.min(PIECE as u64) as usize;
        left -= n as u64;
        let piece = &mut buf[..n];
        object.read_exact_at(piece, from + left)?;
        object.write_all_at(piece, to + left)?;
    }
    Ok(())
}

/// The SHA-256 of the whole file `object` at `path`.
fn hash_object(mut object: &File, path: &Path) -> Result<ObjectDigest> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; PIECE];
    let read = |error: std::io::Error| -> BuildError {
        IoSnafu {
            action: "read the object",
            path,
        }
        .into_error(error)
    };
    object.seek(std::io::SeekFrom::Start(0)).map_err(read)?;
    loop {
        match object.read(&mut buf).map_err(read)? {
            0 => return Ok(ObjectDigest::from_bytes(hasher.finalize().into())),
            n => hasher.update(&buf[..n]),
        }
    }
}

fn content_digest(name: &ObjectName) -> Result<ObjectDigest> {
    match name.content() {
        Some(digest) => Ok(digest),
        None => bad_input("an object that is not content-named"),
    }
}

/// Encodes the image's data blocks into an LSMT file in `sink`, as a ZFile where asked.
fn encode_payload<W: Write>(
    file: &File,
    path: &Path,
    size: u64,
    sink: W,
    compression: ObjectCompression,
) -> Result<(Vec<Run>, LayerSummary)> {
    match compression {
        ObjectCompression::None => {
            let mut encoder = LayerEncoder::new(sink, size).context(LayerSnafu)?;
            let runs = scan_image(file, path, size, &mut encoder)?;
            let (mut sink, summary) = encoder.finish().context(LayerSnafu)?;
            sink.flush().context(IoSnafu {
                action: "write the layer",
                path,
            })?;
            Ok((runs, summary))
        }
        ObjectCompression::Lz4 { block_kib } => {
            let zfile = ZFileEncoder::new(sink, block_kib * 1024).context(LayerSnafu)?;
            encode_zfile(file, path, size, zfile)
        }
        ObjectCompression::Zstd { level, block_kib } => {
            let compressor = ZstdCompressor::new(level).context(LayerSnafu)?;
            let zfile = ZFileEncoder::with_compressor(sink, block_kib * 1024, compressor, u64::MAX)
                .context(LayerSnafu)?;
            encode_zfile(file, path, size, zfile)
        }
    }
}

/// Encodes the image's data blocks into an LSMT file inside the ZFile `zfile`.
fn encode_zfile<W: Write, C: BlockCompressor>(
    file: &File,
    path: &Path,
    size: u64,
    zfile: ZFileEncoder<W, C>,
) -> Result<(Vec<Run>, LayerSummary)> {
    let mut encoder = LayerEncoder::new(zfile, size).context(LayerSnafu)?;
    let runs = scan_image(file, path, size, &mut encoder)?;
    let (zfile, summary) = encoder.finish().context(LayerSnafu)?;
    let (mut sink, _) = zfile.finish().context(LayerSnafu)?;
    sink.flush().context(IoSnafu {
        action: "write the layer",
        path,
    })?;
    Ok((runs, summary))
}

/// The next data region at or after `from`: `(data, hole)`; `(size, size)` past the last.
fn next_region(file: &File, from: u64, size: u64) -> (u64, u64) {
    let data = match rustix::fs::seek(file, SeekFrom::Data(from)) {
        Ok(data) => data,
        Err(rustix::io::Errno::NXIO) => return (size, size),
        // A filesystem that cannot answer holds data everywhere.
        Err(_) => return (from, size),
    };
    let hole = rustix::fs::seek(file, SeekFrom::Hole(data)).unwrap_or(size);
    (data.min(size), hole.clamp(data.min(size), size))
}

/// Reads the image where it holds data, handing each run of non-zero blocks to `encoder`;
/// answers the runs.
fn scan_image<W: Write>(
    file: &File,
    path: &Path,
    size: u64,
    encoder: &mut LayerEncoder<W>,
) -> Result<Vec<Run>> {
    let mut buf = vec![0u8; PIECE];
    let mut runs: Vec<Run> = Vec::new();
    let mut pos = 0u64;
    while pos < size {
        let (data, hole) = next_region(file, pos, size);
        let start = (data / LOGICAL_BLOCK * LOGICAL_BLOCK).max(pos);
        let end = hole
            .next_multiple_of(LOGICAL_BLOCK)
            .min(size)
            .max((start + LOGICAL_BLOCK).min(size));
        let mut at = start;
        while at < end {
            let n = (end - at).min(PIECE as u64) as usize;
            let piece = &mut buf[..n];
            file.read_exact_at(piece, at).context(IoSnafu {
                action: "read the image",
                path,
            })?;
            let mut block = 0usize;
            while block < n {
                if piece[block..block + LOGICAL_BLOCK as usize]
                    .iter()
                    .all(|&b| b == 0)
                {
                    block += LOGICAL_BLOCK as usize;
                    continue;
                }
                let first = block;
                while block < n
                    && !piece[block..block + LOGICAL_BLOCK as usize]
                        .iter()
                        .all(|&b| b == 0)
                {
                    block += LOGICAL_BLOCK as usize;
                }
                let offset = at + first as u64;
                let data = &piece[first..block];
                encoder.data(offset, data).context(LayerSnafu)?;
                runs.push(Run {
                    offset,
                    length: data.len(),
                    crc: crc32c(data),
                });
            }
            at += n as u64;
        }
        pos = end;
    }
    if runs.is_empty() {
        return refuse("an image", "every block reads as zero");
    }
    Ok(runs)
}

/// Reads the layer whose payload lies at `payload` of the object at `path` back through a chain
/// reader: it must hold each of `runs` as the image did, and nothing else. A block that it maps
/// without need, or not at all, changes how much it maps: no run reads as zeros alone.
fn verify_payload(path: &Path, payload: Extent, size: u64, runs: &[Run]) -> Result<()> {
    let differs = |what: String, expected: String, actual: String| {
        crate::error::DigestSnafu {
            what,
            expected,
            actual,
        }
        .fail()
    };
    let layer = OpenLayer::open_payload(FileSource::open(path)?, payload).context(LayerSnafu)?;
    let reader = ChainReader::from_layers(size, vec![layer]).context(LayerSnafu)?;
    let mapped: u64 = (reader.view().iter())
        .map(|mapping| (mapping.end() - mapping.offset()) * SECTOR)
        .sum();
    let given: u64 = runs.iter().map(|run| run.length as u64).sum();
    if mapped != given {
        return differs(
            "what the encoded layer maps, in bytes,".to_owned(),
            given.to_string(),
            mapped.to_string(),
        );
    }
    let mut scratch = ReadScratch::new();
    let mut buf = vec![0u8; PIECE];
    for run in runs {
        let piece = &mut buf[..run.length];
        reader
            .read(run.offset, piece, &mut scratch)
            .context(LayerSnafu)?;
        let back = crc32c(piece);
        if back != run.crc {
            return differs(
                format!("the encoded layer read back at {}", run.offset),
                format!("{:08x}", run.crc),
                format!("{back:08x}"),
            );
        }
    }
    Ok(())
}

/// Writes an object through `write` into `out` under its content name; an object already
/// there at the same size is kept.
fn store_object(
    out: &Path,
    media_type: &str,
    write: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>,
) -> Result<StoredObject> {
    let temp = temporary(out, "object");
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .context(IoSnafu {
            action: "create",
            path: &temp,
        })?;
    let mut sink = HashingWriter {
        inner: BufWriter::with_capacity(1 << 20, file),
        hasher: Sha256::new(),
    };
    let written = write(&mut sink).and_then(|()| sink.inner.flush());
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(error).context(IoSnafu {
            action: "write",
            path: &temp,
        });
    }
    let digest = ObjectDigest::from_bytes(sink.hasher.finalize().into());
    name_object(out, media_type, &temp, digest)
}

/// Gives the whole object at `temp`, whose SHA-256 is `digest`, its name in `out`; one already
/// there at the same size is kept.
fn name_object(
    out: &Path,
    media_type: &str,
    temp: &Path,
    digest: ObjectDigest,
) -> Result<StoredObject> {
    let size = (fs::metadata(temp))
        .context(IoSnafu {
            action: "stat the object",
            path: temp,
        })?
        .len();
    let name = ObjectName::Content(digest);
    let path = out.join(name.to_string());
    match fs::metadata(&path) {
        Ok(existing) if existing.len() == size => {
            let _ = fs::remove_file(temp);
        }
        _ => fs::rename(temp, &path).context(IoSnafu {
            action: "name the object",
            path: &path,
        })?,
    }
    Ok(StoredObject {
        name,
        size,
        media_type: media_type.to_owned(),
        path,
    })
}

struct HashingWriter<W> {
    inner: W,
    hasher: Sha256,
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// The extents of the layer object a node holds before a guest's first read: the tar header,
/// the ZFile's records and jump table, and the blocks holding the LSMT header, index and
/// trailer. Sorted and merged.
fn bootstrap_extents(
    path: &Path,
    payload: Extent,
    summary: &LayerSummary,
    compression: ObjectCompression,
) -> Result<Vec<Extent>> {
    let base = payload.offset;
    let lsmt_tail = Extent {
        offset: summary.index.offset,
        length: summary.layer_size - summary.index.offset,
    };
    let mut extents = vec![Extent {
        offset: 0,
        length: base,
    }];
    match compression {
        ObjectCompression::None => {
            extents.push(Extent {
                offset: base,
                length: agentrun_layer_codec::LSMT_SLOT,
            });
            extents.push(Extent {
                offset: base + lsmt_tail.offset,
                length: lsmt_tail.length,
            });
        }
        ObjectCompression::Lz4 { .. } | ObjectCompression::Zstd { .. } => {
            let source = FileSource::open(path)?;
            let window = Window::new(&source, payload.offset, payload.length);
            let zfile = ZFile::open(&window).context(LayerSnafu)?;
            let block = u64::from(zfile.block_size());
            extents.push(Extent {
                offset: base,
                length: zfile.data_start(),
            });
            let mut frames = vec![0u64];
            let first = lsmt_tail.offset / block;
            let last = (summary.layer_size - 1) / block;
            frames.extend(first..=last);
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
    for extent in extents {
        if extent.length == 0 {
            continue;
        }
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

/// Prefetch hints from extents: aligned to blocks, merged, at most 1,024 ranges (the
/// narrowest gaps closed first) and 64 MiB in disk order.
fn cap_prefetch(mut extents: Vec<(u64, u64)>, size: u64) -> Vec<Extent> {
    for (offset, length) in &mut extents {
        let start = *offset / LOGICAL_BLOCK * LOGICAL_BLOCK;
        let end = (*offset + *length)
            .next_multiple_of(LOGICAL_BLOCK)
            .min(size);
        *offset = start;
        *length = end.saturating_sub(start);
    }
    extents.retain(|(_, l)| *l > 0);
    extents.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::with_capacity(extents.len());
    for (offset, length) in extents {
        match merged.last_mut() {
            Some((o, l)) if offset <= *o + *l => *l = (*l).max(offset + length - *o),
            _ => merged.push((offset, length)),
        }
    }
    if merged.len() > MAX_PREFETCH_RANGES {
        let mut gaps: Vec<u64> = merged
            .windows(2)
            .map(|w| w[1].0 - (w[0].0 + w[0].1))
            .collect();
        gaps.sort_unstable();
        let threshold = gaps[merged.len() - MAX_PREFETCH_RANGES - 1];
        let mut closed: Vec<(u64, u64)> = Vec::with_capacity(MAX_PREFETCH_RANGES);
        for (offset, length) in merged {
            match closed.last_mut() {
                Some((o, l)) if offset - (*o + *l) <= threshold => *l = offset + length - *o,
                _ => closed.push((offset, length)),
            }
        }
        merged = closed;
    }
    let mut out = Vec::with_capacity(merged.len().min(MAX_PREFETCH_RANGES));
    let mut total = 0u64;
    for (offset, length) in merged.into_iter().take(MAX_PREFETCH_RANGES) {
        if total >= MAX_PREFETCH_BYTES {
            break;
        }
        let length = length.min(MAX_PREFETCH_BYTES - total);
        total += length;
        out.push(Extent { offset, length });
    }
    out
}

impl RemoteImage {
    /// The filesystem profile of the image at `path`, read from its superblock: an EROFS
    /// image (opened and checked) or a template's writable ext4 disk.
    pub fn profile(path: &Path) -> Result<FilesystemProfile> {
        let head = read_head(path)?;
        if head[1024..1028] == crate::erofs::MAGIC.to_le_bytes() {
            let image = crate::erofs::ErofsImage::open(FileSource::open(path)?)?;
            return Ok(image.superblock().profile());
        }
        crate::ext4::Ext4Superblock::decode(&head[1024..])?.check_template()
    }

    /// The metadata extents of the EROFS image at `path`, for its prefetch hints.
    pub fn erofs_metadata(path: &Path) -> Result<Vec<(u64, u64)>> {
        crate::erofs::ErofsImage::open(FileSource::open(path)?)?.metadata_extents()
    }
}

/// Reads the image's first 2 KiB (an ext4 or EROFS superblock lies in it).
fn read_head(path: &Path) -> Result<Vec<u8>> {
    let mut file = File::open(path).context(IoSnafu {
        action: "open the image",
        path,
    })?;
    let mut head = vec![0u8; 2048];
    file.read_exact(&mut head).context(IoSnafu {
        action: "read the image's superblock",
        path,
    })?;
    Ok(head)
}

#[cfg(test)]
#[path = "remote.test.rs"]
mod tests;
