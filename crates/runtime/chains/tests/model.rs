//! The disk chains model: random writes, zeros, cuts, captures (holds, folds, rebases),
//! restores, releases and crashes between steps; the visible disk always equals a plain
//! in-memory disk, and every hold reads as the disk did when it was captured.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::{self, File};
use std::io::{IoSlice, IoSliceMut};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_chains::capture::{capture_running, ensure_parent_index};
use agentrun_chains::chain::ChainReader;
use agentrun_chains::cut::{BaseSource, Cut, Drive, DriveUpdater, Served, Settled, settle};
use agentrun_chains::recovery::sweep_merging;
use agentrun_chains::{
    ChainError, DataDirectory, DeltaRoot, FoldPolicy, Hold, LAY_OUT_MOST, METRICS, WriterOptions,
    lay_out,
};
use agentrun_cow::delta::MAX_LAYERS;
use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions, EngineRequest, UpdateOutcome};
use agentrun_error::BoxError;

const BLOCK: u64 = 4096;

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// The engines of a drive's queues; a drive update joins every one.
struct Queues {
    engines: Vec<CowEngine>,
    /// The writer that the engines have open.
    serving: PathBuf,
}

impl Queues {
    fn open(drive: &Drive, queues: usize) -> Self {
        let first = CowEngine::open(drive.link(), EngineOptions::default()).unwrap();
        let mut engines = vec![first];
        for _ in 1..queues {
            let next = engines[0].attach().unwrap();
            engines.push(next);
        }
        Queues {
            engines,
            serving: fs::canonicalize(drive.link()).unwrap(),
        }
    }

    fn read_all(&mut self) -> Vec<u8> {
        let mut buf = vec![0u8; self.engines[0].size() as usize];
        self.engines[0].read(0, &mut buf).unwrap();
        buf
    }
}

impl DriveUpdater for Queues {
    fn update(&mut self, update: &DriveUpdate) -> Result<(), BoxError> {
        let mut result = Ok(());
        let mut applied = 0;
        for engine in &mut self.engines {
            match engine.join(update) {
                Ok(UpdateOutcome::Applied) => applied += 1,
                Ok(UpdateOutcome::Joined) => {}
                Err(error) => {
                    result = Err(BoxError::new(error));
                    break;
                }
            }
        }
        for engine in &mut self.engines {
            engine.leave();
        }
        assert!(applied <= 1);
        if let (Ok(()), DriveUpdate::Switch { child }) = (&result, update) {
            self.serving = child.clone();
        }
        result
    }

    fn serves(&mut self, file: &Path) -> Served {
        served_by(&self.serving, file)
    }
}

/// What a VMM that has `served` open says of `file`.
fn served_by(served: &Path, file: &Path) -> Served {
    use std::os::unix::fs::MetadataExt;
    let inode = |path: &Path| std::fs::metadata(path).map(|m| m.ino()).ok();
    if inode(served) == inode(file) {
        Served::Yes
    } else {
        Served::No
    }
}

/// How often each kind of step ran with an effect, so a run proves it reached them.
#[derive(Debug, Default)]
struct Stats {
    captures: u64,
    folds: u64,
    failed_folds: u64,
    cuts: u64,
    full: u64,
    crashes: u64,
    undone: u64,
    stood: u64,
    restores: u64,
    releases: u64,
}

impl std::ops::AddAssign<&Stats> for Stats {
    fn add_assign(&mut self, other: &Stats) {
        self.captures += other.captures;
        self.folds += other.folds;
        self.failed_folds += other.failed_folds;
        self.cuts += other.cuts;
        self.full += other.full;
        self.crashes += other.crashes;
        self.undone += other.undone;
        self.stood += other.stood;
        self.restores += other.restores;
        self.releases += other.releases;
    }
}

struct Captured {
    hold: Hold,
    head: String,
    /// The most sealed files its chain may have: a capture whose fold failed keeps the others.
    most: usize,
    image: Vec<u8>,
}

struct Model {
    rng: Rng,
    _dir: tempfile::TempDir,
    root: DeltaRoot,
    base: PathBuf,
    run: PathBuf,
    checkpoints: PathBuf,
    drive: Drive,
    queues: Option<Queues>,
    queue_count: usize,
    disk: Vec<u8>,
    holds: Vec<Captured>,
    rebase: bool,
    serial: u64,
    policy: FoldPolicy,
    stats: Stats,
}

impl Model {
    fn new(seed: u64, blocks: u64, queue_count: usize) -> Self {
        let mut rng = Rng(seed | 1);
        let dir = extent_dir();
        let data = DataDirectory::open(&dir.path().join("data")).unwrap();
        let root = data.delta_root().unwrap();
        let base = dir.path().join("base.img");
        let file = File::create(&base).unwrap();
        file.set_len(blocks * BLOCK).unwrap();
        let mut disk = vec![0u8; (blocks * BLOCK) as usize];
        for block in 0..blocks {
            if rng.chance(70) {
                let byte = rng.below(255) as u8 + 1;
                let range = (block * BLOCK) as usize..((block + 1) * BLOCK) as usize;
                disk[range.clone()].fill(byte);
                file.write_all_at(&disk[range], block * BLOCK).unwrap();
            }
        }
        let run = dir.path().join("run");
        let checkpoints = dir.path().join("checkpoints");
        fs::create_dir(&run).unwrap();
        fs::create_dir(&checkpoints).unwrap();
        let drive = Drive::new(root.vm("vm").unwrap(), 0, &run.join("vm-0"));
        let allocate_ahead = if rng.chance(50) { 3 } else { 0 };
        drive
            .create(
                BaseSource::File(&base),
                blocks * BLOCK,
                WriterOptions {
                    allocate_ahead,
                    ..WriterOptions::default()
                },
            )
            .unwrap();
        let queues = Some(Queues::open(&drive, queue_count));
        let fanin = 2 + rng.below(3) as usize;
        let hold_most = 4 + rng.below(13) as usize;
        Model {
            rng,
            _dir: dir,
            root,
            base,
            run,
            checkpoints,
            drive,
            queues,
            queue_count,
            disk,
            holds: Vec::new(),
            rebase: false,
            serial: 0,
            policy: FoldPolicy { fanin, hold_most },
            stats: Stats::default(),
        }
    }

    fn queues(&mut self) -> &mut Queues {
        if self.queues.is_none() {
            // A new VMM opens the drive: the node first checks the index the writer attaches.
            ensure_parent_index(&self.drive).unwrap();
            self.queues = Some(Queues::open(&self.drive, self.queue_count));
        }
        self.queues.as_mut().unwrap()
    }

    fn name(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}{}", self.serial)
    }

    fn range(&mut self, most_blocks: u64) -> (u64, u64) {
        let size = self.disk.len() as u64;
        let sectors = size / 512;
        let start = self.rng.below(sectors);
        let len = 1 + self.rng.below(most_blocks * 8);
        let len = len.min(sectors - start);
        (start * 512, len * 512)
    }

    fn write(&mut self) {
        let (offset, len) = self.range(3);
        let data: Vec<u8> = (0..len).map(|_| self.rng.next() as u8).collect();
        let split = (self.rng.below(len / 512 + 1) * 512) as usize;
        let q = self.rng.below(self.queue_count as u64) as usize;
        let engine = &mut self.queues().engines[q];
        let bufs = [IoSlice::new(&data[..split]), IoSlice::new(&data[split..])];
        engine
            .execute(EngineRequest::Write {
                offset,
                bufs: &bufs,
            })
            .unwrap();
        self.disk[offset as usize..(offset + len) as usize].copy_from_slice(&data);
    }

    fn zero(&mut self) {
        let (offset, len) = self.range(6);
        let q = self.rng.below(self.queue_count as u64) as usize;
        self.queues().engines[q].discard(offset, len).unwrap();
        self.disk[offset as usize..(offset + len) as usize].fill(0);
    }

    fn check_read(&mut self) {
        let (offset, len) = self.range(8);
        let q = self.rng.below(self.queue_count as u64) as usize;
        let split = (self.rng.below(len / 512 + 1) * 512) as usize;
        let mut a = vec![0u8; split];
        let mut b = vec![0u8; len as usize - split];
        let engine = &mut self.queues().engines[q];
        let mut bufs = [IoSliceMut::new(&mut a), IoSliceMut::new(&mut b)];
        engine
            .execute(EngineRequest::Read {
                offset,
                bufs: &mut bufs,
            })
            .unwrap();
        a.extend_from_slice(&b);
        assert_eq!(a, self.disk[offset as usize..(offset + len) as usize]);
    }

    fn check_all(&mut self) {
        let got = self.queues().read_all();
        assert!(got == self.disk, "the visible disk differs from the model");
    }

    fn check_holds(&self) {
        for captured in &self.holds {
            let chain = captured.hold.chain(&captured.head).unwrap();
            assert!(chain.sealed().len() <= captured.most);
            let reader = ChainReader::open(&chain, &self.base).unwrap();
            let mut got = vec![0u8; reader.size() as usize];
            reader.read(0, &mut got).unwrap();
            assert!(
                got == captured.image,
                "hold {} differs",
                captured.hold.name()
            );
        }
    }

    /// Whether the drive's chain is full: a cut is refused only then.
    fn full(&self) -> bool {
        self.drive.chain().unwrap().layers() >= MAX_LAYERS
    }

    fn cut(&mut self) {
        self.queues();
        let name = format!("{}.d0.cow", self.name("cut"));
        let full = self.full();
        let rebase = self.rebase;
        let queues = self.queues.as_mut().unwrap();
        match Cut::run(&self.drive, &name, rebase, queues) {
            Ok(_) => {
                assert!(!full);
                self.stats.cuts += 1;
            }
            Err(ChainError::ChainFull { .. }) => {
                assert!(full);
                self.stats.full += 1;
            }
            Err(error) => panic!("{error:?}"),
        }
    }

    fn capture(&mut self) {
        self.queues();
        let name = self.name("ck");
        let owner = self.checkpoints.join(&name);
        fs::create_dir(&owner).unwrap();
        let full = self.full();
        let queues = self.queues.as_mut().unwrap();
        match capture_running(
            &self.root,
            &self.drive,
            &name,
            &owner,
            queues,
            self.policy,
            self.rebase,
        ) {
            Ok(done) => {
                assert!(!full);
                self.stats.captures += 1;
                self.stats.folds += done.folds.len() as u64;
                self.rebase = true;
                self.holds.push(Captured {
                    hold: done.hold,
                    head: done.head,
                    most: self.policy.hold_most,
                    image: self.disk.clone(),
                });
            }
            Err(ChainError::ChainFull { .. }) => {
                assert!(full);
                self.stats.full += 1;
            }
            Err(error) => panic!("{error:?}"),
        }
    }

    /// A capture whose fold fails (the merging directory refuses new files) stands on the chain
    /// as it is, up to what a restore lays out; past that it is refused and its hold goes. The
    /// guest is on its new writer either way.
    /// The directory is moved aside and a file takes its place, so no fold can be written there
    /// whatever the test's privileges (a mode that refuses writes does not bind root).
    fn capture_with_failing_fold(&mut self) {
        self.queues();
        let full = self.full();
        let failed = METRICS.folds_failed();
        let name = self.name("ck");
        let owner = self.checkpoints.join(&name);
        fs::create_dir(&owner).unwrap();
        let merging = self.root.merging();
        let aside = merging.with_file_name("merging.aside");
        fs::rename(&merging, &aside).unwrap();
        fs::write(&merging, b"").unwrap();
        let queues = self.queues.as_mut().unwrap();
        let result = capture_running(
            &self.root,
            &self.drive,
            &name,
            &owner,
            queues,
            self.policy,
            self.rebase,
        );
        fs::remove_file(&merging).unwrap();
        fs::rename(&aside, &merging).unwrap();
        match result {
            Ok(done) => {
                assert!(done.folds.is_empty());
                self.rebase = true;
                self.holds.push(Captured {
                    hold: done.hold,
                    head: done.head,
                    most: LAY_OUT_MOST,
                    image: self.disk.clone(),
                });
            }
            Err(ChainError::ChainFull { sealed, .. }) => {
                assert!(full || sealed > LAY_OUT_MOST);
                assert!(!self.root.holds().join(&name).exists());
            }
            Err(error) => panic!("{error:?}"),
        }
        self.stats.failed_folds += METRICS.folds_failed() - failed;
    }

    /// The VMM dies: the writer keeps its allocations and recorded zeros.
    fn crash_vmm(&mut self) {
        self.queues = None;
        self.stats.crashes += 1;
    }

    /// The node dies after it made a cut's child, before it sent the update: the next start
    /// reads the writer unsealed and undoes the cut.
    fn crash_before_update(&mut self) {
        if self.full() {
            return;
        }
        let name = format!("{}.d0.cow", self.name("lost"));
        let pending = Cut::prepare(&self.drive, &name, self.rebase).unwrap();
        self.queues = None;
        // The VMM was never told: it serves the old writer.
        let old = self.drive.vm().file(&pending.writer);
        let settled = settle(&self.drive, &|file| served_by(&old, file)).unwrap();
        assert!(matches!(settled, Settled::TakenBack { .. }), "{settled:?}");
        self.stats.undone += 1;
    }

    /// The node dies after the update applied, before it read the answer: the next start reads
    /// the writer sealed and lets the cut stand.
    fn crash_after_update(&mut self) {
        if self.full() {
            return;
        }
        self.queues();
        let name = format!("{}.d0.cow", self.name("sent"));
        let pending = Cut::prepare(&self.drive, &name, self.rebase).unwrap();
        let child = self.drive.vm().file(&pending.child);
        self.queues
            .as_mut()
            .unwrap()
            .update(&DriveUpdate::Switch {
                child: child.clone(),
            })
            .unwrap();
        if self.rng.chance(50) {
            self.queues = None;
        }
        let settled = settle(&self.drive, &|file| served_by(&child, file)).unwrap();
        assert!(matches!(settled, Settled::Stood { .. }), "{settled:?}");
        self.stats.stood += 1;
    }

    /// The node dies during a fold: a partial file is left in `merging/`, which the driver's
    /// start sweeps; the holds are unchanged.
    fn crash_during_fold(&mut self) {
        let partial = self.root.merging().join(".partial.fold.1.1.tmp");
        fs::write(&partial, b"a fold cut short").unwrap();
        let swept = sweep_merging(&self.root).unwrap();
        assert_eq!(swept.len(), 1);
        self.check_holds();
    }

    /// A restore of a random hold into a new VM reads as the hold's capture did.
    fn restore(&mut self) {
        if self.holds.is_empty() {
            return;
        }
        let i = self.rng.below(self.holds.len() as u64) as usize;
        let id = self.name("restored");
        let vm = self.root.vm(&id).unwrap();
        let drive = Drive::new(vm.clone(), 0, &self.run.join(&id));
        let captured = &self.holds[i];
        let laid = lay_out(
            &captured.hold,
            &captured.head,
            &drive,
            BaseSource::File(&self.base),
            WriterOptions::default(),
        );
        match laid {
            Ok(_) => {
                let mut engine = CowEngine::open(drive.link(), EngineOptions::default()).unwrap();
                let mut got = vec![0u8; engine.size() as usize];
                engine.read(0, &mut got).unwrap();
                assert!(got == captured.image, "a restore differs from its hold");
                engine.write(0, &[0xAA; 4096]).unwrap();
                self.stats.restores += 1;
            }
            Err(_) => assert!(captured.hold.chain(&captured.head).unwrap().sealed().len() > 16),
        }
        vm.remove().unwrap();
    }

    fn release(&mut self) {
        if self.holds.is_empty() {
            return;
        }
        let i = self.rng.below(self.holds.len() as u64) as usize;
        let captured = self.holds.remove(i);
        captured.hold.release().unwrap();
        self.stats.releases += 1;
        self.check_holds();
    }

    fn step(&mut self) {
        match self.rng.below(100) {
            0..=34 => self.write(),
            35..=44 => self.zero(),
            45..=59 => self.check_read(),
            60..=67 => self.cut(),
            68..=77 => self.capture(),
            78..=79 => self.capture_with_failing_fold(),
            80..=84 => self.crash_vmm(),
            85..=87 => self.crash_before_update(),
            88..=90 => self.crash_after_update(),
            91 => self.crash_during_fold(),
            92..=95 => self.restore(),
            96..=97 => self.release(),
            _ => self.check_holds(),
        }
    }
}

fn run(seed: u64, blocks: u64, queues: usize, steps: usize) -> Stats {
    let mut model = Model::new(seed, blocks, queues);
    for step in 0..steps {
        model.step();
        if step % 25 == 24 {
            model.check_all();
            model.check_holds();
        }
    }
    model.check_all();
    model.check_holds();
    model.stats
}

/// Every kind of step ran with an effect.
fn check_reached(stats: &Stats) {
    assert!(
        stats.captures > 0 && stats.folds > 0 && stats.cuts > 0,
        "{stats:?}"
    );
    assert!(
        stats.crashes > 0 && stats.undone > 0 && stats.stood > 0,
        "{stats:?}"
    );
    assert!(
        stats.restores > 0 && stats.releases > 0 && stats.failed_folds > 0,
        "{stats:?}"
    );
}

#[test]
fn the_visible_disk_equals_the_model_on_one_queue() {
    let mut stats = Stats::default();
    for seed in 1..=12u64 {
        stats += &run(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), 48, 1, 200);
    }
    check_reached(&stats);
}

#[test]
fn the_visible_disk_equals_the_model_on_several_queues() {
    let mut stats = Stats::default();
    for seed in 1..=6u64 {
        stats += &run(
            seed.wrapping_mul(0xD1B5_4A32_D192_ED03),
            40,
            1 + (seed % 4) as usize,
            200,
        );
    }
    check_reached(&stats);
}

#[test]
fn a_long_run_reaches_the_depth_limit_and_keeps_the_model() {
    // Cuts with few captures fill the chain; the refusal is exact and nothing changes.
    let mut model = Model::new(0xABCD_EF01, 16, 2);
    for _ in 0..40 {
        model.write();
        model.cut();
    }
    assert!(model.full());
    assert!(model.stats.full > 0);
    model.check_all();
    model.capture();
    model.write();
    model.check_all();
}

/// A scratch directory on a filesystem that maps a file's extents.
fn extent_dir() -> tempfile::TempDir {
    tempfile::tempdir_in(agentrun_block_sys::test_support::extent_scratch_root().unwrap()).unwrap()
}
