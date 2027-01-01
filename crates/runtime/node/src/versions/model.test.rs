//! The model of the version store: the real copy-on-write engine over small disks, a random
//! series of writes, takes, deletes, clones, restarts and pauses, and beside it a plain array
//! of bytes for each disk, each version and each clone. Versions of the data disk go to an
//! origin too, whose copy is read by one that has nothing of the node. A failure prints its seed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use agentrun_chains::capture::ensure_parent_index;
use agentrun_chains::cut::{BaseSource, Cut, Drive};
use agentrun_chains::fold::{FoldWindow, fold_window};
use agentrun_chains::names::index_name;
use agentrun_chains::versions::{
    Counted, SourceRules, VersionSource, base_identity, release_replaced, stand_on_store,
};
use agentrun_chains::{ChainReader, DataDirectory, DeltaRoot, DiskChain, WriterOptions};
use agentrun_identity::DiskVersionId;
use parking_lot::Mutex;

use super::compact::{Placement, compact};
use super::record::Disk;
use super::store::{Policy, Take, TakeCut, VersionStore, unlink};
use super::testing::{BLOCK, Engine, Far, Says, as_the_node, deltas, new_id, sandbox};
use super::turn::{Ended, SendRefused, UploadState};

const BLOCKS: u64 = 512;

/// How often the sizes of the files are read again where two looks at them differ.
const LOOKS: usize = 20;
const DISK: usize = (BLOCKS * BLOCK) as usize;
const MOST_FILES: usize = 28;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound.max(1)
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// One disk of the guest: its drive, its engine while the guest runs, and what it holds.
struct Side {
    disk: Disk,
    drive: Drive,
    engine: Option<Engine>,
    base: PathBuf,
    mirror: Vec<u8>,
    cut_once: bool,
}

/// A VM started from a version, and what its disk read then.
struct Started {
    engine: Engine,
    bytes: Vec<u8>,
}

/// A way to break the store, to prove that the model sees it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// At this step one file loses a count.
    MissCount(u64),
    /// At this step a file of the newest chain is put under the name of the file above it.
    WrongName(u64),
}

#[derive(Default, Debug)]
struct Stats {
    takes: usize,
    refused: usize,
    by_rules: usize,
    for_room: usize,
    folds: usize,
    deleted: usize,
    clones: usize,
    opened: usize,
    paused: usize,
    compared: usize,
    uploaded: usize,
    joined: usize,
    let_go: usize,
    given_back: u64,
}

impl std::ops::AddAssign<&Stats> for Stats {
    fn add_assign(&mut self, other: &Stats) {
        self.takes += other.takes;
        self.refused += other.refused;
        self.by_rules += other.by_rules;
        self.for_room += other.for_room;
        self.folds += other.folds;
        self.deleted += other.deleted;
        self.clones += other.clones;
        self.opened += other.opened;
        self.paused += other.paused;
        self.compared += other.compared;
        self.uploaded += other.uploaded;
        self.joined += other.joined;
        self.let_go += other.let_go;
        self.given_back += other.given_back;
    }
}

/// The running VM over the store.
struct Vm<'a> {
    sides: &'a [Side],
    merging: PathBuf,
}

impl Vm<'_> {
    fn stand(&self, store: &VersionStore, disk: Disk) {
        let Some(side) = self.sides.iter().find(|side| side.disk == disk) else {
            return;
        };
        // A process that has not cut the disk yet leaves the VM's directory alone.
        if let (Some(head), Some(cut)) = (store.head(disk), store.newest_cut(disk)) {
            stand_on_store(&side.drive, store.dir(), head, cut).unwrap();
        }
    }
}

impl Placement for Vm<'_> {
    type Guard = ();

    fn lock_sandbox(&self) -> Option<()> {
        Some(())
    }

    fn placed(&self, _guard: &(), store: &VersionStore, disk: Disk) {
        self.stand(store, disk);
    }

    fn settled(&self, _guard: &(), store: &VersionStore) {
        for disk in Disk::ALL {
            self.stand(store, disk);
        }
        let cuts: Vec<&str> = Disk::ALL
            .iter()
            .filter_map(|disk| store.newest_cut(*disk))
            .collect();
        if let Some(side) = self.sides.first() {
            unlink(release_replaced(side.drive.vm(), &self.merging, &cuts).unwrap());
        }
    }
}

struct Model {
    _dir: tempfile::TempDir,
    root: DeltaRoot,
    sides: Vec<Side>,
    store: Mutex<VersionStore>,
    policy: Policy,
    rng: Rng,
    step: u64,
    cuts: u64,
    versions: BTreeMap<DiskVersionId, BTreeMap<Disk, Vec<u8>>>,
    started: Vec<Started>,
    sequences: BTreeSet<u64>,
    far: Far,
    uploads: UploadState,
    /// What the versions at the origin hold, those too that their node has dropped.
    safe: BTreeMap<DiskVersionId, Vec<u8>>,
    fault: Fault,
    stats: Stats,
}

impl Model {
    /// `rules` chooses what holds the versions: 1 a count, 2 a small space, else nothing.
    fn new(seed: u64, rules: u64, disks: &[Disk], fault: Fault) -> Self {
        let mut rng = Rng(seed | 1);
        let dir = crate::testing::extent_dir("versions-model-");
        let data = DataDirectory::open(&dir.path().join("data")).unwrap();
        let root = data.delta_root().unwrap();
        let run = dir.path().join("run");
        fs::create_dir(&run).unwrap();
        let mut sides = Vec::new();
        for (index, disk) in disks.iter().enumerate() {
            let base = dir.path().join(format!("{}.img", disk.name()));
            File::create(&base)
                .unwrap()
                .set_len(BLOCKS * BLOCK)
                .unwrap();
            let link = run.join(format!("vm-{index}"));
            let drive = Drive::new(root.vm("vm").unwrap(), index as u32, &link);
            // Each disk has the base name that every VM gives it.
            match disk {
                Disk::Root => {
                    drive.create_versioned_root(&base, BLOCKS * BLOCK, WriterOptions::default())
                }
                Disk::Data => {
                    drive.create_versioned(&base, BLOCKS * BLOCK, WriterOptions::default())
                }
            }
            .unwrap();
            let engine = Some(Engine::open(&drive));
            sides.push(Side {
                disk: *disk,
                drive,
                engine,
                base,
                mirror: vec![0u8; DISK],
                cut_once: false,
            });
        }
        let policy = match rules {
            1 => Policy {
                call: SourceRules {
                    last: Some(1 + rng.below(20) as u32),
                    within_ms: None,
                },
                ..Policy::default()
            },
            2 => Policy {
                max_bytes: (48 + rng.below(64)) * BLOCK,
                ..Policy::default()
            },
            _ => Policy::default(),
        };
        let store = VersionStore::open(&root, sandbox(), policy, true)
            .unwrap()
            .unwrap();
        Model {
            _dir: dir,
            root,
            sides,
            store: Mutex::new(store),
            policy,
            rng,
            step: 0,
            cuts: 0,
            versions: BTreeMap::new(),
            started: Vec::new(),
            sequences: BTreeSet::new(),
            far: Far::default(),
            uploads: UploadState::default(),
            safe: BTreeMap::new(),
            fault,
            stats: Stats::default(),
        }
    }

    /// The guest writes to the disk at `place`: data, zeros or a discard.
    fn write(&mut self, place: usize) {
        let count = 1 + self.rng.below(8);
        let block = self.rng.below(BLOCKS - count + 1);
        let (at, len) = ((block * BLOCK) as usize, (count * BLOCK) as usize);
        let kind = if self.rng.one_in(5) {
            1 + self.rng.below(2)
        } else {
            0
        };
        let byte = 1 + self.rng.below(255) as u8;
        let side = &mut self.sides[place];
        let Some(engine) = side.engine.as_mut() else {
            return;
        };
        match kind {
            0 => {
                engine.engine.write(at as u64, &vec![byte; len]).unwrap();
                side.mirror[at..at + len].fill(byte);
            }
            1 => {
                engine.engine.write(at as u64, &vec![0u8; len]).unwrap();
                side.mirror[at..at + len].fill(0);
            }
            _ => {
                engine.engine.discard(at as u64, len as u64).unwrap();
                side.mirror[at..at + len].fill(0);
            }
        }
    }

    /// Cuts the disks at `places` and records one version of them, unless the store refuses.
    fn take(&mut self, places: &[usize]) {
        if self.store.lock().check_room().is_err() {
            // The tenant's way out of a refusal: delete a version.
            self.stats.refused += 1;
            self.delete();
            return;
        }
        let mut heads = Vec::new();
        for place in places {
            let side = &mut self.sides[*place];
            let name = format!("s{:05}.d{}.cow", self.cuts, side.drive.index());
            self.cuts += 1;
            ensure_parent_index(&side.drive).unwrap();
            let engine = side.engine.as_mut().unwrap();
            Cut::run(&side.drive, &name, side.cut_once, engine).unwrap();
            side.cut_once = true;
            heads.push(name);
        }
        let mut cuts = BTreeMap::new();
        let mut bytes = BTreeMap::new();
        for (place, head) in places.iter().zip(&heads) {
            let side = &self.sides[*place];
            cuts.insert(
                side.disk,
                TakeCut {
                    dir: side.drive.vm().path(),
                    head,
                    size_bytes: BLOCKS * BLOCK,
                    base: base_identity(&side.base).unwrap(),
                    base_file: Some(&side.base),
                    readers: 0,
                    began_as_version: false,
                },
            );
            bytes.insert(side.disk, side.mirror.clone());
        }
        let take = Take {
            id: new_id(),
            cuts,
            source: VersionSource::Call,
            labels: BTreeMap::new(),
            keep: self.rng.one_in(40),
            expires_at_ms: None,
            durable: places
                .iter()
                .all(|place| self.sides[*place].disk == Disk::Data)
                && self.rng.one_in(6),
            now_ms: self.step,
        };
        let record = self.store.lock().take(&take).unwrap();
        let newest = self.sequences.last().copied();
        assert!(
            newest.is_none_or(|newest| record.sequence > newest),
            "the sequence number {} was given before",
            record.sequence
        );
        self.sequences.insert(record.sequence);
        self.versions.insert(record.id, bytes);
        self.stats.takes += 1;
    }

    fn random_version(&mut self) -> Option<DiskVersionId> {
        let ids: Vec<DiskVersionId> = self.versions.keys().copied().collect();
        (!ids.is_empty()).then(|| ids[self.rng.below(ids.len() as u64) as usize])
    }

    fn delete(&mut self) {
        let Some(id) = self.random_version() else {
            return;
        };
        let gone = {
            let mut store = self.store.lock();
            store.delete(id).unwrap();
            store.drain_gone()
        };
        unlink(gone);
        self.versions.remove(&id);
        self.stats.deleted += 1;
    }

    /// One turn of the uploads, which may meet a cell or an origin that does not answer. A
    /// version of the data disk may be asked for later too, when newer ones are safe already.
    fn upload(&mut self) {
        if self.rng.one_in(4)
            && let Some(id) = self.random_version()
        {
            let mut store = self.store.lock();
            let data = store.version(id).is_some_and(|version| {
                version.cuts.len() == 1 && version.cuts.contains_key(&Disk::Data)
            });
            if data {
                store.request_upload(id).unwrap();
            }
        }
        if self.rng.one_in(6) {
            let says = if self.rng.one_in(2) {
                Says::Lost
            } else {
                Says::Nothing
            };
            self.far.says.lock().push_back(says);
        }
        *self.far.away.lock() = self.rng.one_in(6).then(|| SendRefused {
            operator: false,
            reason: "away".to_owned(),
        });
        let stop = agentrun_publication::Stop::new();
        let turned = self
            .far
            .with(&stop, |up| self.uploads.turn(&self.store, up));
        if let Some(next) = turned.next_ms {
            self.far
                .now_ms
                .fetch_max(next, std::sync::atomic::Ordering::SeqCst);
        }
        if let Some((id, Some(ended))) = turned.version {
            assert_eq!(ended, Ended::Durable, "{turned:?}");
            let bytes = self.versions[&id][&Disk::Data].clone();
            assert!(self.far.read(id) == bytes, "the version {id} at the origin");
            assert!(self.far.depth(id) <= 64);
            self.safe.insert(id, bytes);
            self.stats.uploaded += 1;
            let store = self.store.lock();
            let levels = store.uploaded().map(|uploaded| &uploaded.chain.layers);
            self.stats.joined += usize::from(
                levels.is_some_and(|layers| layers.iter().any(|l| (1..255).contains(&l.level))),
            );
        }
        self.far.says.lock().clear();
    }

    /// Starts a VM from one disk of a random version, at another place than its source had it.
    fn start(&mut self) {
        let Some(id) = self.random_version() else {
            return;
        };
        let (disk, bytes) = {
            let disks = &self.versions[&id];
            let at = self.rng.below(disks.len() as u64) as usize;
            let (disk, bytes) = disks.iter().nth(at).unwrap();
            (*disk, bytes.clone())
        };
        let base = self
            .sides
            .iter()
            .find(|side| side.disk == disk)
            .map(|side| side.base.clone())
            .unwrap();
        let operation = format!("op{}", self.step);
        let identity = base_identity(&base).unwrap();
        let mut held = self
            .store
            .lock()
            .check_out(id, disk, &identity, &operation, 0)
            .unwrap();
        if !held.indexed {
            held.ensure_index().unwrap();
            self.store.lock().adopt_index(&held).unwrap();
        }
        let vm = format!("started{}", self.started.len());
        let link = self.root.path().join(format!("{vm}-link"));
        // The data disk comes at another place than its source had it.
        let index = if disk == Disk::Data { 3 } else { 0 };
        let drive = Drive::new(self.root.vm(&vm).unwrap(), index, &link);
        agentrun_chains::lay_out(
            &held.hold,
            &held.head,
            &drive,
            BaseSource::File(&base),
            WriterOptions::default(),
        )
        .unwrap();
        let mut engine = Engine::open(&drive);
        held.release().unwrap();
        assert_eq!(engine.read_all(), bytes, "a VM started from {id}");
        self.started.push(Started { engine, bytes });
        self.stats.clones += 1;
    }

    /// The store as a new process opens it, and `store` with the sizes that this one saw.
    fn opened(&self, store: &mut VersionStore) -> VersionStore {
        let mut looks = 0;
        loop {
            store.refresh_sizes();
            let again = VersionStore::open(&self.root, sandbox(), self.policy, true)
                .unwrap()
                .unwrap();
            looks += 1;
            // The filesystem may move a block of a file between the two looks at its size.
            if looks == LOOKS || again.counted() == store.counted() {
                return again;
            }
        }
    }

    /// The node's process starts again: a new store object over the same directory.
    fn open_again(&mut self) {
        let mut store = self.store.lock();
        let again = self.opened(&mut store);
        assert_eq!(
            again.versions(),
            store.versions(),
            "the versions after an open"
        );
        assert_eq!(again.counted(), store.counted(), "the counts after an open");
        assert_eq!(again.next_sequence(), store.next_sequence());
        assert_eq!(again.space().all_bytes, store.space().all_bytes);
        assert_eq!(again.uploaded(), store.uploaded(), "the last upload");
        *store = again;
        // What the process knew of its uploads went with it.
        self.uploads = UploadState::default();
        self.stats.opened += 1;
    }

    /// A pause that folds a random run of the VM's own chain, and a resume over what it left.
    fn pause(&mut self) {
        let place = self.rng.below(self.sides.len() as u64) as usize;
        let merging = self.root.merging();
        let side = &mut self.sides[place];
        side.engine = None;
        let vm = side.drive.vm().clone();
        let sealed = side.drive.chain().unwrap().sealed().len();
        if sealed >= 2 {
            let newest = self.rng.below(sealed as u64 - 1) as usize;
            let oldest = newest + 1 + self.rng.below((sealed - newest - 1) as u64) as usize;
            let chain = side.drive.chain().unwrap();
            let head = chain.head().unwrap().name.clone();
            let chain = DiskChain::from_head(vm.path(), &head).unwrap();
            let fold = fold_window(
                &merging,
                vm.path(),
                &chain,
                FoldWindow { newest, oldest },
                &|| false,
            )
            .unwrap();
            for name in chain.sealed().iter().map(|delta| &delta.name) {
                let _ = fs::remove_file(vm.file(&index_name(name)));
            }
            assert!(fold.folded.len() >= 2);
        }
        // A resume opens the chain by its index, and makes the one that the fold left stale.
        ensure_parent_index(&side.drive).unwrap();
        side.engine = Some(Engine::open(&side.drive));
        self.stats.paused += 1;
    }

    fn break_store(&mut self) {
        let mut store = self.store.lock();
        match self.fault {
            Fault::MissCount(step) if step == self.step => {
                if let Some(file) = store.counted_mut().files.values_mut().next() {
                    file.names += 1;
                }
            }
            Fault::WrongName(step) if step == self.step => {
                let chain = store.chain(self.sides[0].disk).unwrap().unwrap();
                let (above, below) = (&chain.files[0].name, &chain.files[1].name);
                let dir = store.dir().path().to_path_buf();
                fs::remove_file(dir.join(above)).unwrap();
                fs::hard_link(dir.join(below), dir.join(above)).unwrap();
            }
            _ => {}
        }
    }

    fn compact(&mut self) {
        let vm = Vm {
            sides: &self.sides,
            merging: self.root.merging(),
        };
        as_the_node(&self.store.lock());
        let done = compact(&self.store, &vm).unwrap();
        self.stats.given_back += done.given_back;
        assert!(!done.not_placed, "a fold was not placed");
        self.stats.by_rules += done.dropped_by_rules;
        self.stats.for_room += done.dropped_for_room;
        self.stats.let_go += usize::from(done.let_uploaded_go);
        self.stats.folds += done.folds.len();
        let store = self.store.lock();
        self.versions.retain(|id, _| store.version(*id).is_some());
        assert_eq!(store.versions().len(), self.versions.len());
    }

    /// What must hold after every step.
    fn check(&self) {
        let mut store = self.store.lock();
        store.refresh_sizes();
        for side in &self.sides {
            let Some(chain) = store.chain(side.disk).unwrap() else {
                continue;
            };
            assert!(
                chain.files.len() <= MOST_FILES,
                "the chain of {:?} is {} deep",
                side.disk,
                chain.files.len()
            );
            if store.newest_cut(side.disk).is_none() {
                continue;
            }
            // From the store's newest head down the VM stands on the store's files.
            let ours = side.drive.chain().unwrap();
            if let Some(at) = ours.sealed().iter().position(|d| d.name == chain.head) {
                assert_eq!(
                    ours.inodes()[at..],
                    chain.inodes[..],
                    "the VM's chain of {:?} below {}",
                    side.disk,
                    chain.head
                );
            }
        }
        // The files of the directory are exactly those that some version reaches, and the sum
        // of their blocks is what the store says.
        let names: Vec<String> = store.counted().files.keys().cloned().collect();
        assert_eq!(deltas(&store), names, "the files of the store");
        assert_eq!(store.dir().uploading(), store.uploading(), "`upload/`");
        let again = self.opened(&mut store);
        assert!(
            again.counted() == store.counted(),
            "the counts of the store: {}",
            differences(again.counted(), store.counted())
        );
        assert_eq!(again.space().all_bytes, store.space().all_bytes);
        let left: Vec<PathBuf> = fs::read_dir(self.root.merging())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert!(left.is_empty(), "merging/ holds {left:?}");
    }

    fn read_version(store: &VersionStore, head: &str, base: &Path) -> Vec<u8> {
        let chain = DiskChain::from_head(store.dir().path(), head).unwrap();
        let reader = ChainReader::open(&chain, base).unwrap();
        let mut bytes = vec![0u8; reader.size() as usize];
        reader.read(0, &mut bytes).unwrap();
        bytes
    }

    /// Reads every version, every started VM and the guest, and compares each byte.
    fn compare(&mut self) {
        let store = self.store.lock();
        for (id, disks) in &self.versions {
            let record = store.version(*id).unwrap();
            for (disk, bytes) in disks {
                let base = store.dir().file(&disk.base_name());
                let read = Self::read_version(&store, &record.cuts[disk].head, &base);
                assert!(read == *bytes, "the {disk:?} disk of the version {id}");
            }
        }
        drop(store);
        for (id, bytes) in &self.safe {
            assert!(
                self.far.read(*id) == *bytes,
                "the version {id} at the origin"
            );
        }
        for (place, started) in self.started.iter_mut().enumerate() {
            assert!(
                started.engine.read_all() == started.bytes,
                "the VM started as number {place}"
            );
        }
        for side in &mut self.sides {
            let read = side.engine.as_mut().unwrap().read_all();
            assert!(read == side.mirror, "the guest's {:?} disk", side.disk);
        }
        self.stats.compared += 1;
    }

    fn step(&mut self) {
        self.step += 1;
        let two = self.sides.len() == 2;
        let places: Vec<usize> = if two {
            for place in 0..2 {
                for _ in 0..1 + self.rng.below(2) {
                    self.write(place);
                }
            }
            match self.rng.below(8) {
                0 => vec![0],
                1 | 2 => vec![0, 1],
                _ => vec![1],
            }
        } else {
            for _ in 0..1 + self.rng.below(3) {
                self.write(0);
            }
            vec![0]
        };
        self.take(&places);
        if self.rng.one_in(3) {
            self.upload();
        }
        if self.rng.one_in(12) {
            self.delete();
        }
        if self.rng.one_in(12) {
            self.start();
        }
        if self.rng.one_in(12) {
            self.open_again();
        }
        if self.rng.one_in(12) {
            self.pause();
        }
        self.break_store();
        self.compact();
        self.check();
        if self.step.is_multiple_of(20) {
            self.compare();
        }
    }
}

/// The files that an open counts otherwise than the store does.
fn differences(opened: &Counted, store: &Counted) -> String {
    let mut text = String::new();
    let names: BTreeSet<&String> = opened.files.keys().chain(store.files.keys()).collect();
    for name in names {
        let (a, b) = (opened.files.get(name), store.files.get(name));
        if a != b {
            text.push_str(&format!("\n{name}: an open says {a:?}, the store {b:?}"));
        }
    }
    text
}

fn run(seed: u64, rules: u64, disks: &[Disk], steps: u64, fault: Fault) -> Stats {
    let mut model = Model::new(seed, rules, disks, fault);
    let stepped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for _ in 0..steps {
            model.step();
        }
        model.compare();
    }));
    if let Err(panic) = stepped {
        eprintln!(
            "the model failed with the seed {seed:#x} at step {} of {disks:?}",
            model.step
        );
        std::panic::resume_unwind(panic);
    }
    model.stats
}

#[test]
fn one_disk_reads_right_whatever_is_taken_dropped_folded_and_started() {
    let mut stats = Stats::default();
    for seed in 1..=6u64 {
        stats += &run(
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            seed,
            &[Disk::Data],
            260,
            Fault::None,
        );
    }
    // The test did what it is for.
    assert!(stats.takes > 1_000, "{stats:?}");
    assert!(stats.by_rules > 0 && stats.for_room > 0, "{stats:?}");
    assert!(stats.folds > 10, "{stats:?}");
    assert!(stats.deleted > 0 && stats.clones > 0, "{stats:?}");
    assert!(stats.opened > 0 && stats.paused > 0, "{stats:?}");
    assert!(stats.uploaded > 100 && stats.joined > 0, "{stats:?}");
    assert!(stats.let_go > 0, "{stats:?}");
    // Linux alone gives blocks of a file back.
    let gives = cfg!(target_os = "linux");
    assert_eq!(stats.given_back > 0, gives, "{stats:?}");
}

#[test]
fn two_disks_read_right_whichever_of_them_a_version_has() {
    let mut stats = Stats::default();
    for seed in 1..=4u64 {
        stats += &run(
            seed.wrapping_mul(0xD1B5_4A32_D192_ED03),
            seed,
            &[Disk::Root, Disk::Data],
            160,
            Fault::None,
        );
    }
    assert!(stats.takes > 400 && stats.folds > 10, "{stats:?}");
    assert!(stats.uploaded > 20, "{stats:?}");
    assert!(stats.by_rules > 0, "{stats:?}");
    // The room is measured for files whose holes take none, as on Linux alone.
    assert!(
        stats.for_room > 0 || cfg!(not(target_os = "linux")),
        "{stats:?}"
    );
    assert!(
        stats.clones > 0 && stats.opened > 0 && stats.paused > 0,
        "{stats:?}"
    );
}

#[test]
#[should_panic(expected = "the counts of the store")]
fn the_model_sees_a_count_that_is_wrong() {
    run(0x5EED, 0, &[Disk::Data], 60, Fault::MissCount(30));
}

#[test]
#[should_panic]
fn the_model_sees_a_file_under_the_wrong_name() {
    run(0x5EED, 0, &[Disk::Data], 60, Fault::WrongName(30));
}
