use super::*;

fn plan(dir: &Path) -> Plan {
    Plan {
        dir: dir.to_path_buf(),
        file: dir.join("slots"),
        slots: 3,
        guest: 7,
        image: dir.join("image"),
        disk: dir.join("disk"),
    }
}

#[test]
fn a_slot_tells_its_guest_its_place_and_its_round() {
    let held = value(7, 2, 5);
    for other in [value(6, 2, 5), value(7, 1, 5), value(7, 2, 4)] {
        assert_ne!(held, other);
    }
    let mut slot = vec![0u8; SLOT];
    fill(&mut slot, held);
    assert!(holds(&slot, held));
    slot[UNIT] ^= 1;
    assert!(!holds(&slot, held));
}

#[test]
fn the_image_is_read_in_whole_units_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image");
    std::fs::create_dir_all(image.join("b")).unwrap();
    std::fs::write(image.join("a"), vec![1; SLOT + UNIT + 9]).unwrap();
    std::fs::write(image.join("b/c"), vec![2; UNIT]).unwrap();
    std::fs::write(image.join("d"), vec![3; UNIT - 1]).unwrap();
    std::os::unix::fs::symlink("a", image.join("link")).unwrap();
    let found: Vec<_> = pieces(&image)
        .unwrap()
        .into_iter()
        .map(|piece| {
            let name = piece.path.strip_prefix(&image).unwrap().to_path_buf();
            (name.display().to_string(), piece.at, piece.len)
        })
        .collect();
    assert_eq!(
        found,
        [
            ("a".to_owned(), 0, SLOT),
            ("a".to_owned(), SLOT as u64, UNIT),
            ("b/c".to_owned(), 0, UNIT),
        ]
    );
    assert!(pieces(&dir.path().join("none")).is_err());
}

/// The writer's direct I/O runs on Linux only.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_of_an_older_round_is_told() {
    // Not in the system's temporary directory: a memory filesystem may take no direct I/O.
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let plan = plan(dir.path());
    std::fs::create_dir_all(&plan.image).unwrap();
    std::fs::write(plan.image.join("a"), vec![1; 2 * UNIT]).unwrap();
    std::fs::write(&plan.disk, vec![1; UNIT]).unwrap();
    assert!(run(&plan).is_err(), "a disk without one read in it");
    std::fs::write(&plan.disk, vec![1; 2 * SLOT + UNIT]).unwrap();
    assert_eq!(disk_pieces(&plan.disk).unwrap().len(), 2);
    std::fs::write(plan.dir.join("stop"), "").unwrap();
    let report = run(&plan).unwrap();
    assert_eq!((report.round, report.rounds_ended_ms.len()), (1, 1));
    assert_eq!((report.writes.done, report.writes.wrong), (3, 0));
    assert_eq!((report.writes.failed, report.pieces), (0, 1));
    assert_eq!(check(&plan, 1).unwrap().wrong, 0);
    assert_eq!(check(&plan, 2).unwrap().wrong, 3);
    let other = Plan { guest: 8, ..plan };
    assert_eq!(check(&other, 1).unwrap().wrong, 3);
}

#[test]
fn an_image_that_changes_between_two_reads_is_told_and_a_disk_may_change() {
    let dir = tempfile::tempdir().unwrap();
    let plan = plan(dir.path());
    std::fs::create_dir_all(&plan.image).unwrap();
    let file = plan.image.join("a");
    std::fs::write(&file, vec![1; UNIT]).unwrap();
    let pieces = pieces(&plan.image).unwrap();
    let stop = plan.dir.join("stop");
    let ((requests, passes), (disk, _)) = std::thread::scope(|scope| {
        let reader = scope.spawn(|| read(&pieces, &stop, true));
        let through = scope.spawn(|| read(&pieces, &stop, false));
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&file, vec![2; UNIT]).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&stop, "").unwrap();
        (reader.join().unwrap(), through.join().unwrap())
    });
    assert_eq!((disk.wrong, disk.failed), (0, 0));
    assert!(passes > 1, "{passes}");
    assert!(requests.wrong > 0, "{requests:?}");
}
