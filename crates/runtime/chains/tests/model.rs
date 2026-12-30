//! The disk chains model: random writes, zeros, cuts, captures (holds, folds, rebases), pauses
//! that end or run on, forks, releases and stops of the VMM and of the node between steps, by
//! the calls that a node and its drivers make. Each guest's disk always equals a plain in-memory
//! disk, every hold reads as the disk did when it was captured, and no directory has a name
//! that its chain does not need.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{IoSlice, IoSliceMut};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_chains::capture::{ensure_parent_index, fold_running, take_into};
use agentrun_chains::chain::ChainReader;
use agentrun_chains::cut::{BaseSource, Cut, Drive, DriveUpdater, Served, Settled, settle};
use agentrun_chains::hold::OWNER;
use agentrun_chains::index::index_fits;
use agentrun_chains::names::{base_name, index_name, writer_name};
use agentrun_chains::recovery::sweep_merging;
use agentrun_chains::{
    ChainError, DataDirectory, DeltaRoot, DiskChain, FoldPolicy, Hold, LAY_OUT_MOST, METRICS,
    Taking, WriterOptions, lay_out,
};
use agentrun_cow::delta::MAX_LAYERS;
use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions, EngineRequest, UpdateOutcome};
use agentrun_error::BoxError;

mod capture;

/// The sealed files past which a guest's chain is folded before a pause that may not end it.
const DEEP: usize = 24;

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
    again: u64,
    cuts: u64,
    full: u64,
    crashes: u64,
    undone: u64,
    stood: u64,
    ran_on: u64,
    made_room: u64,
    moved: u64,
    forks: u64,
    releases: u64,
}

impl std::ops::AddAssign<&Stats> for Stats {
    fn add_assign(&mut self, other: &Stats) {
        self.captures += other.captures;
        self.folds += other.folds;
        self.failed_folds += other.failed_folds;
        self.again += other.again;
        self.cuts += other.cuts;
        self.full += other.full;
        self.crashes += other.crashes;
        self.undone += other.undone;
        self.stood += other.stood;
        self.ran_on += other.ran_on;
        self.made_room += other.made_room;
        self.moved += other.moved;
        self.forks += other.forks;
        self.releases += other.releases;
    }
}

struct Captured {
    hold: Hold,
    head: String,
    /// The most sealed files its chain may have: a capture whose fold failed keeps the others.
    most: usize,
    /// Whether every fold that the policy asks for was made.
    folded: bool,
    image: Vec<u8>,
}

/// A guest's disk: its drive, the engines while a VMM has it, and what it must read.
struct Guest {
    drive: Drive,
    queues: Option<Queues>,
    disk: Vec<u8>,
}

struct Model {
    rng: Rng,
    _dir: tempfile::TempDir,
    root: DeltaRoot,
    base: PathBuf,
    run: PathBuf,
    checkpoints: PathBuf,
    /// One guest at least, and two at most.
    guests: Vec<Guest>,
    queue_count: usize,
    holds: Vec<Captured>,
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
            guests: vec![Guest {
                drive,
                queues,
                disk,
            }],
            queue_count,
            holds: Vec::new(),
            serial: 0,
            policy: FoldPolicy { fanin, hold_most },
            stats: Stats::default(),
        }
    }

    /// One of the guests.
    fn guest(&mut self) -> usize {
        self.rng.below(self.guests.len() as u64) as usize
    }

    fn queues(&mut self, g: usize) -> &mut Queues {
        let count = self.queue_count;
        let guest = &mut self.guests[g];
        guest.queues.get_or_insert_with(|| {
            // A new VMM opens the drive: the node first checks the index the writer attaches.
            ensure_parent_index(&guest.drive).unwrap();
            Queues::open(&guest.drive, count)
        })
    }

    fn name(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}{}", self.serial)
    }

    /// A new checkpoint's name and directory.
    fn checkpoint(&mut self) -> (String, PathBuf) {
        let name = self.name("ck");
        let owner = self.checkpoints.join(&name);
        fs::create_dir(&owner).unwrap();
        (name, owner)
    }

    fn range(&mut self, most_blocks: u64) -> (u64, u64) {
        let size = self.guests[0].disk.len() as u64;
        let sectors = size / 512;
        let start = self.rng.below(sectors);
        let len = 1 + self.rng.below(most_blocks * 8);
        let len = len.min(sectors - start);
        (start * 512, len * 512)
    }

    fn write(&mut self) {
        let g = self.guest();
        let (offset, len) = self.range(3);
        let data: Vec<u8> = (0..len).map(|_| self.rng.next() as u8).collect();
        let split = (self.rng.below(len / 512 + 1) * 512) as usize;
        let q = self.rng.below(self.queue_count as u64) as usize;
        let engine = &mut self.queues(g).engines[q];
        let bufs = [IoSlice::new(&data[..split]), IoSlice::new(&data[split..])];
        engine
            .execute(EngineRequest::Write {
                offset,
                bufs: &bufs,
            })
            .unwrap();
        self.guests[g].disk[offset as usize..(offset + len) as usize].copy_from_slice(&data);
    }

    fn zero(&mut self) {
        let g = self.guest();
        let (offset, len) = self.range(6);
        let q = self.rng.below(self.queue_count as u64) as usize;
        self.queues(g).engines[q].discard(offset, len).unwrap();
        self.guests[g].disk[offset as usize..(offset + len) as usize].fill(0);
    }

    fn check_read(&mut self) {
        let g = self.guest();
        let (offset, len) = self.range(8);
        let q = self.rng.below(self.queue_count as u64) as usize;
        let split = (self.rng.below(len / 512 + 1) * 512) as usize;
        let mut a = vec![0u8; split];
        let mut b = vec![0u8; len as usize - split];
        let engine = &mut self.queues(g).engines[q];
        let mut bufs = [IoSliceMut::new(&mut a), IoSliceMut::new(&mut b)];
        engine
            .execute(EngineRequest::Read {
                offset,
                bufs: &mut bufs,
            })
            .unwrap();
        a.extend_from_slice(&b);
        assert_eq!(
            a,
            self.guests[g].disk[offset as usize..(offset + len) as usize]
        );
    }

    fn check_all(&mut self) {
        for g in 0..self.guests.len() {
            let got = self.queues(g).read_all();
            assert!(got == self.guests[g].disk, "guest {g} differs");
        }
    }

    fn check_holds(&self) {
        for captured in &self.holds {
            let chain = captured.hold.chain(&captured.head).unwrap();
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

    /// Every directory has the names that its chains need and no other, and no chain is deeper
    /// than its policy lets it be.
    fn check_names(&self) {
        for captured in &self.holds {
            let chain = captured.hold.chain(&captured.head).unwrap();
            let levels: Vec<u8> = chain.sealed().iter().map(|s| s.level()).collect();
            assert!(levels.len() <= captured.most, "{levels:?}");
            assert!(
                !captured.folded || self.policy.plan(&levels).is_empty(),
                "{levels:?} is not folded whole by {:?}",
                self.policy
            );
            assert!(index_fits(&chain), "{}", captured.head);
            let mut needed = names_of(&chain);
            needed.insert(index_name(&captured.head));
            needed.insert(OWNER.to_owned());
            assert_eq!(names_in(captured.hold.dir()), needed);
        }
        for guest in &self.guests {
            let chain = guest.drive.chain().unwrap();
            let mut needed = names_of(&chain);
            needed.insert(base_name(0));
            let has = names_in(guest.drive.vm().path());
            assert!(has.is_superset(&needed), "{needed:?} in {has:?}");
            // The first writer's name stays, and one index: the parent's, or that of a file below
            // it until the next cut or capture writes the parent's.
            needed.insert(writer_name(0));
            let mut newest = chain.sealed().iter();
            let index = newest.find(|sealed| has.contains(&index_name(&sealed.name)));
            needed.extend(index.map(|sealed| index_name(&sealed.name)));
            assert!(has.is_subset(&needed), "{has:?}, of which {needed:?}");
        }
        assert_eq!(names_in(&self.root.merging()), BTreeSet::new());
    }

    /// Whether the chain of guest `g` is full: a cut is refused only then.
    fn full(&self, g: usize) -> bool {
        self.guests[g].drive.chain().unwrap().layers() >= MAX_LAYERS
    }

    fn cut(&mut self, g: usize) {
        self.queues(g);
        let name = format!("{}.d0.cow", self.name("cut"));
        let full = self.full(g);
        let Guest { drive, queues, .. } = &mut self.guests[g];
        ensure_parent_index(drive).unwrap();
        match Cut::run(drive, &name, true, queues.as_mut().unwrap()) {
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

    /// The VMM's part of a capture of guest `g`; none where its chain is full, which only a
    /// guest that runs on is refused for.
    fn stop(&mut self, g: usize, name: &str, taking: Taking) -> Option<String> {
        self.queues(g);
        let full = self.full(g);
        let Guest { drive, queues, .. } = &mut self.guests[g];
        match capture::stop(drive, name, taking, queues.as_mut().unwrap()) {
            Ok(head) => {
                assert!(!full || taking == Taking::Sealed);
                Some(head)
            }
            Err(ChainError::ChainFull { .. }) => {
                assert!(full);
                self.stats.full += 1;
                None
            }
            Err(error) => panic!("{error:?}"),
        }
    }

    /// A capture of guest `g` whose hold stays: a snapshot after which it runs on, or a pause
    /// after which its VM is gone.
    fn capture(&mut self, g: usize, taking: Taking) -> bool {
        let (name, owner) = self.checkpoint();
        let Some(head) = self.stop(g, &name, taking) else {
            return false;
        };
        let drive = &self.guests[g].drive;
        let before = DiskChain::from_head(drive.vm().path(), &parent_or(drive, &head, taking));
        let before = before.unwrap().sealed().len();
        let (root, policy) = (&self.root, self.policy);
        let taken = capture::hold(root, drive, &head, &owner, taking, policy).unwrap();
        let (hold, chain) = taken;
        self.stats.folds += u64::from(chain.sealed().len() < before);
        // The node stopped somewhere after the hold had the chain, and seals once more.
        if self.rng.chance(20) {
            if self.rng.chance(50) {
                fs::remove_file(hold.dir().join(index_name(&head))).unwrap();
            }
            let done = &mut capture::Done;
            let again = take_into(root, &hold, &head, drive, taking, done, policy).unwrap();
            assert_eq!(again.inodes(), chain.inodes());
            self.stats.again += 1;
        }
        if taking == Taking::Cut {
            // What the next cut stands on is there already, under the hold's own files.
            let below = DiskChain::from_head(drive.vm().path(), &head).unwrap();
            assert_eq!(below.inodes(), chain.inodes());
            assert!(index_fits(&below));
        }
        self.stats.captures += 1;
        self.holds.push(Captured {
            hold,
            head,
            most: self.policy.hold_most,
            folded: true,
            image: self.guests[g].disk.clone(),
        });
        true
    }

    /// A capture whose fold fails (the merging directory refuses new files) stands on the chain
    /// as it is, up to what a restore lays out; past that it is refused and its hold goes. The
    /// guest is on its new writer either way.
    /// The directory is moved aside and a file takes its place, so no fold can be written there
    /// whatever the test's privileges (a mode that refuses writes does not bind root).
    fn capture_with_failing_fold(&mut self, g: usize) {
        let failed = METRICS.folds_failed();
        let (name, owner) = self.checkpoint();
        let Some(head) = self.stop(g, &name, Taking::Cut) else {
            return;
        };
        let merging = self.root.merging();
        let aside = merging.with_file_name("merging.aside");
        fs::rename(&merging, &aside).unwrap();
        fs::write(&merging, b"").unwrap();
        let drive = &self.guests[g].drive;
        let result = capture::hold(&self.root, drive, &head, &owner, Taking::Cut, self.policy);
        fs::remove_file(&merging).unwrap();
        fs::rename(&aside, &merging).unwrap();
        match result {
            Ok((hold, _)) => {
                self.holds.push(Captured {
                    hold,
                    head,
                    most: LAY_OUT_MOST,
                    folded: false,
                    image: self.guests[g].disk.clone(),
                });
            }
            Err(ChainError::ChainFull { sealed, .. }) => {
                assert!(sealed > LAY_OUT_MOST);
                assert!(!self.root.holds().join(&name).exists());
            }
            Err(error) => panic!("{error:?}"),
        }
        self.stats.failed_folds += METRICS.folds_failed() - failed;
    }

    /// The stop of a move that does not commit: the writer is sealed, the target may have been
    /// sent the hold, and the guest runs on over a new writer. A chain that such moves made deep
    /// is folded first, while the guest runs.
    fn stop_and_run_on(&mut self, g: usize) {
        self.queues(g);
        let deep = self.guests[g].drive.chain().unwrap().sealed().len();
        if deep > DEEP {
            let room = self.name("room");
            let drive = &self.guests[g].drive;
            let folds = fold_running(&self.root, drive, &room, self.policy).unwrap();
            self.stats.made_room += u64::from(folds > 0);
        }
        if self.full(g) {
            self.stats.full += 1;
            return;
        }
        let (name, owner) = self.checkpoint();
        let Some(head) = self.stop(g, &name, Taking::Sealed) else {
            return;
        };
        if self.rng.chance(60) {
            let drive = &self.guests[g].drive;
            let (root, stop) = (&self.root, FoldPolicy::STOP);
            let (hold, chain) =
                capture::hold(root, drive, &head, &owner, Taking::Sealed, stop).unwrap();
            // The rounds sent the files as they are, so the stop folds none that it need not.
            let sealed = DiskChain::from_head(drive.vm().path(), &drive.writer_name().unwrap());
            let sealed = sealed.unwrap();
            if sealed.sealed().len() <= LAY_OUT_MOST {
                assert_eq!(chain.inodes(), sealed.inodes());
            }
            self.holds.push(Captured {
                hold,
                head,
                most: LAY_OUT_MOST,
                folded: false,
                image: self.guests[g].disk.clone(),
            });
        }
        let Guest { drive, queues, .. } = &mut self.guests[g];
        let moved = Cut::move_on(drive, &name, queues.as_mut().unwrap()).unwrap();
        assert!(moved.is_some());
        self.stats.ran_on += 1;
    }

    /// A pause that ends the VM of guest `g`, and its restore in a new one.
    fn pause_and_restore(&mut self, g: usize) {
        if !self.capture(g, Taking::Sealed) {
            return;
        }
        self.guests[g].queues = None;
        self.guests[g].drive.vm().clone().remove().unwrap();
        let from = self.holds.len() - 1;
        self.guests[g] = self.start_from(from);
        self.stats.moved += 1;
    }

    /// A new VM that stands on hold `from`.
    fn start_from(&mut self, from: usize) -> Guest {
        let id = self.name("vm");
        let drive = Drive::new(self.root.vm(&id).unwrap(), 0, &self.run.join(&id));
        let captured = &self.holds[from];
        lay_out(
            &captured.hold,
            &captured.head,
            &drive,
            BaseSource::File(&self.base),
            WriterOptions::default(),
        )
        .unwrap();
        Guest {
            drive,
            queues: None,
            disk: captured.image.clone(),
        }
    }

    /// The VMM dies: the writer keeps its allocations and recorded zeros.
    fn crash_vmm(&mut self, g: usize) {
        self.guests[g].queues = None;
        self.stats.crashes += 1;
    }

    /// The node dies after it made a cut's child, before it sent the update: the next start
    /// reads the writer unsealed and undoes the cut.
    fn crash_before_update(&mut self, g: usize) {
        if self.full(g) {
            return;
        }
        let name = format!("{}.d0.cow", self.name("lost"));
        let Guest { drive, queues, .. } = &mut self.guests[g];
        let pending = Cut::prepare(drive, &name, true).unwrap();
        *queues = None;
        // The VMM was never told: it serves the old writer.
        let old = drive.vm().file(&pending.writer);
        let settled = settle(drive, &|file| served_by(&old, file)).unwrap();
        assert!(matches!(settled, Settled::TakenBack { .. }), "{settled:?}");
        self.stats.undone += 1;
    }

    /// The node dies after the update applied, before it read the answer: the next start reads
    /// the writer sealed and lets the cut stand.
    fn crash_after_update(&mut self, g: usize) {
        if self.full(g) {
            return;
        }
        self.queues(g);
        let name = format!("{}.d0.cow", self.name("sent"));
        let dies = self.rng.chance(50);
        let Guest { drive, queues, .. } = &mut self.guests[g];
        let had = drive
            .chain()
            .unwrap()
            .head()
            .map(|head| index_name(&head.name));
        let pending = Cut::prepare(drive, &name, true).unwrap();
        let child = drive.vm().file(&pending.child);
        let switch = DriveUpdate::Switch {
            child: child.clone(),
        };
        queues.as_mut().unwrap().update(&switch).unwrap();
        if dies {
            *queues = None;
        }
        let settled = settle(drive, &|file| served_by(&child, file)).unwrap();
        assert!(matches!(settled, Settled::Stood { .. }), "{settled:?}");
        // The next cut or capture builds the new parent's index, and the one below it goes.
        ensure_parent_index(drive).unwrap();
        if let Some(index) = had {
            assert!(!drive.vm().file(&index).exists());
        }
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

    /// A second guest on a random hold, or the end of one of two.
    fn fork_or_end(&mut self) {
        if self.guests.len() > 1 {
            let g = self.guest();
            let ended = self.guests.swap_remove(g);
            drop(ended.queues);
            ended.drive.vm().clone().remove().unwrap();
        } else if !self.holds.is_empty() {
            let from = self.rng.below(self.holds.len() as u64) as usize;
            let fork = self.start_from(from);
            self.guests.push(fork);
            self.stats.forks += 1;
        }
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
        let g = self.guest();
        match self.rng.below(100) {
            0..=34 => self.write(),
            35..=44 => self.zero(),
            45..=54 => self.check_read(),
            55..=61 => self.cut(g),
            62..=70 => drop(self.capture(g, Taking::Cut)),
            71..=72 => self.capture_with_failing_fold(g),
            73..=78 => self.stop_and_run_on(g),
            79..=81 => self.pause_and_restore(g),
            82..=84 => self.crash_vmm(g),
            85..=87 => self.crash_before_update(g),
            88..=90 => self.crash_after_update(g),
            91 => self.crash_during_fold(),
            92..=95 => self.fork_or_end(),
            96..=98 => self.release(),
            _ => self.check_holds(),
        }
        self.check_names();
    }

    /// Everything ends: no name of any of it is left.
    fn end(mut self) -> Stats {
        for guest in self.guests.drain(..) {
            drop(guest.queues);
            guest.drive.vm().clone().remove().unwrap();
        }
        for captured in self.holds.drain(..) {
            captured.hold.release().unwrap();
        }
        for dir in [self.root.vms(), self.root.holds(), self.root.merging()] {
            assert_eq!(names_in(&dir), BTreeSet::new(), "{}", dir.display());
        }
        self.stats
    }
}

/// The name that heads what a capture takes of `drive`: the cut's, or its sealed writer's.
fn parent_or(drive: &Drive, head: &str, taking: Taking) -> String {
    match taking {
        Taking::Cut => head.to_owned(),
        Taking::Sealed => drive.writer_name().unwrap(),
    }
}

/// The names that `chain`'s files go by.
fn names_of(chain: &DiskChain) -> BTreeSet<String> {
    let sealed = chain.sealed().iter().map(|delta| delta.name.clone());
    let writer = chain.writer().map(|writer| writer.name.clone());
    sealed.chain(writer).collect()
}

/// The names in the directory `dir`.
fn names_in(dir: &Path) -> BTreeSet<String> {
    let entries = fs::read_dir(dir).unwrap();
    let name = |entry: std::io::Result<fs::DirEntry>| entry.unwrap().file_name();
    entries
        .map(|entry| name(entry).to_string_lossy().into_owned())
        .collect()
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
    model.end()
}

/// Every kind of step ran with an effect.
fn check_reached(stats: &Stats) {
    let reached = [
        stats.captures,
        stats.folds,
        stats.failed_folds,
        stats.again,
        stats.cuts,
        stats.crashes,
        stats.undone,
        stats.stood,
        stats.ran_on,
        stats.moved,
        stats.forks,
        stats.releases,
    ];
    assert!(reached.iter().all(|times| *times > 0), "{stats:?}");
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
        model.cut(0);
        model.check_names();
    }
    assert!(model.full(0));
    assert!(model.stats.full > 0);
    model.check_all();
    // A full chain takes no capture after which its guest runs on, and one that ends it.
    assert!(!model.capture(0, Taking::Cut));
    model.pause_and_restore(0);
    assert!(!model.full(0));
    model.check_names();
    model.write();
    model.check_all();
    // Moves that never commit: the chain is folded before it is full.
    for _ in 0..80 {
        model.write();
        model.stop_and_run_on(0);
        model.check_names();
        while !model.holds.is_empty() {
            model.release();
        }
    }
    assert_eq!(model.stats.ran_on, 80);
    assert!(model.stats.made_room > 0);
    model.check_all();
    model.end();
}

/// A scratch directory on a filesystem that maps a file's extents.
fn extent_dir() -> tempfile::TempDir {
    tempfile::tempdir_in(agentrun_block_sys::test_support::extent_scratch_root().unwrap()).unwrap()
}
