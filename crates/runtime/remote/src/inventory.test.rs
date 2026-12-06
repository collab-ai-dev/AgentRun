use super::*;

fn digest(n: u8) -> ObjectDigest {
    ObjectDigest::of_bytes(&[n])
}

#[test]
fn a_manifest_is_stated_once_any_of_its_objects_is_complete_in_a_directory() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let complete = |dir: &Path, object: ObjectDigest| {
        std::fs::write(dir.join(ObjectName::Content(object).to_string()), b"x").unwrap();
    };
    complete(second.path(), digest(11));
    // A name that is a directory is not a complete object.
    std::fs::create_dir(
        first
            .path()
            .join(ObjectName::Content(digest(21)).to_string()),
    )
    .unwrap();
    let entries = vec![
        (digest(1), vec![digest(10), digest(11)]),
        (digest(2), vec![digest(21)]),
        (digest(3), vec![digest(11)]),
    ];
    let dirs = vec![first.path().to_owned(), second.path().to_owned()];
    let (held, truncated) = held_complete(&entries, &dirs);
    let mut want = vec![digest(1), digest(3)];
    want.sort();
    assert_eq!((held, truncated), (want, false));
}

#[test]
fn an_inventory_names_at_most_1024_manifests_and_says_it_is_truncated() {
    let dir = tempfile::tempdir().unwrap();
    let object = digest(0);
    std::fs::write(
        dir.path().join(ObjectName::Content(object).to_string()),
        b"x",
    )
    .unwrap();
    let entries: Vec<_> = (0..1100u32)
        .map(|n| (ObjectDigest::of_bytes(&n.to_le_bytes()), vec![object]))
        .collect();
    let (held, truncated) = held_complete(&entries, &[dir.path().to_owned()]);
    assert_eq!(held.len(), MAX_INVENTORY_MANIFESTS);
    assert!(truncated);
    assert!(held.windows(2).all(|pair| pair[0] < pair[1]));
}
