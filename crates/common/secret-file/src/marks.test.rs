use std::os::unix::fs::symlink;

use super::*;

#[test]
fn a_file_that_is_written_or_replaced_has_another_mark() {
    let dir = tempfile::tempdir().unwrap();
    let (file, link) = (dir.path().join("key"), dir.path().join("link"));
    let marks = FileMarks::of([&file, &link]);
    assert_eq!(marks, marks.again());
    std::fs::write(&file, "one").unwrap();
    let written = marks.again();
    assert_ne!(marks, written);
    assert_eq!(written, written.again());

    // Replaced by a rename with as many bytes and the same time: the inode tells.
    let next = dir.path().join("next");
    std::fs::write(&next, "two").unwrap();
    let time = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::fs::File::options()
        .write(true)
        .open(&next)
        .unwrap()
        .set_modified(time)
        .unwrap();
    std::fs::rename(&next, &file).unwrap();
    let replaced = written.again();
    assert_ne!(written, replaced);

    // A link's target counts, as in a mounted Secret.
    symlink(&file, &link).unwrap();
    let linked = replaced.again();
    std::fs::write(&file, "three").unwrap();
    assert_ne!(linked, linked.again());
    std::fs::remove_file(&file).unwrap();
    assert_ne!(linked, linked.again());
}
