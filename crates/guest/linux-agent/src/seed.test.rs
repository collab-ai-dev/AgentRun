use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use parking_lot::Mutex;

use super::*;

/// The hold of a workload that nothing stops.
fn nothing_held() -> Arc<crate::hold::WorkloadHold> {
    let births = crate::spawn::Births::start().unwrap();
    let system = crate::hold::KernelHold::of_guest(crate::within::Places::root());
    Arc::new(crate::hold::WorkloadHold::new(Arc::new(system), births))
}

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
        hold: nothing_held(),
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
        hold: nothing_held(),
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
        hold: nothing_held(),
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

/// Counts the thaws and the returns of a workload that stops at once.
#[derive(Default)]
struct Stopped {
    ends: Mutex<Vec<(&'static str, bool)>>,
    machine_id: PathBuf,
}

impl crate::hold::HoldSystem for Stopped {
    fn leave(&self) -> std::io::Result<()> {
        Ok(())
    }

    fn enter(&self) -> std::io::Result<()> {
        self.ends.lock().push(("enter", self.machine_id.exists()));
        Ok(())
    }

    fn set_frozen(&self, frozen: bool) -> std::io::Result<()> {
        if !frozen {
            self.ends.lock().push(("thaw", self.machine_id.exists()));
        }
        Ok(())
    }

    fn is_frozen(&self) -> std::io::Result<bool> {
        Ok(true)
    }

    fn write_back(&self, _path: &str) -> std::io::Result<()> {
        Ok(())
    }
}

/// The capture was taken with the workload stopped: it runs once the guest is itself and has its
/// mounts, whose request ends the hold.
#[test]
fn a_held_workload_waits_past_the_seed_for_its_mounts() {
    let dir = tempfile::tempdir().unwrap();
    let system = Arc::new(Stopped {
        machine_id: dir.path().join("machine-id"),
        ..Stopped::default()
    });
    let births = crate::spawn::Births::start().unwrap();
    let hold = Arc::new(crate::hold::WorkloadHold::new(
        Arc::clone(&system) as Arc<dyn crate::hold::HoldSystem>,
        births,
    ));
    let mut taker = SeedTaker {
        machine_id_file: dir.path().join("machine-id"),
        reclaim_hold: Arc::new(AtomicBool::new(false)),
        sets_clock: false,
        reclaim_min_age_ms: Arc::new(Mutex::new(None)),
        freezer: Arc::new(crate::freeze::Freezer::of_system()),
        hold: Arc::clone(&hold),
    };
    let request = agentrun_guest_wire::operations::HoldWorkloadRequest {
        generation: 1,
        sync_paths: Vec::new(),
        budget_ms: 1_000,
    };
    let plan = SeedPlan {
        restore: "id".to_string(),
        write_machine_id: Some("id".to_string()),
        set_clock_unix_nanos: None,
        reclaim_min_age_ms: None,
    };
    hold.hold(&request).unwrap();
    taker.take(&plan).unwrap();
    assert!(hold.is_held() && system.ends.lock().is_empty());
    hold.release().unwrap();
    let ends = std::mem::take(&mut *system.ends.lock());
    assert_eq!(ends, [("thaw", true), ("enter", true)]);
    // A seed that fails still lets it run: nobody would end the hold of a failed restore.
    hold.hold(&request).unwrap();
    taker.machine_id_file = "/proc/no-such-dir/machine-id".into();
    assert!(taker.take(&plan).is_err());
    assert!(!hold.is_held());
}
