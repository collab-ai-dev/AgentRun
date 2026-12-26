//! The origins a request comes by, and the route each names: the sandbox, the port, the path the
//! guest sees, and where the ticket is.
//!
//! | Origin | Request form | Ticket carrier |
//! |---|---|---|
//! | Path | `/sandbox/{sandbox_id}/{port}/{path}` | `cap` query parameter once, then the cookie |
//! | Browser | Host `<port>-<sandbox_id>.<browser_domain>`, any path | `cap` query parameter once, then the cookie |
//! | SDK | Host `<port>-<sandbox_id>.<sdk_domain>`, any path | `X-Access-Token`, exactly one |
//!
//! To a browser the path origin is one origin for every sandbox: a page of one reads the answers
//! of another. So where the browser origin is served, a browser that navigates to the path origin
//! is sent there, and each port of each sandbox has storage, workers and cookies of its own.
//!
//! The path and the browser origin remove `cap` from the path they forward and refuse the SDK
//! daemon's port; the SDK origin refuses a `cap` query. None forwards a `.` or `..` path segment, so a path can
//! never leave the ingress route on the owner.

use agentrun_identity::SandboxId;
use agentrun_ticket::ForwardedScheme;
use http::header::COOKIE;
use http::{HeaderMap, Method};

use crate::error::RequestError;

/// The query parameter of the path origin's first request.
pub const CAP_QUERY: &str = "cap";

/// The cookie that carries the ticket on the path origin after its first request.
pub const CAP_COOKIE: &str = "__Secure-agentrun-cap";

/// The cookie that carries it on the browser origin. The prefix makes the browser refuse one that
/// another host set for the whole domain.
pub const HOST_CAP_COOKIE: &str = "__Host-agentrun-cap";

/// The header that carries the ticket on the SDK origin.
pub const ACCESS_TOKEN_HEADER: &str = "x-access-token";

/// The prefix of the path origin.
pub const PATH_PREFIX: &str = "/sandbox/";

/// The origin a request came by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IngressOrigin {
    /// `/sandbox/{id}/{port}/{path}` on any host.
    Path,
    /// `<port>-<id>.<browser_domain>`.
    Browser,
    /// `<port>-<id>.<sdk_domain>`.
    Sdk,
}

impl IngressOrigin {
    /// Its name in a log line.
    pub const fn as_str(self) -> &'static str {
        match self {
            IngressOrigin::Path => "path",
            IngressOrigin::Browser => "browser",
            IngressOrigin::Sdk => "sdk",
        }
    }
}

/// The domains under which each port of a sandbox has a host of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Domains {
    /// For browsers; none serves no such origin.
    pub browser: Option<String>,
    /// For the SDK; none serves no such origin.
    pub sdk: Option<String>,
}

impl Domains {
    /// The origin and the label (`<port>-<sandbox_id>`) of a host under one of the domains.
    pub fn label<'a>(&self, host: &'a str) -> Option<(IngressOrigin, &'a str)> {
        [
            (IngressOrigin::Sdk, &self.sdk),
            (IngressOrigin::Browser, &self.browser),
        ]
        .into_iter()
        .find_map(|(origin, domain)| Some((origin, host_label(host, domain.as_deref()?)?)))
    }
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
    /// The cookie that keeps the ticket on this origin, and its path.
    fn cookie(&self) -> (&'static str, String) {
        match self.origin {
            IngressOrigin::Browser => (HOST_CAP_COOKIE, "/".to_owned()),
            IngressOrigin::Path | IngressOrigin::Sdk => (
                CAP_COOKIE,
                format!("{PATH_PREFIX}{}/{}/", self.sandbox_text, self.port),
            ),
        }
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

/// The one label of `host` below `domain`.
fn host_label<'a>(host: &'a str, domain: &str) -> Option<&'a str> {
    let label = host.strip_suffix(domain)?.strip_suffix('.')?;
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

/// The route of a request: by its host when that is under one of `domains`, else by its path.
pub fn parse(
    path: &str,
    query: Option<&str>,
    host: &str,
    domains: &Domains,
) -> Result<Route, RequestError> {
    match domains.label(&host_name(host)) {
        Some((origin, label)) => parse_host(origin, label, path, query),
        None => parse_path(path, query),
    }
}

fn parse_host(
    origin: IngressOrigin,
    label: &str,
    path: &str,
    query: Option<&str>,
) -> Result<Route, RequestError> {
    let (port, id) = label
        .split_once('-')
        .ok_or_else(|| malformed("the host is not <port>-<sandbox_id>"))?;
    let port = parse_port(port).ok_or_else(|| malformed("the host's port does not parse"))?;
    let sandbox_id = sandbox(id)?;
    if !path.starts_with('/') {
        return Err(malformed("the path is not absolute"));
    }
    check_segments(path)?;
    let mut guest_path = path.to_owned();
    let mut cap = None;
    if origin == IngressOrigin::Browser {
        cap = take_cap(query, &mut guest_path)?;
    } else if let Some(query) = query {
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
        origin,
        sandbox: sandbox_id,
        sandbox_text: id.to_owned(),
        port,
        guest_path,
        cap,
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
    let cap = take_cap(query, &mut guest_path)?;
    Ok(Route {
        origin: IngressOrigin::Path,
        sandbox: sandbox_id,
        sandbox_text: id.to_owned(),
        port,
        guest_path,
        cap,
    })
}

/// The ticket of the one `cap` of a query; the rest of the query goes to `guest_path`.
fn take_cap(query: Option<&str>, guest_path: &mut String) -> Result<Option<String>, RequestError> {
    let Some(query) = query else { return Ok(None) };
    let (caps, rest) = split_query(query);
    let cap = match caps.as_slice() {
        [] => None,
        [value] => {
            let value =
                decode_percent(value).ok_or_else(|| malformed("the cap query does not decode"))?;
            if value.is_empty() {
                return Err(malformed("the cap query is empty"));
            }
            Some(value)
        }
        _ => return Err(malformed("the cap query is given more than once")),
    };
    if !rest.is_empty() {
        guest_path.push('?');
        guest_path.push_str(&rest.join("&"));
    }
    Ok(cap)
}

/// The value of the cookie `name`. Two of them that differ are refused: which one a browser meant
/// is not for the ingress to choose.
fn cap_cookie(headers: &HeaderMap, name: &str) -> Result<Option<String>, RequestError> {
    let mut found: Option<&str> = None;
    let texts = headers.get_all(COOKIE).iter();
    let pairs = texts
        .filter_map(|value| value.to_str().ok())
        .flat_map(|text| text.split(';'))
        .filter_map(|pair| pair.trim().split_once('='));
    for (other, value) in pairs {
        let value = value.trim().trim_matches('"');
        if other.trim() != name || value.is_empty() {
            continue;
        }
        if found.is_some_and(|found| found != value) {
            return Err(RequestError::malformed("two ticket cookies differ"));
        }
        found = Some(value);
    }
    Ok(found.map(str::to_owned))
}

/// The ticket a request carries on its origin.
pub fn ticket(route: &Route, headers: &HeaderMap) -> Result<String, RequestError> {
    match route.origin {
        IngressOrigin::Path | IngressOrigin::Browser => match &route.cap {
            Some(cap) => Ok(cap.clone()),
            None => cap_cookie(headers, route.cookie().0)?
                .ok_or_else(|| crate::error::NoTicketSnafu.build()),
        },
        IngressOrigin::Sdk => {
            let mut tokens = headers.get_all(ACCESS_TOKEN_HEADER).iter();
            let Some(token) = tokens.next() else {
                return if is_signed_file(&route.guest_path) {
                    // The SDK signs with the token it holds, which is no daemon's credential.
                    crate::error::SignedUrlSnafu.fail()
                } else {
                    crate::error::NoTicketSnafu.fail()
                };
            };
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

/// Whether a guest's path is a file URL the SDK signed for a caller without its token.
fn is_signed_file(guest_path: &str) -> bool {
    guest_path
        .strip_prefix("/files?")
        .is_some_and(|query| query.split('&').any(|pair| pair.starts_with("signature=")))
}

/// The `Set-Cookie` value that keeps a `cap` query's ticket for its route.
pub fn set_cookie(route: &Route, ticket: &str, max_age_secs: u64) -> String {
    let (name, path) = route.cookie();
    format!("{name}={ticket}; Path={path}; Max-Age={max_age_secs}; HttpOnly; Secure; SameSite=Lax")
}

/// Whether a browser opens the request's URL as a page. Only a browser sends the header, and no
/// script can.
fn is_navigation(method: &Method, headers: &HeaderMap) -> bool {
    method == Method::GET
        && headers
            .get("sec-fetch-mode")
            .is_some_and(|mode| mode == "navigate")
}

/// Where a browser that opens this URL goes instead, once `ticket` passed its check: from the
/// path origin to the browser origin; there, to the same URL without its `cap`, so that the
/// ticket leaves the address bar and the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redirect {
    /// The `Location`.
    pub location: String,
    /// Whether the answer keeps the ticket in the origin's cookie.
    pub keep: bool,
}

/// The redirect of a request to `host`, if it gets one.
pub fn redirect(
    route: &Route,
    method: &Method,
    headers: &HeaderMap,
    host: &str,
    scheme: ForwardedScheme,
    domains: &Domains,
    ticket: &str,
) -> Option<Redirect> {
    if !is_navigation(method, headers) {
        return None;
    }
    let scheme = scheme.as_str();
    match route.origin {
        IngressOrigin::Sdk => None,
        IngressOrigin::Browser => {
            route.cap.as_ref()?;
            let path = &route.guest_path;
            // A second slash would make the path the name of another host.
            let another_host = path
                .strip_prefix('/')
                .is_some_and(|rest| rest.starts_with(['/', '\\']));
            let location = if another_host {
                format!("{scheme}://{host}{path}")
            } else {
                path.clone()
            };
            Some(Redirect {
                location,
                keep: true,
            })
        }
        IngressOrigin::Path => {
            let domain = domains.browser.as_deref()?;
            let port = match host.rsplit_once(':') {
                Some((_, port)) if parse_port(port).is_some() => format!(":{port}"),
                _ => String::new(),
            };
            let (path, join) = (
                &route.guest_path,
                if route.guest_path.contains('?') {
                    '&'
                } else {
                    '?'
                },
            );
            Some(Redirect {
                location: format!(
                    "{scheme}://{}-{}.{domain}{port}{path}{join}{CAP_QUERY}={ticket}",
                    route.port, route.sandbox_text
                ),
                keep: false,
            })
        }
    }
}

#[cfg(test)]
#[path = "route.test.rs"]
mod tests;
