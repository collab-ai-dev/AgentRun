//! The two origins a request comes by, and the route each names: the sandbox, the port, the
//! path the guest sees, and where the ticket is.
//!
//! | Origin | Request form | Ticket carrier |
//! |---|---|---|
//! | Path | `/sandbox/{sandbox_id}/{port}/{path}` | `cap` query parameter once, then the cookie |
//! | SDK | Host `<port>-<sandbox_id>.<sdk_domain>`, any path | `X-Access-Token`, exactly one |
//!
//! The path origin removes `cap` from the path it forwards and refuses the SDK daemon's port; the
//! SDK origin refuses a `cap` query. Neither forwards a `.` or `..` path segment, so a path can
//! never leave the ingress route on the owner.

use agentrun_identity::SandboxId;
use http::HeaderMap;
use http::header::COOKIE;

use crate::error::RequestError;

/// The SDK daemon's port: served on the SDK origin only.
pub const SDK_DAEMON_PORT: u16 = 49983;

/// The query parameter of the path origin's first request.
pub const CAP_QUERY: &str = "cap";

/// The cookie that carries the ticket on the path origin after its first request.
pub const CAP_COOKIE: &str = "__Secure-agentrun-cap";

/// The header that carries the ticket on the SDK origin.
pub const ACCESS_TOKEN_HEADER: &str = "x-access-token";

/// The prefix of the path origin.
pub const PATH_PREFIX: &str = "/sandbox/";

/// The origin a request came by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IngressOrigin {
    /// `/sandbox/{id}/{port}/{path}` on any host.
    Path,
    /// `<port>-<id>.<sdk_domain>`.
    Sdk,
}

/// What a request reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The origin.
    pub origin: IngressOrigin,
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The sandbox ID as the request spelled it.
    pub sandbox_text: String,
    /// The guest port.
    pub port: u16,
    /// The path and query the guest sees, `cap` removed; it starts with `/`.
    pub guest_path: String,
    /// The ticket of a `cap` query.
    pub cap: Option<String>,
}

impl Route {
    /// The cookie path of the path origin: `/sandbox/{id}/{port}/`.
    pub fn cookie_path(&self) -> String {
        format!("{PATH_PREFIX}{}/{}/", self.sandbox_text, self.port)
    }
}

fn malformed(reason: &'static str) -> RequestError {
    RequestError::malformed(reason)
}

/// A port in decimal: 1 to 65535, digits only, no leading zero.
pub fn parse_port(text: &str) -> Option<u16> {
    let bytes = text.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 5
        || bytes[0] == b'0'
        || !bytes.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    text.parse::<u16>().ok().filter(|p| *p != 0)
}

/// The host of a `Host` value: lower case, without its port.
pub fn host_name(host: &str) -> String {
    let host = host.trim();
    let name = if host.starts_with('[') {
        match host.find(']') {
            Some(end) => &host[..=end],
            None => host,
        }
    } else {
        match host.rsplit_once(':') {
            Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
            _ => host,
        }
    };
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// The label of an SDK origin host (`<port>-<sandbox_id>`), when `host` is one.
pub fn sdk_label<'a>(host: &'a str, sdk_domain: &str) -> Option<&'a str> {
    let label = host.strip_suffix(sdk_domain)?.strip_suffix('.')?;
    (!label.is_empty() && !label.contains('.')).then_some(label)
}

fn decode_percent(text: &str) -> Option<String> {
    if !text.contains('%') {
        return Some(text.to_owned());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Refuses a `.` or `..` segment, spelled plainly or percent-encoded.
fn check_segments(path: &str) -> Result<(), RequestError> {
    for segment in path.split('/') {
        let lower = segment.to_ascii_lowercase();
        let decoded = lower.replace("%2e", ".");
        if decoded == "." || decoded == ".." {
            return Err(malformed("a path names a dot segment"));
        }
    }
    Ok(())
}

/// Splits a query into its `cap` values and the rest, in order.
fn split_query(query: &str) -> (Vec<&str>, Vec<&str>) {
    let mut caps = Vec::new();
    let mut rest = Vec::new();
    for piece in query.split('&') {
        if piece.is_empty() {
            continue;
        }
        let name = piece.split_once('=').map_or(piece, |(name, _)| name);
        if name == CAP_QUERY {
            caps.push(piece.split_once('=').map_or("", |(_, value)| value));
        } else {
            rest.push(piece);
        }
    }
    (caps, rest)
}

fn sandbox(text: &str) -> Result<SandboxId, RequestError> {
    SandboxId::parse(text).map_err(|_| malformed("the sandbox ID does not parse"))
}

/// The route of a request: by the SDK origin when its host is under `sdk_domain`, else by the
/// path origin.
pub fn parse(
    path: &str,
    query: Option<&str>,
    host: &str,
    sdk_domain: Option<&str>,
) -> Result<Route, RequestError> {
    let name = host_name(host);
    if let Some(domain) = sdk_domain
        && let Some(label) = sdk_label(&name, domain)
    {
        return parse_sdk(label, path, query);
    }
    parse_path(path, query)
}

fn parse_sdk(label: &str, path: &str, query: Option<&str>) -> Result<Route, RequestError> {
    let (port, id) = label
        .split_once('-')
        .ok_or_else(|| malformed("an SDK host is <port>-<sandbox_id>"))?;
    let port = parse_port(port).ok_or_else(|| malformed("an SDK host's port does not parse"))?;
    let sandbox_id = sandbox(id)?;
    if !path.starts_with('/') {
        return Err(malformed("the path is not absolute"));
    }
    check_segments(path)?;
    let mut guest_path = path.to_owned();
    if let Some(query) = query {
        let (caps, _) = split_query(query);
        if !caps.is_empty() {
            return Err(malformed("the SDK origin takes no cap query"));
        }
        if !query.is_empty() {
            guest_path.push('?');
            guest_path.push_str(query);
        }
    }
    Ok(Route {
        origin: IngressOrigin::Sdk,
        sandbox: sandbox_id,
        sandbox_text: id.to_owned(),
        port,
        guest_path,
        cap: None,
    })
}

fn parse_path(path: &str, query: Option<&str>) -> Result<Route, RequestError> {
    let rest = path
        .strip_prefix(PATH_PREFIX)
        .ok_or_else(|| malformed("the path is not /sandbox/{sandbox_id}/{port}/{path}"))?;
    let (id, after) = rest
        .split_once('/')
        .ok_or_else(|| malformed("the path names no port"))?;
    let (port, remainder) = match after.find('/') {
        Some(at) => (&after[..at], &after[at..]),
        None => (after, ""),
    };
    let port = parse_port(port).ok_or_else(|| malformed("the port does not parse"))?;
    let sandbox_id = sandbox(id)?;
    let mut guest_path = if remainder.is_empty() {
        "/".to_owned()
    } else {
        remainder.to_owned()
    };
    check_segments(&guest_path)?;
    let mut cap = None;
    if let Some(query) = query {
        let (caps, rest) = split_query(query);
        match caps.as_slice() {
            [] => {}
            [value] => {
                let value = decode_percent(value)
                    .ok_or_else(|| malformed("the cap query does not decode"))?;
                if value.is_empty() {
                    return Err(malformed("the cap query is empty"));
                }
                cap = Some(value);
            }
            _ => return Err(malformed("the cap query is given more than once")),
        }
        if !rest.is_empty() {
            guest_path.push('?');
            guest_path.push_str(&rest.join("&"));
        }
    }
    Ok(Route {
        origin: IngressOrigin::Path,
        sandbox: sandbox_id,
        sandbox_text: id.to_owned(),
        port,
        guest_path,
        cap,
    })
}

/// The value of the first `__Secure-agentrun-cap` cookie.
pub fn cap_cookie(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(COOKIE) {
        let Ok(text) = value.to_str() else {
            continue;
        };
        for pair in text.split(';') {
            if let Some((name, value)) = pair.trim().split_once('=')
                && name.trim() == CAP_COOKIE
            {
                let value = value.trim().trim_matches('"');
                if !value.is_empty() {
                    return Some(value.to_owned());
                }
            }
        }
    }
    None
}

/// The ticket a request carries on its origin.
pub fn ticket(route: &Route, headers: &HeaderMap) -> Result<String, RequestError> {
    match route.origin {
        IngressOrigin::Path => match &route.cap {
            Some(cap) => Ok(cap.clone()),
            None => cap_cookie(headers).ok_or_else(|| crate::error::NoTicketSnafu.build()),
        },
        IngressOrigin::Sdk => {
            let mut tokens = headers.get_all(ACCESS_TOKEN_HEADER).iter();
            let token = tokens
                .next()
                .ok_or_else(|| crate::error::NoTicketSnafu.build())?;
            if tokens.next().is_some() {
                return Err(malformed("X-Access-Token is given more than once"));
            }
            token
                .to_str()
                .map(|t| t.trim().to_owned())
                .map_err(|_| malformed("X-Access-Token is not text"))
        }
    }
}

/// The `Set-Cookie` value that keeps a `cap` query's ticket for its route.
pub fn set_cookie(route: &Route, ticket: &str, max_age_secs: u64) -> String {
    format!(
        "{CAP_COOKIE}={ticket}; Path={}; Max-Age={max_age_secs}; HttpOnly; Secure; SameSite=Lax",
        route.cookie_path()
    )
}

#[cfg(test)]
#[path = "route.test.rs"]
mod tests;
