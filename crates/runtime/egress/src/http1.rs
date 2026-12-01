//! The checks of an intercepted HTTP/1 request, before DNS or a connect.
//!
//! Refused: duplicate `Host` fields, conflicting URI authorities, userinfo, invalid ports,
//! `CONNECT`, `Upgrade` and versions other than 1.0 and 1.1; a `Connection` that nominates
//! `Host`, a framing field or `Upgrade`; conflicting `Content-Length` values. One normalized
//! `Host` is regenerated and an origin-form target forwarded; hop-by-hop headers go in both
//! directions.

use std::net::IpAddr;

use agentrun_network_policy::DomainName;
use http::header::{
    CONNECTION, CONTENT_LENGTH, HOST, HeaderMap, HeaderName, HeaderValue, TRANSFER_ENCODING,
    UPGRADE,
};
use http::{Method, Uri, Version};

/// The hop-by-hop headers removed in both directions, beside those `Connection` names.
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "upgrade",
];

/// Why a request is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HttpRefusal {
    /// Not HTTP/1.0 or HTTP/1.1.
    Version,
    /// `CONNECT`.
    Connect,
    /// An upgrade.
    Upgrade,
    /// No `Host`, or more than one.
    Host,
    /// The URI's authority and `Host` disagree.
    Authority,
    /// Userinfo in an authority.
    Userinfo,
    /// A port that is not 1 to 65535.
    Port,
    /// `Connection` nominates `Host`, a framing field or `Upgrade`.
    Nomination,
    /// Conflicting `Content-Length` values.
    ContentLength,
    /// A target that is neither origin-form nor absolute-form.
    Target,
}

impl HttpRefusal {
    /// The refusal's text, as an audit record's reason.
    pub const fn as_str(self) -> &'static str {
        match self {
            HttpRefusal::Version => "http_version",
            HttpRefusal::Connect => "http_connect",
            HttpRefusal::Upgrade => "http_upgrade",
            HttpRefusal::Host => "http_host",
            HttpRefusal::Authority => "http_authority",
            HttpRefusal::Userinfo => "http_userinfo",
            HttpRefusal::Port => "http_port",
            HttpRefusal::Nomination => "http_connection",
            HttpRefusal::ContentLength => "http_content_length",
            HttpRefusal::Target => "http_target",
        }
    }
}

/// The host a request names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RequestHost {
    /// A name, normalized.
    Name(DomainName),
    /// An address literal.
    Address(IpAddr),
}

/// What a checked request claims: its host and port, and the origin-form target forwarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpClaim {
    /// The host.
    pub host: RequestHost,
    /// The port: explicit, else the scheme's default (80).
    pub port: u16,
    /// The origin-form target.
    pub target: String,
}

/// An authority split into host text and port.
fn split_authority(authority: &str, default_port: u16) -> Result<(String, u16), HttpRefusal> {
    if authority.contains('@') {
        return Err(HttpRefusal::Userinfo);
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, rest) = rest.split_once(']').ok_or(HttpRefusal::Host)?;
        match rest.strip_prefix(':') {
            Some(port) => (host, Some(port)),
            None if rest.is_empty() => (host, None),
            None => return Err(HttpRefusal::Host),
        }
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port = match port {
        None => default_port,
        Some(text) => {
            if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HttpRefusal::Port);
            }
            text.parse::<u16>()
                .ok()
                .filter(|port| *port != 0)
                .ok_or(HttpRefusal::Port)?
        }
    };
    if host.is_empty() {
        return Err(HttpRefusal::Host);
    }
    Ok((host.to_ascii_lowercase(), port))
}

fn host_of(text: &str) -> Result<RequestHost, HttpRefusal> {
    if let Ok(address) = text.parse::<IpAddr>() {
        return Ok(RequestHost::Address(address));
    }
    DomainName::parse(text)
        .map(RequestHost::Name)
        .map_err(|_| HttpRefusal::Host)
}

/// Checks a request head and rewrites it for the upstream: one normalized `Host`, an
/// origin-form target, no hop-by-hop header. Answers what the request claims.
pub fn check_request(
    method: &Method,
    uri: &Uri,
    version: Version,
    headers: &mut HeaderMap,
) -> Result<HttpClaim, HttpRefusal> {
    if version != Version::HTTP_11 && version != Version::HTTP_10 {
        return Err(HttpRefusal::Version);
    }
    if method == Method::CONNECT {
        return Err(HttpRefusal::Connect);
    }
    if headers.contains_key(UPGRADE) {
        return Err(HttpRefusal::Upgrade);
    }
    let nominated = nominated(headers);
    if nominated.iter().any(|name| {
        *name == HOST || *name == CONTENT_LENGTH || *name == TRANSFER_ENCODING || *name == UPGRADE
    }) {
        return Err(HttpRefusal::Nomination);
    }
    let lengths: Vec<&HeaderValue> = headers.get_all(CONTENT_LENGTH).iter().collect();
    if let Some(first) = lengths.first() {
        let values: Vec<&str> = lengths
            .iter()
            .flat_map(|value| value.to_str().unwrap_or("x").split(','))
            .map(str::trim)
            .collect();
        if values.iter().any(|value| *value != values[0]) || values[0].parse::<u64>().is_err() {
            return Err(HttpRefusal::ContentLength);
        }
        let _ = first;
    }

    let mut hosts = headers.get_all(HOST).iter();
    let host_header = hosts.next();
    if hosts.next().is_some() {
        return Err(HttpRefusal::Host);
    }
    let host_header = host_header
        .map(|value| value.to_str().map_err(|_| HttpRefusal::Host))
        .transpose()?;

    let (authority, default_port) = match (uri.scheme_str(), uri.authority()) {
        (Some("http"), Some(authority)) => (Some(authority.as_str()), 80),
        (Some("https"), Some(authority)) => (Some(authority.as_str()), 443),
        (None, None) => (None, 80),
        _ => return Err(HttpRefusal::Target),
    };
    let target = match uri.path_and_query() {
        Some(path) if path.as_str().starts_with('/') || path.as_str() == "*" => {
            path.as_str().to_owned()
        }
        None if authority.is_some() => "/".to_owned(),
        _ => return Err(HttpRefusal::Target),
    };

    let from_header = host_header
        .map(|text| split_authority(text, default_port))
        .transpose()?;
    let from_uri = authority
        .map(|text| split_authority(text, default_port))
        .transpose()?;
    let (host, port) = match (from_uri, from_header) {
        (Some(uri), Some(header)) => {
            if uri != header {
                return Err(HttpRefusal::Authority);
            }
            uri
        }
        (Some(uri), None) => uri,
        (None, Some(header)) => header,
        (None, None) => return Err(HttpRefusal::Host),
    };
    let claimed = host_of(&host)?;

    remove_hop_by_hop(headers, &nominated);
    let normalized = match &claimed {
        RequestHost::Name(name) => name.as_str().to_owned(),
        RequestHost::Address(IpAddr::V6(address)) => format!("[{address}]"),
        RequestHost::Address(IpAddr::V4(address)) => address.to_string(),
    };
    let host_value = if port == default_port {
        normalized
    } else {
        format!("{normalized}:{port}")
    };
    headers.remove(HOST);
    if let Ok(value) = HeaderValue::from_str(&host_value) {
        headers.insert(HOST, value);
    }
    Ok(HttpClaim {
        host: claimed,
        port,
        target,
    })
}

/// The headers `Connection` names.
fn nominated(headers: &HeaderMap) -> Vec<HeaderName> {
    headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect()
}

/// Removes the hop-by-hop headers and those `Connection` names: of a request, or of a response
/// on its way back.
pub fn remove_hop_by_hop(headers: &mut HeaderMap, nominated: &[HeaderName]) {
    for name in nominated {
        headers.remove(name);
    }
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
}

/// Removes the hop-by-hop headers of a response.
pub fn response_headers(headers: &mut HeaderMap) {
    let named = nominated(headers);
    remove_hop_by_hop(headers, &named);
}

#[cfg(test)]
#[path = "http1.test.rs"]
mod tests;
