use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::*;

#[test]
fn a_machine_id_is_a_uuids_hex_digits() {
    assert_eq!(
        machine_id_of_uuid("4F2C0A9E-8B7D-4C3A-9F1E-2D3C4B5A6978\n").as_deref(),
        Some("4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978")
    );
    assert_eq!(machine_id_of_uuid("not-a-uuid"), None);
}

#[test]
fn a_machine_id_file_is_written_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent/machine-id");
    write_machine_id(&path, "abc").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "abc\n");
    write_machine_id(&path, "def").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "def\n");
    assert_eq!(
        std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
        1
    );
}

#[test]
fn taking_a_seed_releases_the_hold_writes_the_id_and_keeps_the_age() {
    let dir = tempfile::tempdir().unwrap();
    let hold = Arc::new(AtomicBool::new(true));
    let taker = SeedTaker {
        machine_id_file: dir.path().join("machine-id"),
        reclaim_hold: Arc::clone(&hold),
        sets_clock: false,
        reclaim_min_age_ms: std::sync::Arc::new(parking_lot::Mutex::new(None)),
        freezer: Arc::new(crate::freeze::Freezer::of_system()),
    };
    taker
        .take(&SeedPlan {
            restore: "id".to_string(),
            write_machine_id: Some("4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".to_string()),
            set_clock_unix_nanos: Some(1),
            reclaim_min_age_ms: Some(5000),
        })
        .unwrap();
    assert!(!hold.load(Ordering::Acquire));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("machine-id")).unwrap(),
        "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978\n"
    );
    assert_eq!(*taker.reclaim_min_age_ms.lock(), Some(5000));
}

#[test]
fn a_machine_id_that_cannot_be_written_fails_the_seed() {
    let taker = SeedTaker {
        machine_id_file: "/proc/no-such-dir/machine-id".into(),
        reclaim_hold: Arc::new(AtomicBool::new(false)),
        sets_clock: false,
        reclaim_min_age_ms: std::sync::Arc::new(parking_lot::Mutex::new(None)),
        freezer: Arc::new(crate::freeze::Freezer::of_system()),
    };
    let plan = SeedPlan {
        restore: "id".to_string(),
        write_machine_id: Some("id".to_string()),
        set_clock_unix_nanos: None,
        reclaim_min_age_ms: None,
    };
    assert!(taker.take(&plan).is_err());
}

#[cfg(not(target_os = "linux"))]
#[test]
fn the_clock_is_not_set_off_linux() {
    assert!(set_clock(0).is_err());
}

/// A system with one disk filesystem, which counts its thaws.
struct OneDisk(Arc<std::sync::atomic::AtomicUsize>);

impl crate::freeze::FreezeSystem for OneDisk {
    fn mount_table(&self) -> std::io::Result<String> {
        Ok("22 1 254:0 / / rw - ext4 /dev/vda rw\n".to_owned())
    }

    fn freeze(&self, _point: &str) -> std::io::Result<std::os::fd::OwnedFd> {
        Ok(std::fs::File::open("/dev/null")?.into())
    }

    fn thaw(&self, _held: &std::os::fd::OwnedFd) -> std::io::Result<()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn a_seed_thaws_what_a_capture_froze() {
    let dir = tempfile::tempdir().unwrap();
    let thaws = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let freezer = Arc::new(crate::freeze::Freezer::new(Box::new(OneDisk(Arc::clone(
        &thaws,
    )))));
    let taker = SeedTaker {
        machine_id_file: dir.path().join("machine-id"),
        reclaim_hold: Arc::new(AtomicBool::new(false)),
        sets_clock: false,
        reclaim_min_age_ms: std::sync::Arc::new(parking_lot::Mutex::new(None)),
        freezer: Arc::clone(&freezer),
    };
    freezer.quiesce().unwrap();
    let plan = SeedPlan {
        restore: "id".to_string(),
        write_machine_id: None,
        set_clock_unix_nanos: None,
        reclaim_min_age_ms: None,
    };
    taker.take(&plan).unwrap();
    assert!(!freezer.holds());
    assert_eq!(thaws.load(Ordering::SeqCst), 1);
    // A seed taken again (a hello retried) finds nothing frozen.
    taker.take(&plan).unwrap();
    assert_eq!(thaws.load(Ordering::SeqCst), 1);
}
