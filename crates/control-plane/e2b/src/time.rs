//! RFC 3339 times in UTC, as the E2B SDK parses them.

/// The time E2B answers for a deadline that never comes.
pub const NEVER: &str = "9999-12-31T23:59:59Z";

/// The last second [`NEVER`] names, in Unix seconds.
const NEVER_UNIX_SECS: u64 = 253_402_300_799;

/// A Unix time in milliseconds as RFC 3339 in UTC with `Z`: whole seconds, with a three-digit fraction
/// where the milliseconds are not zero. A time past [`NEVER`] answers [`NEVER`].
pub fn rfc3339_millis(unix_ms: u64) -> String {
    let secs = unix_ms / 1_000;
    let millis = unix_ms % 1_000;
    if secs > NEVER_UNIX_SECS {
        return NEVER.to_owned();
    }
    let whole = rfc3339_seconds(secs);
    if millis == 0 {
        return whole;
    }
    // The whole-second text ends in `Z`; the fraction goes before it.
    let stem = whole.trim_end_matches('Z');
    format!("{stem}.{millis:03}Z")
}

/// A Unix time in seconds as RFC 3339 in UTC with `Z`, whole seconds. A time past [`NEVER`] answers
/// [`NEVER`].
pub fn rfc3339_seconds(unix_secs: u64) -> String {
    if unix_secs > NEVER_UNIX_SECS {
        return NEVER.to_owned();
    }
    let days = unix_secs / 86_400;
    let rest = unix_secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// The proleptic Gregorian date of a count of days since 1970-01-01.
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    // Shifted so that a 400-year era starts on 0000-03-01, which puts the leap day last.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
#[path = "time.test.rs"]
mod tests;
