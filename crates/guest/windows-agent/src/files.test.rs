use super::*;

fn temp_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "agentrun-windows-files-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(path: &std::path::Path, commit: TransferCommit, create: bool) -> UploadOpen {
    UploadOpen {
        path: path.to_str().unwrap().to_string(),
        commit,
        create,
        truncate: true,
    }
}

#[test]
fn an_atomic_upload_replaces_its_target_only_at_commit() {
    let dir = temp_dir();
    let target = dir.join("file.txt");
    std::fs::write(&target, b"old contents").unwrap();
    let mut sink = open_upload(&open(&target, TransferCommit::Atomic, true)).unwrap();
    sink.write_at(0, b"new").unwrap();
    sink.write_at(3, b" bytes").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"old contents");
    sink.commit().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"new bytes");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_aborted_atomic_upload_leaves_the_target() {
    let dir = temp_dir();
    let target = dir.join("file.txt");
    std::fs::write(&target, b"kept").unwrap();
    let mut sink = open_upload(&open(&target, TransferCommit::Atomic, true)).unwrap();
    sink.write_at(0, b"lost").unwrap();
    sink.abort();
    assert_eq!(std::fs::read(&target).unwrap(), b"kept");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A tenant's link under the staging name would have the service write to what it points to, and
/// two uploads of one file would write over each other.
#[test]
fn a_staging_file_is_always_a_new_one() {
    let dir = temp_dir();
    let target = dir.join("file.txt");
    let path = target.to_str().unwrap();
    let (_first, first) = create_staging(path).unwrap();
    let (prefix, number) = first.rsplit_once('-').unwrap();
    let next: u64 = number.parse::<u64>().unwrap() + 1;
    let victim = dir.join("victim");
    std::fs::write(&victim, b"kept").unwrap();
    // The next names are taken, other tests of this process among those that take some.
    for taken in next..next + 8 {
        let _ = std::fs::hard_link(&victim, format!("{prefix}-{taken}"));
    }
    let (mut file, second) = create_staging(path).unwrap();
    assert_ne!(first, second);
    std::io::Write::write_all(&mut file, b"new").unwrap();
    assert_eq!(std::fs::read(&victim).unwrap(), b"kept");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_in_place_upload_writes_by_offset_and_a_download_reads_it() {
    let dir = temp_dir();
    let target = dir.join("data.bin");
    let mut sink = open_upload(&open(&target, TransferCommit::InPlace, true)).unwrap();
    sink.write_at(4, b"tail").unwrap();
    sink.write_at(0, b"head").unwrap();
    sink.commit().unwrap();
    let (mut source, size) = open_download(target.to_str().unwrap()).unwrap();
    assert_eq!(size, 8);
    let mut buf = [0u8; 16];
    let read = source.read_at(2, &mut buf).unwrap();
    assert_eq!(&buf[..read], b"adtail");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_files_and_directories_are_refused() {
    let dir = temp_dir();
    let missing = dir.join("missing");
    let error = open_upload(&open(&missing, TransferCommit::InPlace, false))
        .err()
        .unwrap();
    assert_eq!(error.code, agentrun_guest_wire::AgentErrorCode::NotFound);
    assert!(open_upload(&open(&dir, TransferCommit::Atomic, true)).is_err());
    assert!(open_download(dir.to_str().unwrap()).is_err());
    assert!(open_download(missing.to_str().unwrap()).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_stat_has_no_posix_mode() {
    let dir = temp_dir();
    let file = dir.join("f");
    std::fs::write(&file, b"12345").unwrap();
    let answer = stat(&FileStatRequest {
        follow_symlinks: None,
        path: file.to_str().unwrap().to_string(),
    })
    .unwrap();
    assert_eq!(answer.kind, FileKind::Regular);
    assert_eq!(answer.size, 5);
    assert_eq!(answer.mode, None);
    assert!(answer.modified_unix_nanos > 0);
    let directory = stat(&FileStatRequest {
        follow_symlinks: Some(false),
        path: dir.to_str().unwrap().to_string(),
    })
    .unwrap();
    assert_eq!(directory.kind, FileKind::Directory);
    std::fs::remove_dir_all(dir).unwrap();
}
