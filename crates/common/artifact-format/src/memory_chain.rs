//! The memory chain document: a checkpoint's guest memory as generations of pages.

use agentrun_identity::{ArtifactId, ChainIdentity};
use snafu::ResultExt;

use crate::bitmap::GenerationBitmap;
use crate::disk_chain::{CHAIN_MAJOR, MAX_CHAIN_DOCUMENT_BYTES};
use crate::error::{IdentitySnafu, Result, VersionSnafu, check_limit, invalid};
use crate::frozen::Frozen;
use crate::json::{Reader, Writer};
use crate::names::{ChainObject, MAX_SHORT_TEXT, check_printable, read_uint};

/// The only page size.
pub const PAGE_SIZE: u64 = 4096;
/// The most guest memory a chain describes.
pub const MAX_GUEST_MEMORY: u64 = 2 << 40;
/// The most generations of a chain.
pub const MAX_GENERATIONS: usize = 64;
/// The frame size of a compressed generation.
pub const FRAME_BYTES: u64 = 65_536;
/// The most frames of a compressed generation (1 TiB of packed pages).
pub const MAX_FRAMES: u64 = 16_777_216;
/// The largest VMM state object.
pub const MAX_STATE_BYTES: u64 = 64 << 20;
/// The most recorded prefetch runs.
pub const MAX_MEMORY_PREFETCH: usize = 16_384;

/// One guest memory region: page-aligned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    pub guest_base: u64,
    pub len: u64,
}

/// What the restore's VMM needs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VmmIdentity {
    pub backend: String,
    pub snapshot_format: String,
    pub cpu_template: String,
}

/// What the chain of a running handoff's round names in every field of its VMM.
const ROUNDS: &str = "rounds";

impl VmmIdentity {
    /// The VMM of a round's chain: none. A round holds pages of a guest that still runs, so no
    /// saved state of a VMM belongs to them, the state of the checkpoint they lie over least of
    /// all. The chain of the stop, over the last round, names the VMM and its state.
    pub fn rounds() -> Self {
        VmmIdentity {
            backend: ROUNDS.to_owned(),
            snapshot_format: ROUNDS.to_owned(),
            cpu_template: ROUNDS.to_owned(),
        }
    }

    /// Whether this is [`VmmIdentity::rounds`]: a chain of it is a parent of further
    /// generations and no guest is restored from it.
    pub fn is_rounds(&self) -> bool {
        self.backend == ROUNDS
    }
}

/// The codec of a compressed generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameCodec {
    Lz4,
    Zstd,
}

/// How a generation's owned, non-zero pages are stored, packed in page order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GenerationData {
    /// No object: every owned page reads as zero.
    Empty,
    /// The pages as they are.
    Raw { object: ChainObject },
    /// A ZFile of 64 KiB frames of the pages, and its frame index object (header, jump table
    /// and trailer back to back).
    Zfile {
        codec: FrameCodec,
        object: ChainObject,
        index: ChainObject,
    },
}

impl GenerationData {
    /// The `encoding` tag.
    pub const fn encoding(&self) -> &'static str {
        match self {
            GenerationData::Empty => "empty",
            GenerationData::Raw { .. } => "raw",
            GenerationData::Zfile {
                codec: FrameCodec::Lz4,
                ..
            } => "zfile_lz4",
            GenerationData::Zfile {
                codec: FrameCodec::Zstd,
                ..
            } => "zfile_zstd",
        }
    }
}

/// One generation: the pages it owns, those of them that read as zero, and the data of the
/// rest. A page's offset in the data is its rank among the owned, non-zero pages.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Generation {
    /// The bitmap object of the owned pages.
    pub owned: ChainObject,
    /// The bitmap object of the owned pages that read as zero.
    pub zero: ChainObject,
    /// The owned, non-zero pages.
    pub data: GenerationData,
    /// The number of owned pages.
    pub owned_pages: u64,
    /// The number of owned pages that read as zero.
    pub zero_pages: u64,
}

impl Generation {
    /// The number of pages the data holds.
    pub fn data_pages(&self) -> u64 {
        self.owned_pages.saturating_sub(self.zero_pages)
    }

    /// The number of 64 KiB frames of a compressed generation.
    pub fn frames(&self) -> u64 {
        (self.data_pages() * PAGE_SIZE).div_ceil(FRAME_BYTES)
    }
    /// Whether this is the empty generation of `pages` pages: every page owned as zero, no data,
    /// and both bitmaps the one canonical bitmap of every page of that length. Its bitmap's name
    /// and the lengths alone prove it; no byte is read.
    pub fn is_empty_of(&self, pages: u64) -> bool {
        let canonical = empty_bitmap_name(pages);
        self.owned_pages == pages
            && self.zero_pages == pages
            && matches!(self.data, GenerationData::Empty)
            && self.owned.name == canonical
            && self.zero.name == canonical
    }
}

/// The name of the canonical bitmap of every page of `pages` pages: the empty generation's
/// owned and zero bitmap.
pub fn empty_bitmap_name(pages: u64) -> crate::ObjectName {
    crate::ObjectName::Content(agentrun_identity::ObjectDigest::of_bytes(
        &GenerationBitmap::every_page(pages).encode(),
    ))
}

/// A run of pages a restore read first: `{first_page, pages}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageRun {
    pub first_page: u64,
    pub pages: u64,
}

/// A memory chain document (major 2).
///
/// Its encoding is compact JSON with keys `major`, `minimum_reader_major`, `subject`,
/// `geometry` (`page_size`, `regions`), `vmm`, `generations`, `state`, `max_generation_depth`,
/// `producer`, `prefetch` (always written); its identity is the SHA-256 of that encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryChainDocument {
    /// The oldest reader major that may read the document; at most 2.
    pub minimum_reader_major: u16,
    /// The checkpoint these objects realize.
    pub subject: ArtifactId,
    /// The guest's memory regions: ascending, not overlapping, 1 byte to 2 TiB in all.
    pub regions: Vec<Region>,
    /// What the restore's VMM needs.
    pub vmm: VmmIdentity,
    /// The generations, base first; the base owns every page.
    pub generations: Vec<Generation>,
    /// The VMM state object, fetched whole before a restore.
    pub state: ChainObject,
    /// The deepest chain the producer qualified.
    pub max_generation_depth: u16,
    /// Provenance: 1 to 256 printable ASCII bytes.
    pub producer: String,
    /// Advisory recorded first reads inside the image: not overlapping, at most 16,384.
    pub prefetch: Vec<PageRun>,
}

impl MemoryChainDocument {
    /// The guest's pages.
    pub fn total_pages(&self) -> u64 {
        self.regions
            .iter()
            .map(|r| r.len / PAGE_SIZE)
            .fold(0u64, u64::saturating_add)
    }

    /// Validates and encodes the document.
    pub fn freeze(self) -> Result<Frozen<MemoryChainDocument>> {
        self.validate()?;
        let mut w = Writer::with_capacity(1024 + 700 * self.generations.len());
        self.write(&mut w);
        let bytes = w.into_bytes();
        check_limit(
            "a memory chain document",
            bytes.len() as u64,
            MAX_CHAIN_DOCUMENT_BYTES as u64,
        )?;
        Ok(Frozen::new(self, bytes))
    }

    /// Decodes and validates document bytes, keeping them.
    pub fn decode(bytes: &[u8]) -> Result<Frozen<MemoryChainDocument>> {
        check_limit(
            "a memory chain document",
            bytes.len() as u64,
            MAX_CHAIN_DOCUMENT_BYTES as u64,
        )?;
        let mut r = Reader::new(bytes)?;
        let document = MemoryChainDocument::read(&mut r)?;
        r.finish()?;
        document.validate()?;
        Ok(Frozen::new(document, bytes.to_vec()))
    }

    /// Checks every rule of the document.
    pub fn validate(&self) -> Result<()> {
        if self.minimum_reader_major > CHAIN_MAJOR {
            return VersionSnafu {
                what: "a memory chain document's minimum reader",
                version: u64::from(self.minimum_reader_major),
            }
            .fail();
        }
        let mut next_free = 0u64;
        let mut total = 0u64;
        for (i, region) in self.regions.iter().enumerate() {
            let end = region.guest_base.checked_add(region.len);
            if !region.guest_base.is_multiple_of(PAGE_SIZE)
                || !region.len.is_multiple_of(PAGE_SIZE)
                || region.len == 0
                || end.is_none()
                || (i > 0 && region.guest_base < next_free)
            {
                return invalid(
                    "a memory geometry",
                    "regions not page-aligned, empty, or not ascending and apart",
                );
            }
            next_free = end.unwrap_or(u64::MAX);
            total = total.saturating_add(region.len);
        }
        if total == 0 || total > MAX_GUEST_MEMORY {
            return invalid("a memory geometry", "1 byte to 2 TiB of memory in all");
        }
        check_printable("a VMM backend", &self.vmm.backend, MAX_SHORT_TEXT)?;
        check_printable(
            "a snapshot format",
            &self.vmm.snapshot_format,
            MAX_SHORT_TEXT,
        )?;
        check_printable("a CPU template", &self.vmm.cpu_template, MAX_SHORT_TEXT)?;
        let depth = usize::from(self.max_generation_depth).min(MAX_GENERATIONS);
        if self.max_generation_depth == 0
            || self.generations.is_empty()
            || self.generations.len() > depth
        {
            return invalid(
                "a memory chain document",
                format!("{} generations, not 1 to {depth}", self.generations.len()),
            );
        }
        let pages = total / PAGE_SIZE;
        for (i, generation) in self.generations.iter().enumerate() {
            validate_generation(generation, pages, i == 0)?;
        }
        self.state.validate()?;
        check_limit("the VMM state", self.state.size, MAX_STATE_BYTES)?;
        if (self.state.size == 0) != self.vmm.is_rounds() {
            return invalid(
                "the VMM state",
                "empty for a VMM, or a state for a round, which has none",
            );
        }
        check_printable("a producer", &self.producer, MAX_SHORT_TEXT)?;
        if self.prefetch.len() > MAX_MEMORY_PREFETCH {
            return invalid("a memory chain document", "more than 16,384 prefetch runs");
        }
        let mut runs: Vec<(u64, u64)> = Vec::with_capacity(self.prefetch.len());
        for run in &self.prefetch {
            let end = run.first_page.checked_add(run.pages);
            if run.pages == 0 || end.is_none_or(|end| end > pages) {
                return invalid(
                    "a memory chain document",
                    "a prefetch run empty or past the image",
                );
            }
            runs.push((run.first_page, end.unwrap_or(u64::MAX)));
        }
        runs.sort_unstable();
        if runs.windows(2).any(|pair| pair[1].0 < pair[0].1) {
            return invalid("a memory chain document", "overlapping prefetch runs");
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "major")?;
        let major = r.u64()?;
        if major != u64::from(CHAIN_MAJOR) {
            return VersionSnafu {
                what: "a memory chain document",
                version: major,
            }
            .fail();
        }
        r.key(&mut m, "minimum_reader_major")?;
        let minimum_reader_major = read_uint(r, "minimum_reader_major")?;
        r.key(&mut m, "subject")?;
        let subject = ArtifactId::parse(&r.str()?).context(IdentitySnafu {
            what: "a memory chain's subject",
        })?;
        r.key(&mut m, "geometry")?;
        let mut g = r.object()?;
        r.key(&mut g, "page_size")?;
        if r.u64()? != PAGE_SIZE {
            return invalid("a memory geometry", "a page size other than 4,096");
        }
        r.key(&mut g, "regions")?;
        let mut regions = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            let mut o = r.object()?;
            r.key(&mut o, "guest_base")?;
            let guest_base = r.u64()?;
            r.key(&mut o, "len")?;
            let len = r.u64()?;
            r.end_object(o)?;
            regions.push(Region { guest_base, len });
        }
        r.end_object(g)?;
        r.key(&mut m, "vmm")?;
        let mut v = r.object()?;
        r.key(&mut v, "backend")?;
        let backend = r.string()?;
        r.key(&mut v, "snapshot_format")?;
        let snapshot_format = r.string()?;
        r.key(&mut v, "cpu_template")?;
        let cpu_template = r.string()?;
        r.end_object(v)?;
        r.key(&mut m, "generations")?;
        let mut generations = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            if generations.len() == MAX_GENERATIONS {
                return invalid("a memory chain document", "more than 64 generations");
            }
            generations.push(read_generation(r)?);
        }
        r.key(&mut m, "state")?;
        let state = ChainObject::read(r)?;
        r.key(&mut m, "max_generation_depth")?;
        let max_generation_depth = read_uint(r, "max_generation_depth")?;
        r.key(&mut m, "producer")?;
        let producer = r.string()?;
        r.key(&mut m, "prefetch")?;
        let mut prefetch = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            if prefetch.len() == MAX_MEMORY_PREFETCH {
                return invalid("a memory chain document", "more than 16,384 prefetch runs");
            }
            let mut p = r.object()?;
            r.key(&mut p, "first_page")?;
            let first_page = r.u64()?;
            r.key(&mut p, "pages")?;
            let pages = r.u64()?;
            r.end_object(p)?;
            prefetch.push(PageRun { first_page, pages });
        }
        r.end_object(m)?;
        Ok(MemoryChainDocument {
            minimum_reader_major,
            subject,
            regions,
            vmm: VmmIdentity {
                backend,
                snapshot_format,
                cpu_template,
            },
            generations,
            state,
            max_generation_depth,
            producer,
            prefetch,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("major");
        w.u64(CHAIN_MAJOR.into());
        w.key("minimum_reader_major");
        w.u64(self.minimum_reader_major.into());
        w.key("subject");
        w.display(&self.subject);
        w.key("geometry");
        w.begin_object();
        w.key("page_size");
        w.u64(PAGE_SIZE);
        w.key("regions");
        w.begin_array();
        for region in &self.regions {
            w.element();
            w.begin_object();
            w.key("guest_base");
            w.u64(region.guest_base);
            w.key("len");
            w.u64(region.len);
            w.end_object();
        }
        w.end_array();
        w.end_object();
        w.key("vmm");
        w.begin_object();
        w.key("backend");
        w.str(&self.vmm.backend);
        w.key("snapshot_format");
        w.str(&self.vmm.snapshot_format);
        w.key("cpu_template");
        w.str(&self.vmm.cpu_template);
        w.end_object();
        w.key("generations");
        w.begin_array();
        for generation in &self.generations {
            w.element();
            write_generation(generation, w);
        }
        w.end_array();
        w.key("state");
        self.state.write(w);
        w.key("max_generation_depth");
        w.u64(self.max_generation_depth.into());
        w.key("producer");
        w.str(&self.producer);
        w.key("prefetch");
        w.begin_array();
        for run in &self.prefetch {
            w.element();
            w.begin_object();
            w.key("first_page");
            w.u64(run.first_page);
            w.key("pages");
            w.u64(run.pages);
            w.end_object();
        }
        w.end_array();
        w.end_object();
    }
}

impl Frozen<MemoryChainDocument> {
    /// The chain's identity: the SHA-256 of the encoding.
    pub fn identity(&self) -> ChainIdentity {
        ChainIdentity::from_bytes(self.sha256())
    }
}

fn validate_generation(generation: &Generation, pages: u64, base: bool) -> Result<()> {
    generation.owned.validate()?;
    generation.zero.validate()?;
    let bitmap = GenerationBitmap::encoded_len(pages);
    if generation.owned.size != bitmap || generation.zero.size != bitmap {
        return invalid(
            "a generation",
            format!("a bitmap object that is not {bitmap} bytes"),
        );
    }
    if generation.owned_pages > pages || generation.zero_pages > generation.owned_pages {
        return invalid(
            "a generation",
            "more pages counted than the guest or its owned pages",
        );
    }
    if base && generation.owned_pages != pages {
        return invalid("a generation", "a base that does not own every page");
    }
    if generation.owned_pages == 0 {
        return invalid("a generation", "no owned page");
    }
    let data_bytes = generation.data_pages() * PAGE_SIZE;
    match &generation.data {
        GenerationData::Empty => {
            if data_bytes != 0 {
                return invalid("a generation", "no data object for non-zero pages");
            }
        }
        GenerationData::Raw { object } => {
            object.validate()?;
            if object.size != data_bytes || data_bytes == 0 {
                return invalid(
                    "a generation",
                    "raw data that is not its pages' size, or of no page",
                );
            }
        }
        GenerationData::Zfile { object, index, .. } => {
            object.validate()?;
            index.validate()?;
            let frames = generation.frames();
            if frames == 0 || frames > MAX_FRAMES {
                return invalid("a generation", "compressed data of no frame or above 2^24");
            }
            if index.size != 1024 + 4 * frames {
                return invalid(
                    "a generation",
                    "a frame index that is not 1,024 + 4 bytes per frame",
                );
            }
            // Its two records, and of each frame its entry, its checksum and a byte at least.
            if object.size < 1024 + 9 * frames {
                return invalid("a generation", "compressed data shorter than its framing");
            }
        }
    }
    Ok(())
}

fn read_generation(r: &mut Reader<'_>) -> Result<Generation> {
    let mut m = r.object()?;
    r.key(&mut m, "owned")?;
    let owned = ChainObject::read(r)?;
    r.key(&mut m, "zero")?;
    let zero = ChainObject::read(r)?;
    r.key(&mut m, "data")?;
    let mut d = r.object()?;
    r.key(&mut d, "encoding")?;
    let encoding = r.str()?;
    let data = match &*encoding {
        "empty" => GenerationData::Empty,
        "raw" => {
            r.key(&mut d, "object")?;
            GenerationData::Raw {
                object: ChainObject::read(r)?,
            }
        }
        "zfile_lz4" | "zfile_zstd" => {
            let codec = if &*encoding == "zfile_lz4" {
                FrameCodec::Lz4
            } else {
                FrameCodec::Zstd
            };
            r.key(&mut d, "object")?;
            let object = ChainObject::read(r)?;
            r.key(&mut d, "index")?;
            let index = ChainObject::read(r)?;
            r.key(&mut d, "frame_bytes")?;
            if r.u64()? != FRAME_BYTES {
                return invalid("a generation", "frames of another size than 64 KiB");
            }
            GenerationData::Zfile {
                codec,
                object,
                index,
            }
        }
        other => return invalid("a generation", format!("unknown encoding `{other}`")),
    };
    r.end_object(d)?;
    r.key(&mut m, "owned_pages")?;
    let owned_pages = r.u64()?;
    r.key(&mut m, "zero_pages")?;
    let zero_pages = r.u64()?;
    r.end_object(m)?;
    Ok(Generation {
        owned,
        zero,
        data,
        owned_pages,
        zero_pages,
    })
}

fn write_generation(generation: &Generation, w: &mut Writer) {
    w.begin_object();
    w.key("owned");
    generation.owned.write(w);
    w.key("zero");
    generation.zero.write(w);
    w.key("data");
    w.begin_object();
    w.key("encoding");
    w.str(generation.data.encoding());
    match &generation.data {
        GenerationData::Empty => {}
        GenerationData::Raw { object } => {
            w.key("object");
            object.write(w);
        }
        GenerationData::Zfile { object, index, .. } => {
            w.key("object");
            object.write(w);
            w.key("index");
            index.write(w);
            w.key("frame_bytes");
            w.u64(FRAME_BYTES);
        }
    }
    w.end_object();
    w.key("owned_pages");
    w.u64(generation.owned_pages);
    w.key("zero_pages");
    w.u64(generation.zero_pages);
    w.end_object();
}

#[cfg(test)]
#[path = "memory_chain.test.rs"]
mod tests;
