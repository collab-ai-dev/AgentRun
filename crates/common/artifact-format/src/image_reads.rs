//! The image-reads document: the first reads a startup checkpoint's recording restore made of
//! each overlay image, so a node that restores it can read them ahead of the guest.
//!
//! An image is named by the identity of its disk chain document; each image's reads are byte
//! runs of whole 4 KiB blocks in the order the guest first read them. The document is stored
//! content-named, apart from any root's bundle.

use agentrun_identity::{ChainIdentity, ObjectDigest};

use crate::disk_chain::DiskChainDocument;
use crate::error::{Result, VersionSnafu, check_limit, invalid};
use crate::frozen::Frozen;
use crate::json::{Reader, Writer};
use crate::names::{Extent, read_hex32, write_hex32};

/// The major of the image-reads documents this crate reads and writes.
pub const IMAGE_READS_MAJOR: u16 = 1;
/// The most images of a document: four layers and the image of metadata that names them.
pub const MAX_IMAGE_READS_IMAGES: usize = 5;
/// The most runs of one image's record.
pub const MAX_IMAGE_READS: usize = 16_384;
/// The largest encoded document.
pub const MAX_IMAGE_READS_BYTES: usize = 8 << 20;
/// The unit every run is whole blocks of.
pub const IMAGE_READ_BLOCK: u64 = 4096;

/// The first reads of one image: the image's chain identity and its byte runs, in first-read
/// order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRecord {
    /// The identity of the image's disk chain document.
    pub image: ChainIdentity,
    /// Its byte runs, in the order the guest first read them.
    pub reads: Vec<Extent>,
}

/// An image-reads document (major 1): the record of each image a recording restore read.
///
/// Its encoding is compact JSON (`major`, then `images`, each `{image, reads}`), its name the
/// SHA-256 of that encoding ([`Frozen::digest`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageReads {
    /// One record per image, each image once.
    pub images: Vec<ImageRecord>,
}

impl ImageReads {
    /// Validates and encodes the document.
    pub fn freeze(self) -> Result<Frozen<ImageReads>> {
        self.validate()?;
        let runs: usize = self.images.iter().map(|image| image.reads.len()).sum();
        let mut w = Writer::with_capacity(64 + 96 * self.images.len() + 48 * runs);
        self.write(&mut w);
        let bytes = w.into_bytes();
        check_limit(
            "an image-reads document",
            bytes.len() as u64,
            MAX_IMAGE_READS_BYTES as u64,
        )?;
        Ok(Frozen::new(self, bytes))
    }

    /// Decodes and validates document bytes, keeping them.
    pub fn decode(bytes: &[u8]) -> Result<Frozen<ImageReads>> {
        check_limit(
            "an image-reads document",
            bytes.len() as u64,
            MAX_IMAGE_READS_BYTES as u64,
        )?;
        let mut r = Reader::new(bytes)?;
        let document = ImageReads::read(&mut r)?;
        r.finish()?;
        document.validate()?;
        Ok(Frozen::new(document, bytes.to_vec()))
    }

    /// Checks every rule of the document.
    pub fn validate(&self) -> Result<()> {
        if self.images.is_empty() {
            return invalid("an image-reads document", "no image");
        }
        if self.images.len() > MAX_IMAGE_READS_IMAGES {
            return invalid(
                "an image-reads document",
                format!("more than {MAX_IMAGE_READS_IMAGES} images"),
            );
        }
        for (at, image) in self.images.iter().enumerate() {
            if self.images[..at]
                .iter()
                .any(|earlier| earlier.image == image.image)
            {
                return invalid("an image-reads document", "an image named twice");
            }
            check_reads(&image.reads)?;
        }
        Ok(())
    }

    /// The record of `image`, checked against its chain document `document`: none where the
    /// document names no record of it, or names one that ends past the image's disk or is not
    /// whole blocks of its logical block.
    pub fn reads_of(
        &self,
        image: ChainIdentity,
        document: &DiskChainDocument,
    ) -> Option<&[Extent]> {
        let record = self.images.iter().find(|record| record.image == image)?;
        let block = u64::from(document.logical_block_size).max(IMAGE_READ_BLOCK);
        let fits = record.reads.iter().all(|read| {
            read.offset % block == 0
                && read.length % block == 0
                && read.end().is_some_and(|end| end <= document.virtual_size)
        });
        fits.then_some(record.reads.as_slice())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "major")?;
        let major = r.u64()?;
        if major != u64::from(IMAGE_READS_MAJOR) {
            return VersionSnafu {
                what: "an image-reads document",
                version: major,
            }
            .fail();
        }
        r.key(&mut m, "images")?;
        let mut images = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            if images.len() == MAX_IMAGE_READS_IMAGES {
                return invalid(
                    "an image-reads document",
                    format!("more than {MAX_IMAGE_READS_IMAGES} images"),
                );
            }
            let mut i = r.object()?;
            r.key(&mut i, "image")?;
            let image = ChainIdentity::from_bytes(read_hex32(r, "an image's chain document")?);
            r.key(&mut i, "reads")?;
            let mut reads = Vec::new();
            let mut runs = r.array()?;
            while r.next_element(&mut runs)? {
                if reads.len() == MAX_IMAGE_READS {
                    return invalid(
                        "an image's record",
                        format!("more than {MAX_IMAGE_READS} runs"),
                    );
                }
                reads.push(Extent::read(r, "an image's read")?);
            }
            r.end_object(i)?;
            images.push(ImageRecord { image, reads });
        }
        r.end_object(m)?;
        Ok(ImageReads { images })
    }

    fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("major");
        w.u64(IMAGE_READS_MAJOR.into());
        w.key("images");
        w.begin_array();
        for image in &self.images {
            w.element();
            w.begin_object();
            w.key("image");
            write_hex32(w, image.image.as_bytes());
            w.key("reads");
            w.begin_array();
            for read in &image.reads {
                w.element();
                read.write(w);
            }
            w.end_array();
            w.end_object();
        }
        w.end_array();
        w.end_object();
    }
}

/// Checks one image's runs: 1 to [`MAX_IMAGE_READS`], each non-empty whole blocks, none
/// overlapping another.
fn check_reads(reads: &[Extent]) -> Result<()> {
    if reads.is_empty() {
        return invalid("an image's record", "no read");
    }
    if reads.len() > MAX_IMAGE_READS {
        return invalid(
            "an image's record",
            format!("more than {MAX_IMAGE_READS} runs"),
        );
    }
    for read in reads {
        if read.length == 0 {
            return invalid("an image's read", "an empty run");
        }
        if read.offset % IMAGE_READ_BLOCK != 0 || read.length % IMAGE_READ_BLOCK != 0 {
            return invalid("an image's read", "not whole 4 KiB blocks");
        }
        if read.end().is_none() {
            return invalid("an image's read", "ends past 2^64");
        }
    }
    let mut sorted: Vec<&Extent> = reads.iter().collect();
    sorted.sort_by_key(|read| read.offset);
    if sorted
        .windows(2)
        .any(|pair| pair[0].end().is_none_or(|end| end > pair[1].offset))
    {
        return invalid("an image's record", "two runs overlap");
    }
    Ok(())
}

impl Frozen<ImageReads> {
    /// The document's content name: the SHA-256 of its encoding.
    pub fn digest(&self) -> ObjectDigest {
        ObjectDigest::from_bytes(self.sha256())
    }
}

#[cfg(test)]
#[path = "image_reads.test.rs"]
mod tests;
