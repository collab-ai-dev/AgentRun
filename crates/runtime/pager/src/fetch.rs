//! Reading a generation's data pages: from its raw object, or from the 64 KiB frames of its
//! ZFile, decoded piece by piece so each piece is installed as it lands.

use agentrun_artifact_format::{Generation, GenerationData, PAGE_SIZE};
use agentrun_error::BoxError;
use agentrun_layer_codec::{ByteSource, ReadScratch, ZFile};
use agentrun_remote_reads::{BoxFuture, ObjectRef, RangeBroker, ReadKind};
use snafu::ResultExt;

use crate::error::{PagerError, ReadSnafu, Result};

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
}

/// How one generation's data pages are read.
#[derive(Clone, Debug)]
pub enum PageFetch {
    /// No data object: every owned page reads as zero.
    Empty,
    /// The packed pages as they are.
    Raw { object: ObjectRef },
    /// A ZFile of 64 KiB frames of the packed pages, opened from its frame index.
    Zfile { object: ObjectRef, zfile: ZFile },
}

impl PageFetch {
    /// The reader of `generation`; a ZFile needs its frame index object's bytes.
    pub fn open(generation: &Generation, frame_index: Option<&[u8]>) -> Result<Self> {
        match &generation.data {
            GenerationData::Empty => Ok(PageFetch::Empty),
            GenerationData::Raw { object } => Ok(PageFetch::Raw {
                object: ObjectRef::new(object.name, object.size),
            }),
            GenerationData::Zfile { object, .. } => {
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
                Ok(PageFetch::Zfile {
                    object: ObjectRef::new(object.name, object.size),
                    zfile,
                })
            }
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
            PageFetch::Zfile { object, zfile } => {
                let block = u64::from(zfile.block_size());
                let (first, last) = (start / block, (start + length - 1) / block);
                let refuse = || PagerError::refused("a data span", "past its generation's data");
                let (from, _) = zfile.frame_extent(first).ok_or_else(refuse)?;
                let (at, len) = zfile.frame_extent(last).ok_or_else(refuse)?;
                let mut frames = vec![0u8; (at + u64::from(len) - from) as usize];
                reader
                    .read(object, from, &mut frames, kind)
                    .await
                    .context(ReadSnafu { generation })?;
                let mut decoded = vec![0u8; block as usize];
                let mut done = 0u64;
                for b in first..=last {
                    let (offset, len) = zfile.frame_extent(b).ok_or_else(refuse)?;
                    let at = (offset - from) as usize;
                    let frame = frames.get(at..at + len as usize).ok_or_else(refuse)?;
                    let n = zfile
                        .decode_frame(b, frame, &mut decoded)
                        .map_err(BoxError::new)
                        .context(ReadSnafu { generation })?;
                    let lo = (b * block).max(start);
                    let hi = (b * block + n as u64).min(start + length);
                    let piece = decoded
                        .get((lo - b * block) as usize..(hi - b * block) as usize)
                        .ok_or_else(refuse)?;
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
            PageFetch::Zfile { zfile, .. } => zfile
                .read_at(source, start, out, scratch)
                .map_err(BoxError::new)
                .context(ReadSnafu { generation }),
        }
    }
}

#[cfg(test)]
#[path = "fetch.test.rs"]
pub(crate) mod tests;
