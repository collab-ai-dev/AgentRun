//! Small text forms shared by tickets, keys and forwarded metadata: unpadded base64url in its one
//! spelling, and decimal integers written without allocation.

use base64::Engine as _;
use base64::engine::GeneralPurpose;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// Unpadded base64url. Decoding refuses padding, any character outside `[A-Za-z0-9_-]`, a length
/// of one more than a multiple of four, and set bits after the last whole byte, so each byte
/// string has exactly one spelling.
pub(crate) const B64U: GeneralPurpose = URL_SAFE_NO_PAD;

/// The length of the unpadded base64url text of 32 bytes.
pub(crate) const B64U_32_LEN: usize = 43;

/// Decodes exactly 32 bytes of unpadded base64url.
pub(crate) fn decode_32(text: &[u8]) -> Option<[u8; 32]> {
    if text.len() != B64U_32_LEN {
        return None;
    }
    // The decoder may ask for room up to the next multiple of three.
    let mut buf = [0u8; 33];
    let n = B64U.decode_slice(text, &mut buf).ok()?;
    let mut out = [0u8; 32];
    out.copy_from_slice(buf.get(..32).filter(|_| n == 32)?);
    Some(out)
}

/// The unpadded base64url text of 32 bytes.
pub(crate) fn encode_32(bytes: &[u8; 32]) -> [u8; B64U_32_LEN] {
    let mut out = [0u8; B64U_32_LEN];
    // 32 bytes always encode to exactly 43 characters; a refusal would leave the text empty,
    // which no decoder accepts.
    let _written = B64U.encode_slice(bytes, &mut out).unwrap_or(0);
    out
}

/// An integer's decimal text: an optional `-` and digits with no leading zero.
#[derive(Clone, Copy)]
pub(crate) struct Decimal {
    buf: [u8; 20],
    start: usize,
}

impl Decimal {
    pub(crate) fn new(value: i64) -> Self {
        let mut buf = [0u8; 20];
        let mut start = buf.len();
        let mut rest = value.unsigned_abs();
        loop {
            start -= 1;
            buf[start] = b'0' + (rest % 10) as u8;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        if value < 0 {
            start -= 1;
            buf[start] = b'-';
        }
        Decimal { buf, start }
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.buf[self.start..]
    }
}

/// Parses decimal digits with no sign and no leading zero, the way [`Decimal`] writes a
/// non-negative integer.
pub(crate) fn parse_decimal(text: &[u8]) -> Option<i64> {
    match text {
        [] => None,
        [b'0'] => Some(0),
        [b'0', ..] => None,
        _ => text.iter().try_fold(0i64, |acc, &c| {
            let digit = c.checked_sub(b'0').filter(|d| *d <= 9)?;
            acc.checked_mul(10)?.checked_add(i64::from(digit))
        }),
    }
}

#[cfg(test)]
#[path = "text.test.rs"]
mod tests;
