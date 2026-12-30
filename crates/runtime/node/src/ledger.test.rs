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
