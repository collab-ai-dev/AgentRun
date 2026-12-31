//! Compact JSON with keys in a fixed order: the encoding of every portable document.
//!
//! A document's bytes are its identity, so the reader accepts exactly one spelling of each
//! value, the one [`Writer`] makes: no insignificant whitespace; integers in plain decimal with
//! no sign, leading zero, fraction or exponent; a string escape only for `"` and `\` (`\"`,
//! `\\`), the short control escapes (`\b`, `\f`, `\n`, `\r`, `\t`) and `\u00xx` (lower-case
//! hexadecimal) for every other control character; every other character as itself in UTF-8.
//! Keys are read in the order the caller names them, so an unknown, missing, repeated or
//! misplaced key is refused where it stands, and a valid document needs no re-encoding to be
//! known canonical.

use std::borrow::Cow;
use std::fmt;

use crate::error::{JsonSnafu, KeySnafu, Result};

/// The deepest nesting an opaque value may have.
const MAX_DEPTH: usize = 64;

/// A strict reader over the bytes of one compact JSON document.
#[derive(Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    text: &'a str,
    pos: usize,
}

/// The state of an object being read: whether the next member is its first.
#[derive(Debug)]
#[must_use]
pub struct Members {
    first: bool,
}

/// The state of an array being read: whether the next element is its first.
#[derive(Debug)]
#[must_use]
pub struct Elements {
    first: bool,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `bytes`, which must be UTF-8.
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes).map_err(|e| {
            JsonSnafu {
                offset: e.valid_up_to(),
                reason: "not UTF-8",
            }
            .build()
        })?;
        Ok(Reader {
            bytes,
            text,
            pos: 0,
        })
    }

    /// The byte offset of the next value.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// The bytes from `start` to the current position.
    pub fn since(&self, start: usize) -> &'a [u8] {
        self.bytes.get(start..self.pos).unwrap_or_default()
    }

    /// The next byte, if any.
    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn fail<T>(&self, reason: &'static str) -> Result<T> {
        JsonSnafu {
            offset: self.pos,
            reason,
        }
        .fail()
    }

    fn consume(&mut self, byte: u8, reason: &'static str) -> Result<()> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            self.fail(reason)
        }
    }

    /// Opens an object.
    pub fn object(&mut self) -> Result<Members> {
        self.consume(b'{', "expected an object")?;
        Ok(Members { first: true })
    }

    /// The raw text of the next member's key, without consuming it, or `None` at the end of
    /// the object.
    pub fn peek_key(&self, members: &Members) -> Result<Option<&'a str>> {
        let mut p = self.pos;
        if self.bytes.get(p) == Some(&b'}') {
            return Ok(None);
        }
        if !members.first {
            if self.bytes.get(p) != Some(&b',') {
                return self.fail("expected `,` or `}`");
            }
            p += 1;
        }
        if self.bytes.get(p) != Some(&b'"') {
            return JsonSnafu {
                offset: p,
                reason: "expected a key",
            }
            .fail();
        }
        let start = p + 1;
        let mut q = start;
        loop {
            match self.bytes.get(q) {
                Some(b'"') => break,
                Some(b'\\') => q += 2,
                Some(_) => q += 1,
                None => {
                    return JsonSnafu {
                        offset: q,
                        reason: "an unterminated key",
                    }
                    .fail();
                }
            }
        }
        Ok(self.text.get(start..q))
    }

    /// Reads the next member's key, which must be `name`.
    pub fn key(&mut self, members: &mut Members, name: &'static str) -> Result<()> {
        match self.peek_key(members)? {
            Some(found) if found == name => self.consume_key(members),
            Some(found) => KeySnafu {
                offset: self.pos,
                expected: name,
                found: format!("`{found}`"),
            }
            .fail(),
            None => KeySnafu {
                offset: self.pos,
                expected: name,
                found: "the end of the object".to_owned(),
            }
            .fail(),
        }
    }

    /// Reads the next member's key if it is `name`; answers whether it was.
    pub fn optional_key(&mut self, members: &mut Members, name: &'static str) -> Result<bool> {
        match self.peek_key(members)? {
            Some(found) if found == name => {
                self.consume_key(members)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn consume_key(&mut self, members: &mut Members) -> Result<()> {
        if !members.first {
            self.consume(b',', "expected `,`")?;
        }
        members.first = false;
        self.str()?;
        self.consume(b':', "expected `:`")
    }

    /// Closes an object; a member left unread is refused as unknown.
    pub fn end_object(&mut self, members: Members) -> Result<()> {
        match self.peek_key(&members)? {
            None => {
                self.pos += 1;
                Ok(())
            }
            Some(found) => KeySnafu {
                offset: self.pos,
                expected: "the end of the object",
                found: format!("`{found}`"),
            }
            .fail(),
        }
    }

    /// Opens an array.
    pub fn array(&mut self) -> Result<Elements> {
        self.consume(b'[', "expected an array")?;
        Ok(Elements { first: true })
    }

    /// Moves to the next element; answers `false` (having closed the array) at its end.
    pub fn next_element(&mut self, elements: &mut Elements) -> Result<bool> {
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(false);
        }
        if elements.first {
            elements.first = false;
        } else {
            self.consume(b',', "expected `,` or `]`")?;
        }
        Ok(true)
    }

    /// Reads an unsigned integer.
    pub fn u64(&mut self) -> Result<u64> {
        let mut value: u64 = 0;
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while let Some(d @ b'0'..=b'9') = self.peek() {
                    value = match value
                        .checked_mul(10)
                        .and_then(|v| v.checked_add(u64::from(d - b'0')))
                    {
                        Some(v) => v,
                        None => return self.fail("an integer above 2^64 - 1"),
                    };
                    self.pos += 1;
                }
            }
            Some(b'-') => return self.fail("a negative number"),
            _ => return self.fail("expected an unsigned integer"),
        }
        match self.peek() {
            Some(b'0'..=b'9') => self.fail("an integer with a leading zero"),
            Some(b'.' | b'e' | b'E') => self.fail("a number that is not an integer"),
            _ => Ok(value),
        }
    }

    /// Reads `true` or `false`.
    pub fn bool(&mut self) -> Result<bool> {
        let rest = self.bytes.get(self.pos..).unwrap_or_default();
        if rest.starts_with(b"true") {
            self.pos += 4;
            Ok(true)
        } else if rest.starts_with(b"false") {
            self.pos += 5;
            Ok(false)
        } else {
            self.fail("expected a boolean")
        }
    }

    /// Reads `null` if it is next; answers whether it was.
    pub fn null(&mut self) -> bool {
        let rest = self.bytes.get(self.pos..).unwrap_or_default();
        if rest.starts_with(b"null") {
            self.pos += 4;
            true
        } else {
            false
        }
    }

    /// Reads a string, borrowed where it holds no escape.
    pub fn str(&mut self) -> Result<Cow<'a, str>> {
        self.consume(b'"', "expected a string")?;
        let start = self.pos;
        loop {
            match self.peek() {
                Some(b'"') => {
                    let s = self.text.get(start..self.pos).unwrap_or_default();
                    self.pos += 1;
                    return Ok(Cow::Borrowed(s));
                }
                Some(b'\\') => break,
                Some(0x00..=0x1f) => return self.fail("a control character not escaped"),
                Some(_) => self.pos += 1,
                None => return self.fail("an unterminated string"),
            }
        }
        let mut out = String::from(self.text.get(start..self.pos).unwrap_or_default());
        loop {
            let run = self.pos;
            loop {
                match self.peek() {
                    Some(b'"' | b'\\') => break,
                    Some(0x00..=0x1f) => return self.fail("a control character not escaped"),
                    Some(_) => self.pos += 1,
                    None => return self.fail("an unterminated string"),
                }
            }
            out.push_str(self.text.get(run..self.pos).unwrap_or_default());
            if self.peek() == Some(b'"') {
                self.pos += 1;
                return Ok(Cow::Owned(out));
            }
            self.pos += 1;
            let c = match self.peek() {
                Some(b'"') => '"',
                Some(b'\\') => '\\',
                Some(b'b') => '\u{8}',
                Some(b'f') => '\u{c}',
                Some(b'n') => '\n',
                Some(b'r') => '\r',
                Some(b't') => '\t',
                Some(b'u') => {
                    let hex = self
                        .bytes
                        .get(self.pos + 1..self.pos + 5)
                        .unwrap_or_default();
                    let value = match hex {
                        [b'0', b'0', hi @ (b'0' | b'1'), lo] => {
                            let Some(lo) = lower_hex(*lo) else {
                                return self.fail("an escape the writer never makes");
                            };
                            ((hi - b'0') << 4) | lo
                        }
                        _ => return self.fail("an escape the writer never makes"),
                    };
                    if matches!(value, 0x08 | 0x09 | 0x0a | 0x0c | 0x0d) {
                        return self.fail("an escape the writer never makes");
                    }
                    self.pos += 4;
                    char::from(value)
                }
                _ => return self.fail("an escape the writer never makes"),
            };
            self.pos += 1;
            out.push(c);
        }
    }

    /// Reads a string into an owned `String`.
    pub fn string(&mut self) -> Result<String> {
        Ok(self.str()?.into_owned())
    }

    /// Reads any value and answers its text. Objects may hold any keys, each once; numbers
    /// must be integers.
    pub fn raw_value(&mut self) -> Result<&'a str> {
        let start = self.pos;
        self.skip_value(0)?;
        Ok(self.text.get(start..self.pos).unwrap_or_default())
    }

    fn skip_value(&mut self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return self.fail("a value nested too deeply");
        }
        match self.peek() {
            Some(b'{') => {
                let mut members = self.object()?;
                let mut keys: Vec<&'a str> = Vec::new();
                while let Some(key) = self.peek_key(&members)? {
                    keys.push(key);
                    self.consume_key(&mut members)?;
                    self.skip_value(depth + 1)?;
                }
                self.end_object(members)?;
                // Sorted, since an object may hold as many keys as its document has room for.
                keys.sort_unstable();
                if keys.windows(2).any(|pair| pair[0] == pair[1]) {
                    return self.fail("a key repeated");
                }
                Ok(())
            }
            Some(b'[') => {
                let mut elements = self.array()?;
                while self.next_element(&mut elements)? {
                    self.skip_value(depth + 1)?;
                }
                Ok(())
            }
            Some(b'"') => self.str().map(drop),
            Some(b't' | b'f') => self.bool().map(drop),
            Some(b'n') => {
                if self.null() {
                    Ok(())
                } else {
                    self.fail("expected a value")
                }
            }
            Some(b'-') => {
                self.pos += 1;
                if self.peek() == Some(b'0') {
                    return self.fail("a negative zero");
                }
                self.u64().map(drop)
            }
            Some(b'0'..=b'9') => self.u64().map(drop),
            _ => self.fail("expected a value"),
        }
    }

    /// Refuses bytes after the document.
    pub fn finish(&self) -> Result<()> {
        if self.pos != self.bytes.len() {
            return self.fail("bytes after the document");
        }
        Ok(())
    }
}

fn lower_hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// A writer of compact JSON. Keys and elements are written in the order the caller writes
/// them; a comma is placed before each member and element but the first.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    out: Vec<u8>,
}

impl Writer {
    /// An empty writer.
    pub fn new() -> Self {
        Writer::default()
    }

    /// An empty writer with room for `capacity` bytes.
    pub fn with_capacity(capacity: usize) -> Self {
        Writer {
            out: Vec::with_capacity(capacity),
        }
    }

    /// Opens an object.
    pub fn begin_object(&mut self) {
        self.out.push(b'{');
    }

    /// Closes an object.
    pub fn end_object(&mut self) {
        self.out.push(b'}');
    }

    /// Writes a member's key; its value follows.
    pub fn key(&mut self, name: &str) {
        if self.out.last() != Some(&b'{') {
            self.out.push(b',');
        }
        self.str(name);
        self.out.push(b':');
    }

    /// Opens an array.
    pub fn begin_array(&mut self) {
        self.out.push(b'[');
    }

    /// Closes an array.
    pub fn end_array(&mut self) {
        self.out.push(b']');
    }

    /// Starts an element of an array; its value follows.
    pub fn element(&mut self) {
        if self.out.last() != Some(&b'[') {
            self.out.push(b',');
        }
    }

    /// Writes an unsigned integer.
    pub fn u64(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let mut i = digits.len();
        let mut v = value;
        loop {
            i -= 1;
            // `v % 10` is below 10, so the cast keeps it whole.
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.out.extend_from_slice(&digits[i..]);
    }

    /// Writes `true` or `false`.
    pub fn bool(&mut self, value: bool) {
        self.out
            .extend_from_slice(if value { b"true" } else { b"false" });
    }

    /// Writes `null`.
    pub fn null(&mut self) {
        self.out.extend_from_slice(b"null");
    }

    /// Writes a string.
    pub fn str(&mut self, value: &str) {
        self.out.push(b'"');
        escape_into(value, &mut self.out);
        self.out.push(b'"');
    }

    /// Writes the text of `value` as a string.
    pub fn display(&mut self, value: &dyn fmt::Display) {
        use fmt::Write as _;
        self.out.push(b'"');
        let mut escaper = Escaper { out: &mut self.out };
        // Writing into a vector never fails; a `Display` that fails leaves a partial string,
        // which no identity's `Display` does.
        let _ = write!(escaper, "{value}");
        self.out.push(b'"');
    }

    /// Writes `text`, a value another [`Reader`] read whole.
    pub fn raw(&mut self, text: &str) {
        self.out.extend_from_slice(text.as_bytes());
    }

    /// The bytes written so far.
    pub fn as_bytes(&self) -> &[u8] {
        &self.out
    }

    /// The number of bytes written so far.
    pub fn len(&self) -> usize {
        self.out.len()
    }

    /// Whether nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// The bytes written.
    pub fn into_bytes(self) -> Vec<u8> {
        self.out
    }
}

struct Escaper<'a> {
    out: &'a mut Vec<u8>,
}

impl fmt::Write for Escaper<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        escape_into(s, self.out);
        Ok(())
    }
}

fn escape_into(value: &str, out: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = value.as_bytes();
    let mut run = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let short: &[u8] = match b {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            0x08 => b"\\b",
            0x09 => b"\\t",
            0x0a => b"\\n",
            0x0c => b"\\f",
            0x0d => b"\\r",
            0x00..=0x1f => b"",
            _ => continue,
        };
        out.extend_from_slice(bytes.get(run..i).unwrap_or_default());
        if short.is_empty() {
            out.extend_from_slice(b"\\u00");
            out.push(HEX[usize::from(b >> 4)]);
            out.push(HEX[usize::from(b & 0x0f)]);
        } else {
            out.extend_from_slice(short);
        }
        run = i + 1;
    }
    out.extend_from_slice(bytes.get(run..).unwrap_or_default());
}

#[cfg(test)]
#[path = "json.test.rs"]
mod tests;
