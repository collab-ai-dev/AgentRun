#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::symlink;

use super::*;

fn id(path: &Path) -> FileId {
    regular(path).unwrap()
}

#[test]
fn a_store_s_file_is_found_with_one_list_and_a_miss_does_not_list_again_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("decoded");
    fs::create_dir(&store).unwrap();
    for name in ["a.img", "b.img", ".staged"] {
        fs::write(store.join(name), name).unwrap();
    }
    fs::create_dir(store.join("bases")).unwrap();
    let linked = dir.path().join("image");
    fs::hard_link(store.join("b.img"), &linked).unwrap();
    let hidden = dir.path().join("hidden");
    fs::hard_link(store.join(".staged"), &hidden).unwrap();

    let images = StoreImages::default();
    let lists = Cell::new(0);
    let find = |file| {
        images.find(file, || {
            lists.set(lists.get() + 1);
            vec![dir.path().join("absent"), store.clone()]
        })
    };
    for _ in 0..3 {
        assert_eq!(find(id(&linked)), Some(store.join("b.img")));
    }
    assert_eq!(find(id(&store.join("a.img"))), Some(store.join("a.img")));
    // What a writer still stages is no file of the store.
    assert_eq!(find(id(&hidden)), None);
    assert_eq!(lists.get(), 1);
}

#[test]
fn a_store_s_file_that_was_made_again_is_not_the_one_a_checkpoint_links() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("decoded");
    fs::create_dir(&store).unwrap();
    let named = store.join("a.img");
    fs::write(&named, "first").unwrap();
    let linked = dir.path().join("image");
    fs::hard_link(&named, &linked).unwrap();
    let images = StoreImages::default();
    let find = |file| images.find(file, || vec![store.clone()]);
    assert_eq!(find(id(&linked)), Some(named.clone()));
    fs::remove_file(&named).unwrap();
    fs::write(&named, "again").unwrap();
    assert_eq!(find(id(&linked)), None);
}

#[test]
fn the_names_of_a_process_are_known_with_one_list_of_what_stood_before() {
    let dir = tempfile::tempdir().unwrap();
    let root = DeltaRoot::open(&dir.path().join("deltas")).unwrap();
    let named = |run: &str, own: &str| {
        let path = root.vms().join(run);
        symlink(own, &path).unwrap();
        path
    };
    let before = named("one.g1", "p1");
    let names = RunNames::default();
    let made = named("two.g1", "p2");
    names.named("p2", made.clone());
    let of = |own: &str| names.of(own, [&root].into_iter()).unwrap();
    assert_eq!(of("p1"), [before]);
    assert_eq!(of("p2"), [made]);
    // No list after the first: a name nobody told of stays unknown.
    named("three.g1", "p3");
    assert!(of("p3").is_empty());
    names.forget("p1");
    assert!(of("p1").is_empty());
}
