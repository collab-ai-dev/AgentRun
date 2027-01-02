use super::*;

#[test]
fn every_number_is_done_once_and_a_failure_ends_the_run() {
    let done: Vec<AtomicUsize> = (0..100).map(|_| AtomicUsize::new(0)).collect();
    let (each, _) = together(3, done.len(), |number| {
        done[number].fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
    .unwrap();
    assert_eq!(each.len(), 100);
    assert!(done.iter().all(|count| count.load(Ordering::Relaxed) == 1));

    let failed = together(3, 100, |number| match number {
        7 => fail("step 7", "it is told to"),
        _ => Ok(()),
    });
    assert!(failed.unwrap_err().to_string().contains("step 7"));
}

#[test]
fn a_cell_names_its_figures_by_step_and_threads() {
    let each = [Duration::from_micros(10), Duration::from_micros(30)];
    let mut metrics = Metrics::default();
    Cell::of("take", 2, &each, Duration::from_millis(1)).figures(&mut metrics);
    Cell::of("read", 1, &each, Duration::from_secs(2))
        .moving(1 << 20)
        .figures(&mut metrics);
    assert_eq!(metrics.get("take/2/p50").unwrap().value, 10.0);
    assert_eq!(metrics.get("take/2/p90").unwrap().value, 30.0);
    assert!(metrics.get("take/2/p99").is_none());
    assert_eq!(metrics.get("take/2/rate").unwrap().value, 2_000.0);
    let rate = metrics.get("read/1/rate").unwrap();
    assert_eq!((rate.value, rate.unit), (1.0, "MiB/s"));
}

#[test]
fn a_cell_of_many_times_names_its_slow_ones() {
    let each: Vec<Duration> = (1..=200).map(Duration::from_micros).collect();
    let mut metrics = Metrics::default();
    Cell::of("take", 1, &each, Duration::from_millis(1)).figures(&mut metrics);
    assert_eq!(metrics.get("take/1/p99").unwrap().value, 198.0);
}
