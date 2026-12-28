use super::*;

#[test]
fn the_names_of_a_chain_directory() {
    assert_eq!(writer_name(0), "drive-0.cow");
    assert_eq!(writer_generation_name(1, 3), "drive-1.3.cow");
    assert_eq!(base_name(2), "drive-2.base");
    assert_eq!(image_name(2), "drive-2.img");
    assert_eq!(sealed_name("ck", 0, None), "ck.d0.cow");
    assert_eq!(sealed_name("ck", 1, Some(2)), "ck.d1.2.cow");
    assert_eq!(index_name("ck.d0.cow"), "ck.d0.cow.index");
    assert_eq!(fold_name(0, "ck.d0.cow"), "drive-0.fold.ck.d0.cow");
}

#[test]
fn a_writer_generation_is_one_past_the_largest_that_has_a_name() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(next_writer_name(dir.path(), 0), "drive-0.1.cow");
    assert_eq!(newest_writer_name(dir.path(), 0), "drive-0.cow");
    std::fs::write(dir.path().join("drive-0.cow"), b"").unwrap();
    assert_eq!(next_writer_name(dir.path(), 0), "drive-0.1.cow");
    // A cut removes the name of the writer that it sealed: the generations have gaps.
    std::fs::write(dir.path().join("drive-0.3.cow"), b"").unwrap();
    assert_eq!(newest_writer_name(dir.path(), 0), "drive-0.3.cow");
    assert_eq!(next_writer_name(dir.path(), 0), "drive-0.4.cow");
    // A dangling symlink takes its name too.
    std::os::unix::fs::symlink("missing", dir.path().join("drive-0.7.cow")).unwrap();
    assert_eq!(next_writer_name(dir.path(), 0), "drive-0.8.cow");
    assert_eq!(next_writer_name(dir.path(), 1), "drive-1.1.cow");
    assert_eq!(newest_writer_name(dir.path(), 1), "drive-1.cow");
}

#[test]
fn temporary_names_are_distinct_and_recognized() {
    let a = temporary_name("x.index", "index");
    let b = temporary_name("x.index", "index");
    assert_ne!(a, b);
    assert!(is_temporary(&a));
    assert!(!is_temporary("x.index"));
    assert!(check_name(&a).is_err());
}

#[test]
fn only_plain_names_are_taken() {
    check_name("ck-1.d0.cow").unwrap();
    for bad in ["", ".", "..", "a/b", ".owner", "a\0b", &"x".repeat(256)] {
        assert!(check_name(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_capture_s_hold_is_its_checkpoint_directory_s_name_staged_or_not() {
    assert_eq!(
        hold_of_checkpoint(std::path::Path::new("/d/snapshots/fc-1-ab")).as_deref(),
        Some("fc-1-ab")
    );
    assert_eq!(
        hold_of_checkpoint(std::path::Path::new("/d/snapshots/.fc-1-ab.tmp")).as_deref(),
        Some("fc-1-ab")
    );
    assert_eq!(hold_of_checkpoint(std::path::Path::new("/")), None);
    assert_eq!(staging_name("fc-1-ab"), ".fc-1-ab.tmp");
}
