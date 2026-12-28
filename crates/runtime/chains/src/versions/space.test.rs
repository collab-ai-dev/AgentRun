use super::*;
use crate::testing::{BLOCK as TEST_BLOCK, node};

fn version(sequence: u64, source: VersionSource) -> VersionFacts {
    VersionFacts {
        sequence,
        source,
        keep: false,
        uploading: false,
        has_root: false,
        has_data: true,
        taken_at_ms: sequence,
    }
}

#[test]
fn the_versions_take_what_the_disks_alone_would_not() {
    let space = Space {
        all_bytes: 900,
        present_bytes: 300,
    };
    assert_eq!(space.of_versions(), 600);
    assert!(space.over(599) && !space.over(600));
    let fresh = Space {
        all_bytes: 100,
        present_bytes: 180,
    };
    assert_eq!(fresh.of_versions(), 0);
}

#[test]
fn the_maps_say_what_a_chain_holds_and_what_of_it_is_distinct() {
    let node = node(16);
    let (drive, mut names, _) = node.cuts("vm", 3);
    names.reverse();
    let space = read_maps(drive.vm().path(), &names).unwrap();
    assert_eq!(TEST_BLOCK, BLOCK);
    // Each file owns block 0 and one block of its own.
    assert_eq!(space.files, vec![(2 * BLOCK, 0); 3]);
    assert_eq!(space.distinct_bytes, 4 * BLOCK);
    let one = read_maps(drive.vm().path(), &names[..1]).unwrap();
    assert_eq!(one.distinct_bytes, 2 * BLOCK);
    assert!(read_maps(drive.vm().path(), &["gone.d0.cow".to_owned()]).is_err());
}

#[test]
fn room_is_made_by_the_oldest_of_the_schedule_and_then_of_a_call() {
    // Newest first: 6 5 4 3 2 1, with 4 and 2 of the schedule.
    let mut versions: Vec<VersionFacts> = (1..=6)
        .rev()
        .map(|sequence| version(sequence, VersionSource::Call))
        .collect();
    versions[2].source = VersionSource::Schedule;
    versions[4].source = VersionSource::Schedule;
    let mut gone = Vec::new();
    while let Some(place) = for_room(&versions) {
        gone.push(versions.remove(place).sequence);
    }
    assert_eq!(gone, [2, 4, 1, 3, 5]);
    assert_eq!(versions.len(), 1);
}

#[test]
fn what_is_kept_or_on_its_way_never_goes_for_room() {
    let mut versions: Vec<VersionFacts> = (1..=4)
        .rev()
        .map(|sequence| version(sequence, VersionSource::Call))
        .collect();
    versions[1].keep = true;
    versions[2].uploading = true;
    assert_eq!(for_room(&versions), Some(3));
    versions.remove(3);
    assert_eq!(for_room(&versions), None);
    assert_eq!(for_room(&[]), None);
}

#[test]
fn the_newest_of_a_disk_goes_last_and_the_newest_of_all_never() {
    // The newest has the data disk alone; the root's only version is the oldest.
    let mut versions: Vec<VersionFacts> = (1..=3)
        .rev()
        .map(|sequence| version(sequence, VersionSource::Call))
        .collect();
    versions[2].has_root = true;
    versions[2].has_data = false;
    assert_eq!(for_room(&versions), Some(1));
    versions.remove(1);
    assert_eq!(for_room(&versions), Some(1));
    versions.remove(1);
    assert_eq!(for_room(&versions), None);
}
