#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn one_reading_of_an_image_stands_for_two_seconds() {
    let reads = ReadAhead::new(10);
    let now = Instant::now();
    let image = Path::new("/images/a");
    let first = reads.admit(image, 0, now);
    assert!(first.is_some());
    drop(first);
    assert!(
        reads
            .admit(image, 0, now + Duration::from_millis(1_999))
            .is_none()
    );
    assert!(reads.admit(Path::new("/images/b"), 0, now).is_some());
    assert!(reads.admit(image, 0, now + READ_AHEAD_STANDS).is_some());
}

#[test]
fn a_burst_or_as_many_readings_as_the_threshold_admit_none() {
    let reads = ReadAhead::new(2);
    let now = Instant::now();
    assert!(reads.admit(Path::new("/a"), 2, now).is_none());
    let a = reads.admit(Path::new("/a"), 1, now).unwrap();
    let b = reads.admit(Path::new("/b"), 1, now).unwrap();
    assert_eq!(reads.running(), 2);
    assert!(reads.admit(Path::new("/c"), 0, now).is_none());
    drop(a);
    assert_eq!(reads.running(), 1);
    assert!(reads.admit(Path::new("/c"), 0, now).is_some());
    drop(b);
}

#[test]
fn a_threshold_of_zero_reads_nothing_ahead() {
    let reads = ReadAhead::new(0);
    assert!(reads.admit(Path::new("/a"), 0, Instant::now()).is_none());
    assert!(!reads.start(
        Path::new("/a"),
        &[ByteRun {
            offset: 0,
            len: 4096
        }],
        0
    ));
}

#[test]
fn runs_are_advised_in_steps_of_128_kib() {
    let runs = [
        ByteRun {
            offset: 0,
            len: 300 << 10,
        },
        ByteRun {
            offset: 1 << 20,
            len: 4096,
        },
    ];
    let steps: Vec<(u64, u64)> = steps(&runs).map(|s| (s.offset, s.len)).collect();
    assert_eq!(
        steps,
        vec![
            (0, 128 << 10),
            (128 << 10, 128 << 10),
            (256 << 10, 44 << 10),
            (1 << 20, 4096),
        ]
    );
}

#[test]
fn a_started_reading_gives_its_place_back_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("memory.img");
    std::fs::write(&image, vec![0u8; 8192]).unwrap();
    let reads = ReadAhead::new(4);
    assert!(reads.start(
        &image,
        &[ByteRun {
            offset: 0,
            len: 8192
        }],
        0
    ));
    let until = Instant::now() + Duration::from_secs(10);
    while reads.running() > 0 && Instant::now() < until {
        std::thread::yield_now();
    }
    assert_eq!(reads.running(), 0);
}
