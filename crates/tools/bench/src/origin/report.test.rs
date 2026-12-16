use super::*;

fn restore(start: Instant, began_ms: u64, span_ms: u64) -> Restore {
    let began = start + Duration::from_millis(began_ms);
    Restore {
        began,
        ended: began + Duration::from_millis(span_ms),
        ok: true,
        status: 200,
        reason: None,
    }
}

#[test]
fn the_first_wave_is_taken_in_the_order_restores_began() {
    let start = Instant::now();
    // 300 restores: the first 240 to begin are slow (100 ms), the rest fast (10 ms), so in the
    // order they ended the fast ones come first.
    let mut restores: Vec<Restore> = (0..240).map(|n| restore(start, n, 100)).collect();
    restores.extend((240..300).map(|n| restore(start, n, 10)));
    restores.reverse();
    let burst = BurstReport::of(&restores);
    assert_eq!(burst.width, 300);
    assert_eq!(burst.first_wave.count, 240);
    assert_eq!(burst.first_wave.max_us, 100_000);
    assert_eq!(burst.rest.count, 60);
    assert_eq!(burst.rest.max_us, 10_000);
    assert_eq!(
        burst.burst_wall_us, 100_000,
        "the wall is the slowest restore"
    );
    assert_eq!(burst.fastest_us, 10_000);
}

#[test]
fn a_failed_restore_counts_apart_and_names_its_reason() {
    let start = Instant::now();
    let mut restores = vec![restore(start, 0, 5)];
    restores.push(Restore {
        ok: false,
        status: 503,
        reason: Some("503: draining".to_owned()),
        ..restore(start, 1, 1)
    });
    let burst = BurstReport::of(&restores);
    assert_eq!((burst.ok, burst.failed), (1, 1));
    assert_eq!(burst.failures, vec!["503: draining".to_owned()]);
    assert_eq!(burst.failed_by_status.get(&503), Some(&1));
    assert_eq!(burst.restores.count, 1);
}

#[test]
fn the_text_names_the_headline_numbers() {
    let start = Instant::now();
    let mut burst = BurstReport::of(&[restore(start, 0, 12)]);
    burst.counters.insert("bytes_fetched".to_owned(), 4096.0);
    let report = OriginReport {
        schema: SCHEMA,
        cell: Some("c1".to_owned()),
        bursts: vec![burst],
        ..OriginReport::default()
    };
    let text = text(&report);
    assert!(
        text.starts_with("cold cell c1: 0 checkpoint(s), 1 burst(s)"),
        "{text}"
    );
    assert!(text.contains("wall 12.0 fastest 12.0"), "{text}");
    assert!(text.contains("bytes_fetched: 4096"), "{text}");
}
