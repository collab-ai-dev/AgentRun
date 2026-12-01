//! AWS Signature Version 4, written against the public specification.
//!
//! A request is signed over its method, its canonical path (decoded, then encoded once: the
//! S3 rule), its canonical query, the headers its caller names and the payload's hash. The
//! origin signs `host`, `x-amz-date`, `x-amz-content-sha256` and `x-amz-security-token` where
//! present; it never signs `Range`.

use std::fmt::Write as _;
use std::time::SystemTime;

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::credentials::Credentials;

/// The SHA-256 of the empty payload, in lower-case hex.
pub const EMPTY_PAYLOAD_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
/// The payload hash of a body sent unsigned over TLS.
pub const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";
/// The signing algorithm.
pub const ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// A signing time: `YYYYMMDD'T'HHMMSS'Z'` and its date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmzDate {
    stamp: String,
}

impl AmzDate {
    /// The signing time of `time`, in UTC.
    pub fn of(time: SystemTime) -> AmzDate {
        let secs = match time.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(elapsed) => elapsed.as_secs(),
            Err(_) => 0,
        };
        let days = secs / 86_400;
        let rem = secs % 86_400;
        let (year, month, day) = civil_from_days(days);
        AmzDate {
            stamp: format!(
                "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
                rem / 3600,
                (rem / 60) % 60,
                rem % 60
            ),
        }
    }

    /// The signing time now.
    pub fn now() -> AmzDate {
        AmzDate::of(SystemTime::now())
    }

    /// Takes a stamp in the `x-amz-date` spelling; `None` for any other text.
    pub fn parse(stamp: &str) -> Option<AmzDate> {
        let b = stamp.as_bytes();
        let ok = b.len() == 16
            && b[8] == b'T'
            && b[15] == b'Z'
            && b[..8].iter().chain(&b[9..15]).all(u8::is_ascii_digit);
        ok.then(|| AmzDate {
            stamp: stamp.to_owned(),
        })
    }

    /// The `x-amz-date` value.
    pub fn stamp(&self) -> &str {
        &self.stamp
    }

    /// The date part, `YYYYMMDD`.
    pub fn date(&self) -> &str {
        self.stamp.get(..8).unwrap_or_default()
    }
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's algorithm).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// What a signature covers.
#[derive(Clone, Copy, Debug)]
pub struct SigningInput<'a> {
    /// The method, upper case.
    pub method: &'a str,
    /// The request's path as sent (it may be percent-encoded).
    pub path: &'a str,
    /// The request's query as sent, without `?`.
    pub query: &'a str,
    /// The headers to sign, by name and value; names in any case.
    pub headers: &'a [(&'a str, &'a str)],
    /// The payload's SHA-256 in lower-case hex, or [`UNSIGNED_PAYLOAD`].
    pub payload_hash: &'a str,
}

/// The scope of a signature: the date, region and service.
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    pub region: &'a str,
    pub service: &'a str,
}

/// The canonical request of `input`.
pub fn canonical_request(input: &SigningInput<'_>) -> String {
    let (headers, signed) = canonical_headers(input.headers);
    format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        input.method,
        canonical_path(input.path),
        canonical_query(input.query),
        headers,
        signed,
        input.payload_hash
    )
}

/// The string to sign over a canonical request.
pub fn string_to_sign(date: &AmzDate, scope: Scope<'_>, canonical: &str) -> String {
    format!(
        "{ALGORITHM}\n{}\n{}/{}/{}/aws4_request\n{}",
        date.stamp(),
        date.date(),
        scope.region,
        scope.service,
        hex::encode(Sha256::digest(canonical.as_bytes()))
    )
}

/// The signing key of a secret for one date, region and service.
pub fn signing_key(secret: &str, date: &str, scope: Scope<'_>) -> [u8; 32] {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac(&k_date, scope.region.as_bytes());
    let k_service = hmac(&k_region, scope.service.as_bytes());
    hmac(&k_service, b"aws4_request")
}

/// A computed signature with what an `Authorization` header needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// The signature, in lower-case hex.
    pub signature: String,
    /// The signed header names, `;`-joined.
    pub signed_headers: String,
    /// The `Authorization` header's value.
    pub authorization: String,
}

/// Signs `input` with `credentials` at `date` in `scope`.
pub fn sign(
    input: &SigningInput<'_>,
    credentials: &Credentials,
    date: &AmzDate,
    scope: Scope<'_>,
) -> Signature {
    let canonical = canonical_request(input);
    let to_sign = string_to_sign(date, scope, &canonical);
    let key = signing_key(credentials.secret_access_key(), date.date(), scope);
    let signature = hex::encode(hmac(&key, to_sign.as_bytes()));
    let (_, signed_headers) = canonical_headers(input.headers);
    let authorization = format!(
        "{ALGORITHM} Credential={}/{}/{}/{}/aws4_request, SignedHeaders={}, Signature={}",
        credentials.access_key_id(),
        date.date(),
        scope.region,
        scope.service,
        signed_headers,
        signature
    );
    Signature {
        signature,
        signed_headers,
        authorization,
    }
}

fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    // HMAC accepts a key of any length; `new_from_slice` cannot fail for it.
    match <Hmac<Sha256> as Mac>::new_from_slice(key) {
        Ok(mut mac) => {
            mac.update(data);
            mac.finalize().into_bytes().into()
        }
        Err(_) => [0u8; 32],
    }
}

/// The canonical headers block (each line ending in `\n`) and the signed header list.
fn canonical_headers(headers: &[(&str, &str)]) -> (String, String) {
    let mut entries: Vec<(String, String)> = headers
        .iter()
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), collapse_spaces(value)))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    // A header named twice is one line with its values joined by commas, in order.
    let mut merged: Vec<(String, String)> = Vec::with_capacity(entries.len());
    for (name, value) in entries {
        match merged.last_mut() {
            Some((last, joined)) if *last == name => {
                joined.push(',');
                joined.push_str(&value);
            }
            _ => merged.push((name, value)),
        }
    }
    let mut block = String::new();
    let mut signed = String::new();
    for (i, (name, value)) in merged.iter().enumerate() {
        let _ = writeln!(block, "{name}:{value}");
        if i > 0 {
            signed.push(';');
        }
        signed.push_str(name);
    }
    (block, signed)
}

fn collapse_spaces(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut space = false;
    for c in value.trim().chars() {
        if c == ' ' {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// The canonical path: decoded, then each byte but an unreserved one and `/` encoded once.
pub fn canonical_path(path: &str) -> String {
    if path.is_empty() {
        return "/".to_owned();
    }
    let decoded = percent_decode(path);
    let mut out = String::with_capacity(decoded.len() + 8);
    encode_into(&mut out, &decoded, false);
    out
}

/// The canonical query: each pair decoded then encoded (`/` too), sorted by name then value.
pub fn canonical_query(query: &str) -> String {
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let mut n = String::new();
            encode_into(&mut n, &percent_decode(name), true);
            let mut v = String::new();
            encode_into(&mut v, &percent_decode(value), true);
            (n, v)
        })
        .collect();
    pairs.sort();
    let mut out = String::new();
    for (i, (name, value)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        out.push_str(name);
        out.push('=');
        out.push_str(value);
    }
    out
}

/// Percent-encodes `text` for a URI: unreserved bytes stay; `/` stays unless `slash` is set.
pub fn uri_encode(text: &str, slash: bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    encode_into(&mut out, text.as_bytes(), slash);
    out
}

fn encode_into(out: &mut String, bytes: &[u8], slash: bool) {
    for &b in bytes {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
        if unreserved || (b == b'/' && !slash) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let (Some(hi), Some(lo)) = (
                bytes.get(i + 1).and_then(|c| hex_value(*c)),
                bytes.get(i + 2).and_then(|c| hex_value(*c)),
            )
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
#[path = "sigv4.test.rs"]
mod tests;
