use super::*;
use crate::testing::node;

/// A store that holds the three sealed deltas of one chain, and their names oldest first.
fn store(node: &crate::testing::Node) -> (VersionsDir, Vec<String>) {
    let (drive, names, _) = node.cuts("vm", 3);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    for name in &names {
        dir.link_delta(drive.vm().path(), name).unwrap();
    }
    (dir, names)
}

#[test]
fn each_file_is_counted_by_what_names_it() {
    let node = node(16);
    let (dir, names) = store(&node);
    // Two versions: one at the newest file, one at the middle one.
    let heads = [names[2].clone(), names[1].clone()];
    let counted = count_store(&dir, &heads, &[]).unwrap();
    let count = |name: &String| counted.files[name].names;
    assert_eq!(
        (count(&names[2]), count(&names[1]), count(&names[0])),
        (1, 2, 1)
    );
    assert_eq!(counted.files[&names[2]].parent.as_ref(), Some(&names[1]));
    assert_eq!(counted.files[&names[0]].parent, None);
    assert!(counted.unreached.is_empty());
    let sum: u64 = counted.files.values().map(|f| f.allocated_bytes).sum();
    assert_eq!(counted.all_bytes(), sum);
    assert!(sum >= 3 * 2 * crate::testing::BLOCK, "{sum}");
}

#[test]
fn what_no_version_reaches_is_named_for_removal() {
    let node = node(16);
    let (dir, names) = store(&node);
    dir.put_disk_id("data", b"{}").unwrap();
    dir.write_record(0, b"r").unwrap();
    std::fs::write(dir.file("stray.d0.cow"), b"x").unwrap();
    std::fs::write(dir.file(&index_of(&names[1])), b"index").unwrap();
    std::fs::write(dir.file(&index_of(&names[2])), b"index").unwrap();
    // One version, at the middle file: the newest file and its index are reached by nothing.
    let counted = count_store(&dir, &[names[1].clone()], &["data.id".to_owned()]).unwrap();
    assert_eq!(
        counted.unreached,
        [
            names[2].clone(),
            index_of(&names[2]),
            "stray.d0.cow".to_owned()
        ]
    );
    assert!(counted.files[&names[1]].index_bytes > 0);
    assert_eq!(counted.files[&names[0]].index_bytes, 0);
}

#[test]
fn a_head_whose_file_is_gone_counts_nothing() {
    let node = node(16);
    let (dir, _) = store(&node);
    let counted = count_store(&dir, &["gone.d0.cow".to_owned()], &[]).unwrap();
    assert!(counted.files.is_empty());
    assert_eq!(counted.unreached.len(), 3);
}

#[test]
fn a_dropped_version_frees_what_only_it_named() {
    let node = node(16);
    let (dir, names) = store(&node);
    let heads = [names[2].clone(), names[1].clone()];
    let mut counted = count_store(&dir, &heads, &[]).unwrap();
    // The newest goes: the version below it still stands on the two older files.
    assert_eq!(release_head(&mut counted, &names[2]), [names[2].clone()]);
    assert_eq!(counted.files[&names[1]].names, 1);
    assert!(release_head(&mut counted, "unknown").is_empty());
    assert_eq!(
        release_head(&mut counted, &names[1]),
        [names[1].clone(), names[0].clone()]
    );
    assert!(counted.files.is_empty());
}

#[test]
fn a_path_outside_the_store_is_told_apart() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    assert!(inside(&dir, &dir.file("a")));
    assert!(!inside(&dir, &node.base));
}

#[test]
fn the_sizes_are_read_again() {
    let node = node(16);
    let (dir, names) = store(&node);
    let mut counted = count_store(&dir, &[names[2].clone()], &[]).unwrap();
    let before = counted.clone();
    std::fs::write(dir.file(&index_of(&names[2])), vec![1u8; 8192]).unwrap();
    counted.refresh_sizes(&dir);
    assert!(counted.files[&names[2]].index_bytes >= 8192);
    assert_eq!(counted.files[&names[1]], before.files[&names[1]]);
    assert_eq!(
        counted,
        count_store(&dir, &[names[2].clone()], &[]).unwrap()
    );
}
