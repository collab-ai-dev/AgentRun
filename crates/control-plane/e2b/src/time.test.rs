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
fn every_day_of_four_centuries_is_the_day_a_calendar_counts() {
    let (mut year, mut month, mut date) = (1970, 1, 1);
    for day in 0..146_097u64 {
        assert_eq!(
            rfc3339_seconds(day * 86_400 + 3_661),
            format!("{year:04}-{month:02}-{date:02}T01:01:01Z")
        );
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let days = match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        date += 1;
        if date > days {
            (month, date) = (month + 1, 1);
        }
        if month > 12 {
            (year, month) = (year + 1, 1);
        }
    }
    assert_eq!((year, month, date), (2370, 1, 1), "one whole cycle");
}
