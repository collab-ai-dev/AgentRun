//! What owner ingress changes in the headers it relays.
//!
//! Toward the guest: `Authorization`, `Cookie`, the capability header and the forwarded
//! metadata are stripped, hop-by-hop headers go, every header a client may claim its origin in
//! goes, and `X-Forwarded-For`, `-Proto`, `-Host`, `X-Real-IP` and `Forwarded` are written anew.
//! From the guest: hop-by-hop headers go with every header `Connection` names
//! (except `Upgrade` on an upgrade), `Set-Cookie` and every name of the platform go (a guest
//! cannot speak for the node that serves it), and `Referrer-Policy: no-referrer` is added.

use std::net::IpAddr;

use agentrun_relay::{NOT_HERE_HEADER, NOT_SWITCHED_HEADER, ORIGIN_CLAIMS};
use agentrun_ticket::{
    FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER, FORWARDED_PROTO_HEADER, FORWARDED_SIGNATURE_HEADER,
};
use http::header::{
    AUTHORIZATION, CONNECTION, COOKIE, FORWARDED, HeaderMap, HeaderName, HeaderValue,
    PROXY_AUTHENTICATE, PROXY_AUTHORIZATION, REFERRER_POLICY, SET_COOKIE, TE, TRAILER,
    TRANSFER_ENCODING, UPGRADE,
};

/// The header the public ingress carries the verified ticket in.
pub const CAPABILITY_HEADER: &str = "x-agentrun-capability";

/// The SDK daemon's credential header.
pub const ACCESS_TOKEN_HEADER: &str = "x-access-token";

/// The names that are the platform's own.
const PLATFORM_PREFIX: &str = "x-agentrun-";

const X_FORWARDED_FOR: &str = "x-forwarded-for";
const X_FORWARDED_PROTO: &str = "x-forwarded-proto";
const X_FORWARDED_HOST: &str = "x-forwarded-host";
const X_REAL_IP: &str = "x-real-ip";

/// Hop-by-hop headers beside those `Connection` names.
const HOP_BY_HOP: [&str; 2] = ["keep-alive", "proxy-connection"];

/// Removes the hop-by-hop headers and every header `Connection` names; on an upgrade
/// `Upgrade` stays.
pub fn remove_hop_by_hop(headers: &mut HeaderMap, upgrade: bool) {
    let named: Vec<HeaderName> = headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect();
    for name in named {
        if upgrade && name == UPGRADE {
            continue;
        }
        headers.remove(name);
    }
    for name in [
        CONNECTION,
        TE,
        TRAILER,
        TRANSFER_ENCODING,
        PROXY_AUTHENTICATE,
        PROXY_AUTHORIZATION,
    ] {
        headers.remove(name);
    }
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
    if !upgrade {
        headers.remove(UPGRADE);
    }
}

/// The forwarded facts regenerated for the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForwardedFor<'a> {
    /// The client address, as the public ingress sealed it.
    pub client: &'a str,
    /// The scheme the client used.
    pub scheme: &'a str,
    /// The `Host` the client named; empty for none.
    pub host: &'a str,
}

/// The headers of a request toward the guest.
pub fn to_guest(
    headers: &mut HeaderMap,
    upgrade: Option<&str>,
    forwarded: Option<ForwardedFor<'_>>,
) {
    remove_hop_by_hop(headers, upgrade.is_some());
    for name in [
        AUTHORIZATION.as_str(),
        COOKIE.as_str(),
        CAPABILITY_HEADER,
        FORWARDED_FOR_HEADER,
        FORWARDED_PROTO_HEADER,
        FORWARDED_AT_HEADER,
        FORWARDED_SIGNATURE_HEADER,
        NOT_HERE_HEADER,
        NOT_SWITCHED_HEADER,
    ]
    .into_iter()
    .chain(ORIGIN_CLAIMS)
    {
        headers.remove(name);
    }
    if let Some(protocol) = upgrade
        && let Ok(protocol) = HeaderValue::from_str(protocol)
    {
        headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(UPGRADE, protocol);
    }
    let Some(forwarded) = forwarded else { return };
    if let Ok(value) = HeaderValue::from_str(forwarded.client) {
        headers.insert(X_FORWARDED_FOR, value.clone());
        headers.insert(X_REAL_IP, value);
    }
    if let Ok(value) = HeaderValue::from_str(forwarded.scheme) {
        headers.insert(X_FORWARDED_PROTO, value);
    }
    if !forwarded.host.is_empty()
        && let Ok(value) = HeaderValue::from_str(forwarded.host)
    {
        headers.insert(X_FORWARDED_HOST, value);
    }
    if let Ok(value) = HeaderValue::from_str(&forwarded_value(forwarded)) {
        headers.insert(FORWARDED, value);
    }
}

/// The `Forwarded` value (RFC 7239) of the facts: an IPv6 address or any value that is not a
/// token is quoted.
pub fn forwarded_value(forwarded: ForwardedFor<'_>) -> String {
    let client = match forwarded.client.parse::<IpAddr>() {
        Ok(IpAddr::V6(address)) => format!("\"[{address}]\""),
        Ok(IpAddr::V4(address)) => address.to_string(),
        Err(_) => quoted(forwarded.client),
    };
    let mut value = format!("for={client};proto={}", token_or_quoted(forwarded.scheme));
    if !forwarded.host.is_empty() {
        value.push_str(";host=");
        value.push_str(&token_or_quoted(forwarded.host));
    }
    value
}

fn token_or_quoted(text: &str) -> String {
    let token = !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte));
    if token { text.to_owned() } else { quoted(text) }
}

fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        if character == '"' || character == '\\' {
            out.push('\\');
        }
        out.push(character);
    }
    out.push('"');
    out
}

/// Headers of an answer that act on the whole origin in the browser, beyond the path that was
/// asked: they widen a service worker, clear the storage, or pin transport and reporting for the
/// host. A path URL shares its host with every sandbox, so no guest sends them.
const ORIGIN_WIDE: [&str; 10] = [
    "service-worker-allowed",
    "clear-site-data",
    "strict-transport-security",
    "alt-svc",
    "public-key-pins",
    "public-key-pins-report-only",
    "nel",
    "report-to",
    "reporting-endpoints",
    "origin-agent-cluster",
];

/// The headers of a guest's answer, plain or the head of an upgrade.
pub fn from_guest(headers: &mut HeaderMap, upgrade: bool, sdk: bool) {
    remove_hop_by_hop(headers, upgrade);
    headers.remove(SET_COOKIE);
    let platforms: Vec<HeaderName> = headers
        .keys()
        .filter(|name| name.as_str().starts_with(PLATFORM_PREFIX))
        .cloned()
        .collect();
    for name in platforms {
        headers.remove(name);
    }
    for name in ORIGIN_WIDE {
        headers.remove(name);
    }
    if sdk {
        headers.remove(ACCESS_TOKEN_HEADER);
    }
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
}

#[cfg(test)]
#[path = "headers.test.rs"]
mod tests;
