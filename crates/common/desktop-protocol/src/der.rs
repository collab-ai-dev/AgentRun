//! The subset of DER the RDCleanPath PDU uses: single-byte tags, definite minimal lengths,
//! non-negative minimal integers, UTF-8 strings, octet strings and sequences.

use snafu::ensure;

use crate::error::{MalformedSnafu, Result};

pub(crate) const INTEGER: u8 = 0x02;
pub(crate) const OCTET_STRING: u8 = 0x04;
pub(crate) const UTF8_STRING: u8 = 0x0c;
pub(crate) const SEQUENCE: u8 = 0x30;

/// The tag of explicit context-specific field `number`.
pub(crate) const fn context(number: u8) -> u8 {
    0xa0 | number
}

/// The context-specific field number of `tag`, if it is one.
pub(crate) const fn context_number(tag: u8) -> Option<u8> {
    if tag & 0xe0 == 0xa0 && tag & 0x1f != 0x1f {
        Some(tag & 0x1f)
    } else {
        None
    }
}

const WHAT: &str = "an RDCleanPath PDU";

fn malformed<T>(reason: impl Into<String>) -> Result<T> {
    MalformedSnafu {
        what: WHAT,
        reason: reason.into(),
    }
    .fail()
}

/// Appends a definite length in its minimal form.
fn push_length(out: &mut Vec<u8>, len: usize) {
    if let Ok(short) = u8::try_from(len)
        && short < 0x80
    {
        out.push(short);
        return;
    }
    let bytes = len.to_be_bytes();
    let skip = bytes.iter().take_while(|byte| **byte == 0).count();
    // At most 8 length bytes: the count fits the low seven bits.
    let count = u8::try_from(bytes.len() - skip).unwrap_or(0x7f) & 0x7f;
    out.push(0x80 | count);
    out.extend_from_slice(&bytes[skip..]);
}

/// Appends one TLV.
pub(crate) fn push_tlv(out: &mut Vec<u8>, tag: u8, content: &[u8]) {
    out.push(tag);
    push_length(out, content.len());
    out.extend_from_slice(content);
}

/// The content of a non-negative INTEGER in its minimal form.
pub(crate) fn integer_content(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let skip = bytes
        .iter()
        .take(bytes.len() - 1)
        .take_while(|byte| **byte == 0)
        .count();
    let mut out = Vec::with_capacity(9);
    if bytes[skip] & 0x80 != 0 {
        out.push(0);
    }
    out.extend_from_slice(&bytes[skip..]);
    out
}

/// Appends `[number] EXPLICIT INTEGER value`.
pub(crate) fn push_explicit_integer(out: &mut Vec<u8>, number: u8, value: u64) {
    let mut inner = Vec::with_capacity(11);
    push_tlv(&mut inner, INTEGER, &integer_content(value));
    push_tlv(out, context(number), &inner);
}

/// Appends `[number] EXPLICIT <tag> content`.
pub(crate) fn push_explicit(out: &mut Vec<u8>, number: u8, tag: u8, content: &[u8]) {
    let mut inner = Vec::with_capacity(content.len() + 6);
    push_tlv(&mut inner, tag, content);
    push_tlv(out, context(number), &inner);
}

/// Reads TLVs one after another from a buffer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Reader { rest: bytes }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// The next TLV's tag and content.
    pub(crate) fn next(&mut self) -> Result<(u8, &'a [u8])> {
        let [tag, first, rest @ ..] = self.rest else {
            return malformed("a value is cut short");
        };
        ensure!(
            tag & 0x1f != 0x1f,
            MalformedSnafu {
                what: WHAT,
                reason: "a tag of more than one byte",
            }
        );
        let (len, rest) = if *first < 0x80 {
            (usize::from(*first), rest)
        } else {
            let count = usize::from(first & 0x7f);
            if count == 0 {
                return malformed("an indefinite length");
            }
            if count > 4 || rest.len() < count {
                return malformed("a length that does not fit");
            }
            let (digits, rest) = rest.split_at(count);
            if digits[0] == 0 {
                return malformed("a length that is not minimal");
            }
            let len = digits
                .iter()
                .fold(0usize, |len, digit| (len << 8) | usize::from(*digit));
            if len < 0x80 {
                return malformed("a length that is not minimal");
            }
            (len, rest)
        };
        if rest.len() < len {
            return malformed("a value runs past its container");
        }
        let (content, rest) = rest.split_at(len);
        self.rest = rest;
        Ok((*tag, content))
    }

    /// The one TLV of an explicit field's content, which must be of `tag`.
    pub(crate) fn single(content: &'a [u8], tag: u8) -> Result<&'a [u8]> {
        let mut reader = Reader::new(content);
        let (found, inner) = reader.next()?;
        if found != tag {
            return malformed(format!("a value has tag {found:#04x}, not {tag:#04x}"));
        }
        if !reader.is_empty() {
            return malformed("an explicit field holds more than one value");
        }
        Ok(inner)
    }
}

/// A non-negative minimal INTEGER of at most `max`.
pub(crate) fn read_integer(content: &[u8], max: u64) -> Result<u64> {
    let Some((first, rest)) = content.split_first() else {
        return malformed("an empty integer");
    };
    if first & 0x80 != 0 {
        return malformed("a negative integer");
    }
    if *first == 0 && rest.first().is_some_and(|next| next & 0x80 == 0) {
        return malformed("an integer that is not minimal");
    }
    let digits = if *first == 0 { rest } else { content };
    if digits.len() > 8 {
        return malformed("an integer over 64 bits");
    }
    let value = digits
        .iter()
        .fold(0u64, |value, digit| (value << 8) | u64::from(*digit));
    if value > max {
        return malformed(format!("an integer of {value} is over {max}"));
    }
    Ok(value)
}

/// A UTF-8 string's text.
pub(crate) fn read_utf8(content: &[u8]) -> Result<String> {
    match std::str::from_utf8(content) {
        Ok(text) => Ok(text.to_string()),
        Err(_) => malformed("a UTF8String that is not UTF-8"),
    }
}

#[cfg(test)]
#[path = "der.test.rs"]
mod tests;
