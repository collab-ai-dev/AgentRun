use super::*;

#[test]
fn an_id_follows_from_the_place_and_is_none_of_the_reserved_ones() {
    let ids: std::collections::BTreeSet<u64> = (0..100u64)
        .flat_map(|dir| (0..100u32).map(move |n| id_of(dir, &n.to_string())))
        .collect();
    assert_eq!(ids.len(), 10_000);
    assert!(
        ids.iter()
            .all(|id| (FIRST_ID..=i64::MAX as u64).contains(id))
    );
    assert_eq!(id_of(1, "a"), id_of(1, "a"));
    // The directory and the name do not run into each other.
    assert_ne!(id_of(0x61, ""), id_of(0, "a"));
}

#[test]
fn a_place_with_any_name_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let kept = Kept {
        home: None,
        id: u64::MAX >> 1,
        dir: true,
        own: Some(Own {
            mode: 0o750,
            uid: 1000,
            gid: u32::MAX - 1,
        }),
    };
    let nodes: Nodes = [((7, "a\nb \"c\"".to_owned()), kept)].into();
    let whole = || nodes.clone().into_iter().collect();
    open(dir.path(), "boot-1").record(&[], 1, whole).unwrap();
    assert_eq!(
        read(dir.path(), "boot-1").unwrap(),
        Found::Whole(nodes.clone())
    );
}
