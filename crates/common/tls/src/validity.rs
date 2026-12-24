//! From when until when a certificate is valid, read from its bytes. The TLS library checks the
//! times of a peer's certificate and tells nobody those of this process's own.

use rustls::pki_types::CertificateDer;

const SEQUENCE: u8 = 0x30;
const INTEGER: u8 = 0x02;
const VERSION: u8 = 0xa0;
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
        let mut whole = Der(certificate.as_ref());
        let mut certificate = Der(whole.take(SEQUENCE)?);
        let mut signed = Der(certificate.take(SEQUENCE)?);
        if signed.0.first() == Some(&VERSION) {
            signed.take(VERSION)?;
        }
        signed.take(INTEGER)?; // the serial number
        signed.take(SEQUENCE)?; // the signature's algorithm
        signed.take(SEQUENCE)?; // the issuer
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

/// The rest of a run of DER values.
struct Der<'a>(&'a [u8]);

impl<'a> Der<'a> {
    /// The content of the next value, which has this tag.
    fn take(&mut self, tag: u8) -> Option<&'a [u8]> {
        let (&found, rest) = self.0.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (length, rest) = if first < 0x80 {
            (usize::from(first), rest)
        } else {
            // The long form: so many bytes hold the length.
            let bytes = usize::from(first & 0x7f);
            if bytes == 0 || bytes > 4 {
                return None;
            }
            let (digits, rest) = rest.split_at_checked(bytes)?;
            let length = digits.iter().fold(0, |sum, b| sum << 8 | usize::from(*b));
            (length, rest)
        };
        let (content, rest) = rest.split_at_checked(length)?;
        self.0 = rest;
        (found == tag).then_some(content)
    }

    /// The next value, a time in one of the two forms: `YYMMDDHHMMSSZ` until 2049, else with four
    /// digits of the year.
    fn time(&mut self) -> Option<i64> {
        let (tag, digits) = match *self.0.first()? {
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
