//! base36: digits `0-9` then `a-z`, lower case only, fixed width left-padded with `0`, so the
//! text order of two fixed-width fields equals their numeric order.

/// The alphabet, in value order.
pub const ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// The width that holds every 128-bit value: `36^25 > 2^128`.
pub const U128_WIDTH: usize = 25;

/// Whether `c` is a base36 character.
pub const fn is_base36(c: u8) -> bool {
    c.is_ascii_digit() || c.is_ascii_lowercase()
}

/// The value of a base36 character.
pub const fn digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'z' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// `value` as exactly 25 base36 characters.
pub fn encode_u128(mut value: u128) -> [u8; U128_WIDTH] {
    let mut out = [b'0'; U128_WIDTH];
    let mut i = U128_WIDTH;
    while value > 0 && i > 0 {
        i -= 1;
        out[i] = ALPHABET[(value % 36) as usize];
        value /= 36;
    }
    out
}

/// The value of 25 base36 characters, or `None` when a character is not base36 or the value
/// exceeds `2^128 - 1`.
pub fn decode_u128(text: &[u8]) -> Option<u128> {
    let mut value: u128 = 0;
    for &c in text {
        value = value.checked_mul(36)?.checked_add(u128::from(digit(c)?))?;
    }
    Some(value)
}

#[cfg(test)]
#[path = "base36.test.rs"]
mod tests;
