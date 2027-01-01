#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// The names a probe left in `dir`.
fn left(dir: &Path) -> Vec<std::ffi::OsString> {
    let entries = fs::read_dir(dir).unwrap();
    entries.map(|entry| entry.unwrap().file_name()).collect()
}

/// The magic of `dir`'s file system (`statfs`).
#[cfg(target_os = "linux")]
fn kind(dir: &Path) -> i64 {
    rustix::fs::statfs(dir).unwrap().f_type as i64
}

/// Linux only: elsewhere nothing opens a file for direct I/O, which the probe asks for.
#[cfg(target_os = "linux")]
#[test]
fn a_file_system_that_nodes_run_on_passes_and_keeps_nothing_of_the_probe() {
    const EXT4: i64 = 0xEF53;
    const XFS: i64 = 0x5846_5342;
    let dir = tempfile::tempdir().unwrap();
    if ![EXT4, XFS].contains(&kind(dir.path())) {
        return;
    }
    probe(dir.path(), false).unwrap();
    probe(dir.path(), true).unwrap();
    assert!(left(dir.path()).is_empty());
}

/// Linux only: its memory file system is the one every host has that no node may use.
#[cfg(target_os = "linux")]
#[test]
fn a_file_system_that_cannot_hold_deltas_is_refused_by_the_check_it_fails() {
    const TMPFS: i64 = 0x0102_1994;
    let shm = Path::new("/dev/shm");
    if !shm.is_dir() || kind(shm) != TMPFS {
        return;
    }
    let Ok(dir) = tempfile::tempdir_in(shm) else {
        return;
    };
    // A memory file system takes no direct I/O before Linux 6.6, and has no extent map.
    let error = probe(dir.path(), true).unwrap_err();
    assert!(
        matches!(error, crate::EngineError::FileSystem { .. }),
        "{error:?}"
    );
    let text = error.to_string();
    assert!(
        text.contains("no direct I/O") || text.contains("no extent map"),
        "{text}"
    );
    assert!(text.contains(&format!("{:?}", dir.path())), "{text}");
    assert!(left(dir.path()).is_empty());
}

/// Not on Linux: the engine opens no file for direct I/O, so no root of a node passes.
#[cfg(not(target_os = "linux"))]
#[test]
fn a_host_without_direct_io_is_refused_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let error = probe(dir.path(), true).unwrap_err().to_string();
    assert!(error.contains("it takes no direct I/O"), "{error}");
    assert!(error.contains(&format!("{:?}", dir.path())), "{error}");
    assert!(left(dir.path()).is_empty());
}

#[test]
fn a_directory_that_is_not_there_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone");
    let error = probe(&gone, false).unwrap_err();
    let absent = rustix::io::Errno::NOENT.raw_os_error();
    assert_eq!(error.raw_os_error(), Some(absent));
    assert!(error.to_string().contains("gone"), "{error}");
}

#[test]
fn a_call_the_file_system_does_not_have_is_its_refusal_and_another_failure_is_not() {
    use rustix::io::Errno;
    let failed = |errno: Errno| -> Result<()> {
        Err(std::io::Error::from(errno)).context(IoSnafu { op: "punch" })
    };
    let dir = Path::new("/data/deltas");
    let refused = needs(dir, "it punches no holes", failed(Errno::OPNOTSUPP)).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the file system of \"/data/deltas\" cannot hold deltas: it punches no holes"
    );
    let full = needs(dir, "it punches no holes", failed(Errno::NOSPC)).unwrap_err();
    assert!(full.is_no_space());
}
