//! From when until when a certificate is valid, read from its bytes. The TLS library checks the
//! times of a peer's certificate and tells nobody those of this process's own.

use rustls::pki_types::CertificateDer;

use crate::der::{Der, SEQUENCE, after_issuer};

const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;

/// The times of a certificate, in Unix seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Validity {
    /// The first second it is valid.
    pub not_before: i64,
    /// The last one.
    pub not_after: i64,
}

impl Validity {
    /// The times of `certificate`; none where its bytes are not laid out as RFC 5280 says.
    pub fn of(certificate: &CertificateDer<'_>) -> Option<Self> {
        let mut signed = after_issuer(certificate)?;
        let mut validity = Der(signed.take(SEQUENCE)?);
        Some(Validity {
            not_before: validity.time()?,
            not_after: validity.time()?,
        })
    }

    /// Whether the certificate is valid at `now`.
    pub fn includes(&self, now: i64) -> bool {
        (self.not_before..=self.not_after).contains(&now)
    }

    /// The part of its life that is left at `now`, from 1 to 0.
    pub fn left(&self, now: i64) -> f64 {
        let life = self.not_after.saturating_sub(self.not_before).max(1);
        let left = self.not_after.saturating_sub(now).clamp(0, life);
        left as f64 / life as f64
    }
}

impl Der<'_> {
    /// The next value, a time in one of the two forms: `YYMMDDHHMMSSZ` until 2049, else with four
    /// digits of the year.
    fn time(&mut self) -> Option<i64> {
        let (tag, digits) = match self.tag()? {
            UTC_TIME => (UTC_TIME, 2),
            GENERALIZED_TIME => (GENERALIZED_TIME, 4),
            _ => return None,
        };
        let text = std::str::from_utf8(self.take(tag)?).ok()?;
        let text = text.strip_suffix('Z')?;
        if text.len() != digits + 10 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
        let year = match (number(0, digits)?, digits) {
            (year, 4) => year,
            (year, _) if year < 50 => 2000 + year,
            (year, _) => 1900 + year,
        };
        let part = |index: usize| number(digits + 2 * index, digits + 2 * index + 2);
        let (month, day) = (part(0)?, part(1)?);
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        Some(((days(year, month, day) * 24 + part(2)?) * 60 + part(3)?) * 60 + part(4)?)
    }
}

/// The days from 1970-01-01 to a day of the Gregorian calendar. A year begins in March here, so
/// that the leap day is its last.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

#[cfg(test)]
#[path = "validity.test.rs"]
mod tests;
