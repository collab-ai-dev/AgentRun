#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::*;

const GIB: u64 = 1 << 30;

/// A filesystem of 100 GiB with `used` GiB in use; the ceiling at 85 GiB.
struct Meter(Mutex<Option<DiskReading>>);

impl Meter {
    fn used(used: u64) -> Arc<Self> {
        Arc::new(Meter(Mutex::new(Some(DiskReading {
            size: 100 * GIB,
            available: (100 - used) * GIB,
        }))))
    }
}

impl DiskMeter for Meter {
    fn measure(&self, _dir: &Path) -> Option<DiskReading> {
        *self.0.lock()
    }
}

fn ledger(meter: &Arc<Meter>) -> MaintenanceLedger {
    MaintenanceLedger::new(
        Arc::clone(meter) as Arc<dyn DiskMeter>,
        DiskWatermarks::default(),
        950_000,
    )
}

fn output(gib: u64) -> Need {
    Need {
        output: gib * GIB,
        ..Need::default()
    }
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn a_job_fits_where_the_used_bytes_and_every_running_job_s_stay_under_the_ceiling() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let first = ledger.background(dir.path(), &output(10)).unwrap();
    // 70 + 10 held + 6 new is above 85.
    assert_eq!(
        ledger.background(dir.path(), &output(6)).unwrap_err(),
        Refused::Room
    );
    let second = ledger.background(dir.path(), &output(5)).unwrap();
    assert_eq!(ledger.held(dir.path()), 15 * GIB);
    drop(first);
    drop(second);
    assert!(ledger.idle());
    assert_eq!(ledger.held(dir.path()), 0);
}

#[test]
fn a_job_that_gives_back_more_than_it_takes_runs_above_the_ceiling() {
    let meter = Meter::used(90);
    let ledger = ledger(&meter);
    let dir = dir();
    assert_eq!(
        ledger.background(dir.path(), &output(1)).unwrap_err(),
        Refused::Room
    );
    let first = ledger.relieving(dir.path(), &output(6)).unwrap();
    // The bytes that are there bound it all the same, with what the others hold.
    assert_eq!(
        ledger.relieving(dir.path(), &output(5)).unwrap_err(),
        Refused::Room
    );
    drop(first);
    assert!(ledger.idle());
}

#[test]
fn the_available_bytes_must_cover_what_is_held() {
    // With no ceiling below the filesystem's size, the available bytes bound the jobs.
    let meter = Arc::new(Meter(Mutex::new(Some(DiskReading {
        size: 100 * GIB,
        available: 4 * GIB,
    }))));
    let ledger = MaintenanceLedger::new(
        Arc::clone(&meter) as Arc<dyn DiskMeter>,
        DiskWatermarks {
            evict_above_ppm: 1_000_000,
            evict_to_ppm: 750_000,
        },
        1_000_000,
    );
    let dir = dir();
    assert_eq!(
        ledger.background(dir.path(), &output(5)).unwrap_err(),
        Refused::Room
    );
    drop(ledger.background(dir.path(), &output(4)).unwrap());
}

#[test]
fn a_filesystem_not_measured_admits_every_job() {
    let meter = Arc::new(Meter(Mutex::new(None)));
    let ledger = ledger(&meter);
    let dir = dir();
    let _big = ledger.background(dir.path(), &output(1 << 20)).unwrap();
}

#[test]
fn a_pin_is_counted_once_however_many_jobs_pin_it_and_goes_with_its_last_holder() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let pinned = |staging: u64| Need {
        staging: staging * GIB,
        output: 0,
        pins: vec![
            ("object".to_owned(), 6 * GIB),
            ("object".to_owned(), 6 * GIB),
        ],
    };
    let first = ledger.background(dir.path(), &pinned(4)).unwrap();
    assert_eq!(ledger.held(dir.path()), 10 * GIB);
    // The pin is held already: only the staging is new.
    let second = ledger.background(dir.path(), &pinned(5)).unwrap();
    assert_eq!(ledger.held(dir.path()), 15 * GIB);
    drop(first);
    assert_eq!(ledger.held(dir.path()), 11 * GIB);
    drop(second);
    assert_eq!(ledger.held(dir.path()), 0);
}

#[test]
fn staging_goes_back_before_the_output() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let mut charge = ledger
        .background(
            dir.path(),
            &Need {
                staging: 8 * GIB,
                output: 4 * GIB,
                pins: Vec::new(),
            },
        )
        .unwrap();
    assert!(ledger.background(dir.path(), &output(4)).is_err());
    charge.staged();
    charge.staged();
    assert_eq!(ledger.held(dir.path()), 4 * GIB);
    drop(ledger.background(dir.path(), &output(4)).unwrap());
    drop(charge);
    assert!(ledger.idle());
}

#[test]
fn a_foreground_job_with_no_job_running_is_answered_at_once() {
    let meter = Meter::used(84);
    let ledger = ledger(&meter);
    let dir = dir();
    let started = Instant::now();
    assert_eq!(
        ledger
            .foreground(dir.path(), &output(2), started + Duration::from_secs(30))
            .unwrap_err(),
        Refused::Room
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(
        ledger
            .foreground(dir.path(), &output(1), started + Duration::from_secs(30))
            .unwrap(),
    );
}

#[test]
fn a_foreground_job_waits_for_a_release_and_no_background_job_is_admitted_meanwhile() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let running = ledger.background(dir.path(), &output(10)).unwrap();
    std::thread::scope(|scope| {
        let waiter = scope.spawn(|| {
            ledger
                .foreground(
                    dir.path(),
                    &output(10),
                    Instant::now() + Duration::from_secs(30),
                )
                .map(drop)
        });
        // Wait until the foreground job waits.
        let until = Instant::now() + Duration::from_secs(10);
        while ledger.state.lock().waiting == 0 {
            assert!(Instant::now() < until, "the foreground job never waited");
            std::thread::yield_now();
        }
        assert_eq!(
            ledger.background(dir.path(), &output(1)).unwrap_err(),
            Refused::ForegroundWaits
        );
        drop(running);
        waiter.join().unwrap().unwrap();
    });
    assert!(ledger.idle());
    drop(ledger.background(dir.path(), &output(1)).unwrap());
}

#[test]
fn a_foreground_job_gives_up_at_its_deadline() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let _running = ledger.background(dir.path(), &output(10)).unwrap();
    assert_eq!(
        ledger
            .foreground(
                dir.path(),
                &output(10),
                Instant::now() + Duration::from_millis(50)
            )
            .unwrap_err(),
        Refused::Room
    );
    assert_eq!(ledger.state.lock().waiting, 0);
    drop(ledger.background(dir.path(), &output(1)).unwrap());
}

#[test]
fn another_filesystem_s_jobs_take_none_of_this_one_s_room() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let mut state = ledger.state.lock();
    state
        .held
        .insert(device_of(dir.path()).wrapping_add(1), 50 * GIB);
    drop(state);
    drop(ledger.background(dir.path(), &output(10)).unwrap());
    // A directory not made yet is on its nearest ancestor's filesystem.
    assert_eq!(
        device_of(&dir.path().join("not").join("made")),
        device_of(dir.path())
    );
}

#[test]
fn the_rule_fits_bytes_under_the_ceiling_and_within_the_available() {
    let marks = DiskWatermarks::default();
    let reading = DiskReading {
        size: 100 * GIB,
        available: 30 * GIB,
    };
    assert!(fits(Some(reading), 15 * GIB, marks));
    assert!(!fits(Some(reading), 15 * GIB + 1, marks));
    assert!(fits(None, u64::MAX, marks));
}

/// The writes of a capture of `gib` in `dir`, of which one GiB may still come after the large
/// files.
fn writes(dir: &Path, gib: u64) -> Writes {
    Writes {
        dir: dir.to_path_buf(),
        bytes: gib * GIB,
        rest: GIB,
    }
}

#[test]
fn a_capture_holds_its_bytes_until_they_are_written_and_the_rest_until_it_ends() {
    // 95 GiB is the ceiling of a capture, 85 GiB that of a job.
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    let mut first = ledger.reserve(&[writes(dir.path(), 15)]).unwrap();
    assert_eq!(first.bytes(), 15 * GIB);
    assert_eq!(ledger.held(dir.path()), 15 * GIB);
    // Two that fit alone and not together: the second has none of it.
    let short = ledger.reserve(&[writes(dir.path(), 12)]).unwrap_err();
    assert_eq!(short.len(), 1);
    assert_eq!((short[0].asked, short[0].missing), (12 * GIB, 2 * GIB));
    assert_eq!(ledger.held(dir.path()), 15 * GIB);
    // A job of the maintenance finds the capture's bytes taken.
    assert_eq!(
        ledger.background(dir.path(), &output(1)).unwrap_err(),
        Refused::Room
    );
    first.written();
    first.written();
    assert_eq!(ledger.held(dir.path()), GIB);
    let second = ledger.reserve(&[writes(dir.path(), 12)]).unwrap();
    drop(first);
    assert_eq!(ledger.held(dir.path()), 12 * GIB);
    drop(second);
    assert_eq!(ledger.held(dir.path()), 0);
}

#[test]
fn a_capture_holds_room_on_all_its_filesystems_or_on_none() {
    /// Two filesystems, of which the second is nearly full.
    struct Two(PathBuf);
    impl DiskMeter for Two {
        fn measure(&self, dir: &Path) -> Option<DiskReading> {
            Some(DiskReading {
                size: 100 * GIB,
                available: if dir.starts_with(&self.0) {
                    6 * GIB
                } else {
                    50 * GIB
                },
            })
        }
    }
    let (roomy, full) = (dir(), other_filesystem());
    let Some(full) = full else {
        return;
    };
    let ledger = MaintenanceLedger::new(
        Arc::new(Two(full.path().to_path_buf())),
        DiskWatermarks::default(),
        950_000,
    );
    let both = [writes(roomy.path(), 10), writes(full.path(), 4)];
    let short = ledger.reserve(&both).unwrap_err();
    assert_eq!(short.len(), 1);
    assert!(short[0].dir.starts_with(full.path()));
    assert_eq!(short[0].missing, 3 * GIB);
    assert_eq!(ledger.held(roomy.path()), 0, "nothing is held");
    let held = ledger
        .reserve(&[writes(roomy.path(), 10), writes(full.path(), 1)])
        .unwrap();
    assert_eq!(ledger.held(roomy.path()), 10 * GIB);
    assert_eq!(ledger.held(full.path()), GIB);
    drop(held);
}

/// A directory on another filesystem than the temporary ones, where the host has one.
fn other_filesystem() -> Option<tempfile::TempDir> {
    use std::os::unix::fs::MetadataExt;
    let here = std::fs::metadata(std::env::temp_dir()).ok()?.dev();
    let other = Path::new("/dev/shm");
    let elsewhere = std::fs::metadata(other).is_ok_and(|meta| meta.dev() != here);
    elsewhere.then(|| tempfile::tempdir_in(other).ok())?
}

#[test]
fn the_writes_of_a_capture_in_two_directories_of_one_filesystem_are_one_need() {
    let meter = Meter::used(70);
    let ledger = ledger(&meter);
    let dir = dir();
    // The second directory is still to be made.
    let writes = [writes(dir.path(), 13), writes(&dir.path().join("a/b"), 13)];
    let short = ledger.reserve(&writes).unwrap_err();
    assert_eq!((short[0].asked, short[0].missing), (26 * GIB, GIB));
    *meter.0.lock() = None;
    let held = ledger.reserve(&writes).unwrap();
    assert_eq!(held.bytes(), 26 * GIB, "what is not measured has room");
}
