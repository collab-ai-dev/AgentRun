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
    let gone = root.path().join("publication");
    let pin = Pin::create(root, "pin", &gone).unwrap();
    pin.retain_base(&node.data, &node.base, "drive-0.base")
        .unwrap();
    // The pin of a publication that goes on after the restart, and the base it retains.
    let goes_on = node.checkpoint("goes-on");
    let kept = Pin::create(root, "kept", &goes_on).unwrap();
    kept.retain_base(&node.data, &node.base, "drive-0.base")
        .unwrap();
    let live = root.vm("live").unwrap();
    fs::write(live.file(".i.index.1.1.tmp"), b"").unwrap();
    fs::write(live.file("drive-0.cow"), b"").unwrap();
    root.vm("gone").unwrap();
    // An import that a kill left staged as a directory.
    fs::create_dir_all(root.merging().join("import-1/inner")).unwrap();
    fs::write(root.merging().join("import-1/inner/part"), b"partial").unwrap();
    let mut report = sweep_at_start(root, |vm| vm == "live");
    report.partial_folds.sort();
    assert_eq!(report.partial_folds, [".x.fold.1.2.tmp", "import-1"]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(fs::read_dir(root.merging()).unwrap().count(), 0);
    assert_eq!(report.holds, ["orphan"]);
    assert_eq!(report.pins, ["pin"]);
    let retained = node.data.retained_bases().unwrap();
    assert_eq!(fs::read_dir(&retained).unwrap().count(), 1);
    assert!(kept.dir().join("drive-0.base").is_file());
    assert_eq!(Pin::open(root, "kept").unwrap(), Some(kept.clone()));
    assert_eq!(Pin::open(root, "pin").unwrap(), None);
    fs::remove_dir(&goes_on).unwrap();
    assert_eq!(sweep_at_start(root, |vm| vm == "live").pins, ["kept"]);
    assert_eq!(fs::read_dir(&retained).unwrap().count(), 0);
    // A stop after the symlink, and one before the retained directory went.
    for made in [false, true] {
        let pin = Pin::create(root, "cut", &gone).unwrap();
        let own = retained.join("cut");
        std::os::unix::fs::symlink(own.join("drive-0.base"), pin.dir().join("drive-0.base"))
            .unwrap();
        if made {
            fs::create_dir(&own).unwrap();
        }
        let again = sweep_at_start(root, |vm| vm == "live");
        assert_eq!(again.pins, ["cut"]);
        assert!(again.failed.is_empty() && !own.exists());
    }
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

#[test]
fn the_start_sweep_goes_on_past_what_it_cannot_remove() {
    use std::os::unix::fs::PermissionsExt;
    let node = node(4);
    let root = &node.root;
    // A directory in `merging/` whose content does not go: it is read-only.
    let stuck = root.merging().join("stuck");
    fs::create_dir_all(&stuck).unwrap();
    fs::write(stuck.join("part"), b"partial").unwrap();
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o500)).unwrap();
    let removable = fs::remove_file(stuck.join("part")).is_err();
    let orphan_owner = node.checkpoint("orphan");
    Hold::create(root, "orphan", &orphan_owner).unwrap();
    fs::remove_dir(&orphan_owner).unwrap();
    Pin::create(root, "pin", &orphan_owner).unwrap();
    root.vm("gone").unwrap();
    let report = sweep_at_start(root, |_| false);
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o700)).unwrap();
    // Root removes it all the same: then nothing is left to go past.
    if removable {
        assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
        assert!(report.partial_folds.is_empty());
    }
    assert_eq!(report.holds, ["orphan"]);
    assert_eq!(report.pins, ["pin"]);
    assert_eq!(report.vms, ["gone"]);
}
