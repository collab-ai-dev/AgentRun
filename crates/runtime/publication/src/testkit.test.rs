//! Fixtures of the publication's tests: a sealed checkpoint with a memory image, a disk chain of
//! sealed deltas over an ext4 base, the orders that publish it, and a cell's record of present
//! copies. Only the crate's public API is used, so the integration tests include this file too.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_artifact_format::{AgentVersion, ArtifactKind, ObjectName, Region};
use agentrun_cow::PositionalIo;
use agentrun_cow::delta::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, CopyId, OperationId, TenantId, Uuid};
use agentrun_publication::disk::DiskEncoder;
use agentrun_publication::store::PublicationStore;
use agentrun_publication::target::CopyRegistry;
use agentrun_publication::{
    ArtifactRow, Compression, DiskBase, DiskPlan, EncodeOrder, LayoutEntry, LocalDisk, MemoryImage,
    MemoryPlan, StepClass, Stop,
};
use parking_lot::Mutex;

/// The tenant of every fixture.
pub const TENANT: &str = "t0a1b2c3";
/// The page size.
pub const PAGE: u64 = 4096;
/// The pages of the fixture's guest.
pub const PAGES: u64 = 16;
/// The disk's size: 256 blocks.
pub const DISK: u64 = 1 << 20;

/// A new artifact of the fixture's tenant.
pub fn artifact() -> ArtifactId {
    ArtifactId::new(false, TenantId::parse(TENANT).unwrap(), Uuid::now_v7())
}

/// A new operation.
pub fn operation() -> OperationId {
    OperationId::from_uuid(Uuid::now_v7())
}

/// Writes a sealed delta `name` in `dir` over `parent`: each `(block, Some(byte))` a data block
/// filled with `byte`, each `(block, None)` an owned zero.
pub fn sealed_delta(
    dir: &Path,
    name: &str,
    parent_kind: ParentKind,
    parent: &str,
    size: u64,
    blocks: &[(u64, Option<u8>)],
) -> PathBuf {
    let header = DeltaHeader {
        size,
        sealed: false,
        parent_kind,
        parent_name: parent.to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::PageCache,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    };
    let path = dir.join(name);
    let file = agentrun_cow::file::create_delta(&path, &header).unwrap();
    let layout = header.layout();
    for (block, fill) in blocks {
        match fill {
            Some(byte) => {
                file.write_all_at(&[*byte; PAGE as usize], layout.block_offset(*block))
                    .unwrap();
                file.write_all_at(&[1], layout.map_offset() + block)
                    .unwrap();
            }
            None => file
                .write_all_at(&[2], layout.map_offset() + block)
                .unwrap(),
        }
    }
    let io = PositionalIo::new(file.try_clone().unwrap());
    agentrun_cow::file::seal_file(&file, &io).unwrap();
    path
}

/// A filesystem of two groups of 1,024 blocks of 4 KiB with 256 inodes of 256 bytes each: its
/// descriptors in block 1, its bitmaps in blocks 2 to 5, its inode tables from blocks 6 and 22.
/// The second group's inodes were never made.
pub fn ext4_filesystem() -> Vec<u8> {
    const BLOCK: usize = 4096;
    let put = |image: &mut [u8], at: usize, bytes: &[u8]| {
        image[at..at + bytes.len()].copy_from_slice(bytes);
    };
    let mut image = vec![0u8; 2048 * BLOCK];
    let sb = 1024;
    put(&mut image, sb + 0x04, &2048u32.to_le_bytes());
    put(&mut image, sb + 0x18, &2u32.to_le_bytes());
    put(&mut image, sb + 0x20, &1024u32.to_le_bytes());
    put(&mut image, sb + 0x28, &256u32.to_le_bytes());
    put(&mut image, sb + 0x38, &0xEF53u16.to_le_bytes());
    put(&mut image, sb + 0x4C, &1u32.to_le_bytes());
    put(&mut image, sb + 0x58, &256u16.to_le_bytes());
    put(&mut image, sb + 0x60, &0x80u32.to_le_bytes());
    put(&mut image, sb + 0x64, &0x400u32.to_le_bytes());
    put(&mut image, sb + 0xFE, &64u16.to_le_bytes());
    for (group, (blocks, inodes, table, flags, unused)) in
        [(2u32, 4u32, 6u32, 0u16, 224u16), (3, 5, 22, 1, 256)]
            .into_iter()
            .enumerate()
    {
        let at = BLOCK + group * 64;
        put(&mut image, at, &blocks.to_le_bytes());
        put(&mut image, at + 0x4, &inodes.to_le_bytes());
        put(&mut image, at + 0x8, &table.to_le_bytes());
        put(&mut image, at + 0x12, &flags.to_le_bytes());
        put(&mut image, at + 0x1C, &unused.to_le_bytes());
    }
    image
}

/// Writes an ext4-looking image of `size` bytes: a superblock of 4 KiB blocks, and each
/// `(block, byte)` filled.
pub fn ext4_image(path: &Path, size: u64, blocks: &[(u64, u8)]) {
    let file = File::create(path).unwrap();
    file.set_len(size).unwrap();
    let mut sb = [0u8; 1024];
    sb[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    sb[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    sb[0x60..0x64].copy_from_slice(&0x2u32.to_le_bytes());
    file.write_all_at(&sb, 1024).unwrap();
    for (block, byte) in blocks {
        file.write_all_at(&[*byte; PAGE as usize], block * PAGE)
            .unwrap();
    }
}

/// A page of the memory image: its index and fill byte.
pub const MEMORY_PAGES: [(u64, u8); 4] = [(0, 0x11), (3, 0x33), (7, 0x77), (15, 0xFF)];

/// A sealed checkpoint: its directory, the hold of its disk chain and the orders that publish it.
#[derive(Debug)]
pub struct Checkpoint {
    /// The artifact.
    pub artifact: ArtifactId,
    /// The operation that publishes it.
    pub operation: OperationId,
    /// The checkpoint directory.
    pub dir: PathBuf,
    /// The hold: the base image and the sealed deltas.
    pub hold: PathBuf,
    /// The deltas, newest first.
    pub deltas: Vec<PathBuf>,
    /// The base image.
    pub base: PathBuf,
    /// The artifact's row.
    pub row: ArtifactRow,
}

/// The chain that registers the image under `checkpoint`'s disk, encoded in a store of its own:
/// its document's file and its one layer.
pub fn template_of(root: &Path, checkpoint: &Checkpoint) -> (PathBuf, ObjectName) {
    let store = PublicationStore::open(&root.join("registrar")).unwrap();
    let stop = Stop::new();
    let template = DiskEncoder {
        store: &store,
        compression: Compression::Lz4,
        tenant: checkpoint.artifact.tenant(),
        producer: "agentrun-test 1",
        stop: &stop,
        reserve: 0,
    }
    .flat(&checkpoint.base, None)
    .unwrap();
    let document = root.join("template.json");
    fs::write(&document, template.document.bytes()).unwrap();
    (document, template.document.lowers[0].name)
}

impl Checkpoint {
    /// Lays a checkpoint out under `root`.
    pub fn new(root: &Path) -> Self {
        let artifact = artifact();
        let dir = root.join("snapshots").join(artifact.to_string());
        let hold = root.join("hold");
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::create_dir_all(&hold).unwrap();

        let memory = File::create(dir.join("memory.bin")).unwrap();
        memory.set_len(PAGES * PAGE).unwrap();
        for (page, byte) in MEMORY_PAGES {
            let mut bytes = vec![byte; PAGE as usize];
            bytes[0] = page as u8;
            memory.write_all_at(&bytes, page * PAGE).unwrap();
        }
        // A page written with zeros reads as zero all the same.
        memory
            .write_all_at(&[0u8; PAGE as usize], 5 * PAGE)
            .unwrap();
        fs::write(dir.join("vmstate.bin"), vec![0x5A; 8192]).unwrap();
        File::create(dir.join("drive-0.img"))
            .unwrap()
            .set_len(DISK)
            .unwrap();
        fs::write(dir.join("config/network-policy"), b"{\"rules\":[]}").unwrap();
        let manifest = format!(
            concat!(
                "{{\"schema_version\":4,\"state_path\":\"{d}/vmstate.bin\",",
                "\"memory_path\":\"{d}/memory.bin\",\"node_local\":{{\"layer\":\"x\"}},",
                "\"writable_rootfs\":{{\"file\":{{\"path\":\"{d}/drive-0.img\",\"size\":{s},",
                "\"node_local\":\"y\"}}}},\"elsewhere\":\"/var/lib/other\"}}"
            ),
            d = dir.display(),
            s = DISK
        );
        fs::write(dir.join("manifest.json"), manifest).unwrap();

        let base = hold.join("base.img");
        ext4_image(
            &base,
            DISK,
            &[(2, 0x02), (10, 0x10), (11, 0x11), (40, 0x40)],
        );
        let d0 = sealed_delta(
            &hold,
            "d0.cow",
            ParentKind::RawFile,
            "base.img",
            DISK,
            &[(10, Some(0xA0)), (12, Some(0xA2)), (20, None), (40, None)],
        );
        let d1 = sealed_delta(
            &hold,
            "d1.cow",
            ParentKind::SealedDelta,
            "d0.cow",
            DISK,
            &[
                (10, None),
                (11, Some(0xB1)),
                (30, Some(0xB3)),
                (31, Some(0xB4)),
            ],
        );

        let layout = [
            "config/network-policy",
            "drive-0.img",
            "manifest.json",
            "memory.bin",
            "vmstate.bin",
        ]
        .iter()
        .map(|name| LayoutEntry {
            name: (*name).to_owned(),
            size: fs::metadata(dir.join(name)).unwrap().len(),
            media_type: "application/octet-stream".to_owned(),
        })
        .collect();
        let row = ArtifactRow {
            kind: ArtifactKind::Snapshot,
            parent: None,
            template: "t0a1b2c3/python@3".to_owned(),
            agent_version: AgentVersion { major: 1, minor: 2 },
            checkpoint: dir.clone(),
            manifest_file: "manifest.json".to_owned(),
            layout,
            memory_chain: None,
            toolkits: None,
            image_reads: None,
        };
        Checkpoint {
            artifact,
            operation: operation(),
            dir,
            hold,
            deltas: vec![d1, d0],
            base,
            row,
        }
    }

    /// The memory plan: the image encoded as a seed.
    pub fn memory_plan(&self, compression: Compression) -> MemoryPlan {
        MemoryPlan::Encode {
            image: MemoryImage {
                image: "memory.bin".to_owned(),
                state: "vmstate.bin".to_owned(),
                page_size: PAGE,
                regions: vec![Region {
                    guest_base: 0,
                    len: PAGES * PAGE,
                }],
                backend: "firecracker".to_owned(),
                snapshot_format: "firecracker-14".to_owned(),
                cpu_template: "T2S".to_owned(),
                compression,
            },
            file: "memory.bin".to_owned(),
        }
    }

    /// The disk plan: the deltas over the base image.
    pub fn disk_plan(&self, compression: Compression) -> DiskPlan {
        DiskPlan::Local(LocalDisk {
            file: "drive-0.img".to_owned(),
            base: DiskBase::Image(self.base.clone()),
            deltas: self.deltas.clone(),
            compression,
            content_names: false,
            recorded: None,
            derived_from: None,
            shared: None,
        })
    }

    /// The `encode` order of the checkpoint.
    pub fn encode_order(&self, compression: Compression) -> EncodeOrder {
        EncodeOrder {
            artifact_id: self.artifact,
            operation_id: self.operation,
            artifact: Some(self.row.clone()),
            memory: Some(self.memory_plan(compression)),
            disk: Some(self.disk_plan(compression)),
            written_drives: vec![0],
            tools: None,
            class: StepClass::Background,
        }
    }

    /// The disk the chain assembles, block by block, as the node's own chain reads it.
    pub fn disk_bytes(&self) -> Vec<u8> {
        let chain = agentrun_chains::DiskChain::from_head(&self.hold, "d1.cow").unwrap();
        let reader = agentrun_chains::ChainReader::open(&chain, &self.base).unwrap();
        let mut out = vec![0u8; DISK as usize];
        reader.read(0, &mut out).unwrap();
        out
    }

    /// The memory image's bytes.
    pub fn memory_bytes(&self) -> Vec<u8> {
        fs::read(self.dir.join("memory.bin")).unwrap()
    }
}

/// A cell's record of present copies, in memory; counts its calls.
#[derive(Debug, Default)]
pub struct Registry {
    /// The present copy of each name.
    pub present: Mutex<BTreeMap<ObjectName, CopyId>>,
    /// The calls answered.
    pub calls: AtomicUsize,
    /// Whether the cell answers no lookup.
    pub unreachable: std::sync::atomic::AtomicBool,
    /// The name of the thread that asked last.
    pub asked_on: Mutex<String>,
}

impl Registry {
    /// Records `copy` of `name` as present.
    pub fn insert(&self, name: ObjectName, copy: CopyId) {
        self.present.lock().insert(name, copy);
    }

    /// Forgets the present copy of `name` (it was condemned).
    pub fn condemn(&self, name: &ObjectName) {
        self.present.lock().remove(name);
    }
}

impl CopyRegistry for Registry {
    async fn present(
        &self,
        _origin: &str,
        names: &[ObjectName],
    ) -> Result<Vec<Option<CopyId>>, BoxError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.asked_on.lock() = std::thread::current().name().unwrap_or("").to_owned();
        if self.unreachable.load(Ordering::SeqCst) {
            return Err(BoxError::new(agentrun_origin::OriginError::Timeout {
                what: "a lookup of present copies",
                after: std::time::Duration::from_secs(5),
                location: snafu::location!(),
            }));
        }
        let present = self.present.lock();
        Ok(names
            .iter()
            .map(|name| present.get(name).copied())
            .collect())
    }
}

/// The disk a chain document assembles, read through the layer codec's chain reader, each
/// layer's object fetched whole by `fetch`.
pub fn read_disk(
    document: &agentrun_artifact_format::DiskChainDocument,
    fetch: &dyn Fn(&ObjectName) -> Vec<u8>,
) -> Vec<u8> {
    let sources: Vec<Vec<u8>> = document.lowers.iter().map(|l| fetch(&l.name)).collect();
    let reader = agentrun_layer_codec::ChainReader::open(document, sources).unwrap();
    let mut out = vec![0u8; document.virtual_size as usize];
    let mut scratch = agentrun_layer_codec::ReadScratch::new();
    reader.read(0, &mut out, &mut scratch).unwrap();
    out
}

/// The memory image a chain document realizes, page by page from the newest generation that
/// owns each page, each object fetched whole by `fetch`.
pub fn read_memory(
    document: &agentrun_artifact_format::MemoryChainDocument,
    fetch: &dyn Fn(&ObjectName) -> Vec<u8>,
) -> Vec<u8> {
    use agentrun_artifact_format::{GenerationBitmap, GenerationData};
    let pages = document.total_pages();
    let mut out = vec![0u8; (pages * PAGE) as usize];
    let mut done = vec![false; pages as usize];
    for generation in document.generations.iter().rev() {
        let owned = GenerationBitmap::decode(&fetch(&generation.owned.name), pages).unwrap();
        let zero = GenerationBitmap::decode(&fetch(&generation.zero.name), pages).unwrap();
        assert_eq!(owned.count_ones(), generation.owned_pages);
        assert_eq!(zero.count_ones(), generation.zero_pages);
        let data: Vec<u8> = match &generation.data {
            GenerationData::Empty => Vec::new(),
            GenerationData::Raw { object } => fetch(&object.name),
            GenerationData::Zfile { object, index, .. } => {
                let bytes = fetch(&object.name);
                let zfile = agentrun_layer_codec::ZFile::from_frame_index(
                    &fetch(&index.name),
                    bytes.len() as u64,
                )
                .unwrap();
                let mut decoded = vec![0u8; zfile.original_size() as usize];
                let mut scratch = agentrun_layer_codec::ReadScratch::new();
                zfile
                    .read_at(&bytes, 0, &mut decoded, &mut scratch)
                    .unwrap();
                decoded
            }
        };
        let mut rank = 0usize;
        for page in owned.iter_ones() {
            if zero.get(page) {
                if !done[page as usize] {
                    done[page as usize] = true;
                }
                continue;
            }
            if !done[page as usize] {
                let at = page as usize * PAGE as usize;
                let from = rank * PAGE as usize;
                out[at..at + PAGE as usize].copy_from_slice(&data[from..from + PAGE as usize]);
                done[page as usize] = true;
            }
            rank += 1;
        }
    }
    out
}

/// Fetches objects from a publication store.
pub fn from_store(
    store: &agentrun_publication::store::PublicationStore,
) -> impl Fn(&ObjectName) -> Vec<u8> + '_ {
    move |name| fs::read(store.object_path(name)).unwrap()
}
