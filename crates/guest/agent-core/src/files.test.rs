use std::os::unix::fs::PermissionsExt;

use agentrun_guest_wire::AgentErrorCode;

use super::*;

fn open(path: &Path, commit: TransferCommit) -> UploadOpen {
    UploadOpen {
        path: path.to_str().unwrap().to_string(),
        commit,
        create: true,
        truncate: true,
        mode: None,
        transfer_id: 42,
    }
}

#[test]
fn an_atomic_upload_writes_beside_its_target_and_renames_over_it() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("t.txt");
    std::fs::write(&target, b"before").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
    let mut sink = open_upload(&open(&target, TransferCommit::Atomic)).unwrap();
    sink.write_at(0, b"after").unwrap();
    let temporary = dir.path().join(".t.txt.agentrun-upload.42");
    assert!(temporary.exists());
    assert_eq!(std::fs::read(&target).unwrap(), b"before");
    sink.commit().unwrap();
    assert!(!temporary.exists());
    assert_eq!(std::fs::read(&target).unwrap(), b"after");
    // The replaced file's mode is kept.
    let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o640);
}

#[test]
fn an_atomic_upload_takes_a_named_mode_and_an_abort_leaves_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("t");
    let mut named = open(&target, TransferCommit::Atomic);
    named.mode = Some(0o600);
    let mut sink = open_upload(&named).unwrap();
    sink.write_at(0, b"x").unwrap();
    sink.commit().unwrap();
    assert_eq!(
        std::fs::metadata(&target).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    let sink = open_upload(&open(&target, TransferCommit::Atomic)).unwrap();
    sink.abort();
    assert_eq!(std::fs::read(&target).unwrap(), b"x");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn an_in_place_upload_creates_cuts_or_refuses_as_asked() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("new");
    let mut created = open(&target, TransferCommit::InPlace);
    created.mode = Some(0o600);
    let mut sink = open_upload(&created).unwrap();
    sink.write_at(3, b"end").unwrap();
    sink.commit().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"\0\0\0end");
    assert_eq!(
        std::fs::metadata(&target).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    let mut keep = open(&target, TransferCommit::InPlace);
    keep.truncate = false;
    let mut sink = open_upload(&keep).unwrap();
    sink.write_at(0, b"AB").unwrap();
    sink.commit().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"AB\0end");
    let mut absent = open(&dir.path().join("absent"), TransferCommit::InPlace);
    absent.create = false;
    assert_eq!(
        open_upload(&absent).err().unwrap().code,
        AgentErrorCode::NotFound
    );
}

#[test]
fn only_regular_files_and_devices_move() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let error = open_upload(&open(&socket, TransferCommit::InPlace))
        .err()
        .unwrap();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    assert!(open_download(socket.to_str().unwrap()).is_err());
    assert!(open_download(dir.path().to_str().unwrap()).is_err());
    assert_eq!(
        open_download("relative").err().unwrap().code,
        AgentErrorCode::InvalidRequest
    );
    // A character device moves; its size reads as its end.
    let (mut null, size) = open_download("/dev/null").unwrap();
    assert_eq!(size, 0);
    let mut buffer = [0u8; 4];
    assert_eq!(null.read_at(0, &mut buffer).unwrap(), 0);
}

#[test]
fn a_download_reads_at_its_offsets() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f");
    std::fs::write(&file, b"0123456789").unwrap();
    let (mut source, size) = open_download(file.to_str().unwrap()).unwrap();
    assert_eq!(size, 10);
    let mut buffer = [0u8; 4];
    assert_eq!(source.read_at(6, &mut buffer).unwrap(), 4);
    assert_eq!(&buffer, b"6789");
    assert_eq!(source.read_at(10, &mut buffer).unwrap(), 0);
}

#[test]
fn a_stat_follows_a_link_only_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f");
    std::fs::write(&file, b"abc").unwrap();
    let link = dir.path().join("l");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let request = |follow| FileStatRequest {
        follow_symlinks: follow,
        path: link.to_str().unwrap().to_string(),
    };
    assert_eq!(stat(&request(None)).unwrap().kind, FileKind::Symlink);
    let followed = stat(&request(Some(true))).unwrap();
    assert_eq!(followed.kind, FileKind::Regular);
    assert_eq!(followed.size, 3);
    assert!(followed.modified_unix_nanos > 0);
    assert!(followed.mode.is_some());
    let directory = stat(&FileStatRequest {
        follow_symlinks: None,
        path: dir.path().to_str().unwrap().to_string(),
    })
    .unwrap();
    assert_eq!(directory.kind, FileKind::Directory);
    let missing = stat(&FileStatRequest {
        follow_symlinks: None,
        path: dir.path().join("none").to_str().unwrap().to_string(),
    })
    .unwrap_err();
    assert_eq!(missing.code, AgentErrorCode::NotFound);
}

#[test]
fn an_atomic_upload_replaces_what_a_link_names_and_keeps_the_link() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("shared")).unwrap();
    std::fs::write(dir.path().join("shared/config"), b"before").unwrap();
    let link = |name: &str, to: &str| {
        let link = dir.path().join(name);
        std::os::unix::fs::symlink(to, &link).unwrap();
        link
    };
    let to_file = link("config", "shared/config");
    let to_nothing = link("new", "shared/new");
    let around = link("around", "around");
    for (target, lands) in [(&to_file, "shared/config"), (&to_nothing, "shared/new")] {
        let mut sink = open_upload(&open(target, TransferCommit::Atomic)).unwrap();
        sink.write_at(0, b"after").unwrap();
        sink.commit().unwrap();
        assert!(std::fs::symlink_metadata(target).unwrap().is_symlink());
        assert_eq!(std::fs::read(dir.path().join(lands)).unwrap(), b"after");
    }
    assert!(open_upload(&open(&around, TransferCommit::Atomic)).is_err());
    let device = open(Path::new("/dev/null"), TransferCommit::Atomic);
    let refused = open_upload(&device).err().unwrap();
    assert_eq!(refused.code, AgentErrorCode::InvalidRequest);
}

#[test]
fn an_atomic_upload_that_is_dropped_leaves_nothing_and_writes_through_no_leftover() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("t");
    let elsewhere = dir.path().join("elsewhere");
    std::fs::write(&elsewhere, b"another's").unwrap();
    // A link where the upload writes: made by who knows its name.
    let beside = dir.path().join(".t.agentrun-upload.42");
    std::os::unix::fs::symlink(&elsewhere, &beside).unwrap();
    let mut sink = open_upload(&open(&target, TransferCommit::Atomic)).unwrap();
    sink.write_at(0, b"x").unwrap();
    assert_eq!(std::fs::read(&elsewhere).unwrap(), b"another's");
    let mode = std::fs::symlink_metadata(&beside)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o7777, 0o600);
    drop(sink);
    assert!(!beside.exists() && !target.exists());
}

#[test]
fn a_replaced_file_s_owner_and_mode_go_on_unless_the_open_names_a_mode() {
    let dir = tempfile::tempdir().unwrap();
    let replaced = dir.path().join("replaced");
    std::fs::write(&replaced, b"").unwrap();
    std::fs::set_permissions(&replaced, std::fs::Permissions::from_mode(0o640)).unwrap();
    let replaced = std::fs::metadata(&replaced).unwrap();
    let file = File::create(dir.path().join("new")).unwrap();
    let mode = || file.metadata().unwrap().permissions().mode() & 0o7777;
    settle(&file, Some(&replaced), None, Some((1, 1))).unwrap();
    assert_eq!(mode(), 0o640);
    settle(&file, Some(&replaced), Some(0o600), None).unwrap();
    assert_eq!(mode(), 0o600);
    settle(&file, None, None, None).unwrap();
    assert_eq!(mode(), DEFAULT_MODE);
    assert_eq!(file.metadata().unwrap().uid(), replaced.uid());
}
