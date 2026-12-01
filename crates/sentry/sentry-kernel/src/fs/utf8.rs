//! Names that are not UTF-8. The view is UTF-8: a path is decoded at each entry and encoded at
//! each guest call. A valid UTF-8 path with no `0xF4` byte is unchanged; otherwise each invalid
//! byte maps to `U+10FF00 + byte` (always `U+10FF80` to `U+10FFFF`), and a valid character already
//! in that range is escaped byte by byte the same way, so the map stays one to one. No escape
//! makes `/` or NUL.
//!
//! The sentry keeps raw bytes in its records and compares them as they are: the map is one to
//! one and keeps every byte below `0x80`, so a decode at entry and an encode at each guest call
//! give the same bytes, and the length checks count encoded bytes. These functions are the map
//! where a text must be UTF-8.

use std::borrow::Cow;

const BASE: u32 = 0x10_FF00;

fn push_escaped(out: &mut String, byte: u8) {
    if let Some(c) = char::from_u32(BASE + u32::from(byte)) {
        out.push(c);
    }
}

/// Decodes raw bytes into the view's UTF-8.
pub fn decode(raw: &[u8]) -> Cow<'_, str> {
    if !raw.contains(&0xF4)
        && let Ok(s) = std::str::from_utf8(raw)
    {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(raw.len() + 8);
    let mut rest = raw;
    while !rest.is_empty() {
        let (valid, bad) = match std::str::from_utf8(rest) {
            Ok(s) => (s, 0),
            Err(e) => {
                let (v, _) = rest.split_at(e.valid_up_to());
                // The prefix is valid by the error's own bound.
                let v = std::str::from_utf8(v).unwrap_or_default();
                (v, e.error_len().unwrap_or(rest.len() - e.valid_up_to()))
            }
        };
        for c in valid.chars() {
            if (BASE + 0x80..=BASE + 0xFF).contains(&u32::from(c)) {
                let mut b = [0u8; 4];
                for &byte in c.encode_utf8(&mut b).as_bytes() {
                    push_escaped(&mut out, byte);
                }
            } else {
                out.push(c);
            }
        }
        let at = valid.len();
        for &byte in &rest[at..at + bad] {
            push_escaped(&mut out, byte);
        }
        rest = &rest[at + bad..];
    }
    Cow::Owned(out)
}

/// Encodes the view's UTF-8 back to raw bytes: each character of `U+10FF80..U+10FFFF` is its byte.
pub fn encode(view: &str) -> Cow<'_, [u8]> {
    if !view.as_bytes().contains(&0xF4) {
        return Cow::Borrowed(view.as_bytes());
    }
    let mut out = Vec::with_capacity(view.len());
    for c in view.chars() {
        let v = u32::from(c);
        if (BASE + 0x80..=BASE + 0xFF).contains(&v) {
            out.push((v - BASE) as u8);
        } else {
            let mut b = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
#[path = "utf8.test.rs"]
mod tests;
