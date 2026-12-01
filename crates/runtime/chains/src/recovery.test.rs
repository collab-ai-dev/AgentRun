use std::fs;
use std::time::Duration;

use super::*;
use crate::hold::{Hold, Pin};
use crate::testing::node;

#[test]
fn the_start_sweep_removes_what_no_one_owns() {
    let node = node(4);
    let root = &node.root;
    fs::write(root.merging().join(".x.fold.1.2.tmp"), b"partial").unwrap();
    let owned = Hold::create(root, "owned", &node.checkpoint("owned")).unwrap();
    let orphan_owner = node.checkpoint("orphan");
    let orphan = Hold::create(root, "orphan", &orphan_owner).unwrap();
    fs::remove_dir(&orphan_owner).unwrap();
    fs::write(owned.dir().join(".a.index.index.1.1.tmp"), b"").unwrap();
    Pin::create(root, "pin").unwrap();
    let live = root.vm("live").unwrap();
    fs::write(live.file(".i.index.1.1.tmp"), b"").unwrap();
    fs::write(live.file("drive-0.cow"), b"").unwrap();
    root.vm("gone").unwrap();
    let report = sweep_at_start(root, |vm| vm == "live").unwrap();
    assert_eq!(report.partial_folds, [".x.fold.1.2.tmp"]);
    assert_eq!(report.holds, ["orphan"]);
    assert_eq!(report.pins, ["pin"]);
    assert_eq!(report.vms, ["gone"]);
    assert_eq!(report.temporaries.len(), 2);
    assert!(owned.dir().is_dir());
    assert!(!orphan.dir().exists());
    assert!(live.file("drive-0.cow").exists());
    assert!(!live.file(".i.index.1.1.tmp").exists());
}

#[test]
fn the_lifecycle_sweep_spares_a_young_orphan_hold() {
    let node = node(4);
    let owner = node.checkpoint("young");
    Hold::create(&node.root, "young", &owner).unwrap();
    fs::remove_dir(&owner).unwrap();
    let now = SystemTime::now();
    assert!(
        sweep_orphan_holds(&node.root, Duration::from_secs(3600), now)
            .unwrap()
            .is_empty()
    );
    let later = now + Duration::from_secs(7200);
    assert_eq!(
        sweep_orphan_holds(&node.root, Duration::from_secs(3600), later).unwrap(),
        ["young"]
    );
    assert!(
        sweep_temporaries(&node.root.path().join("missing"))
            .unwrap()
            .is_empty()
    );
}
