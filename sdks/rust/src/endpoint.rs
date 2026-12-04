//! Endpoints and the text of paths and queries.

use std::fmt;
use std::str::FromStr;

use http::Uri;
use http::uri::{Authority, Scheme};
use snafu::OptionExt;

use crate::error::{Error, InvalidArgumentSnafu, InvalidEndpointSnafu, Result};

/// The base URL of a public API or of a data plane: `http` or `https`, a host and port, and an
/// optional path prefix. It carries no credential, query or fragment.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Endpoint {
    scheme: Scheme,
    authority: Authority,
    prefix: String,
}

impl Endpoint {
    /// Parses a base URL such as `http://127.0.0.1:8080` or `https://api.example.com/agentrun`.
    pub fn parse(text: &str) -> Result<Self> {
        let refuse = |reason: &str| {
            InvalidEndpointSnafu {
                endpoint: text.to_string(),
                reason: reason.to_string(),
            }
            .fail()
        };
        let uri: Uri = match text.trim().parse() {
            Ok(uri) => uri,
            Err(_) => return refuse("not a URL"),
        };
        let scheme = match uri.scheme_str() {
            Some("http") => Scheme::HTTP,
            Some("https") => Scheme::HTTPS,
            Some(_) => return refuse("the scheme is neither http nor https"),
            None => return refuse("the URL names no scheme"),
        };
        let Some(authority) = uri.authority().cloned() else {
            return refuse("the URL names no host");
        };
        if authority.as_str().contains('@') {
            return refuse("an endpoint carries no credential; give the token separately");
        }
        if authority.host().is_empty() {
            return refuse("the URL names no host");
        }
        if uri.query().is_some() {
            return refuse("an endpoint carries no query");
        }
        let prefix = uri.path().trim_end_matches('/').to_string();
        Ok(Endpoint {
            scheme,
            authority,
            prefix,
        })
    }

    /// Whether the endpoint is reached over TLS.
    pub fn is_https(&self) -> bool {
        self.scheme == Scheme::HTTPS
    }

    /// The host and port.
    pub fn authority(&self) -> &str {
        self.authority.as_str()
    }

    /// The URI of `path` (which starts with `/`) and an encoded `query` under this endpoint.
    pub(crate) fn uri(&self, path: &str, query: &str) -> Result<Uri> {
        let mut text = format!(
            "{}://{}{}{}",
            self.scheme, self.authority, self.prefix, path
        );
        if !query.is_empty() {
            text.push('?');
            text.push_str(query);
        }
        text.parse::<Uri>()
            .ok()
            .with_context(|| InvalidArgumentSnafu {
                what: "path",
                reason: format!("{path:?} does not make a URI"),
            })
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}{}", self.scheme, self.authority, self.prefix)
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Endpoint({self})")
    }
}

impl FromStr for Endpoint {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        Endpoint::parse(text)
    }
}

/// Whether `byte` passes unencoded in a path segment or a query component.
fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// Percent-encodes `text` so that it is exactly one path segment or query component.
pub(crate) fn encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        if unreserved(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

/// One path segment from caller text: nonempty, and encoded so it can be nothing else.
pub(crate) fn segment(what: &'static str, text: &str) -> Result<String> {
    if text.is_empty() {
        return InvalidArgumentSnafu {
            what,
            reason: "it is empty".to_string(),
        }
        .fail();
    }
    Ok(encode(text))
}

/// A query string under construction: `name=value` pairs, each value encoded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Query(String);

impl Query {
    /// Appends `name=value`.
    pub(crate) fn push(&mut self, name: &str, value: impl fmt::Display) {
        if !self.0.is_empty() {
            self.0.push('&');
        }
        self.0.push_str(name);
        self.0.push('=');
        self.0.push_str(&encode(&value.to_string()));
    }

    /// Appends `name=value` where a value is given.
    pub(crate) fn push_opt(&mut self, name: &str, value: Option<impl fmt::Display>) {
        if let Some(value) = value {
            self.push(name, value);
        }
    }

    /// The encoded query, without `?`.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
#[path = "endpoint.test.rs"]
mod tests;
