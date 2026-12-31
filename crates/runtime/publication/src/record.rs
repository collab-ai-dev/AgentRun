//! The records a publication keeps: the step the control process orders, and its outcome.
//!
//! Both cross the remote channel as their JSON bytes, so one thing has one encoding. A step is
//! tagged by `step` (`encode`, `send`, `round`, `stop`), an outcome by `outcome` (`encoded`,
//! `sent`, `held`, `generation`, `gone`, `failed`). Unknown fields and unknown plans are refused.

use std::collections::BTreeMap;
use std::path::PathBuf;

use agentrun_artifact_format::{
    AgentVersion, ArtifactKind, DiskChainDocument, ObjectName, PAGE_SIZE, Region, check_blob_name,
};
use agentrun_identity::{
    ArtifactId, ChainIdentity, ContentDigest, CopyId, ObjectDigest, OperationId,
};
use agentrun_node_channel::remote::v1;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{EncodeSnafu, FailureClass, LayerSnafu, PublicationError, Result, refused};

/// The kind of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Lay the closure out, encode its chains, name its blobs, answer its manifest.
    Encode,
    /// Store every object the origin lacks as a new copy, then the root.
    Send,
    /// Encode one round of a running handoff.
    Round,
    /// Encode the held capture taken after a running handoff's rounds over their chain.
    Stop,
}

/// One step of a publication, as the control process orders it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum PublicationStep {
    /// The `encode` step.
    Encode(Box<EncodeOrder>),
    /// The `send` step.
    Send(SendOrder),
    /// The `round` step: one round of a running handoff, outside any job's fence.
    Round(Box<RoundOrder>),
    /// The `stop` step: the stop over a running handoff's rounds, outside any job's fence.
    Stop(Box<StopOrder>),
}

impl PublicationStep {
    /// The step's kind.
    pub fn kind(&self) -> StepKind {
        match self {
            PublicationStep::Encode(_) => StepKind::Encode,
            PublicationStep::Send(_) => StepKind::Send,
            PublicationStep::Round(_) => StepKind::Round,
            PublicationStep::Stop(_) => StepKind::Stop,
        }
    }

    /// The artifact the step publishes.
    pub fn artifact_id(&self) -> ArtifactId {
        match self {
            PublicationStep::Encode(order) => order.artifact_id,
            PublicationStep::Send(order) => order.artifact_id,
            PublicationStep::Round(order) => order.artifact_id,
            PublicationStep::Stop(order) => order.artifact_id,
        }
    }

    /// Where the step runs. A handoff's send is the one that goes to its peers alone.
    pub fn class(&self) -> StepClass {
        match self {
            PublicationStep::Encode(order) => order.class,
            PublicationStep::Send(order) if order.peers_only => StepClass::Handoff,
            PublicationStep::Send(_) => StepClass::Background,
            PublicationStep::Round(_) | PublicationStep::Stop(_) => StepClass::Handoff,
        }
    }

    /// Decodes a step's record and checks its plans.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let step: PublicationStep = serde_json::from_slice(bytes).map_err(|error| {
            crate::error::RefusedSnafu {
                reason: format!("an undecodable step: {error}"),
            }
            .build()
        })?;
        match &step {
            PublicationStep::Encode(order) => order.check()?,
            PublicationStep::Round(order) => order.check()?,
            PublicationStep::Stop(order) => order.check()?,
            PublicationStep::Send(_) => {}
        }
        Ok(step)
    }

    /// The step's record.
    pub fn encode(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).context(EncodeSnafu)
    }

    /// The fence and the step a `Publish` request carries.
    pub fn from_request(request: &v1::Publish) -> Result<(u64, Self)> {
        Ok((request.fence, PublicationStep::decode(&request.step)?))
    }
}

/// Where a step runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepClass {
    /// A running handoff's step, on the serving runtime.
    Handoff,
    /// Any other step, on the background runtime.
    #[default]
    Background,
}

/// The `encode` step's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodeOrder {
    /// The artifact.
    pub artifact_id: ArtifactId,
    /// The operation that publishes it.
    pub operation_id: OperationId,
    /// The artifact's row; none where the node's store no longer holds it.
    #[serde(default)]
    pub artifact: Option<ArtifactRow>,
    /// The plan of the memory; none for a closure with no memory.
    #[serde(default)]
    pub memory: Option<MemoryPlan>,
    /// The plan of the disk; none for a closure with no disk.
    #[serde(default)]
    pub disk: Option<DiskPlan>,
    /// The drives whose guest wrote to them, by their index in the device layout: one at most,
    /// and `disk` is its plan. The closure's file of a drive holds its base alone.
    pub written_drives: Vec<u32>,
    /// The tools drive the guest booted from.
    #[serde(default)]
    pub tools: Option<ToolsDrive>,
    /// Where the step runs.
    #[serde(default)]
    pub class: StepClass,
}

impl EncodeOrder {
    /// Checks what the order says of itself, before any file is read.
    pub fn check(&self) -> Result<()> {
        if let Some(row) = &self.artifact {
            row.check()?;
        }
        if let Some(MemoryPlan::Encode { image, file }) = &self.memory {
            check_blob_name(file).map_err(|_| refused_error("a memory file name"))?;
            image.check()?;
        }
        Ok(())
    }

    /// Whether the closure leaves out objects that it names and the durable origin holds.
    pub fn references(&self) -> bool {
        self.disk.as_ref().is_some_and(DiskPlan::references)
            || (self.memory.as_ref()).is_some_and(|memory| !memory.referenced().is_empty())
    }
}

fn refused_error(what: &str) -> PublicationError {
    crate::error::RefusedSnafu {
        reason: format!("{what} that is not a closure name"),
    }
    .build()
}

/// The `round` step's order: one round of a running handoff, as one more generation of the
/// memory chain named for the handoff's checkpoint, and the root's chain at the round's cut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundOrder {
    /// The handoff's checkpoint, which the chain is named for.
    pub artifact_id: ArtifactId,
    /// The round's number, from 1.
    pub round: u32,
    /// The round's directory: its pages at their image offsets, and the runs it owns.
    pub dir: PathBuf,
    /// The chain of the round before; at the first round, the chain the guest's memory stands
    /// on, or none for a booted guest's (a seed).
    #[serde(default)]
    pub parent: Option<ChainIdentity>,
    /// The parent is another checkpoint's chain, of the subject's tenant: the first round of a
    /// guest that did not boot.
    #[serde(default)]
    pub lineage: bool,
    /// The root's chain at the round's cut, where it was cut: the plan that the stop's encode has
    /// of the same deltas, so that each is encoded once.
    #[serde(default)]
    pub root: Option<LocalDisk>,
    /// How the round's pages are stored.
    pub memory_compression: Compression,
}

/// The lowest layers of a disk chain, and the image that they make: what a chain stands on that
/// other chains stand on too, a registered template's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChainBase {
    /// How many.
    pub layers: u32,
    /// The assembly digest of those layers, which names their decoded image.
    pub image: ObjectDigest,
    /// The image's size.
    pub size: u64,
}

impl ChainBase {
    /// What the `layers` lowest layers of `chain` are; none where it has not that many, or for no
    /// layer.
    pub fn of(chain: &DiskChainDocument, layers: usize) -> Option<ChainBase> {
        if layers == 0 || layers > chain.lowers.len() {
            return None;
        }
        let mut lowest = chain.clone();
        lowest.lowers.truncate(layers);
        Some(ChainBase {
            layers: u32::try_from(layers).ok()?,
            image: ObjectDigest::from_bytes(*lowest.assembly_digest().as_bytes()),
            size: lowest.virtual_size,
        })
    }

    /// Whether the lowest layers of `chain` are these.
    pub fn is_under(&self, chain: &DiskChainDocument) -> bool {
        usize::try_from(self.layers).is_ok_and(|layers| ChainBase::of(chain, layers) == Some(*self))
    }
}

impl RoundOrder {
    fn check(&self) -> Result<()> {
        if self.round == 0 {
            return refused("a round numbered 0");
        }
        let deltas = self.root.iter().flat_map(|root| &root.deltas);
        if !self.dir.is_absolute() || deltas.into_iter().any(|delta| !delta.is_absolute()) {
            return refused("a round's path that is not absolute");
        }
        if self.lineage && self.parent.is_none() {
            return refused("a round over a lineage it does not name");
        }
        Ok(())
    }
}

/// The `stop` step's order: the held capture taken after a running handoff's rounds, its diff
/// encoded as the last generation of the rounds' chain, naming the capture's regions, VMM and
/// state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopOrder {
    /// The handoff's checkpoint, which the chain is named for.
    pub artifact_id: ArtifactId,
    /// The capture's directory.
    pub dir: PathBuf,
    /// The capture's diff and what its chain document says of it.
    pub image: MemoryImage,
    /// The chain of the last round.
    pub parent: ChainIdentity,
}

impl StopOrder {
    fn check(&self) -> Result<()> {
        if !self.dir.is_absolute() {
            return refused("a capture's path that is not absolute");
        }
        self.image.check()
    }
}

/// The artifact's row as the node's store holds it: what the seal saw and what the root names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactRow {
    /// What the artifact is.
    #[serde(with = "kind_text")]
    pub kind: ArtifactKind,
    /// The parent's content digest.
    #[serde(default)]
    pub parent: Option<ContentDigest>,
    /// The checkpoint's template reference.
    pub template: String,
    /// The agent wire version of the checkpoint's guest.
    #[serde(with = "agent_version_text")]
    pub agent_version: AgentVersion,
    /// The checkpoint directory.
    pub checkpoint: PathBuf,
    /// The closure's VMM checkpoint manifest, whose canonical bytes the publication stores.
    pub manifest_file: String,
    /// The seal's layout: every file of the closure.
    pub layout: Vec<LayoutEntry>,
    /// The memory chain the row names, if any.
    #[serde(default)]
    pub memory_chain: Option<ChainIdentity>,
    /// The checkpoint's toolkit mounts, export path and exports, as compact JSON.
    #[serde(default)]
    pub toolkits: Option<String>,
    /// The image-reads document the checkpoint's startup build wrote into the node's
    /// publication store, which the root names.
    #[serde(default)]
    pub image_reads: Option<crate::store::StoredObject>,
}

impl ArtifactRow {
    fn check(&self) -> Result<()> {
        let mut names: Vec<&str> = Vec::with_capacity(self.layout.len());
        for entry in &self.layout {
            check_blob_name(&entry.name)
                .map_err(|_| refused_error(&format!("a layout entry `{}`", entry.name)))?;
            names.push(&entry.name);
        }
        names.sort_unstable();
        if names.windows(2).any(|pair| pair[0] == pair[1]) {
            return refused("a layout that names a file twice");
        }
        if self.entry(&self.manifest_file).is_none() {
            return refused("a checkpoint manifest the layout does not name");
        }
        Ok(())
    }

    /// The layout's entry `name`.
    pub fn entry(&self, name: &str) -> Option<&LayoutEntry> {
        self.layout.iter().find(|entry| entry.name == name)
    }
}

/// One file of a sealed closure.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutEntry {
    /// Its relative, `/`-separated name.
    pub name: String,
    /// Its length when sealed.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
}

/// How the memory is published.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MemoryPlan {
    /// The memory file is an ordinary blob of the closure.
    Blob,
    /// A full memory image with no chain: encoded here as a seed.
    Encode {
        /// The image and what its chain document says of it.
        image: MemoryImage,
        /// The closure file the chain stands for.
        file: String,
    },
    /// A chain the control process encoded into the publication store.
    Sealed {
        /// The closure file the chain stands for.
        file: String,
        /// The chain.
        chain: ChainIdentity,
        /// The data objects of the generations beneath the newest that the durable origin holds:
        /// the publication references them, so the store need not hold them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        referenced: Vec<GrantedCopy>,
    },
}

impl MemoryPlan {
    /// The copies of the objects that the memory's chain references; none where the closure
    /// carries it whole.
    pub fn referenced(&self) -> &[GrantedCopy] {
        match self {
            MemoryPlan::Sealed { referenced, .. } => referenced,
            MemoryPlan::Blob | MemoryPlan::Encode { .. } => &[],
        }
    }
}

/// A full memory image and what its chain document says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryImage {
    /// The closure file holding the image, its regions back to back.
    pub image: String,
    /// The closure file holding the VMM's state.
    pub state: String,
    /// The page size: 4,096.
    pub page_size: u64,
    /// The guest's memory regions.
    #[serde(with = "regions")]
    pub regions: Vec<Region>,
    /// The VMM backend.
    pub backend: String,
    /// The snapshot format.
    pub snapshot_format: String,
    /// The CPU template.
    pub cpu_template: String,
    /// How the generation's data is stored: zstd at level 1 where the record names none.
    #[serde(default = "Compression::memory_default")]
    pub compression: Compression,
}

impl MemoryImage {
    fn check(&self) -> Result<()> {
        for name in [&self.image, &self.state] {
            check_blob_name(name).map_err(|_| refused_error("a memory image name"))?;
        }
        if self.page_size != PAGE_SIZE {
            return refused(format!("a page size of {}", self.page_size));
        }
        Ok(())
    }

    /// The image's pages.
    pub fn pages(&self) -> u64 {
        self.regions
            .iter()
            .map(|r| r.len / PAGE_SIZE)
            .fold(0, u64::saturating_add)
    }
}

/// How the disk is published.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DiskPlan {
    /// The disk file is an ordinary blob of the closure.
    Blob,
    /// The closure's own flat image, encoded whole as one layer.
    Flat(FlatDisk),
    /// A local chain: sealed deltas over a base.
    Local(LocalDisk),
    /// The deltas a cut sealed, over the chain whose layers it references.
    Cut(CutDisk),
}

/// A flat image of the closure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlatDisk {
    /// The closure file holding the image; the chain stands for it.
    pub blob: String,
    /// The chain document the image derives from, whose filesystem and role it keeps.
    #[serde(default)]
    pub base: Option<PathBuf>,
    /// How the layer is stored.
    #[serde(default)]
    pub compression: Compression,
}

/// A local chain of sealed deltas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalDisk {
    /// The closure file the chain stands for.
    pub file: String,
    /// The base under the deltas.
    pub base: DiskBase,
    /// The sealed deltas, newest first, each in the directory of the first.
    pub deltas: Vec<PathBuf>,
    /// How the layers are stored.
    #[serde(default)]
    pub compression: Compression,
    /// Each delta's layer is named by its content, not assigned a name: a peer serves only
    /// objects named by their digest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub content_names: bool,
    /// The first reads a backing recorded of the disk, `[offset, length]` in its order: the
    /// chain's prefetch list in place of its base's hint. None keeps the hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<Vec<[u64; 2]>>,
    /// The chain document an image base is the realization of, whose filesystem, role and block
    /// size the disk keeps. None reads an ext4 superblock through the chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<PathBuf>,
    /// The lowest layers of the base's chain that its template shares with other chains, where
    /// the node knows them: the root names them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<ChainBase>,
}

/// The deltas a cut sealed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutDisk {
    /// The closure file the chain stands for.
    pub file: String,
    /// The deltas the cut sealed, newest first.
    pub checkpoints: Vec<PathBuf>,
    /// The chain document whose layers the chain references.
    pub referenced: PathBuf,
    /// How the layers are stored.
    #[serde(default)]
    pub compression: Compression,
}

/// The base of a local chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DiskBase {
    /// The document of the immutable chain a served disk stood on, whose layers the publication
    /// store holds whole: the closure carries them.
    Chain(PathBuf),
    /// A raw image file, encoded as the chain's first layer.
    Image(PathBuf),
    /// A chain whose layers the durable origin holds: the publication references them, so it
    /// reads no byte of the base and sends none.
    Registered(RegisteredBase),
}

impl DiskPlan {
    /// Whether the plan leaves layers of the disk's chain out of the closure.
    pub fn references(&self) -> bool {
        match self {
            DiskPlan::Local(local) => matches!(local.base, DiskBase::Registered(_)),
            DiskPlan::Cut(_) => true,
            DiskPlan::Blob | DiskPlan::Flat(_) => false,
        }
    }
}

/// A chain under a disk that the publication references.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredBase {
    /// The chain's document.
    pub document: PathBuf,
    /// The copy the origin holds of each of its layers, as the node was told it.
    pub copies: Vec<GrantedCopy>,
    /// The chain's image, to encode once the origin holds no copy of one of them. None where the
    /// node gets a layer that the origin lost elsewhere, and stores it.
    pub image: Option<PathBuf>,
}

impl LocalDisk {
    /// The copies of the layers that the disk's chain references; none where it carries its base.
    pub fn referenced(&self) -> &[GrantedCopy] {
        match &self.base {
            DiskBase::Registered(base) => &base.copies,
            DiskBase::Chain(_) | DiskBase::Image(_) => &[],
        }
    }

    /// Has the disk carry the image of its base from now on; false where it does already, or has
    /// no image to carry.
    pub fn carry_base(&mut self) -> bool {
        let DiskBase::Registered(RegisteredBase {
            image: Some(image), ..
        }) = &self.base
        else {
            return false;
        };
        self.base = DiskBase::Image(image.clone());
        true
    }
}

/// How a layer or a generation's data is stored, spelled `lz4`, `zstd:N` or `none`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Compression {
    /// A ZFile of LZ4 blocks, each with its CRC32C: a disk layer's default.
    #[default]
    Lz4,
    /// A ZFile of zstd blocks at a level from 1 to 22, each with its CRC32C.
    Zstd(u8),
    /// As it is.
    None,
}

impl Compression {
    /// A memory generation's default: zstd at level 1.
    pub const MEMORY_DEFAULT: Compression = Compression::Zstd(1);

    /// A memory generation's default, for a record that names none.
    pub const fn memory_default() -> Compression {
        Compression::MEMORY_DEFAULT
    }

    /// The compression's text.
    pub fn as_str(self) -> String {
        match self {
            Compression::Lz4 => "lz4".to_owned(),
            Compression::Zstd(level) => format!("zstd:{level}"),
            Compression::None => "none".to_owned(),
        }
    }

    /// Parses `lz4`, `zstd:N` (N from 1 to 22) or `none`.
    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        match text {
            "lz4" => Ok(Compression::Lz4),
            "none" => Ok(Compression::None),
            other => match other.strip_prefix("zstd:").map(str::parse::<u8>) {
                Some(Ok(level)) if (1..=22).contains(&level) => Ok(Compression::Zstd(level)),
                _ => Err(format!(
                    "compression `{other}`: `lz4`, `zstd:N` (N from 1 to 22) or `none`"
                )),
            },
        }
    }

    /// The block compressor of a ZFile of this compression; none for data stored as it is.
    pub fn compressor(self) -> Result<Option<AnyCompressor>> {
        Ok(match self {
            Compression::None => None,
            Compression::Lz4 => Some(AnyCompressor::Lz4(agentrun_layer_codec::Lz4Compressor)),
            Compression::Zstd(level) => Some(AnyCompressor::Zstd(
                agentrun_layer_codec::ZstdCompressor::new(level).context(LayerSnafu {
                    what: "a zstd compressor",
                })?,
            )),
        })
    }
}

impl TryFrom<String> for Compression {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        Compression::parse(&text)
    }
}

impl From<Compression> for String {
    fn from(compression: Compression) -> String {
        compression.as_str()
    }
}

/// The block compressor a [`Compression`] names.
#[derive(Debug)]
pub enum AnyCompressor {
    /// LZ4.
    Lz4(agentrun_layer_codec::Lz4Compressor),
    /// zstd at its level.
    Zstd(agentrun_layer_codec::ZstdCompressor),
}

impl agentrun_layer_codec::BlockCompressor for AnyCompressor {
    fn codec(&self) -> u8 {
        match self {
            AnyCompressor::Lz4(c) => c.codec(),
            AnyCompressor::Zstd(c) => c.codec(),
        }
    }

    fn level(&self) -> u8 {
        match self {
            AnyCompressor::Lz4(c) => c.level(),
            AnyCompressor::Zstd(c) => c.level(),
        }
    }

    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> agentrun_layer_codec::Result<()> {
        match self {
            AnyCompressor::Lz4(c) => c.compress(input, output),
            AnyCompressor::Zstd(c) => c.compress(input, output),
        }
    }

    fn another(&self) -> agentrun_layer_codec::Result<Self> {
        match self {
            AnyCompressor::Lz4(c) => c.another().map(AnyCompressor::Lz4),
            AnyCompressor::Zstd(c) => c.another().map(AnyCompressor::Zstd),
        }
    }
}

/// The tools drive the guest booted from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsDrive {
    /// Where the node holds it.
    pub path: PathBuf,
    /// Its content digest.
    pub digest: ObjectDigest,
    /// Its size.
    pub size: u64,
}

/// The `send` step's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendOrder {
    /// The artifact.
    pub artifact_id: ArtifactId,
    /// The manifest digest `encode` answered.
    pub manifest_digest: ContentDigest,
    /// The uploads an earlier attempt left open, by key.
    #[serde(default)]
    pub uploads: BTreeMap<String, String>,
    /// A handoff's: the closure stays laid out for the node's peers and its canonical root is
    /// kept where the range provider reads roots; nothing is stored in the origin.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub peers_only: bool,
    /// The copies the origin holds of objects the closure references and another publication
    /// stored (the chains a served closure stands on): a handoff's root names these, so a target
    /// reads from the origin what no peer serves it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub granted: Vec<GrantedCopy>,
    /// What a commit of the root an earlier send stored was refused for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair: Option<CopyRepair>,
}

/// A sent root whose commit named copies a condemnation took: the send stores a new copy of each
/// such object and of the root, and keeps every other copy the root bound.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyRepair {
    /// The refused root's durable location. A plan that names its copy is the refused attempt's.
    pub location: String,
    /// Every copy the refused root bound.
    pub copies: Vec<SentCopy>,
    /// The objects whose copy was taken; none where only the root's was.
    #[serde(with = "object_names_text")]
    pub stale: Vec<ObjectName>,
}

/// A copy of an object the origin holds, as the root that granted it names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantedCopy {
    /// The object.
    #[serde(with = "object_name_text")]
    pub name: ObjectName,
    /// The copy.
    pub copy: CopyId,
}

/// What a step found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum PublicationOutcome {
    /// The closure is laid out and encoded.
    Encoded {
        /// The manifest and what it publishes.
        content: EncodedContent,
    },
    /// Every object and the root are stored.
    Sent {
        /// The durable location of the root.
        location: String,
        /// Every copy the root binds.
        objects: Vec<SentCopy>,
        /// Bytes this step stored.
        sent_bytes: u64,
        /// Bytes found already present.
        present_bytes: u64,
    },
    /// A handoff's closure is laid out for the node's peers and its canonical root kept;
    /// nothing went to the origin.
    Held {
        /// The canonical root's name.
        root: String,
        /// Every copy the root binds, each an object the export holds in the store.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        objects: Vec<SentCopy>,
    },
    /// A round or a stop is one more generation of the handoff's chain.
    Generation {
        /// The memory chain whose newest generation it is.
        memory_chain: ChainIdentity,
        /// The root's chain document at the round's cut, where it was cut and encoded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rootfs_chain: Option<ContentDigest>,
        /// The layers of that chain that this node does not hold.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rootfs_base: Option<ChainBase>,
    },
    /// The inputs left the node: a fact, not a retry.
    Gone,
    /// The origin holds no copy of these layers that the closure references, and neither does
    /// the publication store: the closure is encoded again with its base in it.
    Unreferenced {
        /// The layers.
        #[serde(with = "object_names_text")]
        names: Vec<ObjectName>,
    },
    /// The step failed.
    Failed {
        /// What the failure means for the job.
        class: FailureClass,
        /// Why.
        reason: String,
        /// The uploads left open, by key, for the next attempt to resume.
        #[serde(default)]
        open: BTreeMap<String, String>,
    },
}

impl PublicationOutcome {
    /// The outcome of a failed step. Its reason names every cause: a job that waits for an
    /// operator is read by its reason alone.
    pub fn failed(error: &PublicationError, open: BTreeMap<String, String>) -> Self {
        let mut reason = error.to_string();
        let mut cause = std::error::Error::source(error);
        while let Some(under) = cause {
            reason.push_str(": ");
            reason.push_str(&under.to_string());
            cause = under.source();
        }
        PublicationOutcome::Failed {
            class: error.class(),
            reason,
            open,
        }
    }
}

/// The content `encode` answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodedContent {
    /// The manifest's content digest.
    pub manifest_digest: ContentDigest,
    /// The manifest's canonical encoding.
    pub manifest: String,
    /// The memory chain the root names.
    #[serde(default)]
    pub memory_chain: Option<ChainIdentity>,
    /// The disk chain the root names.
    #[serde(default)]
    pub rootfs_chain: Option<ChainIdentity>,
    /// The objects the root binds a copy of: those the publication stores, and the registered
    /// layers it references.
    pub objects: u64,
    /// The bytes of those it stores.
    pub bytes: u64,
}

/// One copy a root binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentCopy {
    /// The object.
    #[serde(with = "object_name_text")]
    pub name: ObjectName,
    /// The copy.
    pub copy: CopyId,
    /// The object's size.
    pub size: u64,
    /// Whether this publication stored the copy (`true`) or reused a present one.
    pub new: bool,
}

/// An outcome as the remote process keeps it, under `<state>/publications/<artifact>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepRecord {
    /// The step.
    pub kind: StepKind,
    /// The fence it ran under.
    pub fence: u64,
    /// What it found.
    pub outcome: PublicationOutcome,
}

impl StepRecord {
    /// The record's JSON bytes.
    pub fn encode(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).context(EncodeSnafu)
    }

    /// The answer the remote channel carries: the outcome's record.
    pub fn to_answer(&self) -> Result<v1::Record> {
        Ok(v1::Record {
            json: serde_json::to_vec(&self.outcome).context(EncodeSnafu)?,
        })
    }
}

pub(crate) mod kind_text {
    use agentrun_artifact_format::ArtifactKind;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(kind: &ArtifactKind, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(kind.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ArtifactKind, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        ArtifactKind::parse(&text).map_err(serde::de::Error::custom)
    }
}

pub(crate) mod agent_version_text {
    use agentrun_artifact_format::AgentVersion;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(version: &AgentVersion, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(version)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<AgentVersion, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        AgentVersion::parse(&text).map_err(serde::de::Error::custom)
    }
}

pub(crate) mod object_name_text {
    use agentrun_artifact_format::ObjectName;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(name: &ObjectName, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(name)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ObjectName, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        ObjectName::parse(&text).map_err(serde::de::Error::custom)
    }
}

mod object_names_text {
    use agentrun_artifact_format::ObjectName;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(names: &[ObjectName], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(names.iter().map(ToString::to_string))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<ObjectName>, D::Error> {
        Vec::<String>::deserialize(d)?
            .iter()
            .map(|text| ObjectName::parse(text).map_err(serde::de::Error::custom))
            .collect()
    }
}

mod regions {
    use agentrun_artifact_format::Region;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Text {
        guest_base: u64,
        len: u64,
    }

    pub fn serialize<S: Serializer>(regions: &[Region], s: S) -> Result<S::Ok, S::Error> {
        let text: Vec<Text> = regions
            .iter()
            .map(|r| Text {
                guest_base: r.guest_base,
                len: r.len,
            })
            .collect();
        text.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Region>, D::Error> {
        let text = Vec::<Text>::deserialize(d)?;
        Ok(text
            .into_iter()
            .map(|t| Region {
                guest_base: t.guest_base,
                len: t.len,
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "record.test.rs"]
mod tests;
