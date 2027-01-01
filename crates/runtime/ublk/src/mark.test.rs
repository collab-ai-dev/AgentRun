use std::fs;

use agentrun_ublk_sys::abi::{UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED};

use super::*;

#[test]
fn a_mark_spells_its_file_name() {
    let mark = DeviceMark::new(0xabc).unwrap();
    assert_eq!(mark.file_name(), "0000000000000abc");
    assert_eq!(DeviceMark::parse("0000000000000abc"), Some(mark));
    assert_eq!(DeviceMark::parse("0000000000000ABC"), None);
    assert_eq!(DeviceMark::parse("abc"), None);
    assert_eq!(DeviceMark::parse("0000000000000000"), None);
    assert_eq!(DeviceMark::new(0), None);
    assert_ne!(DeviceMark::mint().unwrap().value(), 0);
}

#[test]
fn a_created_mark_is_held_and_leaves_no_staging_file() {
    let dir = tempfile::tempdir().unwrap();
    let held = MarkFile::create(dir.path(), None).unwrap();
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec![held.mark().file_name()]);
    // Another open of the file finds the lock held.
    assert!(matches!(
        probe_mark(dir.path(), held.mark()).unwrap(),
        MarkState::Held
    ));
    let mark = held.mark();
    drop(held);
    // Its holder gone, the lock is free and taken.
    let MarkState::Free(taken) = probe_mark(dir.path(), mark).unwrap() else {
        panic!("the mark's lock is not free");
    };
    assert!(matches!(
        probe_mark(dir.path(), mark).unwrap(),
        MarkState::Held
    ));
    taken.remove().unwrap();
    assert!(matches!(
        probe_mark(dir.path(), mark).unwrap(),
        MarkState::NoFile
    ));
}

#[test]
fn a_held_mark_is_looked_at_five_times() {
    let dir = tempfile::tempdir().unwrap();
    let held = MarkFile::create(dir.path(), None).unwrap();
    let mut sleeps = Vec::new();
    let state = take_mark(dir.path(), held.mark(), |d| sleeps.push(d)).unwrap();
    assert!(matches!(state, MarkState::Held));
    assert_eq!(sleeps, vec![MARK_LOCK_GAP; 4]);
    let mark = held.mark();
    drop(held);
    let mut slept = 0;
    let state = take_mark(dir.path(), mark, |_| slept += 1).unwrap();
    assert!(matches!(state, MarkState::Free(_)));
    assert_eq!(slept, 0);
}

fn device(state: u16, pid: i32, mark: u64) -> ObservedDevice {
    ObservedDevice {
        dev_id: 1,
        state,
        ublksrv_pid: pid,
        mark,
    }
}

#[test]
fn the_sweep_deletes_only_unstarted_devices_of_free_marks() {
    let own = DeviceMark::new(1).unwrap();
    let free = |_| MarkView::Free;
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_LIVE, 10, 2), own, free),
        SweepVerdict::Started
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_QUIESCED, 10, 2), own, free),
        SweepVerdict::Started
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_DEAD, 77, 2), own, free),
        SweepVerdict::Started
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_DEAD, 0, 0), own, free),
        SweepVerdict::Unmarked
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_DEAD, -1, 1), own, free),
        SweepVerdict::Own
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_DEAD, 0, 2), own, |_| MarkView::NoFile),
        SweepVerdict::NoMarkFile
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_DEAD, 0, 2), own, |_| MarkView::Held),
        SweepVerdict::Held
    );
    assert_eq!(
        sweep_verdict(&device(UBLK_S_DEV_DEAD, 0, 2), own, free),
        SweepVerdict::Delete
    );
}

#[test]
fn devices_are_listed_by_their_character_devices() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["ublkc12", "ublkc3", "ublkb3", "ublkcx", "other"] {
        fs::create_dir(dir.path().join(name)).unwrap();
    }
    assert_eq!(list_devices(dir.path()).unwrap(), vec![3, 12]);
    assert!(list_devices(&dir.path().join("none")).unwrap().is_empty());
}

#[test]
fn a_lock_on_a_file_its_name_no_longer_reaches_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mark = DeviceMark::new(0x1234).unwrap();
    let path = dir.path().join(mark.file_name());
    std::fs::write(&path, b"1").unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    // The name now reaches another file: a lock on the first proves nothing of the second.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"2").unwrap();
    assert!(!super::same_file(&held, &dir.path().join("missing")));
    assert!(!super::same_file(&held, &path));
    let fresh = std::fs::File::open(&path).unwrap();
    assert!(super::same_file(&fresh, &path));
    assert!(matches!(
        probe_mark(dir.path(), mark).unwrap(),
        MarkState::Free(_)
    ));
}

#[test]
fn a_gone_process_s_mark_is_held_as_long_as_its_devices_are_in_hand() {
    let dir = tempfile::tempdir().unwrap();
    let own = MarkFile::create(dir.path(), None).unwrap();
    let gone = |_: ()| {
        let file = MarkFile::create(dir.path(), None).unwrap();
        file.mark()
    };
    let (swept, served, empty) = (gone(()), gone(()), gone(()));
    let live = MarkFile::create(dir.path(), None).unwrap();
    let marks = HeldMarks::new(own.mark(), dir.path().to_path_buf());
    let other = HeldMarks::new(live.mark(), dir.path().to_path_buf());
    let may = |marks: &HeldMarks, mark, keep| marks.may_delete(mark, keep).unwrap();
    assert_eq!(may(&marks, own.mark(), false), MayDelete::Yes);
    assert_eq!(may(&marks, live.mark(), false), MayDelete::NotNow);
    assert_eq!(
        may(&marks, DeviceMark::new(5).unwrap(), false),
        MayDelete::Never
    );
    assert_eq!(may(&marks, swept, false), MayDelete::Yes);
    assert_eq!(may(&marks, served, true), MayDelete::Yes);
    assert_eq!(may(&marks, empty, true), MayDelete::Yes);
    // Asked again it is still this process's, though its file is locked.
    assert_eq!(may(&marks, served, false), MayDelete::Yes);
    assert_eq!(may(&other, swept, false), MayDelete::NotNow);

    // The host could not be read: every file stays, and what was only swept is free again.
    marks.settle(None);
    assert!(marks.holds(served) && marks.holds(empty) && !marks.holds(swept));
    let borne = BTreeSet::from([swept.value(), served.value()]);
    marks.settle(Some(&borne));
    assert!(marks.holds(served) && !marks.holds(empty));
    assert!(!dir.path().join(empty.file_name()).exists());
    assert_eq!(may(&other, swept, false), MayDelete::Yes);
    assert_eq!(may(&other, served, false), MayDelete::NotNow);
}

#[test]
fn a_node_is_gone_once_the_directory_of_its_state_was_removed() {
    let marks = tempfile::tempdir().unwrap();
    let host = tempfile::tempdir().unwrap();
    let home = host.path().join("node").join("system");
    fs::create_dir_all(&home).unwrap();
    let mark = MarkFile::create(marks.path(), Some(&home)).unwrap().mark();
    let gone = |mark| node_is_gone(marks.path(), mark);
    assert!(!gone(mark));

    // A directory that cannot be looked at, or whose filesystem is not mounted now, is not gone.
    let file = marks.path().join(mark.file_name());
    let stated = fs::read_to_string(&file).unwrap();
    let of_another_filesystem = {
        let mut lines: Vec<&str> = stated.lines().collect();
        lines[1] = "1234567 8";
        lines.join("\n")
    };
    fs::write(&file, of_another_filesystem).unwrap();
    assert!(!gone(mark));
    fs::remove_dir_all(host.path().join("node")).unwrap();
    assert!(!gone(mark), "nothing says that it was removed");
    fs::write(&file, &stated).unwrap();
    assert!(gone(mark), "its filesystem is here and it is not on it");

    // Another node was laid out in its place.
    fs::create_dir_all(host.path().join("other")).unwrap();
    fs::create_dir_all(&home).unwrap();
    let is_same_inode = {
        use std::os::unix::fs::MetadataExt;
        let ino = fs::metadata(&home).unwrap().ino();
        stated.lines().nth(1).unwrap().ends_with(&format!(" {ino}"))
    };
    assert_eq!(gone(mark), !is_same_inode);

    // A mark that states no directory, or has no file, says nothing.
    let silent = MarkFile::create(marks.path(), None).unwrap().mark();
    assert!(!gone(silent) && !gone(DeviceMark::new(7).unwrap()));
    assert!(MarkFile::create(marks.path(), Some(&marks.path().join("none"))).is_err());
}

/// Whoever can write the marks' directory decides which started devices are deleted.
#[test]
fn a_directory_that_everybody_may_write_holds_no_mark() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    for mode in [0o777, 0o1777, 0o757] {
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode)).unwrap();
        let refused = MarkFile::create(dir.path(), None).unwrap_err().to_string();
        assert!(refused.contains("writable by everybody"), "{refused}");
    }
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o775)).unwrap();
    MarkFile::create(dir.path(), None).unwrap();
}
