//! Reading a generation's data pages: from its raw object, or from the 64 KiB frames of its
//! ZFile, decoded piece by piece so each piece is installed as it lands. A compressed
//! generation keeps its last decoded frames ([`GenerationFrames`]): a read of frames it keeps
//! fetches nothing, and a read that lacks some fetches one run, from the first frame it lacks to
//! the last.

use std::sync::Arc;

use agentrun_artifact_format::{FRAME_BYTES, FrameCodec, Generation, GenerationData, PAGE_SIZE};
use agentrun_error::BoxError;
use agentrun_layer_codec::{
    BlockKey, ByteSource, CODEC_LZ4, CODEC_ZSTD, Decoded, DecodedBlocks, Encoded, ReadScratch,
    Refusal, ZFile,
};
use agentrun_remote_reads::{
    BoxFuture, Delivered, ObjectRef, RangeBroker, ReadKind, Want, join_wants,
};
use snafu::ResultExt;

use crate::error::{PagerError, ReadSnafu, Result};
use crate::frames::GenerationFrames;
use crate::metrics::METRICS;

/// What reads a generation's objects: the process's range broker, or a fake in tests.
pub trait DataReader: Send + Sync {
    /// Fills `buf` with the bytes at `offset` of `object`, read as `kind`.
    fn read<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>>;

    /// Brings `length` bytes at `offset` of `object` into the node's cache, copying nothing out;
    /// a reader with no cache warms nothing.
    fn warm<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        let _ = (object, offset, length);
        Box::pin(async { Ok(()) })
    }

    /// Fetches what the node lacks of `length` bytes at `offset` of `object` as a guest's read,
    /// copying nothing out, and hands back the runs it waited for: a held read inside
    /// [`Delivered::serve`] takes their bytes. A reader with no cache fetches nothing.
    fn warm_guest<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<Delivered, BoxError>> {
        let _ = (object, offset, length);
        Box::pin(async { Ok(Delivered::default()) })
    }

    /// Lets go of `length` bytes at `offset` of `object` whose bytes failed their format's own
    /// check, so the next read fetches them again.
    fn withdraw<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        let _ = (object, offset, length);
        Box::pin(async { Ok(()) })
    }

    /// Reads `buf` at `offset` of `object` again, whose bytes failed the format's `check`; answers
    /// whether the reader had bytes that pass. One with several sources asks each alone; the default
    /// lets go of the bytes and reads once.
    fn read_again<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
        check: &'a (dyn Fn(&[u8]) -> bool + Send + Sync),
    ) -> BoxFuture<'a, std::result::Result<bool, BoxError>> {
        let withdrawn = self.withdraw(object, offset, buf.len() as u64);
        Box::pin(async move {
            withdrawn.await?;
            self.read(object, offset, buf, kind).await?;
            Ok(check(buf))
        })
    }
}

impl DataReader for RangeBroker {
    fn read<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            RangeBroker::read(self, object, offset, buf, kind)
                .await
                .map_err(BoxError::new)
        })
    }

    fn warm<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            RangeBroker::warm(self, object, offset, length)
                .await
                .map_err(BoxError::new)
        })
    }

    fn warm_guest<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<Delivered, BoxError>> {
        Box::pin(async move {
            RangeBroker::warm_guest(self, object, offset, length)
                .await
                .map_err(BoxError::new)
        })
    }

    fn withdraw<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            RangeBroker::withdraw(self, object, offset, length)
                .await
                .map_err(BoxError::new)
        })
    }

    fn read_again<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
        check: &'a (dyn Fn(&[u8]) -> bool + Send + Sync),
    ) -> BoxFuture<'a, std::result::Result<bool, BoxError>> {
        Box::pin(async move {
            RangeBroker::read_again(self, object, offset, buf, kind, check)
                .await
                .map_err(BoxError::new)
        })
    }
}

/// How one generation's data pages are read.
#[derive(Clone, Debug)]
pub enum PageFetch {
    /// No data object: every owned page reads as zero.
    Empty,
    /// The packed pages as they are.
    Raw { object: ObjectRef },
    /// A ZFile of 64 KiB frames of the packed pages, opened from its frame index, with the
    /// frames the generation keeps.
    Zfile {
        object: ObjectRef,
        zfile: Arc<ZFile>,
        frames: Arc<GenerationFrames>,
    },
}

impl PageFetch {
    /// The reader of `generation`; a ZFile needs its frame index object's bytes.
    pub fn open(generation: &Generation, frame_index: Option<&[u8]>) -> Result<Self> {
        match &generation.data {
            GenerationData::Empty => Ok(PageFetch::Empty),
            GenerationData::Raw { object } => Ok(PageFetch::Raw {
                object: ObjectRef::new(object.name, object.size),
            }),
            GenerationData::Zfile { object, codec, .. } => {
                let index = frame_index.ok_or_else(|| {
                    PagerError::refused("a compressed generation", "no frame index")
                })?;
                let zfile = ZFile::from_frame_index(index, object.size)
                    .map_err(|e| PagerError::refused("a frame index", e.to_string()))?;
                if zfile.original_size() != generation.data_pages() * PAGE_SIZE {
                    return Err(PagerError::refused(
                        "a frame index",
                        "a decoded size other than the generation's data pages",
                    ));
                }
                let named = match codec {
                    FrameCodec::Lz4 => CODEC_LZ4,
                    FrameCodec::Zstd => CODEC_ZSTD,
                };
                if zfile.record().codec != named {
                    return Err(PagerError::refused(
                        "a frame index",
                        "another codec than its document names",
                    ));
                }
                if u64::from(zfile.block_size()) != FRAME_BYTES {
                    return Err(PagerError::refused(
                        "a frame index",
                        "frames of another size than its document names",
                    ));
                }
                // A frame's own checksum is all that tells a guest's page from a damaged one: its
                // object is read by ranges, which nothing hashes.
                if !zfile.checks_itself() {
                    return Err(PagerError::refused(
                        "a frame index",
                        "an object with bytes that no checksum covers",
                    ));
                }
                // Its frames check themselves: their cached chunks carry no checksum more.
                let reference = ObjectRef {
                    self_checked: true,
                    ..ObjectRef::new(object.name, object.size)
                };
                Ok(PageFetch::Zfile {
                    object: reference,
                    zfile: Arc::new(zfile),
                    frames: Arc::new(GenerationFrames::new()),
                })
            }
        }
    }

    /// The same reader with its data object named as `bind` names it: the copy a grant binds it
    /// to, for one. Whether the object checks itself is kept whatever `bind` answers.
    #[must_use]
    pub fn bind(self, bind: impl Fn(ObjectRef) -> ObjectRef) -> Self {
        let bound = |object: ObjectRef| ObjectRef {
            self_checked: object.self_checked,
            ..bind(object)
        };
        match self {
            PageFetch::Empty => PageFetch::Empty,
            PageFetch::Raw { object } => PageFetch::Raw {
                object: bound(object),
            },
            PageFetch::Zfile {
                object,
                zfile,
                frames,
            } => PageFetch::Zfile {
                object: bound(object),
                zfile,
                frames,
            },
        }
    }

    /// The data object, if the generation has one.
    pub fn object(&self) -> Option<&ObjectRef> {
        match self {
            PageFetch::Empty => None,
            PageFetch::Raw { object } | PageFetch::Zfile { object, .. } => Some(object),
        }
    }

    /// The bytes of the data object that hold `pages` data pages from `data_page`: those pages
    /// of a raw object, or the whole frames of a ZFile that hold them. `None` for a generation
    /// with no data object, for no page, and past its data.
    pub fn object_range(&self, data_page: u64, pages: u64) -> Option<std::ops::Range<u64>> {
        let start = data_page.checked_mul(PAGE_SIZE)?;
        let end = data_page.checked_add(pages)?.checked_mul(PAGE_SIZE)?;
        match self {
            _ if pages == 0 => None,
            PageFetch::Empty => None,
            PageFetch::Raw { object } => (end <= object.size).then_some(start..end),
            PageFetch::Zfile { zfile, .. } => {
                let block = u64::from(zfile.block_size());
                let (from, _) = zfile.frame_extent(start / block)?;
                let (at, len) = zfile.frame_extent((end - 1) / block)?;
                Some(from..at.checked_add(u64::from(len))?)
            }
        }
    }

    /// Reads `pages` data pages from `data_page` through `reader` as `kind`, handing each
    /// decoded piece to `install` with the page it starts at (counted from `data_page`) as it
    /// lands; `install` answers whether to go on. Answers the pages handed over.
    pub async fn fetch(
        &self,
        generation: usize,
        reader: &dyn DataReader,
        data_page: u64,
        pages: u64,
        kind: ReadKind,
        mut install: impl FnMut(u64, &[u8]) -> bool,
    ) -> Result<u64> {
        let start = data_page * PAGE_SIZE;
        let length = pages * PAGE_SIZE;
        match self {
            PageFetch::Empty => Err(PagerError::refused(
                "a data span",
                "a generation with no data object",
            )),
            PageFetch::Raw { object } => {
                let mut buf = vec![0u8; length as usize];
                reader
                    .read(object, start, &mut buf, kind)
                    .await
                    .context(ReadSnafu { generation })?;
                install(0, &buf);
                Ok(pages)
            }
            PageFetch::Zfile {
                object,
                zfile,
                frames,
            } => {
                let block = u64::from(zfile.block_size());
                let (first, last) = (start / block, (start + length - 1) / block);
                let mut have = kept_frames(object, zfile, frames, first, last);
                if let Some((a, b)) = lacking(&have) {
                    let (from, span) = run_extent(zfile, first + a as u64, first + b as u64)?;
                    let mut bytes = Encoded::with_len(span as usize);
                    reader
                        .read(object, from, &mut bytes, kind)
                        .await
                        .context(ReadSnafu { generation })?;
                    let place = Lacking {
                        object,
                        zfile,
                        frames,
                        from,
                        first: first + a as u64,
                        waits: true,
                    };
                    match place.decode(&bytes, &mut have[a..=b]) {
                        Err(error) if error.refusal() == Some(Refusal::BlockCrc) => {
                            // The run a damaged frame came in is let go and fetched again.
                            let (low, high) = (first + a as u64, first + b as u64);
                            let hold = |bytes: &[u8]| zfile.frames_hold(bytes, from, low, high);
                            reader
                                .read_again(object, from, &mut bytes, kind, &hold)
                                .await
                                .context(ReadSnafu { generation })?;
                            place.decode(&bytes, &mut have[a..=b])
                        }
                        other => other,
                    }
                    .map_err(BoxError::new)
                    .context(ReadSnafu { generation })?;
                }
                let mut done = 0u64;
                for (i, frame) in have.iter().enumerate() {
                    let b = first + i as u64;
                    let frame = frame.as_ref().ok_or_else(past_data)?;
                    let lo = (b * block).max(start);
                    let hi = (b * block + frame.len() as u64).min(start + length);
                    let piece = frame
                        .get((lo - b * block) as usize..(hi - b * block) as usize)
                        .ok_or_else(past_data)?;
                    let piece_pages = piece.len() as u64 / PAGE_SIZE;
                    if !install((lo - start) / PAGE_SIZE, piece) {
                        return Ok(done + piece_pages);
                    }
                    done += piece_pages;
                }
                Ok(done)
            }
        }
    }

    /// Reads data pages from `data_page` into `out` (whole pages) from `source`, the data
    /// object's bytes, on a thread that may block.
    pub fn read_blocking<S: ByteSource>(
        &self,
        generation: usize,
        source: &S,
        data_page: u64,
        out: &mut [u8],
        scratch: &mut ReadScratch,
    ) -> Result<()> {
        let start = data_page * PAGE_SIZE;
        match self {
            PageFetch::Empty => Err(PagerError::refused(
                "a data read",
                "a generation with no data object",
            )),
            PageFetch::Raw { .. } => source
                .read_exact_at(start, out)
                .map_err(BoxError::new)
                .context(ReadSnafu { generation }),
            PageFetch::Zfile {
                object,
                zfile,
                frames,
            } => {
                let _ = scratch;
                let (first, last) = blocks_of(zfile, start, out.len() as u64)?;
                let mut have = kept_frames(object, zfile, frames, first, last);
                if let Some((a, b)) = lacking(&have) {
                    let decoded = zfile
                        .read_frames(source, first + a as u64, first + b as u64)
                        .map_err(BoxError::new)
                        .context(ReadSnafu { generation })?
                        .into_iter()
                        .enumerate()
                        .collect();
                    keep(
                        object,
                        zfile,
                        frames,
                        first + a as u64,
                        decoded,
                        &mut have[a..],
                    )?;
                }
                copy_frames(zfile, &have, first, start, out)
            }
        }
    }

    /// Reads data pages from `data_page` into `out` only from bytes `source` holds and frames
    /// the generation keeps, waiting on nothing: raw pages as they are, ZFile frames decoded.
    /// Answers whether it did; a frame that fails its CRC32C declines. On `false` the bytes of
    /// `out` are unspecified.
    pub fn read_held<S: ByteSource>(
        &self,
        generation: usize,
        source: &S,
        data_page: u64,
        out: &mut [u8],
    ) -> Result<bool> {
        let start = data_page * PAGE_SIZE;
        match self {
            PageFetch::Empty => Err(PagerError::refused(
                "a data read",
                "a generation with no data object",
            )),
            PageFetch::Raw { .. } => source
                .read_held(start, out)
                .map_err(BoxError::new)
                .context(ReadSnafu { generation }),
            PageFetch::Zfile {
                object,
                zfile,
                frames,
            } => {
                let (first, last) = blocks_of(zfile, start, out.len() as u64)?;
                let mut have = kept_frames(object, zfile, frames, first, last);
                if let Some((a, b)) = lacking(&have) {
                    let (from, span) = run_extent(zfile, first + a as u64, first + b as u64)?;
                    let mut bytes = Encoded::with_len(span as usize);
                    let held = source
                        .read_held(from, &mut bytes)
                        .map_err(BoxError::new)
                        .context(ReadSnafu { generation })?;
                    if !held {
                        return Ok(false);
                    }
                    let place = Lacking {
                        object,
                        zfile,
                        frames,
                        from,
                        first: first + a as u64,
                        // This may be a device's ring thread, which every queue's requests wait on.
                        waits: false,
                    };
                    match place.decode(&bytes, &mut have[a..=b]) {
                        Ok(()) => {}
                        // The read that may wait withdraws it.
                        Err(error) if error.refusal() == Some(Refusal::BlockCrc) => {
                            return Ok(false);
                        }
                        Err(error) => {
                            return Err(BoxError::new(error)).context(ReadSnafu { generation });
                        }
                    }
                }
                copy_frames(zfile, &have, first, start, out)?;
                Ok(true)
            }
        }
    }

    /// Whether every frame behind `pages` data pages from `data_page` is kept by the
    /// generation: a read of them needs no byte of its object. A raw or empty generation keeps
    /// none.
    pub fn frames_kept(&self, data_page: u64, pages: u64) -> bool {
        let PageFetch::Zfile {
            object,
            zfile,
            frames,
        } = self
        else {
            return false;
        };
        let Ok((first, last)) = blocks_of(zfile, data_page * PAGE_SIZE, pages * PAGE_SIZE) else {
            return false;
        };
        (first..=last).all(|b| frame_key(object, zfile, b).is_some_and(|k| frames.contains(&k)))
    }
}

fn past_data() -> PagerError {
    PagerError::refused("a data span", "past its generation's data")
}

/// The first and last blocks behind `length` decoded bytes at `start`.
fn blocks_of(zfile: &ZFile, start: u64, length: u64) -> Result<(u64, u64)> {
    let block = u64::from(zfile.block_size());
    let end = start
        .checked_add(length)
        .filter(|&end| end > start && end <= zfile.original_size())
        .ok_or_else(past_data)?;
    Ok((start / block, (end - 1) / block))
}

/// The key of block `block`'s frame.
fn frame_key(object: &ObjectRef, zfile: &ZFile, block: u64) -> Option<BlockKey> {
    let (offset, encoded) = zfile.frame_extent(block)?;
    Some(BlockKey {
        object: object.name,
        offset,
        encoded,
        decoded: u32::try_from(zfile.block_len(block)).ok()?,
        representation: zfile.representation(),
    })
}

/// The frames of blocks `first..=last` the generation keeps now, each counted as a kept read.
fn kept_frames(
    object: &ObjectRef,
    zfile: &ZFile,
    frames: &GenerationFrames,
    first: u64,
    last: u64,
) -> Vec<Option<Arc<Decoded>>> {
    let have: Vec<Option<Arc<Decoded>>> = (first..=last)
        .map(|b| frame_key(object, zfile, b).and_then(|k| frames.get(&k)))
        .collect();
    let kept = have.iter().filter(|f| f.is_some()).count() as u64;
    if kept > 0 {
        METRICS.kept_frame_reads(kept);
    }
    have
}

/// The first and last frames not kept, as positions in `have`.
fn lacking(have: &[Option<Arc<Decoded>>]) -> Option<(usize, usize)> {
    let a = have.iter().position(Option::is_none)?;
    let b = have.iter().rposition(Option::is_none)?;
    Some((a, b))
}

/// The encoded run of blocks `first..=last`: its first byte and length.
fn run_extent(zfile: &ZFile, first: u64, last: u64) -> Result<(u64, u64)> {
    let (from, _) = zfile.frame_extent(first).ok_or_else(past_data)?;
    let (at, len) = zfile.frame_extent(last).ok_or_else(past_data)?;
    Ok((from, at + u64::from(len) - from))
}

/// The frames of a run that a reader lacks: those of blocks from `first`, whose encoded run starts
/// at the object's byte `from`.
struct Lacking<'a> {
    object: &'a ObjectRef,
    zfile: &'a ZFile,
    frames: &'a GenerationFrames,
    from: u64,
    first: u64,
    /// The reader waits for a frame that another one decodes now.
    waits: bool,
}

impl Lacking<'_> {
    /// Fills each place of `have` that is empty with its block's frame, decoded from the encoded
    /// run `bytes` where no other reader of the generation has decoded it by now. A frame kept
    /// inside the run was fetched with it, rather than split into two fetches, but is not decoded
    /// again.
    fn decode(
        &self,
        bytes: &[u8],
        have: &mut [Option<Arc<Decoded>>],
    ) -> agentrun_layer_codec::Result<()> {
        let (mut decoded, mut shared) = (0, 0);
        for (i, place) in have.iter_mut().enumerate().filter(|(_, f)| f.is_none()) {
            let block = self.first + i as u64;
            let decode = || {
                let frame = self.zfile.decode_in_run(bytes, self.from, block);
                frame.map(Arc::new)
            };
            let (frame, is_own) = match frame_key(self.object, self.zfile, block) {
                Some(key) => self.frames.decoded_once(&key, self.waits, decode)?,
                None => (decode()?, true),
            };
            *(if is_own { &mut decoded } else { &mut shared }) += 1;
            *place = Some(frame);
        }
        METRICS.decoded_frames(decoded);
        METRICS.shared_decodes(shared);
        Ok(())
    }
}

/// Keeps the frames decoded from block `first` (each at its place counted from it), and places
/// them in `have`.
fn keep(
    object: &ObjectRef,
    zfile: &ZFile,
    frames: &GenerationFrames,
    first: u64,
    decoded: Vec<(usize, Decoded)>,
    have: &mut [Option<Arc<Decoded>>],
) -> Result<()> {
    METRICS.decoded_frames(decoded.len() as u64);
    for (i, frame) in decoded {
        let frame = Arc::new(frame);
        if let Some(key) = frame_key(object, zfile, first + i as u64) {
            frames.insert(&key, &frame);
        }
        *have.get_mut(i).ok_or_else(past_data)? = Some(frame);
    }
    Ok(())
}

/// Copies the decoded bytes at `start` from the frames of blocks from `first` into `out`.
fn copy_frames(
    zfile: &ZFile,
    have: &[Option<Arc<Decoded>>],
    first: u64,
    start: u64,
    out: &mut [u8],
) -> Result<()> {
    let block = u64::from(zfile.block_size());
    let end = start + out.len() as u64;
    for (i, frame) in have.iter().enumerate() {
        let b = first + i as u64;
        let frame = frame.as_ref().ok_or_else(past_data)?;
        let lo = (b * block).max(start);
        let hi = (b * block + frame.len() as u64).min(end);
        let src = frame
            .get((lo - b * block) as usize..(hi - b * block) as usize)
            .ok_or_else(past_data)?;
        out.get_mut((lo - start) as usize..(hi - start) as usize)
            .ok_or_else(past_data)?
            .copy_from_slice(src);
    }
    Ok(())
}

/// The largest warm of a playback's fetch: consecutive reads' object bytes are joined up to it.
pub const LARGEST_WARM: u64 = 4 << 20;

/// One warm of a playback's fetch: bytes of one generation's data object, and the reads (by
/// their index in the plan) whose bytes it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warm {
    pub generation: usize,
    pub range: std::ops::Range<u64>,
    pub reads: Vec<usize>,
}

/// The warms of a playback: `ranges[i]` names read `i`'s object bytes by generation, of whose data
/// object `size_of` answers the size. In object space a generation's data runs lie end to end, so
/// what touches there is one warm of whole chunks, up to `largest` bytes, however far apart the
/// plan names it: few and large where zero pages would part the same runs on the device. The warm
/// with the plan's earliest read goes first.
pub fn join_warms(
    ranges: &[Vec<(usize, std::ops::Range<u64>)>],
    size_of: impl Fn(usize) -> u64,
    largest: u64,
) -> Vec<Warm> {
    let wants = ranges.iter().enumerate().flat_map(|(place, named)| {
        named
            .iter()
            .map(move |(generation, range)| (place, *generation, range.clone()))
    });
    let wants = wants.map(|(place, generation, range)| Want {
        of: generation,
        size: size_of(generation),
        range,
        place,
    });
    (join_wants(wants, largest).into_iter())
        .map(|request| Warm {
            generation: request.of,
            range: request.range,
            reads: request.places,
        })
        .collect()
}

#[derive(Debug)]
struct LandedState {
    /// Each read's warms not yet ended.
    pending: Vec<u32>,
    ended: bool,
    /// The reads in the order they landed, not yet taken.
    order: std::collections::VecDeque<usize>,
    /// Each read taken by the prefault.
    taken: Vec<bool>,
    /// The first read not yet taken, in plan order.
    next: usize,
}

/// Which reads of a playback have landed: each once every warm of its bytes has ended, failed
/// or not, and every read once the fetch ends or is dropped. The prefault waits on it.
#[derive(Debug)]
pub struct Landed {
    state: parking_lot::Mutex<LandedState>,
    changed: parking_lot::Condvar,
}

impl Landed {
    /// `reads` reads, of which `warms` hold the bytes.
    pub fn new(reads: usize, warms: &[Warm]) -> Arc<Self> {
        let mut pending = vec![0u32; reads];
        for warm in warms {
            for &read in &warm.reads {
                if let Some(count) = pending.get_mut(read) {
                    *count += 1;
                }
            }
        }
        // A read with no bytes to warm (zero pages) has landed from the start, in plan order.
        let order = (0..reads).filter(|&read| pending[read] == 0).collect();
        Arc::new(Landed {
            state: parking_lot::Mutex::new(LandedState {
                pending,
                ended: false,
                order,
                taken: vec![false; reads],
                next: 0,
            }),
            changed: parking_lot::Condvar::new(),
        })
    }

    /// A warm of `reads`' bytes ended.
    pub fn warm_ended(&self, reads: &[usize]) {
        let mut state = self.state.lock();
        for &read in reads {
            if let Some(count) = state.pending.get_mut(read)
                && *count > 0
            {
                *count -= 1;
                if *count == 0 {
                    state.order.push_back(read);
                }
            }
        }
        drop(state);
        self.changed.notify_all();
    }

    /// The next read for the prefault to take: in the order reads land, and once the fetch
    /// ends the rest in plan order; none once every read was taken. Blocking; one caller takes.
    pub fn take_next(&self) -> Option<usize> {
        let mut state = self.state.lock();
        loop {
            while let Some(read) = state.order.pop_front() {
                if let Some(taken) = state.taken.get_mut(read)
                    && !*taken
                {
                    *taken = true;
                    return Some(read);
                }
            }
            if state.ended {
                while state.next < state.taken.len() && state.taken[state.next] {
                    state.next += 1;
                }
                let read = state.next;
                let taken = state.taken.get_mut(read)?;
                *taken = true;
                return Some(read);
            }
            self.changed.wait(&mut state);
        }
    }

    /// The fetch ended: every read has landed.
    pub fn end(&self) {
        self.state.lock().ended = true;
        self.changed.notify_all();
    }

    /// Whether read `read` has landed.
    pub fn has_landed(&self, read: usize) -> bool {
        let state = self.state.lock();
        state.ended || state.pending.get(read).is_none_or(|&count| count == 0)
    }

    /// Waits until read `read` has landed. Blocking.
    pub fn wait(&self, read: usize) {
        let mut state = self.state.lock();
        while !(state.ended || state.pending.get(read).is_none_or(|&count| count == 0)) {
            self.changed.wait(&mut state);
        }
    }
}

/// Ends a playback's fetch where its task ends or is dropped.
struct EndOnDrop(Arc<Landed>);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// What a playback's fetch did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub warms: usize,
    pub bytes: u64,
    pub failed: usize,
    /// The first failure's whole error chain.
    pub first_failure: Option<String>,
}

/// A playback's fetch in progress; dropping it ends the fetch, every read landed.
#[derive(Debug)]
pub struct PlaybackFetch {
    landed: Arc<Landed>,
    task: Option<tokio::task::JoinHandle<Fetched>>,
    /// The whole error chain of the first warm that failed, set before its reads land.
    first_failure: Arc<parking_lot::Mutex<Option<String>>>,
}

impl PlaybackFetch {
    /// Warms `warms` of `source` through `reader` on `runtime`, at most `at_once` at a time,
    /// each read marked landed as the last warm of its bytes ends.
    pub fn start<S>(
        source: Arc<crate::source::DeviceSource<S>>,
        reader: Arc<dyn DataReader>,
        reads: usize,
        warms: Vec<Warm>,
        at_once: usize,
        runtime: &tokio::runtime::Handle,
    ) -> Self
    where
        S: ByteSource + Send + Sync + 'static,
    {
        let landed = Landed::new(reads, &warms);
        let guard = EndOnDrop(Arc::clone(&landed));
        let first_failure = Arc::new(parking_lot::Mutex::new(None));
        let failures = Arc::clone(&first_failure);
        let task = runtime.spawn(async move {
            let end_guard = guard;
            let at_once = Arc::new(tokio::sync::Semaphore::new(at_once.max(1)));
            let mut running = tokio::task::JoinSet::new();
            for warm in warms {
                let Ok(place) = Arc::clone(&at_once).acquire_owned().await else {
                    break;
                };
                let source = Arc::clone(&source);
                let reader = Arc::clone(&reader);
                let landed = Arc::clone(&end_guard.0);
                let failures = Arc::clone(&failures);
                running.spawn(async move {
                    let warmed = source
                        .warm_object(warm.generation, warm.range.clone(), reader.as_ref())
                        .await;
                    // Kept before its reads land: a prefault that fails on them finds it.
                    if let Err(error) = &warmed {
                        failures.lock().get_or_insert_with(|| error_chain(error));
                    }
                    landed.warm_ended(&warm.reads);
                    drop(place);
                    (warm.range.end - warm.range.start, warmed)
                });
            }
            let mut fetched = Fetched::default();
            while let Some(joined) = running.join_next().await {
                let Ok((bytes, warmed)) = joined else {
                    continue;
                };
                fetched.warms += 1;
                match warmed {
                    Ok(()) => fetched.bytes += bytes,
                    Err(error) => {
                        fetched.failed += 1;
                        fetched
                            .first_failure
                            .get_or_insert_with(|| error_chain(&error));
                    }
                }
            }
            fetched
        });
        PlaybackFetch {
            landed,
            task: Some(task),
            first_failure,
        }
    }

    /// The reads landed so far.
    pub fn landed(&self) -> &Arc<Landed> {
        &self.landed
    }

    /// The whole error chain of the first warm that failed so far, waiting for nothing.
    pub fn first_failure(&self) -> Option<String> {
        self.first_failure.lock().clone()
    }

    /// Waits for the fetch to end and answers what it did.
    pub async fn finish(mut self) -> Fetched {
        match self.task.take() {
            Some(task) => task.await.unwrap_or_default(),
            None => Fetched::default(),
        }
    }

    /// Lets the fetch run to its end with no one waiting.
    pub fn detach(mut self) {
        drop(self.task.take());
    }
}

impl Drop for PlaybackFetch {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.landed.end();
    }
}

/// `error` and every error under it, joined.
pub fn error_chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[cfg(test)]
#[path = "fetch.test.rs"]
pub(crate) mod tests;
