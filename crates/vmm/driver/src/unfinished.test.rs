#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::{BackendId, BackendKind};

use super::*;
use crate::jail::cgroup::LeafWork;

struct Rig {
    keeper: Arc<LeafKeeper<CgroupLeaf>>,
    dir: tempfile::TempDir,
}

fn rig() -> Rig {
    Rig {
        keeper: LeafKeeper::new(
            0,
            LeafWork {
                make: Box::new(|| Err(std::io::Error::other("no make is planned"))),
                remove: Box::new(|_| Ok(())),
                share: Box::new(|_, _| Ok(())),
            },
        ),
        dir: tempfile::tempdir().unwrap(),
    }
}

impl Rig {
    /// A spawn that has made its run directory and one directory of its own.
    fn spawn(&self) -> (Unfinished<'_>, RunDir, PathBuf) {
        let id = BackendId::new(BackendKind::Firecracker, 7, 1).unwrap();
        let run_dir = RunDir::new(self.dir.path(), id);
        let own = self.dir.path().join("own");
        std::fs::create_dir_all(own.join("capture")).unwrap();
        std::fs::create_dir_all(run_dir.path()).unwrap();
        let tree = crate::jail::cgroup::CgroupTree::new(self.dir.path(), "node", self.dir.path());
        let leaf = tree.leaf(id);
        let unfinished = Unfinished::new(&self.keeper, run_dir.clone(), leaf, vec![own.clone()]);
        (unfinished, run_dir, own)
    }
}

#[test]
fn a_spawn_that_fails_ends_its_process_and_leaves_nothing() {
    let rig = rig();
    let ended = Arc::new(AtomicUsize::new(0));
    let (mut unfinished, run_dir, own) = rig.spawn();
    let count = Arc::clone(&ended);
    unfinished.runs(Box::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
        true
    }));
    drop(unfinished);
    assert_eq!(ended.load(Ordering::SeqCst), 1);
    assert!(!run_dir.path().exists() && !own.exists());
    assert_eq!(rig.keeper.retired(), 1);
    // Its exit was seen: the leaf is removed at once.
    assert!(rig.keeper.run_pass());
    assert_eq!(rig.keeper.retired(), 0);
}

#[test]
fn a_leaf_whose_process_was_not_seen_to_end_gets_time_to_empty() {
    let rig = rig();
    let (mut unfinished, _, _) = rig.spawn();
    unfinished.runs(Box::new(|| false));
    drop(unfinished);
    assert!(!rig.keeper.run_pass(), "not before it emptied");
    assert_eq!(rig.keeper.retired(), 1);
}

#[test]
fn a_spawn_that_finished_keeps_all_it_made() {
    let rig = rig();
    let (mut unfinished, run_dir, own) = rig.spawn();
    unfinished.runs(Box::new(|| panic!("its process runs on")));
    unfinished.finish();
    assert!(run_dir.path().exists() && own.exists());
    assert_eq!(rig.keeper.retired(), 0);
}

#[test]
fn a_spawn_with_no_process_yet_still_settles_its_leaf() {
    let rig = rig();
    let (unfinished, run_dir, _) = rig.spawn();
    drop(unfinished);
    assert!(!run_dir.path().exists());
    assert_eq!(rig.keeper.retired(), 1);
}
