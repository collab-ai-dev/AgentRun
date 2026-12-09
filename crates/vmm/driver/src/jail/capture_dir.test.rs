use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use super::*;

/// What a capture whose memory went into a lent layer makes.
const NAMES: [&str; 2] = ["config.json", "state.json"];
/// What a capture that writes upstream's own memory file makes.
const ALL: [&str; 3] = ["config.json", "state.json", "memory-ranges"];

/// A staging directory made as a spawn makes it, and a checkpoint directory beside it.
fn made() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(CAPTURE_DIR);
    make(&dir).unwrap();
    let into = root.path().join("checkpoint");
    fs::create_dir(&into).unwrap();
    (root, dir, into)
}

/// The owner of `path`: this process's user where it made it.
fn me(path: &Path) -> u32 {
    fs::metadata(path).unwrap().uid()
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o777
}

fn count(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

#[test]
fn the_directory_is_its_owner_s_alone_and_made_once() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(CAPTURE_DIR);
    make(&dir).unwrap();
    assert!(dir.is_dir());
    assert_eq!(mode(&dir), CAPTURE_DIR_MODE);
    // Made again: what it holds stays, and its mode is its owner's alone again.
    fs::write(dir.join("kept"), b"x").unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    make(&dir).unwrap();
    assert!(dir.join("kept").exists());
    assert_eq!(mode(&dir), CAPTURE_DIR_MODE);
    // A file of that name, or a link to a directory, is no staging directory.
    let file = root.path().join("file");
    fs::write(&file, b"x").unwrap();
    let error = make(&file).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert!(error.to_string().contains("is not a directory"), "{error}");
    let link = root.path().join("link");
    symlink(&dir, &link).unwrap();
    assert!(make(&link).is_err());
}

#[test]
fn a_capture_s_files_move_into_the_checkpoint_and_anything_else_goes() {
    let (_root, dir, into) = made();
    let uid = me(&dir);
    for name in ALL {
        fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
    // What the VMM made beside the capture's files.
    fs::write(dir.join("stray"), b"x").unwrap();
    fs::create_dir(dir.join("nested")).unwrap();
    fs::write(dir.join("nested").join("deep"), b"x").unwrap();
    symlink("/etc/passwd", dir.join("link")).unwrap();
    take(&dir, &into, &ALL, uid, false).unwrap();
    for name in ALL {
        let moved = into.join(name);
        assert!(fs::symlink_metadata(&moved).unwrap().is_file());
        assert_eq!(fs::read(&moved).unwrap(), name.as_bytes());
    }
    assert_eq!(count(&into), ALL.len());
    assert_eq!(count(&dir), 0);
    assert!(fs::metadata("/etc/passwd").is_ok());
}

#[test]
fn a_name_the_checkpoint_holds_is_never_replaced() {
    let (_root, dir, into) = made();
    let uid = me(&dir);
    // The node made the image in the checkpoint and lent it by descriptor alone.
    fs::write(into.join("memory-ranges"), b"the node's image").unwrap();
    for name in ALL {
        fs::write(dir.join(name), b"the VMM's").unwrap();
    }
    let error = take(&dir, &into, &ALL, uid, false).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(
        fs::read(into.join("memory-ranges")).unwrap(),
        b"the node's image"
    );
    // What moved before the refusal went, and so did what stayed behind.
    assert!(!into.join("config.json").exists());
    assert!(!into.join("state.json").exists());
    assert_eq!(count(&dir), 0);
    // A lent layer's capture names no memory file: the VMM's files land beside the image.
    for name in NAMES {
        fs::write(dir.join(name), b"the VMM's").unwrap();
    }
    take(&dir, &into, &NAMES, uid, false).unwrap();
    assert_eq!(count(&into), ALL.len());
    assert_eq!(
        fs::read(into.join("memory-ranges")).unwrap(),
        b"the node's image"
    );
}

#[test]
fn a_link_a_second_name_or_another_owner_s_file_is_refused_whole() {
    let (_root, dir, into) = made();
    let uid = me(&dir);
    // A link moves as a link, and is refused where it lands.
    fs::write(dir.join("config.json"), b"{}").unwrap();
    symlink("/etc/passwd", dir.join("state.json")).unwrap();
    assert!(take(&dir, &into, &NAMES, uid, false).is_err());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    assert!(fs::metadata("/etc/passwd").is_ok());
    // A file with a second name.
    fs::write(dir.join("config.json"), b"{}").unwrap();
    fs::write(dir.join("state.json"), b"{}").unwrap();
    fs::hard_link(dir.join("state.json"), dir.join("other")).unwrap();
    assert!(take(&dir, &into, &NAMES, uid, false).is_err());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    // A file of another user than the VMM's.
    for name in NAMES {
        fs::write(dir.join(name), b"{}").unwrap();
    }
    assert!(take(&dir, &into, &NAMES, uid.wrapping_add(1), false).is_err());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    // A file the VMM never made.
    fs::write(dir.join("config.json"), b"{}").unwrap();
    assert!(take(&dir, &into, &NAMES, uid, false).is_err());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_lent_directory_is_the_account_s_until_it_is_taken_back() {
    let (_root, dir, _into) = made();
    let uid = me(&dir);
    // A lend starts empty, whatever a capture before it left.
    fs::write(dir.join("left"), b"x").unwrap();
    fs::create_dir(dir.join("nested")).unwrap();
    fs::write(dir.join("nested").join("deep"), b"x").unwrap();
    // A node that is not user 0 lends nothing and takes nothing back.
    lend(&dir, None).unwrap();
    assert_eq!(count(&dir), 0);
    take_back(&dir, None).unwrap();
    assert_eq!(me(&dir), uid);
    assert_eq!(mode(&dir), CAPTURE_DIR_MODE);
    // Only user 0 gives a directory to another account.
    let account = (4_000_001, 4_000_002);
    if uid != 0 {
        assert!(lend(&dir, Some(account)).is_err());
        return;
    }
    fs::write(dir.join("left"), b"x").unwrap();
    lend(&dir, Some(account)).unwrap();
    assert_eq!(count(&dir), 0);
    let meta = fs::metadata(&dir).unwrap();
    assert_eq!((meta.uid(), meta.gid()), account);
    assert_eq!(meta.mode() & 0o777, CAPTURE_DIR_MODE);
    take_back(&dir, Some(account)).unwrap();
    let meta = fs::metadata(&dir).unwrap();
    assert_eq!((meta.uid(), meta.gid()), (0, 0));
    // A taken file becomes user 0's.
    for name in NAMES {
        fs::write(dir.join(name), b"{}").unwrap();
        std::os::unix::fs::chown(dir.join(name), Some(account.0), Some(account.1)).unwrap();
    }
    let into = dir.parent().unwrap().join("checkpoint");
    take(&dir, &into, &NAMES, account.0, true).unwrap();
    for name in NAMES {
        let meta = fs::metadata(into.join(name)).unwrap();
        assert_eq!((meta.uid(), meta.gid()), (0, 0));
    }
}

#[test]
fn one_filesystem_is_told_from_another() {
    let (root, dir, into) = made();
    assert!(same_filesystem(&dir, &into).unwrap());
    assert!(same_filesystem(&dir, root.path()).unwrap());
    // `/dev` is a filesystem of its own on Linux and macOS alike; it is only read.
    assert!(!same_filesystem(&dir, Path::new("/dev")).unwrap());
    assert!(!same_filesystem(Path::new("/dev"), &into).unwrap());
    // A path that is not there answers nothing.
    let error = same_filesystem(&dir, &root.path().join("missing")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn a_lent_link_goes_and_the_file_it_names_stays() {
    let (_root, dir, into) = made();
    // The node makes the output empty in the checkpoint and links it into the lent directory.
    let file = into.join("snapshot.vmstate");
    fs::write(&file, b"").unwrap();
    lend(&dir, None).unwrap();
    fs::hard_link(&file, dir.join("snapshot.vmstate")).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().nlink(), 2);
    // What the VMM writes through the link is the checkpoint's file.
    fs::write(dir.join("snapshot.vmstate"), b"the guest's state").unwrap();
    take_back(&dir, None).unwrap();
    clear(&dir).unwrap();
    assert_eq!(count(&dir), 0);
    assert_eq!(mode(&dir), CAPTURE_DIR_MODE);
    assert_eq!(fs::read(&file).unwrap(), b"the guest's state");
    assert_eq!(fs::metadata(&file).unwrap().nlink(), 1);
    // The next lend finds the directory empty, and the checkpoint keeps the file.
    lend(&dir, None).unwrap();
    assert_eq!(count(&dir), 0);
    assert!(file.exists());
}
