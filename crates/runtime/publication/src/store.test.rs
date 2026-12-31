use std::fs;
use std::os::unix::fs::MetadataExt;

use agentrun_identity::ObjectDigest;

use super::*;
use crate::FailureClass;
use crate::testkit::{Checkpoint, operation};

fn name_of(bytes: &[u8]) -> ObjectName {
    ObjectName::Content(ObjectDigest::of_bytes(bytes))
}

#[test]
fn a_closure_is_laid_out_once_and_answered_from_after() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let laid = store
        .lay_out(
            &checkpoint.artifact,
            &checkpoint.operation,
            &checkpoint.dir,
            &checkpoint.row.layout,
            &[],
        )
        .unwrap();
    assert!(!laid.reused);
    assert_eq!(laid.dir, store.closure_dir(&checkpoint.artifact));
    for entry in &checkpoint.row.layout {
        let copied = fs::read(laid.dir.join(&entry.name)).unwrap();
        assert_eq!(copied, fs::read(checkpoint.dir.join(&entry.name)).unwrap());
    }
    // The source goes; a retried step answers from the laid-out copy.
    fs::remove_dir_all(&checkpoint.dir).unwrap();
    let again = store
        .lay_out(
            &checkpoint.artifact,
            &operation(),
            &checkpoint.dir,
            &checkpoint.row.layout,
            &[],
        )
        .unwrap();
    assert!(again.reused);
    assert_eq!(again.copied_bytes, 0);
}

#[test]
fn a_file_that_a_chain_stands_for_is_not_copied() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let lay_out = |chained: &[&str]| {
        store.lay_out(
            &checkpoint.artifact,
            &checkpoint.operation,
            &checkpoint.dir,
            &checkpoint.row.layout,
            chained,
        )
    };
    let laid = lay_out(&["memory.bin"]).unwrap();
    assert!(!laid.dir.join("memory.bin").exists());
    assert!(laid.dir.join("vmstate.bin").exists());
    assert!(lay_out(&["memory.bin"]).unwrap().reused);
    // A later plan that reads the file has it copied.
    let whole = lay_out(&[]).unwrap();
    assert!(!whole.reused && whole.copied_bytes > laid.copied_bytes);
    assert_eq!(
        fs::read(whole.dir.join("memory.bin")).unwrap(),
        fs::read(checkpoint.dir.join("memory.bin")).unwrap()
    );
    assert!(lay_out(&["memory.bin"]).unwrap().reused);
    // One whose checkpoint is gone too has no file to read, and the layout stays.
    fs::remove_dir_all(&whole.dir).unwrap();
    let laid = lay_out(&["memory.bin"]).unwrap();
    fs::remove_dir_all(&checkpoint.dir).unwrap();
    let error = lay_out(&[]).unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Gone { .. }),
        "{error}"
    );
    assert!(laid.dir.join("vmstate.bin").exists());
}

#[test]
fn a_stale_staging_directory_is_removed_first() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let staging = store.root().join(format!(
        ".{}.{}.staging",
        checkpoint.artifact, checkpoint.operation
    ));
    fs::create_dir_all(staging.join("junk")).unwrap();
    fs::write(staging.join("junk/half"), b"half a copy").unwrap();
    let laid = store
        .lay_out(
            &checkpoint.artifact,
            &checkpoint.operation,
            &checkpoint.dir,
            &checkpoint.row.layout,
            &[],
        )
        .unwrap();
    assert!(!staging.exists());
    assert!(!laid.dir.join("junk").exists());
}

#[test]
fn a_closure_unlike_its_seal_ends_the_step() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    for change in ["grow", "add", "remove", "symlink"] {
        let checkpoint = Checkpoint::new(&root.path().join(change));
        match change {
            "grow" => {
                let file = fs::OpenOptions::new()
                    .append(true)
                    .open(checkpoint.dir.join("memory.bin"))
                    .unwrap();
                file.set_len(file.metadata().unwrap().len() + 4096).unwrap();
            }
            "add" => fs::write(checkpoint.dir.join("extra"), b"x").unwrap(),
            "remove" => fs::remove_file(checkpoint.dir.join("vmstate.bin")).unwrap(),
            _ => std::os::unix::fs::symlink("/etc/hosts", checkpoint.dir.join("config/link"))
                .unwrap(),
        }
        let error = store
            .lay_out(
                &checkpoint.artifact,
                &checkpoint.operation,
                &checkpoint.dir,
                &checkpoint.row.layout,
                &[],
            )
            .unwrap_err();
        assert_eq!(error.class(), FailureClass::Terminal, "{change}: {error}");
        assert!(
            !store.closure_dir(&checkpoint.artifact).exists(),
            "{change}"
        );
    }
}

#[test]
fn a_gone_checkpoint_directory_is_gone() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    fs::remove_dir_all(&checkpoint.dir).unwrap();
    let error = store
        .lay_out(
            &checkpoint.artifact,
            &checkpoint.operation,
            &checkpoint.dir,
            &checkpoint.row.layout,
            &[],
        )
        .unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Gone { .. }),
        "{error}"
    );
}

#[test]
fn an_object_is_linked_once_and_found_present_after() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let source = root.path().join("blob");
    fs::write(&source, b"blob bytes").unwrap();
    let name = name_of(b"blob bytes");
    assert_eq!(
        store.link_object(&name, &source, 10).unwrap(),
        Placed::Linked
    );
    assert_eq!(
        fs::metadata(store.object_path(&name)).unwrap().ino(),
        fs::metadata(&source).unwrap().ino()
    );
    assert_eq!(
        store.link_object(&name, &source, 10).unwrap(),
        Placed::Present
    );
    assert!(store.holds(&name, 10));
    assert!(!store.holds(&name, 11));
}

#[test]
fn a_name_found_at_another_size_is_moved_aside_and_published_again() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let name = name_of(b"right bytes");
    fs::write(store.object_path(&name), b"torn").unwrap();
    let torn_before = crate::METRICS.torn_objects_total.value();
    assert_eq!(
        store.write_object(&name, b"right bytes").unwrap(),
        Placed::Copied
    );
    assert_eq!(fs::read(store.object_path(&name)).unwrap(), b"right bytes");
    assert!(crate::METRICS.torn_objects_total.value() > torn_before);
    let aside: Vec<_> = fs::read_dir(store.objects().join(".staging"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".torn"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
}

#[test]
fn a_source_of_another_size_than_its_name_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let source = root.path().join("blob");
    fs::write(&source, b"12345").unwrap();
    let name = name_of(b"12345");
    assert!(store.link_object(&name, &source, 6).is_err());
    assert!(!store.object_path(&name).exists());
}

#[test]
fn a_staged_object_is_committed_under_its_name_once() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let name = name_of(b"staged");
    for expected in [Placed::Copied, Placed::Present] {
        let (path, mut file) = store.create_staged("test").unwrap();
        file.write_all(b"staged").unwrap();
        drop(file);
        assert_eq!(store.commit(&path, &name, 6).unwrap(), expected);
        assert!(!path.exists());
    }
    assert!(store.holds(&name, 6));
}

#[test]
fn a_release_takes_the_closure_and_leaves_the_objects() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let laid = store
        .lay_out(
            &checkpoint.artifact,
            &checkpoint.operation,
            &checkpoint.dir,
            &checkpoint.row.layout,
            &[],
        )
        .unwrap();
    let blob = laid.dir.join("vmstate.bin");
    let name = name_of(&fs::read(&blob).unwrap());
    store.link_object(&name, &blob, 8192).unwrap();
    store.release(&checkpoint.artifact).unwrap();
    assert!(!laid.dir.exists());
    assert!(store.holds(&name, 8192));
    store.release(&checkpoint.artifact).unwrap();
}

#[test]
fn a_kept_root_replaces_the_one_kept_before_and_goes_with_the_release() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let artifact = crate::testkit::artifact();
    assert_eq!(store.kept_root(&artifact), None);
    let first = store.keep_root(&artifact, b"first root").unwrap();
    assert_eq!(first, ObjectDigest::of_bytes(b"first root"));
    assert_eq!(fs::read(store.root_path(&first)).unwrap(), b"first root");
    let second = store.keep_root(&artifact, b"second root").unwrap();
    assert!(
        !store.root_path(&first).exists(),
        "the root kept before goes"
    );
    assert_eq!(store.kept_root(&artifact), Some(second));
    store.release(&artifact).unwrap();
    assert!(!store.root_path(&second).exists());
    assert_eq!(store.kept_root(&artifact), None);
    assert_eq!(fs::read_dir(store.roots()).unwrap().count(), 0);
}

#[test]
fn what_a_writer_left_half_made_is_told_once_it_is_old() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let day = Duration::from_secs(24 * 3600);
    let aged = |path: PathBuf, age: Duration| {
        if path
            .extension()
            .is_some_and(|extension| extension == "staging")
        {
            fs::create_dir(&path).unwrap();
        } else {
            fs::write(&path, b"half").unwrap();
        }
        let file = File::open(&path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
        path
    };
    let staging = store.objects().join(".staging");
    let old = 25 * day / 24;
    let mut left = vec![
        aged(staging.join("memory.1.partial"), old),
        aged(staging.join("sha256:00.1.torn"), old),
        aged(store.root().join(".a.b.staging"), old),
        aged(store.root().join("a.encoded.1.partial"), old),
        aged(store.roots().join("sha256:00.1.partial"), old),
    ];
    // What a writer may still be at, and what is whole.
    aged(staging.join("memory.2.partial"), day / 24);
    aged(store.root().join(".a.c.staging"), day / 24);
    aged(store.root().join("a.encoded.json"), old);
    aged(store.roots().join("sha256:01"), old);
    aged(store.objects().join("sha256:02"), old);
    let mut told = store.left_half_made(day).unwrap();
    left.sort();
    told.sort();
    assert_eq!(told, left);
}
