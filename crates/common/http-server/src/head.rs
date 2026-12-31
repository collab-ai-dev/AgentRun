//! What no server behind another may leave to the one in front: a request whose end or whose path the
//! two could read differently.

use http::Version;
use http::header::{CONTENT_LENGTH, HeaderMap, TRANSFER_ENCODING};

/// Refuses a body whose end is stated in two ways, or in one that is not understood.
pub fn check_framing(version: Version, headers: &HeaderMap) -> Result<(), &'static str> {
    let mut lengths = headers.get_all(CONTENT_LENGTH).iter();
    let length = lengths.next();
    if lengths.next().is_some() {
        return Err("Content-Length is given more than once");
    }
    if let Some(length) = length {
        let digits = length.as_bytes();
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return Err("Content-Length is not a decimal length");
        }
    }
    let mut encodings = headers.get_all(TRANSFER_ENCODING).iter();
    let Some(encoding) = encodings.next() else {
        return Ok(());
    };
    if length.is_some() {
        return Err("Content-Length and Transfer-Encoding are both given");
    }
    let chunked = encoding.as_bytes().trim_ascii();
    if encodings.next().is_some() || !chunked.eq_ignore_ascii_case(b"chunked") {
        return Err("Transfer-Encoding is not exactly chunked");
    }
    if version != Version::HTTP_11 {
        return Err("Transfer-Encoding on HTTP/1.0");
    }
    Ok(())
}

/// Refuses a path with a `.` or `..` segment, spelled plainly or percent-encoded: what a client
/// left there says that it did not mean the path that arrived.
pub fn check_segments(path: &str) -> Result<(), &'static str> {
    let dots = |segment: &str| {
        let decoded = segment.to_ascii_lowercase().replace("%2e", ".");
        decoded == "." || decoded == ".."
    };
    if path.split('/').any(dots) {
        return Err("a path names a dot segment");
    }
    Ok(())
}

#[cfg(test)]
#[path = "head.test.rs"]
mod tests;
