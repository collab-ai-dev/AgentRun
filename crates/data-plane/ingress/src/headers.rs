//! What the ingress takes off the headers it passes on, either way.

use agentrun_relay::ORIGIN_CLAIMS;
use http::header::CONNECTION;
use http::{HeaderMap, HeaderName};

use crate::route::{ACCESS_TOKEN_HEADER, IngressOrigin};

/// The prefix of the headers only the ingress and owners write.
const INTERNAL_PREFIX: &str = "x-agentrun-";

/// Whether `name` belongs to one hop and is forwarded neither way.
fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "keep-alive"
            | "proxy-connection"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

/// The tokens of every `Connection` header, lower case.
pub(crate) fn connection_tokens(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Removes the hop-by-hop headers, every header `Connection` names, and those `also` holds of. One
/// pass over the names there are costs less than a lookup of each name there may be.
fn strip(headers: &mut HeaderMap, also: impl Fn(&str) -> bool) {
    let mut gone: Vec<HeaderName> = headers
        .keys()
        .filter(|name| is_hop_by_hop(name.as_str()) || also(name.as_str()))
        .cloned()
        .collect();
    if gone.contains(&CONNECTION) {
        gone.extend(
            connection_tokens(headers)
                .iter()
                .filter(|token| !is_hop_by_hop(token))
                .filter_map(|token| HeaderName::from_bytes(token.as_bytes()).ok()),
        );
    }
    for name in gone {
        headers.remove(name);
    }
}

/// Removes the hop-by-hop headers and every header `Connection` names.
pub(crate) fn strip_hop_by_hop(headers: &mut HeaderMap) {
    strip(headers, |_| false);
}

/// Leaves of a client's headers what goes to an owner: no hop-by-hop header, no cookie, no claim of
/// where the request came from, none of the platform's own, and on the SDK origin no ticket.
pub(crate) fn strip_client(headers: &mut HeaderMap, origin: IngressOrigin) {
    strip(headers, |name| {
        name == "cookie"
            || name.starts_with(INTERNAL_PREFIX)
            || (origin == IngressOrigin::Sdk && name == ACCESS_TOKEN_HEADER)
            // Each claim begins with one of these, and few other names do.
            || (matches!(name.as_bytes().first(), Some(b'c' | b'f' | b't' | b'x'))
                && ORIGIN_CLAIMS.contains(&name))
    });
}

#[cfg(test)]
#[path = "headers.test.rs"]
mod tests;
