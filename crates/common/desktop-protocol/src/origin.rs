//! The one origin a gateway serves its page from: the operator configures it, the page is loaded
//! from it, and a link starts with it.

use std::fmt;
use std::net::Ipv4Addr;

use crate::bounds::SOCKET_PATH;
use crate::error::{MalformedSnafu, Result};

/// `https://host[:port]` in its serialized form (lowercase, no default port, no path), or
/// `http://` for a loopback development origin. A request's `Origin` must equal it byte for byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserOrigin {
    origin: String,
    socket: String,
}

impl BrowserOrigin {
    /// Checks an origin's text.
    pub fn parse(text: &str) -> Result<Self> {
        let refuse = |reason: &str| {
            MalformedSnafu {
                what: "a browser origin",
                reason: format!("{text:?}: {reason}"),
            }
            .fail()
        };
        let (scheme, authority, socket_scheme) = if let Some(rest) = text.strip_prefix("https://") {
            ("https", rest, "wss")
        } else if let Some(rest) = text.strip_prefix("http://") {
            ("http", rest, "ws")
        } else {
            return refuse("it is neither https nor http");
        };
        if authority.is_empty()
            || !authority
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-:[]".contains(&b))
        {
            return refuse(
                "it is not a lowercase host and port, with no path, query or credential",
            );
        }
        let (host, port) = match authority.rfind(':') {
            Some(colon) if !authority[colon..].contains(']') => {
                (&authority[..colon], Some(&authority[colon + 1..]))
            }
            _ => (authority, None),
        };
        if !host_text(host) {
            return refuse("its host is neither a name nor an address");
        }
        if let Some(port) = port {
            let default = if scheme == "https" { "443" } else { "80" };
            if port.parse::<u16>().is_err() || port.starts_with('0') || port == default {
                return refuse("its port is not a port in serialized form (no default port)");
            }
        }
        if scheme == "http" && !loopback(host) {
            return refuse("plain http serves only a loopback development origin");
        }
        Ok(BrowserOrigin {
            origin: text.to_string(),
            socket: format!("{socket_scheme}://{authority}"),
        })
    }

    /// The origin's text.
    pub fn as_str(&self) -> &str {
        &self.origin
    }

    /// The origin of the gateway's WebSocket (`wss://host[:port]`).
    pub fn socket_origin(&self) -> &str {
        &self.socket
    }

    /// The URL of the gateway's WebSocket.
    pub fn socket_url(&self) -> String {
        format!("{}{SOCKET_PATH}", self.socket)
    }

    /// Whether a request's `Origin` header value is exactly this origin.
    pub fn admits(&self, origin: &[u8]) -> bool {
        self.origin.as_bytes() == origin
    }
}

impl fmt::Display for BrowserOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.origin)
    }
}

/// Whether `host` is a name, an IPv4 address or a bracketed IPv6 address, by its characters.
fn host_text(host: &str) -> bool {
    match host.strip_prefix('[') {
        Some(inside) => inside.strip_suffix(']').is_some_and(|inside| {
            !inside.is_empty() && inside.bytes().all(|b| b.is_ascii_hexdigit() || b == b':')
        }),
        None => {
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        }
    }
}

fn loopback(host: &str) -> bool {
    host == "localhost"
        || host == "[::1]"
        || host
            .parse::<Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
#[path = "origin.test.rs"]
mod tests;
