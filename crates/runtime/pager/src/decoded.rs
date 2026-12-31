//! A generation decoded: its bitmaps and its frame index out of the bytes of their objects. Every
//! reader of the generation can share one, whatever chain names it: its objects' names, its counts
//! and the image's pages say all of it.

use std::sync::{Arc, Weak};

use agentrun_artifact_format::{Generation, GenerationBitmap};
use agentrun_layer_codec::ZFile;
use agentrun_remote_reads::ObjectRef;
use snafu::ResultExt;

use crate::chain::GenerationPages;
use crate::error::{FormatSnafu, PagerError, Result};
use crate::fetch::PageFetch;
use crate::frames::GenerationFrames;

/// A generation decoded.
#[derive(Clone, Debug)]
pub struct DecodedGeneration {
    /// The pages it owns, and those of them that read as zero.
    pub pages: Arc<GenerationPages>,
    /// The reader of its data, whose object is named as the generation names it.
    pub fetch: PageFetch,
}

impl DecodedGeneration {
    /// Decodes `generation` of an image of `pages` pages from its owned and zero bitmap objects
    /// and, for a compressed one, its frame index object. Its counts must be the bitmaps'.
    pub fn decode(
        generation: &Generation,
        pages: u64,
        owned: &[u8],
        zero: &[u8],
        index: Option<&[u8]>,
    ) -> Result<Self> {
        let bitmaps = GenerationPages {
            owned: GenerationBitmap::decode(owned, pages).context(FormatSnafu)?,
            zero: GenerationBitmap::decode(zero, pages).context(FormatSnafu)?,
        };
        if bitmaps.owned.count_ones() != generation.owned_pages
            || bitmaps.zero.count_ones() != generation.zero_pages
        {
            return Err(PagerError::refused(
                "a generation",
                "bitmaps of other counts than its document states",
            ));
        }
        Ok(DecodedGeneration {
            pages: Arc::new(bitmaps),
            fetch: PageFetch::open(generation, index)?,
        })
    }

    /// The bytes of its bitmaps.
    pub fn bitmap_bytes(&self) -> u64 {
        self.pages.owned.held_bytes() + self.pages.zero.held_bytes()
    }

    /// The same generation, which this does not keep.
    pub fn downgrade(&self) -> WeakGeneration {
        WeakGeneration {
            pages: Arc::downgrade(&self.pages),
            fetch: match &self.fetch {
                PageFetch::Empty => WeakFetch::Empty,
                PageFetch::Raw { object } => WeakFetch::Raw(*object),
                PageFetch::Zfile {
                    object,
                    zfile,
                    frames,
                } => WeakFetch::Zfile(*object, Arc::downgrade(zfile), Arc::downgrade(frames)),
            },
        }
    }
}

/// A decoded generation that lasts as long as its readers do.
#[derive(Clone, Debug)]
pub struct WeakGeneration {
    pages: Weak<GenerationPages>,
    fetch: WeakFetch,
}

#[derive(Clone, Debug)]
enum WeakFetch {
    Empty,
    Raw(ObjectRef),
    Zfile(ObjectRef, Weak<ZFile>, Weak<GenerationFrames>),
}

impl WeakGeneration {
    /// The generation, where a reader still has it.
    pub fn upgrade(&self) -> Option<DecodedGeneration> {
        let fetch = match &self.fetch {
            WeakFetch::Empty => PageFetch::Empty,
            WeakFetch::Raw(object) => PageFetch::Raw { object: *object },
            WeakFetch::Zfile(object, zfile, frames) => PageFetch::Zfile {
                object: *object,
                zfile: zfile.upgrade()?,
                frames: frames.upgrade()?,
            },
        };
        Some(DecodedGeneration {
            pages: self.pages.upgrade()?,
            fetch,
        })
    }
}

#[cfg(test)]
#[path = "decoded.test.rs"]
mod tests;
