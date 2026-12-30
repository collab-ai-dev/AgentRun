use super::*;

fn ms(took: u64, ended: u64) -> Request {
    Request {
        took: Duration::from_millis(took),
        ended: Duration::from_millis(ended),
    }
}

#[test]
fn the_longest_request_is_named_with_its_moment() {
    let mut requests: Vec<Request> = (0..998).map(|at| ms(1, at)).collect();
    requests.insert(500, ms(40, 620));
    requests.push(ms(3, 1_000));
    let report = report(DiskLoad::Commit, requests, Duration::from_secs(2));
    assert_eq!(report.requests, 1_000);
    assert_eq!(report.per_second, 500.0);
    assert_eq!((report.p50_us, report.p99_us), (1e3, 1e3));
    assert_eq!(report.p999_us, 3e3);
    assert_eq!((report.longest_us, report.longest_at_ms), (4e4, 620.0));
}

#[test]
fn a_load_without_a_request_is_zeros() {
    let report = report(DiskLoad::Mixed, Vec::new(), Duration::ZERO);
    assert_eq!((report.requests, report.per_second), (0, 0.0));
    assert_eq!((report.p999_us, report.longest_us), (0.0, 0.0));
}

#[test]
fn the_flushes_of_every_virtio_disk_are_added_up() {
    let dir = tempfile::tempdir().unwrap();
    for (name, flushes, mode) in [
        ("vda", "7", "write back"),
        ("vdb", "5", "write through"),
        ("vdc", "0", "write through"),
        ("loop0", "9", "write back"),
    ] {
        let disk = dir.path().join(name);
        std::fs::create_dir_all(disk.join("queue")).unwrap();
        let stat = format!("{} {flushes} 3\n", "1 ".repeat(15).trim());
        std::fs::write(disk.join("stat"), stat).unwrap();
        std::fs::write(disk.join("queue/write_cache"), format!("{mode}\n")).unwrap();
    }
    let found = disks(dir.path());
    assert_eq!(found.flushes, 12);
    assert_eq!(found.write_caches, ["write back", "write through"]);
    assert_eq!(disks(&dir.path().join("none")), Disks::default());
}

#[test]
fn a_filled_file_is_written_and_synced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("load");
    fill(&path, (1 << 20) + 4096).unwrap();
    let before = std::fs::read(&path).unwrap();
    assert_eq!(before.len(), (1 << 20) + 4096);
    let zeros = before.iter().filter(|byte| **byte == 0).count();
    assert!(zeros < before.len() / 100, "{zeros} zeros");
    let report = run(&path, DiskLoad::Commit, Duration::from_millis(50)).unwrap();
    assert!(report.requests > 0 && report.longest_us >= report.p50_us);
    let after = std::fs::read(&path).unwrap();
    assert_eq!(after.len(), before.len());
    assert_ne!(after, before);
}

#[test]
fn a_file_without_a_block_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("load");
    std::fs::write(&path, b"short").unwrap();
    let error = run(&path, DiskLoad::Commit, Duration::ZERO).unwrap_err();
    assert!(error.to_string().contains("fill it first"), "{error}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_mixed_load_reads_and_writes() {
    // Direct I/O, which a filesystem in memory may refuse: the build's directory is on a disk.
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("load");
    fill(&path, 1 << 20).unwrap();
    let report = run(&path, DiskLoad::Mixed, Duration::from_millis(50)).unwrap();
    assert!(report.requests >= MIXED_THREADS as u64);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 1 << 20);
}
