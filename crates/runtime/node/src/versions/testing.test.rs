//! What the tests of the version store share: one drive with the real copy-on-write engine over
//! a small base, cut by cut, and the takes of its cuts.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use agentrun_chains::cut::{BaseSource, Cut, Drive, DriveUpdater, Served};
use agentrun_chains::versions::{VersionSource, base_identity};
use agentrun_chains::{
    ChainReader, DataDirectory, DeltaRoot, DiskChain, WriterOptions, lay_out_version,
};
use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions};
use agentrun_error::BoxError;
use agentrun_identity::{DiskVersionId, SandboxId, Uuid};

use super::record::Disk;
use super::store::{CheckedOut, Policy, Take, TakeCut, VersionStore};

pub(crate) const BLOCK: u64 = 4096;

/// The engine of the one drive.
pub(crate) struct Engine {
    pub(crate) engine: CowEngine,
    serving: PathBuf,
}

impl DriveUpdater for Engine {
    fn update(&mut self, update: &DriveUpdate) -> Result<(), BoxError> {
        match update {
            DriveUpdate::Seal => self.engine.seal(),
            DriveUpdate::Unseal => self.engine.unseal(),
            DriveUpdate::Switch { child } => self.engine.switch_to(child).inspect(|()| {
                self.serving = child.clone();
            }),
        }
        .map_err(BoxError::new)
    }

    fn serves(&mut self, file: &Path) -> Served {
        use std::os::unix::fs::MetadataExt;
        let inode = |path: &Path| fs::metadata(path).map(|m| m.ino()).ok();
        if inode(&self.serving) == inode(file) {
            Served::Yes
        } else {
            Served::No
        }
    }
}

/// A node's delta root with one running drive over a base of holes.
pub(crate) struct Bench {
    _dir: tempfile::TempDir,
    pub(crate) root: DeltaRoot,
    pub(crate) base: PathBuf,
    pub(crate) drive: Drive,
    pub(crate) engine: Engine,
    pub(crate) blocks: u64,
    cuts: u64,
}

pub(crate) fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

pub(crate) fn new_id() -> DiskVersionId {
    DiskVersionId::new(sandbox(), Uuid::now_v7())
}

impl Bench {
    pub(crate) fn new(blocks: u64) -> Self {
        let dir = crate::testing::extent_dir("versions-");
        let data = DataDirectory::open(&dir.path().join("data")).unwrap();
        let root = data.delta_root().unwrap();
        let base = dir.path().join("base.img");
        File::create(&base)
            .unwrap()
            .set_len(blocks * BLOCK)
            .unwrap();
        let run = dir.path().join("run");
        fs::create_dir(&run).unwrap();
        let drive = Drive::new(root.vm("vm").unwrap(), 0, &run.join("vm-0"));
        drive
            .create(
                BaseSource::File(&base),
                blocks * BLOCK,
                WriterOptions {
                    allocate_ahead: 0,
                    ..WriterOptions::default()
                },
            )
            .unwrap();
        let engine = Engine {
            engine: CowEngine::open(drive.link(), EngineOptions::default()).unwrap(),
            serving: fs::canonicalize(drive.link()).unwrap(),
        };
        Bench {
            _dir: dir,
            root,
            base,
            drive,
            engine,
            blocks,
            cuts: 0,
        }
    }

    /// The store of the bench's sandbox, made if absent.
    pub(crate) fn store(&self, policy: Policy) -> VersionStore {
        VersionStore::open(&self.root, sandbox(), policy, true)
            .unwrap()
            .unwrap()
    }

    /// The guest writes `count` blocks of `byte` from `block` on.
    pub(crate) fn write(&mut self, block: u64, count: u64, byte: u8) {
        self.engine
            .engine
            .write(block * BLOCK, &vec![byte; (count * BLOCK) as usize])
            .unwrap();
    }

    /// The guest discards `count` blocks from `block` on.
    pub(crate) fn discard(&mut self, block: u64, count: u64) {
        self.engine
            .engine
            .discard(block * BLOCK, count * BLOCK)
            .unwrap();
    }

    /// What the guest's disk reads.
    pub(crate) fn read(&mut self) -> Vec<u8> {
        let mut bytes = vec![0u8; (self.blocks * BLOCK) as usize];
        self.engine.engine.read(0, &mut bytes).unwrap();
        bytes
    }

    /// Cuts the drive. Answers the name of the sealed file.
    pub(crate) fn cut(&mut self) -> String {
        let name = format!("cut{:04}.d0.cow", self.cuts);
        // Each cut after the first makes its writer look the names below its parent up again.
        agentrun_chains::capture::ensure_parent_index(&self.drive).unwrap();
        Cut::run(&self.drive, &name, self.cuts > 0, &mut self.engine).unwrap();
        self.cuts += 1;
        name
    }

    /// The take of the data disk at the cut `head`, by a call of the tenant.
    pub(crate) fn take<'a>(&'a self, head: &'a str, now_ms: u64) -> Take<'a> {
        let cut = TakeCut {
            dir: self.drive.vm().path(),
            head,
            size_bytes: self.blocks * BLOCK,
            base: base_identity(&self.base).unwrap(),
            base_file: Some(&self.base),
            readers: 0,
            began_as_version: false,
        };
        Take {
            id: new_id(),
            cuts: BTreeMap::from([(Disk::Data, cut)]),
            source: VersionSource::Call,
            labels: BTreeMap::new(),
            keep: false,
            expires_at_ms: None,
            durable: false,
            now_ms,
        }
    }

    /// Writes one block, cuts and takes: one version whose content is all its own.
    pub(crate) fn version(
        &mut self,
        store: &mut VersionStore,
        block: u64,
        byte: u8,
    ) -> DiskVersionId {
        self.write(block, 1, byte);
        let head = self.cut();
        let now = store.next_sequence() * 1_000;
        store.take(&self.take(&head, now)).unwrap().id
    }

    /// What the version `id` of `store` reads.
    pub(crate) fn read_version(&self, store: &VersionStore, id: DiskVersionId) -> Vec<u8> {
        let head = &store.version(id).unwrap().cuts[&Disk::Data].head;
        let chain = DiskChain::from_head(store.dir().path(), head).unwrap();
        let reader = ChainReader::open(&chain, &store.dir().file("data.base")).unwrap();
        let mut bytes = vec![0u8; reader.size() as usize];
        reader.read(0, &mut bytes).unwrap();
        bytes
    }

    /// Starts a VM named `vm` from a held version: its drive and its engine.
    pub(crate) fn start_from(&self, vm: &str, held: &CheckedOut) -> (Drive, Engine) {
        let run = self.root.path().join(format!("{vm}-0"));
        let drive = Drive::new(self.root.vm(vm).unwrap(), 0, &run);
        lay_out_version(
            &held.hold,
            &held.head,
            &drive,
            BaseSource::File(&self.base),
            WriterOptions {
                allocate_ahead: 0,
                ..WriterOptions::default()
            },
        )
        .unwrap();
        let engine = Engine {
            engine: CowEngine::open(drive.link(), EngineOptions::default()).unwrap(),
            serving: fs::canonicalize(drive.link()).unwrap(),
        };
        (drive, engine)
    }

    /// Whether `merging/` holds nothing.
    pub(crate) fn merging_is_empty(&self) -> bool {
        fs::read_dir(self.root.merging()).unwrap().next().is_none()
    }
}

/// The bench's running VM, which stands on what its store folds.
pub(crate) struct Running<'a>(pub(crate) &'a Bench);

impl super::compact::Placement for Running<'_> {
    type Guard = ();

    fn lock_sandbox(&self) -> Option<()> {
        Some(())
    }

    fn placed(&self, _guard: &(), store: &VersionStore, disk: Disk) {
        if let (Some(head), Some(cut)) = (store.head(disk), store.newest_cut(disk)) {
            agentrun_chains::versions::stand_on_store(&self.0.drive, store.dir(), head, cut)
                .unwrap();
        }
    }

    fn settled(&self, guard: &(), store: &VersionStore) {
        self.placed(guard, store, Disk::Data);
        let cuts: Vec<&str> = store.newest_cut(Disk::Data).into_iter().collect();
        let gone = agentrun_chains::versions::release_replaced(
            self.0.drive.vm(),
            &self.0.root.merging(),
            &cuts,
        )
        .unwrap();
        super::store::unlink(gone);
    }
}

/// The delta files of `store`'s directory.
pub(crate) fn deltas(store: &VersionStore) -> Vec<String> {
    store
        .dir()
        .names()
        .unwrap()
        .into_iter()
        .filter(|name| name.ends_with(".cow"))
        .collect()
}

impl Engine {
    /// The engine over the writer that `drive` points at.
    pub(crate) fn open(drive: &Drive) -> Self {
        Engine {
            engine: CowEngine::open(drive.link(), EngineOptions::default()).unwrap(),
            serving: fs::canonicalize(drive.link()).unwrap(),
        }
    }

    /// What the engine's disk reads.
    pub(crate) fn read_all(&mut self) -> Vec<u8> {
        let mut bytes = vec![0u8; self.engine.size() as usize];
        self.engine.read(0, &mut bytes).unwrap();
        bytes
    }
}
