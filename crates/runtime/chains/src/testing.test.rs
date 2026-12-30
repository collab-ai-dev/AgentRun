//! What the unit tests of the crate share: a node's directories over a raw base, drives, and a
//! drive updater that runs each update on a local engine.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions};
use agentrun_error::BoxError;

use crate::capture::{Taking, ensure_parent_index, take_into};
use crate::chain::DiskChain;
use crate::cut::{BaseSource, Cut, Drive, DriveUpdater};
use crate::fold::FoldPolicy;
use crate::hold::Hold;
use crate::root::{DataDirectory, DeltaRoot};
use crate::writer::WriterOptions;

pub(crate) const BLOCK: u64 = 4096;

/// The byte every byte of block `block` of the base holds.
pub(crate) fn base_byte(block: u64) -> u8 {
    (block * 13 + 0x21) as u8
}

/// A node's directories: one data directory, its delta root, a run directory, a raw base.
pub(crate) struct Node {
    pub(crate) _dir: tempfile::TempDir,
    pub(crate) data: DataDirectory,
    pub(crate) root: DeltaRoot,
    pub(crate) base: PathBuf,
    pub(crate) run: PathBuf,
    pub(crate) checkpoints: PathBuf,
    pub(crate) blocks: u64,
}

pub(crate) fn node(blocks: u64) -> Node {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDirectory::open(&dir.path().join("data")).unwrap();
    let root = data.delta_root().unwrap();
    let base = dir.path().join("store-base.img");
    let file = File::create(&base).unwrap();
    file.set_len(blocks * BLOCK).unwrap();
    for block in 0..blocks {
        file.write_all_at(&[base_byte(block); BLOCK as usize], block * BLOCK)
            .unwrap();
    }
    let run = dir.path().join("run");
    std::fs::create_dir(&run).unwrap();
    let checkpoints = dir.path().join("checkpoints");
    std::fs::create_dir(&checkpoints).unwrap();
    Node {
        _dir: dir,
        data,
        root,
        base,
        run,
        checkpoints,
        blocks,
    }
}

impl Node {
    /// Drive 0 of the VM `id`, its first writer over the base.
    pub(crate) fn drive(&self, id: &str) -> Drive {
        let vm = self.root.vm(id).unwrap();
        let drive = Drive::new(vm, 0, &self.run.join(format!("{id}-drive-0")));
        drive
            .create(
                BaseSource::File(&self.base),
                self.blocks * BLOCK,
                WriterOptions {
                    allocate_ahead: 0,
                    ..WriterOptions::default()
                },
            )
            .unwrap();
        drive
    }

    /// A checkpoint directory that exists.
    pub(crate) fn checkpoint(&self, name: &str) -> PathBuf {
        let dir = self.checkpoints.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The base's bytes.
    pub(crate) fn base_image(&self) -> Vec<u8> {
        std::fs::read(&self.base).unwrap()
    }
}

/// Runs each drive update on the engine that serves the drive.
pub(crate) struct EngineUpdater {
    pub(crate) engine: CowEngine,
    /// The writer that the engine has open.
    pub(crate) serving: PathBuf,
}

impl EngineUpdater {
    pub(crate) fn open(drive: &Drive) -> Self {
        EngineUpdater {
            engine: CowEngine::open(drive.link(), EngineOptions::default()).unwrap(),
            serving: std::fs::canonicalize(drive.link()).unwrap(),
        }
    }

    pub(crate) fn read_all(&mut self) -> Vec<u8> {
        let mut buf = vec![0u8; self.engine.size() as usize];
        self.engine.read(0, &mut buf).unwrap();
        buf
    }
}

impl DriveUpdater for EngineUpdater {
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

    fn serves(&mut self, file: &Path) -> crate::cut::Served {
        use std::os::unix::fs::MetadataExt;
        let inode = |path: &Path| std::fs::metadata(path).map(|m| m.ino()).ok();
        if inode(&self.serving) == inode(file) {
            crate::cut::Served::Yes
        } else {
            crate::cut::Served::No
        }
    }
}

impl Node {
    /// `cuts` cuts of drive 0 of the VM `id`: before cut `i` the guest writes block 0 and block
    /// `i + 1`, so each sealed delta holds one block of its own and one that the next covers.
    /// Answers the names of the sealed deltas, oldest first, and what the disk reads.
    pub(crate) fn cuts(&self, id: &str, cuts: u64) -> (Drive, Vec<String>, Vec<u8>) {
        let drive = self.drive(id);
        let mut updater = EngineUpdater::open(&drive);
        let mut names = Vec::new();
        for i in 0..cuts {
            updater
                .engine
                .write(0, &[0x80 + i as u8; BLOCK as usize])
                .unwrap();
            updater
                .engine
                .write((i + 1) * BLOCK, &[i as u8 + 1; BLOCK as usize])
                .unwrap();
            let name = format!("c{i}.d0.cow");
            crate::cut::Cut::run(&drive, &name, false, &mut updater).unwrap();
            names.push(name);
        }
        let bytes = updater.read_all();
        (drive, names, bytes)
    }
}

/// What the node calls once a VMM did its part of a capture: nothing is left to do.
pub(crate) struct Done;

impl DriveUpdater for Done {
    fn update(&mut self, _update: &DriveUpdate) -> Result<(), BoxError> {
        Ok(())
    }

    fn serves(&mut self, _file: &Path) -> crate::cut::Served {
        crate::cut::Served::Unknown
    }
}

/// A capture that stands.
pub(crate) struct Captured {
    pub(crate) hold: Hold,
    pub(crate) head: String,
    pub(crate) chain: DiskChain,
}

impl Node {
    /// A capture of `drive` into the hold `name`: the VMM's part on `updater`, then the node's.
    pub(crate) fn capture(
        &self,
        drive: &Drive,
        name: &str,
        taking: Taking,
        updater: &mut EngineUpdater,
        policy: FoldPolicy,
    ) -> Captured {
        let head = crate::names::sealed_name(name, drive.index(), None);
        match taking {
            Taking::Cut => {
                ensure_parent_index(drive).unwrap();
                Cut::run(drive, &head, true, updater).unwrap();
            }
            Taking::Sealed => drop(drive.seal_in_place(updater).unwrap()),
        }
        let hold = Hold::create(&self.root, name, &self.checkpoint(name)).unwrap();
        let chain = take_into(&self.root, &hold, &head, drive, taking, &mut Done, policy).unwrap();
        Captured { hold, head, chain }
    }
}
