use std::time::Duration;

use super::*;

#[test]
fn buckets_are_quarters_of_powers_of_two() {
    for micros in 0..4 {
        assert_eq!(bucket_of(micros), micros as usize);
    }
    assert_eq!(bucket_of(4), 8);
    assert_eq!(bucket_of(7), 11);
    assert_eq!(bucket_of(8), 12);
    assert_eq!(bucket_of(9), 12);
    assert_eq!(bucket_of(10), 13);
    assert_eq!(bucket_of(15), 15);
    assert_eq!(bucket_of(16), 16);
    assert_eq!(bucket_of(MAX_MICROS - 1), BUCKETS - 1);
    assert_eq!(bucket_of(MAX_MICROS), BUCKETS - 1);
    assert_eq!(bucket_of(u64::MAX), BUCKETS - 1);
    assert_eq!(bucket_upper(BUCKETS - 1), MAX_MICROS);
    // Every value from 4 µs on lies inside its bucket's bounds.
    for micros in (4..100_000u64).chain([1 << 20, (1 << 27) + 12345]) {
        let b = bucket_of(micros);
        let lower = (4 + (b % 4) as u64) << (b / 4 - 2);
        assert!(
            lower <= micros && micros < bucket_upper(b),
            "{micros} in {b}"
        );
    }
}

#[test]
fn a_quantile_needs_sixty_four_samples() {
    let times = FirstByteTimes::new();
    for _ in 0..63 {
        times.record(Duration::from_millis(1));
    }
    assert_eq!(times.quantile(0.5), None);
    times.record(Duration::from_millis(1));
    let p50 = times.quantile(0.5).unwrap();
    // 1,000 µs lies in [896, 1024): the answer is the bucket's upper end.
    assert_eq!(p50, Duration::from_micros(1024));
}

#[test]
fn the_p95_answers_the_slow_tail() {
    let times = FirstByteTimes::new();
    for i in 0..100 {
        let ms = if i % 10 == 0 { 100 } else { 2 };
        times.record(Duration::from_millis(ms));
    }
    let p50 = times.quantile(0.5).unwrap();
    let p95 = times.quantile(0.95).unwrap();
    assert!(p50 <= Duration::from_micros(2048), "{p50:?}");
    assert!(p95 >= Duration::from_millis(100), "{p95:?}");
    assert!(p95 <= Duration::from_micros(114_688), "{p95:?}");
    assert_eq!(times.quantile(0.0).unwrap(), p50);
}

#[test]
fn old_samples_age_out_by_halves() {
    let times = FirstByteTimes::new();
    for _ in 0..HALF_SAMPLES {
        times.record(Duration::from_secs(1));
    }
    for _ in 0..HALF_SAMPLES {
        times.record(Duration::from_micros(100));
    }
    assert_eq!(times.samples(), 2 * HALF_SAMPLES);
    // The third half overwrites the first: the slow samples are gone.
    for _ in 0..HALF_SAMPLES {
        times.record(Duration::from_micros(100));
    }
    assert_eq!(times.samples(), 2 * HALF_SAMPLES);
    assert!(times.quantile(1.0).unwrap() < Duration::from_millis(1));
    assert_eq!(times.recorded(), 3 * HALF_SAMPLES);
}

#[test]
fn concurrent_records_are_all_counted_within_a_half() {
    let times = std::sync::Arc::new(FirstByteTimes::new());
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let times = times.clone();
            std::thread::spawn(move || {
                for _ in 0..200 {
                    times.record(Duration::from_micros(500));
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(times.recorded(), 800);
    assert_eq!(times.samples(), 800);
}
