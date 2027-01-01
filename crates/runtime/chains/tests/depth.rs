//! Many captures of one running guest in a row: the engine stands on the folds that each
//! capture leaves, so its chain stays near the hold's depth and no capture is refused for want
//! of room.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use agentrun_chains::cut::{BaseSource, Drive, DriveUpdater, Served};
use agentrun_chains::{DataDirectory, FoldPolicy, Taking, WriterOptions};
use agentrun_cow::delta::MAX_LAYERS;
use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions};
use agentrun_error::BoxError;

mod capture;

const BLOCK: u64 = 4096;
const BLOCKS: u64 = 64;

/// The VMM's engine on one queue.
struct Engine {
    engine: CowEngine,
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

/// A directory on a filesystem that maps extents, as the engine needs.
fn extent_dir() -> tempfile::TempDir {
    let root = agentrun_block_sys::test_support::extent_scratch_root().unwrap();
    tempfile::Builder::new().tempdir_in(root).unwrap()
}

/// `captures` captures of one running guest, each writing a block first. Answers the depth of
/// the VM's chain after each.
fn run(captures: usize) -> Vec<usize> {
    let dir = extent_dir();
    let data = DataDirectory::open(&dir.path().join("data")).unwrap();
    let root = data.delta_root().unwrap();
    let base = dir.path().join("base.img");
    File::create(&base)
        .unwrap()
        .set_len(BLOCKS * BLOCK)
        .unwrap();
    let run = dir.path().join("run");
    let checkpoints = dir.path().join("checkpoints");
    fs::create_dir(&run).unwrap();
    fs::create_dir(&checkpoints).unwrap();
    let drive = Drive::new(root.vm("vm").unwrap(), 0, &run.join("vm-0"));
    drive
        .create(
            BaseSource::File(&base),
            BLOCKS * BLOCK,
            WriterOptions::default(),
        )
        .unwrap();
    let mut engine = Engine {
        engine: CowEngine::open(drive.link(), EngineOptions::default()).unwrap(),
        serving: fs::canonicalize(drive.link()).unwrap(),
    };
    let policy = FoldPolicy::default();
    let mut depths = Vec::new();
    for n in 0..captures {
        let block = (n as u64) % BLOCKS;
        engine
            .engine
            .write(block * BLOCK, &[(n % 251) as u8 + 1; BLOCK as usize])
            .unwrap();
        let before = engine.read_all();
        let name = format!("ck{n}");
        let owner = checkpoints.join(&name);
        fs::create_dir(&owner).unwrap();
        let taken = capture::stop(&drive, &name, Taking::Cut, &mut engine)
            .and_then(|head| capture::hold(&root, &drive, &head, &owner, Taking::Cut, policy));
        let taken = taken.unwrap_or_else(|error| panic!("capture {n}: {error:?}"));
        assert_eq!(
            engine.read_all(),
            before,
            "the guest's disk after capture {n}"
        );
        let depth = drive.chain().unwrap().sealed().len();
        assert!(
            depth + 2 <= MAX_LAYERS,
            "capture {n} left a chain of {depth} sealed deltas"
        );
        depths.push(depth);
        drop(taken);
    }
    depths
}

impl Engine {
    fn read_all(&mut self) -> Vec<u8> {
        let mut buf = vec![0u8; (BLOCKS * BLOCK) as usize];
        self.engine.read(0, &mut buf).unwrap();
        buf
    }
}

#[test]
fn many_captures_in_a_row_keep_the_chain_near_the_holds_depth() {
    let depths = run(40);
    let deepest = depths.iter().copied().max().unwrap_or(0);
    assert!(
        deepest + 2 <= MAX_LAYERS,
        "the chain reached {deepest} sealed deltas: {depths:?}"
    );
}
