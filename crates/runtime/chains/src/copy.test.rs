use std::os::unix::fs::PermissionsExt;

use super::*;

fn source(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("base");
    let file = fs::File::create(&path).unwrap();
    file.set_len(1 << 20).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&file, &[3u8; 4096], 8192).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    path
}

#[test]
fn a_link_on_one_filesystem_is_a_hard_link() {
    let dir = tempfile::tempdir().unwrap();
    let from = source(dir.path());
    let to = dir.path().join("kept");
    assert_eq!(link_or_copy(&from, &to).unwrap(), LinkOutcome::Linked);
    assert_eq!(
        fs::metadata(&to).unwrap().ino(),
        fs::metadata(&from).unwrap().ino()
    );
    // The same file under the name stands.
    assert_eq!(link_or_copy(&from, &to).unwrap(), LinkOutcome::Existing);
}

#[test]
fn across_filesystems_the_base_is_copied_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let from = source(dir.path());
    let to = dir.path().join("kept");
    let before = METRICS.base_copies();
    let outcome = link_or_copy_with(&from, &to, |_, _| {
        Err(io::Error::from_raw_os_error(
            rustix::io::Errno::XDEV.raw_os_error(),
        ))
    })
    .unwrap();
    let LinkOutcome::Copied(report) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(report.length, 1 << 20);
    assert!(METRICS.base_copies() > before);
    assert_eq!(fs::read(&from).unwrap(), fs::read(&to).unwrap());
    assert_ne!(
        fs::metadata(&to).unwrap().ino(),
        fs::metadata(&from).unwrap().ino()
    );
    assert_eq!(
        fs::metadata(&to).unwrap().permissions().mode() & 0o777,
        0o444
    );
}

#[test]
fn another_file_under_the_name_is_refused_and_the_link_limit_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let from = source(dir.path());
    let to = dir.path().join("kept");
    fs::write(&to, b"other").unwrap();
    assert!(matches!(
        link_or_copy(&from, &to),
        Err(crate::ChainError::Refused { .. })
    ));
    let limited = link_or_copy_with(&from, &dir.path().join("x"), |_, _| {
        Err(io::Error::from_raw_os_error(
            rustix::io::Errno::MLINK.raw_os_error(),
        ))
    });
    assert!(matches!(limited, Err(crate::ChainError::LinkLimit { .. })));
}
