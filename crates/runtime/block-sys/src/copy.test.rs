use std::fs::{self, File};
use std::os::unix::fs::{FileExt, PermissionsExt};

use super::*;

fn source(dir: &Path, length: u64, writes: &[(u64, u8, usize)]) -> PathBuf {
    let path = dir.join("source");
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    file.set_len(length).unwrap();
    for (at, byte, len) in writes {
        file.write_all_at(&vec![*byte; *len], *at).unwrap();
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o440)).unwrap();
    path
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_copy_has_the_source_bytes_length_and_mode() {
    let dir = tempfile::tempdir().unwrap();
    let writes = [
        (0, 1u8, 4096),
        (3 << 20, 2, 3 << 20),
        ((9 << 20) - 100, 3, 100),
    ];
    let src = source(dir.path(), 9 << 20, &writes);
    let target = dir.path().join("target");
    let report = ExtentCopy::with_buffer(64 << 10)
        .copy_to(&src, &target)
        .unwrap();
    assert_eq!(report.length, 9 << 20);
    assert!(report.data_bytes >= 4096 + (3 << 20) + 100);
    assert!(report.extents >= 1);
    assert_eq!(fs::read(&src).unwrap(), fs::read(&target).unwrap());
    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o440);
    assert_eq!(names(dir.path()), vec!["source", "target"]);
}

#[test]
fn a_copy_replaces_an_existing_target() {
    let dir = tempfile::tempdir().unwrap();
    let src = source(dir.path(), 1 << 20, &[(4096, 9, 4096)]);
    let target = dir.path().join("target");
    fs::write(&target, b"older").unwrap();
    ExtentCopy::new().copy_to(&src, &target).unwrap();
    assert_eq!(fs::read(&src).unwrap(), fs::read(&target).unwrap());
}

#[test]
fn a_failed_copy_removes_only_its_staged_name() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let target = dir.path().join("target");
    fs::write(&target, b"kept").unwrap();
    assert!(ExtentCopy::new().copy_to(&missing, &target).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"kept");
    assert_eq!(names(dir.path()), vec!["target"]);
}

#[test]
fn a_target_with_no_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let src = source(dir.path(), 4096, &[]);
    let error = ExtentCopy::new().copy_to(&src, Path::new("/")).unwrap_err();
    assert!(matches!(error, crate::BlockError::Path { .. }), "{error:?}");
}

#[test]
fn a_copy_between_open_files_keeps_the_holes_zero() {
    let dir = tempfile::tempdir().unwrap();
    let src = source(dir.path(), 2 << 20, &[(1 << 20, 5, 4096)]);
    let from = File::open(&src).unwrap();
    let to = tempfile::tempfile().unwrap();
    let report = ExtentCopy::new().copy(&from, &to).unwrap();
    assert_eq!(report.length, 2 << 20);
    let mut got = vec![0u8; 2 << 20];
    to.read_exact_at(&mut got, 0).unwrap();
    assert_eq!(got, fs::read(&src).unwrap());
}
