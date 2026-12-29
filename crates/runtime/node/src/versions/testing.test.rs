//! What the tests of the version store share: one drive with the real copy-on-write engine over
//! a small base, cut by cut, and the takes of its cuts.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_chains::cut::{BaseSource, Cut, Drive, DriveUpdater, Served};
use agentrun_chains::versions::{VersionSource, base_identity};
use agentrun_chains::{
    ChainReader, DataDirectory, DeltaRoot, DiskChain, WriterOptions, lay_out_version,
};
use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions};
use agentrun_error::BoxError;
use agentrun_identity::{CopyId, DiskVersionId, ObjectDigest, SandboxId, Uuid};
use agentrun_publication::{Compression, Stop};
use parking_lot::Mutex;

use super::record::{Disk, VersionRecord};
use super::report::{ListChange, REPORT_ROWS, RosterPage, VersionIndex};
use super::store::{CheckedOut, Policy, Take, TakeCut, VersionStore};
use super::turn::{
    CommitAnswer, Room, SendRefused, Uploader, VersionAuthority, VersionCommit, VersionOrigin,
};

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

/// The `n`th version of the sandbox, for a test that needs IDs and no versions.
pub(crate) fn version_id(n: u8) -> DiskVersionId {
    let mut bytes = [0u8; 16];
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes[15] = n;
    DiskVersionId::new(sandbox(), Uuid::from_bytes(bytes))
}

pub(crate) fn new_id() -> DiskVersionId {
    DiskVersionId::new(sandbox(), Uuid::now_v7())
}

/// Another sandbox, for a test of several stores.
pub(crate) fn sandbox_of(n: u8) -> SandboxId {
    let text = format!("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7x{n}");
    SandboxId::parse(&text).unwrap()
}

impl Bench {
    pub(crate) fn new(blocks: u64) -> Self {
        Self::allocating(blocks, 0)
    }

    /// A drive whose writers allocate 32 KiB at a first write, as those of a guest do. Its one test
    /// needs Linux: only there a hole can be punched in a file that is written.
    #[cfg(target_os = "linux")]
    pub(crate) fn with_chunks(blocks: u64) -> Self {
        Self::allocating(blocks, WriterOptions::default().allocate_ahead)
    }

    fn allocating(blocks: u64, allocate_ahead: u8) -> Self {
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
            .create_versioned(
                &base,
                blocks * BLOCK,
                WriterOptions {
                    allocate_ahead,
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

/// Lets this process write the sealed files of `store`. A node runs as user 0, whom their mode
/// does not stop; a test is somebody else.
pub(crate) fn as_the_node(store: &VersionStore) {
    use std::os::unix::fs::PermissionsExt;
    for name in deltas(store) {
        let file = store.dir().file(&name);
        fs::set_permissions(file, fs::Permissions::from_mode(0o640)).unwrap();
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

/// What the control store says to a commit in place of what it would say.
#[derive(Debug)]
pub(crate) enum Says {
    /// Nothing, and the commit was not applied.
    Nothing,
    /// Nothing, though the commit was applied.
    Lost,
    /// This.
    Answer(CommitAnswer),
}

/// A record of a durable version, as the cell has it.
#[derive(Clone, Debug)]
pub(crate) struct Recorded {
    pub(crate) version: VersionRecord,
    pub(crate) document: ObjectDigest,
    pub(crate) copies: BTreeMap<String, CopyId>,
}

/// A cell and its origin, as an upload sees them.
#[derive(Debug, Default)]
pub(crate) struct Far {
    pub(crate) now_ms: AtomicU64,
    /// The objects at the origin, by their keys.
    pub(crate) objects: Mutex<BTreeMap<String, Vec<u8>>>,
    /// The copies that the control store knows, by their objects' names.
    pub(crate) present: Mutex<BTreeMap<String, CopyId>>,
    pub(crate) records: Mutex<BTreeMap<DiskVersionId, Recorded>>,
    pub(crate) deleted: Mutex<BTreeSet<DiskVersionId>>,
    /// What the next commits are answered: those with their objects sent, and the questions.
    pub(crate) says: Mutex<VecDeque<Says>>,
    pub(crate) says_first: Mutex<VecDeque<CommitAnswer>>,
    /// Whether the origin answers no send, and why.
    pub(crate) away: Mutex<Option<SendRefused>>,
    /// Each commit: whether its objects were sent, and until when it is good.
    pub(crate) commits: Mutex<Vec<(bool, u64)>>,
    pub(crate) let_go: Mutex<Vec<String>>,
    pub(crate) full: Mutex<bool>,
    /// The bytes that were sent.
    pub(crate) sent_bytes: AtomicU64,
}

impl VersionAuthority for Far {
    fn available(&self) -> bool {
        true
    }

    fn commit(&self, commit: &VersionCommit<'_>) -> Result<CommitAnswer, BoxError> {
        self.commits.lock().push((commit.sent, commit.not_after_ms));
        let nothing = || {
            BoxError::new(crate::error::EngineError::invalid(
                "the cell does not answer",
            ))
        };
        if commit.sent {
            match self.says.lock().pop_front() {
                Some(Says::Nothing) => return Err(nothing()),
                Some(Says::Answer(answer)) => return Ok(answer),
                Some(Says::Lost) => {
                    self.apply(commit);
                    return Err(nothing());
                }
                None => {}
            }
        } else if let Some(answer) = self.says_first.lock().pop_front() {
            return Ok(answer);
        }
        Ok(self.apply(commit))
    }

    fn present(
        &self,
        names: &[agentrun_artifact_format::ObjectName],
    ) -> Result<Vec<Option<CopyId>>, BoxError> {
        let present = self.present.lock();
        Ok(names
            .iter()
            .map(|name| present.get(&name.to_string()).copied())
            .collect())
    }
}

impl Far {
    fn apply(&self, commit: &VersionCommit<'_>) -> CommitAnswer {
        let id = commit.version.id;
        if self.deleted.lock().contains(&id) {
            return CommitAnswer::Deleted;
        }
        let mut records = self.records.lock();
        if let Some(recorded) = records.get(&id) {
            return CommitAnswer::Committed {
                document: recorded.document,
            };
        }
        assert_eq!(commit.objects.len(), {
            let names: BTreeSet<String> =
                commit.objects.iter().map(|o| o.name.to_string()).collect();
            names.len()
        });
        if !commit.sent {
            assert!(commit.objects.iter().all(|o| o.copy.is_none() && !o.new));
            return CommitAnswer::Fits;
        }
        let mut copies = BTreeMap::new();
        let mut present = self.present.lock();
        for object in &commit.objects {
            let copy = object.copy.expect("a sent object names its copy");
            let name = object.name.to_string();
            let key = format!("objects/{name}.{copy}");
            let bytes = self.objects.lock().get(&key).map(Vec::len);
            assert_eq!(bytes, Some(object.bytes as usize), "{name} was sent");
            assert_eq!(object.new, present.get(&name) != Some(&copy), "{name}");
            present.insert(name.clone(), copy);
            copies.insert(name, copy);
        }
        records.insert(
            id,
            Recorded {
                version: commit.version.clone(),
                document: commit.document,
                copies,
            },
        );
        CommitAnswer::Committed {
            document: commit.document,
        }
    }

    /// The disk of a recorded version, read by one that has nothing of its node.
    pub(crate) fn read(&self, id: DiskVersionId) -> Vec<u8> {
        self.read_at(id, 0, None)
    }

    /// `len` bytes of it at `offset`; all of them without a length.
    pub(crate) fn read_at(&self, id: DiskVersionId, offset: u64, len: Option<usize>) -> Vec<u8> {
        let recorded = self.records.lock()[&id].clone();
        let objects = self.objects.lock();
        let fetch = |name: &str| {
            let copy = recorded.copies.get(name);
            let copy = copy.unwrap_or_else(|| panic!("the record of {id} holds no {name}"));
            objects[&format!("objects/{name}.{copy}")].clone()
        };
        let document = fetch(&recorded.document.to_string());
        let document = agentrun_artifact_format::DiskChainDocument::decode(&document).unwrap();
        let layers: Vec<Vec<u8>> = document
            .lowers
            .iter()
            .map(|layer| fetch(&layer.name.to_string()))
            .collect();
        let reader = agentrun_layer_codec::ChainReader::open(&document, layers).unwrap();
        let mut bytes = vec![0u8; len.unwrap_or(document.virtual_size as usize)];
        let mut scratch = agentrun_layer_codec::ReadScratch::new();
        reader.read(offset, &mut bytes, &mut scratch).unwrap();
        bytes
    }

    /// The layers of the chain that the record of `id` names.
    pub(crate) fn depth(&self, id: DiskVersionId) -> usize {
        self.records.lock()[&id].copies.len() - 1
    }

    /// Runs `turn` with what a node's uploads have.
    pub(crate) fn with<T>(&self, stop: &Stop, turn: impl FnOnce(&Uploader<'_>) -> T) -> T {
        turn(&Uploader {
            cell: self,
            origin: self,
            room: self,
            now_ms: &|| self.now_ms.load(Ordering::SeqCst),
            producer: "agentrun-test 1",
            compression: Compression::Lz4,
            stop,
            began: &|_| {},
        })
    }
}

impl VersionOrigin for Far {
    fn send(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        _digest: &str,
        _bound: Duration,
    ) -> Result<(), SendRefused> {
        if let Some(refused) = self.away.lock().clone() {
            return Err(refused);
        }
        let bytes = fs::read(path).unwrap();
        assert_eq!(bytes.len() as u64, size);
        self.sent_bytes.fetch_add(size, Ordering::SeqCst);
        assert!(self.objects.lock().insert(key.to_owned(), bytes).is_none());
        Ok(())
    }

    fn let_go(&self, keys: &[String]) {
        self.let_go.lock().extend_from_slice(keys);
    }
}

impl Room for Far {
    fn hold<'a>(&'a self, dir: &Path, _bytes: u64) -> Option<Box<dyn std::fmt::Debug + 'a>> {
        assert!(dir.is_dir());
        (!*self.full.lock()).then(|| Box::new(()) as _)
    }
}

/// A list as the cell has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListRow {
    pub(crate) digest: String,
    pub(crate) versions: BTreeMap<DiskVersionId, VersionRecord>,
    pub(crate) ended: BTreeMap<DiskVersionId, u64>,
    pub(crate) dropped: usize,
    pub(crate) open: bool,
}

/// What happens to the next call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NextCall {
    /// It never arrives.
    Lost,
    /// It is applied, and nobody hears of it.
    Unheard,
}

/// A cell that applies a report as the control store does.
#[derive(Default)]
pub(crate) struct ListsCell {
    pub(crate) rows: Mutex<BTreeMap<SandboxId, ListRow>>,
    pub(crate) fates: Mutex<VecDeque<NextCall>>,
    pub(crate) calls: Mutex<Vec<String>>,
    pub(crate) away: AtomicBool,
}

fn no_answer() -> BoxError {
    BoxError::new(crate::error::EngineError::invalid("no answer"))
}

impl VersionIndex for ListsCell {
    fn available(&self) -> bool {
        true
    }

    fn ready(&self) -> bool {
        !self.away.load(Ordering::SeqCst)
    }

    fn report(&self, changes: &[(SandboxId, ListChange)]) -> Result<Vec<SandboxId>, BoxError> {
        let named = |c: &ListChange| c.versions.len() + c.ended.len() + c.dropped.len();
        let rows: usize = changes.iter().map(|(_, change)| 1 + named(change)).sum();
        assert!((1..=REPORT_ROWS).contains(&rows), "{rows} rows");
        self.calls.lock().push(format!("report {rows}"));
        let fate = self.fates.lock().pop_front();
        if fate == Some(NextCall::Lost) {
            return Err(no_answer());
        }
        let mut whole = Vec::new();
        for (sandbox, change) in changes {
            let mut rows = self.rows.lock();
            let row = rows.entry(*sandbox).or_default();
            assert!(change.size_bytes > 0);
            if change.gone {
                row.open = false;
                continue;
            }
            if row.open && row.digest == change.digest {
                // What came and went before a report is in no digest.
                for ended in &change.ended {
                    row.ended.insert(ended.record.id, ended.ended_at_ms);
                }
                continue;
            }
            match &change.base {
                None => {
                    row.versions.clear();
                }
                Some(base) if row.open && row.digest == *base => {}
                Some(_) => {
                    whole.push(*sandbox);
                    continue;
                }
            }
            row.open = true;
            row.digest.clone_from(&change.digest);
            for version in &change.versions {
                row.versions.insert(version.id, version.clone());
            }
            for ended in &change.ended {
                row.versions.remove(&ended.record.id);
                row.ended.insert(ended.record.id, ended.ended_at_ms);
            }
            for dropped in &change.dropped {
                row.dropped += usize::from(row.versions.remove(dropped).is_some());
            }
        }
        if fate == Some(NextCall::Unheard) {
            return Err(no_answer());
        }
        Ok(whole)
    }

    fn roster(&self, page: &RosterPage) -> Result<Vec<SandboxId>, BoxError> {
        self.calls
            .lock()
            .push(format!("roster {}", page.disks.len()));
        if self.fates.lock().pop_front().is_some() {
            return Err(no_answer());
        }
        let mut rows = self.rows.lock();
        let within = |id: &SandboxId| {
            let id = id.to_string();
            page.after.is_none_or(|after| id > after.to_string())
                && page.upto.is_none_or(|upto| id <= upto.to_string())
        };
        let named: BTreeSet<SandboxId> = page.disks.iter().map(|(id, _)| *id).collect();
        assert!(named.iter().all(within));
        for (id, row) in rows.iter_mut() {
            row.open &= !within(id) || named.contains(id);
        }
        let differs = |(id, digest): &&(SandboxId, String)| {
            !rows
                .get(id)
                .is_some_and(|row| row.open && row.digest == *digest)
        };
        Ok(page
            .disks
            .iter()
            .filter(differs)
            .map(|(id, _)| *id)
            .collect())
    }
}

impl ListsCell {
    pub(crate) fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock())
    }

    pub(crate) fn row(&self, of: SandboxId) -> ListRow {
        self.rows.lock().get(&of).cloned().unwrap_or_default()
    }
}
