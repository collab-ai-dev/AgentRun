//! The gateway's WebSocket URL, on the page's own origin.

use agentrun_desktop_protocol::SOCKET_PATH;
use snafu::ensure;

use crate::error::{OriginSnafu, Result};

/// Whether `host` (a name, an IPv4 address, or a bracketed IPv6 address) is a loopback host.
fn loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host == "[::1]"
        || host
            .strip_prefix("127.")
            .is_some_and(|rest| rest.split('.').count() == 3 && rest.split('.').all(octet))
}

fn octet(text: &str) -> bool {
    !text.is_empty() && text.len() <= 3 && text.parse::<u8>().is_ok()
}

/// Whether `authority` is `host[:port]` with a host of letters, digits, `.`, `-`, or a bracketed
/// IPv6 address, and a port of digits.
fn authority_text(authority: &str) -> Option<&str> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let (inside, after) = rest.split_at(end);
        if inside.is_empty() || !inside.bytes().all(|b| b.is_ascii_hexdigit() || b == b':') {
            return None;
        }
        let after = &after[1..];
        (&authority[..end + 2], after.strip_prefix(':'))
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty()
        || !(host.starts_with('[')
            || host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'))
    {
        return None;
    }
    if let Some(port) = port
        && (port.is_empty() || port.len() > 5 || port.parse::<u16>().is_err())
    {
        return None;
    }
    Some(host)
}

/// The URL of the gateway's WebSocket for a page served from `origin` (`https://host[:port]`,
/// or `http://` on a loopback host for development): `wss://host[:port]/connect`.
pub fn socket_url(origin: &str) -> Result<String> {
    let refuse = |reason| OriginSnafu { origin, reason }.fail();
    let (scheme, authority) = if let Some(authority) = origin.strip_prefix("https://") {
        ("wss", authority)
    } else if let Some(authority) = origin.strip_prefix("http://") {
        ("ws", authority)
    } else {
        return refuse("it is neither https nor http");
    };
    let Some(host) = authority_text(authority) else {
        return refuse("it is not a host and an optional port, with no path");
    };
    ensure!(
        scheme == "wss" || loopback(host),
        OriginSnafu {
            origin,
            reason: "plain http serves only a loopback development origin",
        }
    );
    Ok(format!("{scheme}://{authority}{SOCKET_PATH}"))
}

#[cfg(test)]
#[path = "origin.test.rs"]
mod tests;
