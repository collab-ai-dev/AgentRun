use super::{NEVER, rfc3339_millis, rfc3339_seconds};

#[test]
fn the_epoch_and_known_days() {
    assert_eq!(rfc3339_seconds(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339_seconds(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(rfc3339_seconds(1_709_210_096), "2024-02-29T12:34:56Z");
    assert_eq!(rfc3339_seconds(1_780_704_000), "2026-06-06T00:00:00Z");
    assert_eq!(rfc3339_seconds(4_107_542_400), "2100-03-01T00:00:00Z");
}

#[test]
fn milliseconds_add_a_fraction_only_when_not_zero() {
    assert_eq!(rfc3339_millis(1_709_210_096_000), "2024-02-29T12:34:56Z");
    assert_eq!(
        rfc3339_millis(1_709_210_096_007),
        "2024-02-29T12:34:56.007Z"
    );
    assert_eq!(
        rfc3339_millis(1_709_210_096_120),
        "2024-02-29T12:34:56.120Z"
    );
}

#[test]
fn the_end_of_time_is_never() {
    assert_eq!(rfc3339_seconds(253_402_300_799), NEVER);
    assert_eq!(rfc3339_seconds(253_402_300_800), NEVER);
    assert_eq!(rfc3339_seconds(u64::MAX), NEVER);
    assert_eq!(rfc3339_millis(u64::MAX), NEVER);
    assert_eq!(
        rfc3339_millis(253_402_300_799_999),
        "9999-12-31T23:59:59.999Z"
    );
}

#[test]
fn every_day_of_four_centuries_round_trips_through_its_text() {
    // Day by day from 1970 for 400 years: dates stay consecutive and well formed.
    let mut previous: Option<(u64, u64, u64)> = None;
    for day in 0..146_097u64 {
        let text = rfc3339_seconds(day * 86_400);
        let year: u64 = text[0..4].parse().unwrap();
        let month: u64 = text[5..7].parse().unwrap();
        let date: u64 = text[8..10].parse().unwrap();
        assert!((1..=12).contains(&month), "{text}");
        assert!((1..=31).contains(&date), "{text}");
        if let Some((y, m, d)) = previous {
            let next_day = (year, month, date) == (y, m, d + 1);
            let next_month = (year, month, date) == (y, m + 1, 1);
            let next_year = (year, month, date) == (y + 1, 1, 1) && m == 12 && d == 31;
            assert!(
                next_day || next_month || next_year,
                "{text} after {y}-{m}-{d}"
            );
        }
        previous = Some((year, month, date));
    }
}
