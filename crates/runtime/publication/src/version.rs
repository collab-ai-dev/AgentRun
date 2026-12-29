//! The encode of a disk version: what changed since the version of the same disk that the origin
//! has, as one more layer of its chain, or the whole disk as the first layer of a new one.
//!
//! What changed is found by names. A sealed file's name stands for one content of its disk,
//! whatever was folded below it since, so two versions read the same below the newest name that
//! both of their chains have. What lies above that name on either side is a candidate, and where
//! the earlier version has files above it (a fold spanned it, or it is the younger one), the
//! bytes decide.
//!
//! The chain at the origin stays short without reading anything back from it: each layer has a
//! level, and a version whose new layer finds fifteen of its level on top of the chain takes
//! their blocks in, with the content they have in this version.

use std::path::Path;

use agentrun_artifact_format::{
    CHAIN_MAJOR, DiskChainDocument, DiskLayer, FilesystemProfile, Frozen, ObjectName, RootRole,
};
use agentrun_chains::{ChainContent, DiskChain, Owner, data_blocks, owned_blocks};
use agentrun_cow::delta::BLOCK;
use agentrun_identity::{ObjectDigest, TenantId};
use agentrun_layer_codec::{LSMT_SLOT, LayerError};
use snafu::ResultExt;

use crate::block_set::BlockSet;
use crate::disk::{
    DISK_CHAIN_MEDIA_TYPE, DiskEncoder, EncodedLayer, MAX_LAYER_DEPTH, Naming, PIECE, RunSink,
    chain_ext4_profile, ext4_profile, hash_file, write_layer,
};
use crate::error::{ChainSnafu, FormatSnafu, PublicationError, Result, refused};
use crate::record::Compression;
use crate::stop::Stop;
use crate::store::{PublicationStore, StoredObject};

/// The level of a layer that no other ever takes in: a whole disk, and a layer whose blocks this
/// node does not know.
pub const WHOLE_LEVEL: u8 = u8::MAX;

/// How many layers of one level on top of a chain a new one takes in: with it they are sixteen
/// that become one.
pub const JOINED: usize = 15;

/// The bytes of one entry of a layer's index.
const INDEX_ENTRY: u64 = 16;

/// The largest file that a layer's archive holds under plain headers. A larger one is copied once
/// behind longer headers, so for that moment two of it exist.
const PLAIN_ARCHIVE: u64 = 8 << 30;

/// The disk of a version: its chain laid out in a directory of its own.
#[derive(Clone, Copy, Debug)]
pub struct VersionDisk<'a> {
    /// The directory that has the files of the chain by the names they have in their store, and
    /// those of the earlier version beside them.
    pub dir: &'a Path,
    /// The newest file of the chain.
    pub head: &'a str,
    /// The base of the disk.
    pub base: &'a Path,
}

/// A layer that the origin has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownLayer {
    /// Its level.
    pub level: u8,
    /// The blocks it has; none where this node cannot tell, and then nothing takes it in.
    pub blocks: Option<BlockSet>,
}

/// The version of the same disk that the origin has, which the next one goes over.
#[derive(Clone, Copy, Debug)]
pub struct Earlier<'a> {
    /// Its chain document.
    pub document: &'a Frozen<DiskChainDocument>,
    /// The newest file of its chain, in the directory of the version's disk.
    pub head: &'a str,
    /// Its layers, the oldest first: one for each that the document names.
    pub layers: &'a [KnownLayer],
}

/// What a version adds to the chain at the origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Nothing: the disk reads as the earlier version does.
    Nothing,
    /// One layer.
    Layer {
        /// How many layers of the earlier chain stay below it, counted from the oldest. None
        /// where the chain begins anew with this one.
        kept: usize,
        /// Its level.
        level: u8,
        /// The blocks it has.
        blocks: BlockSet,
    },
}

/// What a version sends, found before a byte of it is written.
#[derive(Debug)]
pub struct VersionPlan {
    content: ChainContent,
    change: Change,
    filesystem: Option<FilesystemProfile>,
}

/// The new layer of a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLayer {
    /// The layer.
    pub layer: EncodedLayer,
    /// Its level.
    pub level: u8,
    /// The blocks it has.
    pub blocks: BlockSet,
}

/// An encoded version: what the origin is to have of it.
#[derive(Clone, Debug)]
pub struct EncodedVersion {
    /// The chain document.
    pub document: Frozen<DiskChainDocument>,
    /// The document as an object.
    pub document_object: StoredObject,
    /// How many layers of the earlier chain stay, counted from the oldest.
    pub kept: usize,
    /// The layer that is new; none where nothing changed.
    pub layer: Option<NewLayer>,
}

/// What a failed encode means for its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeFailure {
    /// It was told to stop.
    Stopped,
    /// The disk of the node has no room for the staged layer: no fault of the version.
    NoRoom,
    /// A file of the version is not there: no try finds it again.
    Gone,
    /// The content is refused: over an earlier chain, the disk is encoded once more, whole; over
    /// nothing, the version is given up.
    Invalid,
    /// It may work later.
    Failed,
}

/// The class of a failed encode.
pub fn encode_failure(error: &PublicationError) -> EncodeFailure {
    use std::io::ErrorKind;
    let kind = match error {
        PublicationError::Stopped { .. } => return EncodeFailure::Stopped,
        PublicationError::Gone { .. } => return EncodeFailure::Gone,
        PublicationError::Refused { .. }
        | PublicationError::TooLarge { .. }
        | PublicationError::Format { .. } => return EncodeFailure::Invalid,
        PublicationError::Io { error, .. } => Some(error.kind()),
        PublicationError::Chain { source, .. } => match source.raw_os_error() {
            Some(code) => Some(std::io::Error::from_raw_os_error(code).kind()),
            None => return EncodeFailure::Invalid,
        },
        PublicationError::Layer { source, .. } => match source {
            LayerError::Sink { error, .. } => Some(error.kind()),
            LayerError::Source { .. } => None,
            _ => return EncodeFailure::Invalid,
        },
        _ => None,
    };
    match kind {
        Some(ErrorKind::NotFound) => EncodeFailure::Gone,
        Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => EncodeFailure::NoRoom,
        _ => EncodeFailure::Failed,
    }
}

impl VersionPlan {
    /// What the version of `disk` sends over `earlier`, or whole where there is none. The disk is
    /// read only where the names leave open whether a block changed.
    pub fn new(disk: &VersionDisk<'_>, earlier: Option<&Earlier<'_>>, stop: &Stop) -> Result<Self> {
        let chain = DiskChain::from_head(disk.dir, disk.head).context(ChainSnafu)?;
        if let Some(earlier) = earlier
            && (earlier.document.virtual_size != chain.size()
                || earlier.layers.len() != earlier.document.lowers.len())
        {
            return refused(format!(
                "a version of {} bytes over a chain of {} bytes with {} of its {} layers known",
                chain.size(),
                earlier.document.virtual_size,
                earlier.layers.len(),
                earlier.document.lowers.len()
            ));
        }
        stop.check()?;
        let content = ChainContent::open(&chain, disk.base).context(ChainSnafu)?;
        stop.check()?;
        let changed = match earlier {
            Some(earlier) => Some(changed_since(disk, &chain, &content, earlier, stop)?),
            None => None,
        };
        let all = whole(&content, disk.base)?;
        let change = match (earlier, changed) {
            (Some(_), Some(changed)) if changed.is_empty() => Change::Nothing,
            (Some(earlier), Some(changed)) => over(&content, earlier, changed, &all),
            _ => anew(all),
        };
        // A chain that goes on keeps the profile that its first version stated.
        let anew = matches!(change, Change::Layer { kept: 0, .. });
        let filesystem = anew.then(|| profile(disk));
        Ok(VersionPlan {
            content,
            change,
            filesystem,
        })
    }

    /// What it adds to the chain.
    pub fn change(&self) -> &Change {
        &self.change
    }

    /// The most bytes that its encode writes: the blocks of the layer as they are, what a codec
    /// adds to blocks that do not compress, an index entry for each block, and the archive. No
    /// byte where nothing changed but the document.
    pub fn staged_bound(&self) -> u64 {
        let Change::Layer { blocks, .. } = &self.change else {
            return 1 << 20;
        };
        let raw = blocks.bytes();
        let one = raw
            .saturating_add(raw / 128)
            .saturating_add(blocks.blocks().saturating_mul(INDEX_ENTRY))
            .saturating_add(2 << 20);
        if one >= PLAIN_ARCHIVE {
            one.saturating_mul(2)
        } else {
            one
        }
    }
}

/// The chain begins anew: one layer of every block that may hold anything but zeros.
fn anew(all: BlockSet) -> Change {
    Change::Layer {
        kept: 0,
        level: WHOLE_LEVEL,
        blocks: all,
    }
}

/// The blocks that read otherwise in the version than in the earlier one.
fn changed_since(
    disk: &VersionDisk<'_>,
    chain: &DiskChain,
    content: &ChainContent,
    earlier: &Earlier<'_>,
    stop: &Stop,
) -> Result<BlockSet> {
    let old = DiskChain::from_head(disk.dir, earlier.head).context(ChainSnafu)?;
    let names = |chain: &DiskChain| -> Vec<String> {
        chain.sealed().iter().map(|d| d.name.clone()).collect()
    };
    let (ours, theirs) = (names(chain), names(&old));
    // The newest name that both have. Where there is none, both stand on their base.
    let common = ours.iter().find(|name| theirs.contains(name));
    let above = |names: &[String]| -> usize {
        common
            .and_then(|common| names.iter().position(|name| name == common))
            .unwrap_or(names.len())
    };
    let (above_ours, above_theirs) = (above(&ours), above(&theirs));
    let mut candidates = BlockSet::new();
    for name in ours[..above_ours].iter().chain(&theirs[..above_theirs]) {
        stop.check()?;
        let mut owned = BlockSet::new();
        for run in owned_blocks(&disk.dir.join(name)).context(ChainSnafu)? {
            owned.push(run);
        }
        candidates = candidates.union(&owned);
    }
    if above_theirs == 0 {
        return Ok(candidates);
    }
    let before = ChainContent::open(&old, disk.base).context(ChainSnafu)?;
    differing(content, &before, &candidates, stop)
}

/// Those of `candidates` whose bytes differ between the two contents.
fn differing(
    now: &ChainContent,
    before: &ChainContent,
    candidates: &BlockSet,
    stop: &Stop,
) -> Result<BlockSet> {
    let mut out = BlockSet::new();
    let mut ours = vec![0u8; PIECE as usize];
    let mut theirs = vec![0u8; PIECE as usize];
    for run in candidates.runs() {
        let mut at = run.start;
        while at < run.end {
            stop.check()?;
            let blocks = (run.end - at).min(PIECE / BLOCK);
            let bytes = (blocks * BLOCK) as usize;
            now.read(at * BLOCK, &mut ours[..bytes])
                .context(ChainSnafu)?;
            before
                .read(at * BLOCK, &mut theirs[..bytes])
                .context(ChainSnafu)?;
            let pairs = ours[..bytes]
                .chunks_exact(BLOCK as usize)
                .zip(theirs[..bytes].chunks_exact(BLOCK as usize));
            for (i, (a, b)) in pairs.enumerate() {
                if a != b {
                    out.push(at + i as u64..at + i as u64 + 1);
                }
            }
            at += blocks;
        }
    }
    Ok(out)
}

/// Every block that may hold anything but zeros: those whose newest owner has data, and the data
/// of the base that no file covers.
fn whole(content: &ChainContent, base: &Path) -> Result<BlockSet> {
    let mut based = BlockSet::new();
    for run in data_blocks(base, content.size()).context(ChainSnafu)? {
        based.push(run);
    }
    let mut runs = based.runs().iter().peekable();
    let mut all = BlockSet::new();
    for block in 0..content.blocks() {
        while runs.peek().is_some_and(|run| run.end <= block) {
            runs.next();
        }
        let has = match content.owner(block) {
            Some(Owner::Data(_)) => true,
            Some(Owner::Base) => runs.peek().is_some_and(|run| run.start <= block),
            _ => false,
        };
        if has {
            all.push(block..block + 1);
        }
    }
    Ok(all)
}

/// The data that a layer has, decoded: what lies between its header and its index.
fn data_bytes(layer: &DiskLayer) -> u64 {
    layer.index.offset.saturating_sub(LSMT_SLOT)
}

/// The layer that `changed` is over the earlier chain: it takes in the layers of its own level on
/// top of the chain, again at each level it reaches; and it is the whole disk where the chain
/// would keep nothing, grow too deep, or take more than twice what the disk holds.
fn over(
    content: &ChainContent,
    earlier: &Earlier<'_>,
    changed: BlockSet,
    all: &BlockSet,
) -> Change {
    let mut kept = earlier.layers.len();
    let mut level = 0u8;
    let mut blocks = changed;
    while kept >= JOINED && level < WHOLE_LEVEL {
        let top = &earlier.layers[kept - JOINED..kept];
        let sets: Vec<&BlockSet> = top
            .iter()
            .filter(|layer| layer.level == level)
            .filter_map(|layer| layer.blocks.as_ref())
            .collect();
        if sets.len() < JOINED {
            break;
        }
        for set in sets {
            blocks = blocks.union(set);
        }
        kept -= JOINED;
        level += 1;
    }
    let data = blocks
        .runs()
        .iter()
        .flat_map(|run| run.clone())
        .filter(|block| !matches!(content.owner(*block), Some(Owner::Zero) | None))
        .count() as u64
        * BLOCK;
    let below: u64 = (earlier.document.lowers.iter().take(kept))
        .map(data_bytes)
        .sum();
    let deep = kept + 1 > usize::from(MAX_LAYER_DEPTH.min(earlier.document.max_layer_depth));
    if kept == 0 || deep || below.saturating_add(data) > all.bytes().saturating_mul(2) {
        return anew(all.clone());
    }
    Change::Layer {
        kept,
        level,
        blocks,
    }
}

/// The filesystem that the disk's document states: what its superblock says as the guest has it,
/// or the base's where the guest put something else there. A disk is never refused for what a
/// guest wrote to it, and no reader compares this.
fn profile(disk: &VersionDisk<'_>) -> FilesystemProfile {
    chain_ext4_profile(disk.base, &[disk.dir.join(disk.head)])
        .or_else(|_| ext4_profile(disk.base))
        .unwrap_or(FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0,
            ro_compat_features: 0,
        })
}

/// Feeds `blocks` as `content` has them, in disk order. A block of zeros is an explicit zero
/// where the layer stands over others, and nothing where it stands on nothing.
fn feed(
    content: &ChainContent,
    blocks: &BlockSet,
    alone: bool,
    stop: &Stop,
    sink: &mut dyn RunSink,
) -> Result<()> {
    let mut buf = vec![0u8; PIECE as usize];
    let mut fed = false;
    for run in blocks.runs() {
        let mut at = run.start;
        while at < run.end {
            stop.check()?;
            let count = (run.end - at).min(PIECE / BLOCK);
            let piece = &mut buf[..(count * BLOCK) as usize];
            content.read(at * BLOCK, piece).context(ChainSnafu)?;
            let zero = |i: usize| {
                piece[i * BLOCK as usize..(i + 1) * BLOCK as usize]
                    .iter()
                    .all(|byte| *byte == 0)
            };
            let mut i = 0;
            while i < count as usize {
                let first = i;
                let zeros = zero(i);
                while i < count as usize && zero(i) == zeros {
                    i += 1;
                }
                let offset = (at + first as u64) * BLOCK;
                if !zeros {
                    sink.data(offset, &piece[first * BLOCK as usize..i * BLOCK as usize])?;
                    fed = true;
                } else if !alone {
                    sink.zero(offset, (i - first) as u64 * BLOCK)?;
                    fed = true;
                }
            }
            at += count;
        }
    }
    // A layer says something, or its document has none to name: a disk of zeros says that its
    // first block is one.
    if !fed {
        sink.zero(0, BLOCK)?;
    }
    Ok(())
}

/// Encodes versions of one tenant into a staging store of their own.
#[derive(Clone, Copy, Debug)]
pub struct VersionEncoder<'a> {
    /// The staging store.
    pub store: &'a PublicationStore,
    /// How the layer is stored: chosen once for a version.
    pub compression: Compression,
    /// The tenant whose guest wrote the disk.
    pub tenant: TenantId,
    /// The producer build that the document names.
    pub producer: &'a str,
    /// The stop of the encode.
    pub stop: &'a Stop,
}

impl VersionEncoder<'_> {
    /// Writes the layer of `plan`, if it has one, and the document of the version, into the
    /// staging store. `earlier` is what the plan was made over. The layer is read back before
    /// it is named.
    pub fn encode(
        &self,
        plan: &VersionPlan,
        earlier: Option<&Earlier<'_>>,
    ) -> Result<EncodedVersion> {
        let (kept, level, blocks) = match (&plan.change, earlier) {
            (Change::Nothing, Some(earlier)) => {
                let document =
                    DiskChainDocument::decode(earlier.document.bytes()).context(FormatSnafu {
                        what: "a disk chain document",
                    })?;
                return self.finish(document, earlier.layers.len(), None);
            }
            (Change::Nothing, None) => return refused("a version that changed nothing of nothing"),
            (
                Change::Layer {
                    kept,
                    level,
                    blocks,
                },
                _,
            ) => (*kept, *level, blocks),
        };
        let below = earlier.filter(|_| kept > 0).map(|earlier| earlier.document);
        if kept > below.map_or(0, |document| document.lowers.len()) {
            return refused("a version over more layers than the earlier one has");
        }
        let layer = write_layer(
            self.store,
            plan.content.size(),
            self.compression,
            Naming::Assigned(self.tenant),
            &mut |sink| feed(&plan.content, blocks, below.is_none(), self.stop, sink),
        )?;
        let mut lowers: Vec<DiskLayer> =
            below.map_or_else(Vec::new, |document| document.lowers[..kept].to_vec());
        let staying: Vec<_> = below
            .iter()
            .flat_map(|document| &document.bootstrap)
            .filter(|extent| lowers.iter().any(|lower| lower.name == extent.object))
            .cloned()
            .collect();
        lowers.push(layer.disk_layer());
        let disk = DiskEncoder {
            store: self.store,
            compression: self.compression,
            tenant: self.tenant,
            producer: self.producer,
            stop: self.stop,
        };
        let bootstrap = disk.bootstrap(&staying, std::slice::from_ref(&layer), true)?;
        let subject = match below {
            Some(document) => document.subject,
            None => hash_file(&self.store.object_path(&layer.name))?,
        };
        let filesystem = match (below, plan.filesystem) {
            (Some(document), _) => document.filesystem,
            (None, Some(profile)) => profile,
            (None, None) => return refused("a new chain of an unknown filesystem"),
        };
        let document = DiskChainDocument {
            minimum_reader_major: CHAIN_MAJOR,
            subject,
            logical_block_size: BLOCK as u32,
            virtual_size: plan.content.size(),
            filesystem,
            root: RootRole::Disk,
            lowers,
            writable_upper_alignment: BLOCK as u32,
            max_layer_depth: MAX_LAYER_DEPTH,
            producer: self.producer.to_owned(),
            bootstrap,
            prefetch: Vec::new(),
        }
        .freeze()
        .context(FormatSnafu {
            what: "a disk chain document",
        })?;
        let layer = NewLayer {
            layer,
            level,
            blocks: blocks.clone(),
        };
        self.finish(document, kept, Some(layer))
    }

    /// The version with its document in the staging store.
    fn finish(
        &self,
        document: Frozen<DiskChainDocument>,
        kept: usize,
        layer: Option<NewLayer>,
    ) -> Result<EncodedVersion> {
        let name = ObjectName::Content(ObjectDigest::from_bytes(*document.identity().as_bytes()));
        self.store.write_object(&name, document.bytes())?;
        let document_object = StoredObject {
            name,
            size: document.bytes().len() as u64,
            media_type: DISK_CHAIN_MEDIA_TYPE.to_owned(),
        };
        Ok(EncodedVersion {
            document,
            document_object,
            kept,
            layer,
        })
    }
}

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
