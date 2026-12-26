//! The path of a call to a peer of the control plane, built from its parts and never from text.
//!
//! A path that is written with `format!` lets a value move the parts behind it: an ID that holds a
//! `?` turns the caller's tenant into the name of a parameter nobody reads, and the peer then
//! answers for no tenant at all. [`InternalPath`] encodes each value where it stands, so a value is
//! always exactly one segment or one query value, whatever it holds. Its fixed parts are
//! `&'static str`: a formatted string does not compile there.

use std::fmt::{self, Display, Write};

/// The path and query of one call.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InternalPath {
    text: String,
    asks: bool,
}

/// The whole URL of one call: an origin and an [`InternalPath`], and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InternalUrl(String);

/// Writes the percent-encoded form of what is displayed into it: every byte but
/// `[A-Za-z0-9._~-]`.
struct Encoded<'a>(&'a mut String);

impl Write for Encoded<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-') {
                self.0.push(char::from(byte));
            } else {
                write!(self.0, "%{byte:02X}")?;
            }
        }
        Ok(())
    }
}

/// Appends the percent-encoded form of `value`. Writing to a `String` does not fail.
fn encode_into(out: &mut String, value: impl Display) {
    let _ = write!(Encoded(out), "{value}");
}

/// Percent-encodes one component: every byte but `[A-Za-z0-9._~-]`.
pub fn encode_component(value: impl Display) -> String {
    let mut out = String::new();
    encode_into(&mut out, value);
    out
}

impl InternalPath {
    /// A path that starts with the fixed text `root`, which starts with `/`.
    pub fn new(root: &'static str) -> Self {
        InternalPath {
            text: root.to_owned(),
            asks: false,
        }
    }

    /// The path with one more segment, whose text is `value`.
    #[must_use]
    pub fn segment(mut self, value: impl Display) -> Self {
        self.text.push('/');
        let start = self.text.len();
        encode_into(&mut self.text, value);
        // A segment of dots alone names another place to a peer that resolves a path first.
        if matches!(&self.text[start..], "." | "..") {
            let dots = self.text.len() - start;
            self.text.truncate(start);
            self.text.push_str(&"%2E".repeat(dots));
        }
        self
    }

    /// The path with the fixed segments `rest`, written without the leading `/`.
    #[must_use]
    pub fn fixed(mut self, rest: &'static str) -> Self {
        self.text.push('/');
        self.text.push_str(rest);
        self
    }

    /// The path with the verb `:name` on its last segment.
    #[must_use]
    pub fn verb(mut self, name: &'static str) -> Self {
        self.text.push(':');
        self.text.push_str(name);
        self
    }

    /// The path with one more query pair. Every segment comes before the first pair.
    #[must_use]
    pub fn query(mut self, name: &'static str, value: impl Display) -> Self {
        self.text.push(if self.asks { '&' } else { '?' });
        self.asks = true;
        self.text.push_str(name);
        self.text.push('=');
        encode_into(&mut self.text, value);
        self
    }

    /// The path with one more query pair where there is a value.
    #[must_use]
    pub fn query_opt(self, name: &'static str, value: Option<impl Display>) -> Self {
        match value {
            Some(value) => self.query(name, value),
            None => self,
        }
    }

    /// The path as it is sent.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether the text is one path and at most one query, as a client asks once more before it
    /// sends: only a fixed part can break it.
    pub fn is_whole(&self) -> bool {
        self.text.starts_with('/')
            && !self.text.contains('#')
            && self.text.bytes().filter(|b| *b == b'?').count() == usize::from(self.asks)
    }

    /// The URL of the path at `origin` (`http://host:port`).
    pub fn at(&self, origin: &str) -> InternalUrl {
        InternalUrl(format!("{}{}", origin.trim_end_matches('/'), self.text))
    }
}

impl Display for InternalPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl InternalUrl {
    /// The URL as it is sent.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for InternalUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
#[path = "path.test.rs"]
mod tests;
