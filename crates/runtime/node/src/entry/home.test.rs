#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{HOMING_FOR, ShardReading, TemplateHomes, held_in, holds, lightest, measure};

fn reading(dir: &str, room: bool, snapshots: u64) -> ShardReading {
    counted(dir, snapshots, u64::from(snapshots > 0), room, None)
}

/// A shard of `snapshots` bytes in `count` snapshots, whose filesystem is `used_ppm` used.
fn counted(
    dir: &str,
    snapshots: u64,
    count: u64,
    room: bool,
    used_ppm: Option<u64>,
) -> ShardReading {
    ShardReading {
        dir: PathBuf::from(dir),
        room,
        used_ppm,
        snapshots,
        count,
    }
}

/// A judge that every directory has room in, unmeasured.
fn roomy(_: &Path) -> (bool, Option<u64>) {
    (true, None)
}

#[test]
fn the_home_is_the_shard_with_room_and_the_fewest_snapshot_bytes() {
    let shards = [
        reading("/d0", true, 900),
        reading("/d1", true, 100),
        reading("/d2", false, 0),
    ];
    assert_eq!(lightest(&shards, &[], b"disk"), PathBuf::from("/d1"));
    // A shard many homings arrive at gives way to an equal one.
    let even = [reading("/d0", true, 0), reading("/d1", true, 0)];
    let first = lightest(&even, &[], b"disk");
    let other = if first == Path::new("/d0") {
        "/d1"
    } else {
        "/d0"
    };
    assert_eq!(
        lightest(&even, &[first.as_path()], b"disk"),
        PathBuf::from(other)
    );
    // Where no shard has room, the least used filesystem, an unmeasured one last.
    let full = [
        counted("/d0", 0, 0, false, None),
        counted("/d1", 1, 1, false, Some(990_000)),
        counted("/d2", 5, 1, false, Some(970_000)),
    ];
    assert_eq!(lightest(&full, &[], b"disk"), PathBuf::from("/d2"));
    let unmeasured = [
        counted("/d0", 5, 1, false, None),
        counted("/d1", 1, 1, false, None),
    ];
    assert_eq!(lightest(&unmeasured, &[], b"disk"), PathBuf::from("/d0"));
}

#[test]
fn a_template_homed_and_not_decoded_counts_as_a_snapshot_of_the_mean_size() {
    // A mean of 333 bytes: d1 holds 200 fewer, and one template arriving there outweighs it.
    let shards = [
        counted("/d0", 600, 1, true, None),
        counted("/d1", 400, 2, true, None),
    ];
    let d1 = Path::new("/d1");
    assert_eq!(lightest(&shards, &[], b"k"), PathBuf::from("/d1"));
    assert_eq!(lightest(&shards, &[d1], b"k"), PathBuf::from("/d0"));
    // Equal scores go to the shard fewer templates arrive at.
    let shards = [
        counted("/d0", 0, 0, true, None),
        counted("/d1", 0, 0, true, None),
    ];
    let d0 = Path::new("/d0");
    assert_eq!(lightest(&shards, &[d0], b"k"), PathBuf::from("/d1"));
    assert_eq!(lightest(&shards, &[d0, d1, d1], b"k"), PathBuf::from("/d0"));
    // A shard with no room is passed over, however light.
    let shards = [
        counted("/d0", 900, 3, true, Some(100_000)),
        counted("/d1", 0, 0, false, Some(960_000)),
    ];
    assert_eq!(lightest(&shards, &[], b"k"), PathBuf::from("/d0"));
}

#[test]
fn templates_arriving_together_go_to_different_shards() {
    let root = tempfile::tempdir().unwrap();
    let dirs: Vec<PathBuf> = (0..2).map(|n| root.path().join(format!("d{n}"))).collect();
    // Snapshots of 64 KiB and 96 KiB: a gap below the mean snapshot size.
    for (dir, sizes) in dirs
        .iter()
        .zip([vec![64usize << 10], vec![32 << 10, 64 << 10]])
    {
        for (n, size) in sizes.into_iter().enumerate() {
            let snapshot = dir.join("snapshots").join(format!("s{n}"));
            std::fs::create_dir_all(&snapshot).unwrap();
            std::fs::write(snapshot.join("memory"), vec![1u8; size]).unwrap();
        }
    }
    let homes = TemplateHomes::new(Duration::from_secs(10));
    let first = homes.home("upper.img", &dirs, &roomy);
    assert_eq!(first, dirs[0], "the lighter shard");
    // No decode between them: the next disk goes to the other shard.
    let second = homes.home("other.img", &dirs, &roomy);
    assert_eq!(second, dirs[1]);
}

#[test]
fn ties_on_a_fresh_node_spread_templates_by_their_score() {
    let even = [reading("/d0", true, 0), reading("/d1", true, 0)];
    let homes: std::collections::BTreeSet<PathBuf> = (0..32)
        .map(|n| lightest(&even, &[], format!("template-{n}").as_bytes()))
        .collect();
    assert_eq!(homes.len(), 2, "both shards take templates");
    // A disk's tie always goes the same way.
    assert_eq!(lightest(&even, &[], b"same"), lightest(&even, &[], b"same"));
}

#[test]
fn a_homing_is_kept_until_its_disk_is_decoded() {
    let root = tempfile::tempdir().unwrap();
    let dirs: Vec<PathBuf> = (0..2).map(|n| root.path().join(format!("d{n}"))).collect();
    for dir in &dirs {
        std::fs::create_dir_all(dir).unwrap();
    }
    let homes = TemplateHomes::new(Duration::from_secs(10));
    let home = homes.home("upper.img", &dirs, &roomy);
    assert!(dirs.contains(&home));
    // Filling the home's snapshots does not move a disk homed already.
    std::fs::create_dir_all(home.join("snapshots")).unwrap();
    std::fs::write(home.join("snapshots").join("big"), vec![1u8; 1 << 16]).unwrap();
    assert_eq!(homes.home("upper.img", &dirs, &roomy), home);
    // A second disk arriving meanwhile goes to the other shard.
    let second = homes.home("lower.img", &dirs, &roomy);
    assert_ne!(second, home);
    homes.decoded("upper.img");
    homes.decoded("lower.img");
    // Once decoded the disk is homed again, by the readings as last made: still equal, so by its
    // arrivals and score.
    assert!(dirs.contains(&homes.home("upper.img", &dirs, &roomy)));
    assert!(HOMING_FOR >= Duration::from_secs(60));
}

#[test]
fn a_home_is_chosen_by_what_the_background_measured_last() {
    let root = tempfile::tempdir().unwrap();
    let dirs: Vec<PathBuf> = (0..2).map(|n| root.path().join(format!("d{n}"))).collect();
    let fill = |dir: &Path, size: usize| {
        std::fs::create_dir_all(dir.join("snapshots")).unwrap();
        std::fs::write(dir.join("snapshots/memory"), vec![1u8; size]).unwrap();
    };
    fill(&dirs[0], 1 << 20);
    fill(&dirs[1], 1 << 12);
    let homes = TemplateHomes::new(Duration::ZERO);
    homes.measure(&dirs);
    assert_eq!(homes.home("a.img", &dirs, &roomy), dirs[1]);
    homes.decoded("a.img");
    // A registration reads what was measured, whatever the disks hold since.
    fill(&dirs[1], 1 << 22);
    assert_eq!(homes.home("a.img", &dirs, &roomy), dirs[1]);
    homes.decoded("a.img");
    homes.measure(&dirs);
    assert_eq!(homes.home("a.img", &dirs, &roomy), dirs[0]);
}

#[test]
fn a_node_of_one_shard_homes_everything_there() {
    let homes = TemplateHomes::new(Duration::from_secs(10));
    let dirs = [PathBuf::from("/only")];
    assert_eq!(
        homes.home("x.img", &dirs, &|_| (false, None)),
        PathBuf::from("/only")
    );
    assert_eq!(homes.home("x.img", &[], &roomy), PathBuf::new());
}

#[test]
fn an_image_a_shard_holds_is_found_by_name_and_size() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(second.path().join("decoded")).unwrap();
    std::fs::write(second.path().join("decoded").join("img"), vec![0u8; 4096]).unwrap();
    let dirs = [first.path().to_path_buf(), second.path().to_path_buf()];
    assert!(holds(second.path(), "img", 4096));
    assert!(
        !holds(second.path(), "img", 8192),
        "another size is another image"
    );
    assert_eq!(held_in(&dirs, "img", 4096), Some(second.path()));
    assert_eq!(held_in(&dirs, "other", 4096), None);
}

#[test]
fn a_shards_snapshot_bytes_are_what_its_snapshots_take() {
    let dir = tempfile::tempdir().unwrap();
    let empty = measure(dir.path()).bytes;
    std::fs::create_dir_all(dir.path().join("snapshots").join("s1")).unwrap();
    std::fs::write(
        dir.path().join("snapshots").join("s1").join("memory"),
        vec![7u8; 1 << 16],
    )
    .unwrap();
    agentrun_chains::name_boot(&dir.path().join("snapshots"), "boot-1").unwrap();
    let measured = measure(dir.path());
    assert!(measured.bytes >= empty + (1 << 16));
    assert_eq!(measured.count, 1, "the boot's name is no snapshot");
}

/// A closure stays where it stands, and the rounds of a handoff and its restore agree on one place
/// before it does.
#[test]
fn a_closure_is_given_one_data_directory() {
    let node = crate::testing::FakeNode::with(
        crate::subsystems::TemplateHooks::default(),
        crate::testing::two_data_dirs,
    );
    let first = node.settings.data_dir.clone();
    let second = node.home_in_the_second();
    let core = &node.engine().core;
    let artifact = || agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let home = |artifact: &agentrun_identity::ArtifactId, beside: Option<PathBuf>| {
        let directory = core.closure_directory(artifact, None, |_| beside);
        assert_eq!(
            directory.file_name().unwrap().to_string_lossy(),
            format!("remote-{artifact}")
        );
        core.data_dir_of(&directory).to_path_buf()
    };
    // Beside what a part of it lies over, and there again with nothing said.
    let given = artifact();
    assert_eq!(
        home(&given, Some(first.join("decoded").join("a.img"))),
        first
    );
    assert_eq!(home(&given, None), first);
    // With nothing under it, the home of any template.
    assert_eq!(home(&artifact(), None), second);
    // Not beside an image whose disk is full.
    node.disk.set_at(&first, 990_000);
    node.engine().observe_disk_pressure();
    let other = artifact();
    assert_eq!(
        home(&other, Some(first.join("decoded").join("a.img"))),
        second
    );
    // Where the other has no room either, one more image of it there would help nothing.
    node.disk.set_at(&second, 990_000);
    node.engine().observe_disk_pressure();
    let full = artifact();
    assert_eq!(
        home(&full, Some(first.join("decoded").join("a.img"))),
        first
    );
    // One that stands is replaced in place.
    let stands = artifact();
    std::fs::create_dir_all(first.join("snapshots").join(format!("remote-{stands}"))).unwrap();
    assert_eq!(home(&stands, None), first);
}
