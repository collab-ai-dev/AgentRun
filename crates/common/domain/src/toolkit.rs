//! Where a toolkit's image is read from, and how large it may be.
//!
//! Sandboxes run programs of the image, and the request may carry a key: so a source is read
//! over TLS or not at all, from the one host [`fetch_host`] names. The API server asks it before
//! it accepts a build, and the node asks it again before it connects.

use crate::error::{Result, invalid};

/// The largest toolkit image a build may make. One that is still built counts as this where the
/// images that every node holds are bounded.
pub const TOOLKIT_IMAGE_MAX_BYTES: u64 = 20 << 20;

/// The scheme of a source's URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceScheme {
    /// An object behind a web server.
    Https,
    /// An object or a prefix of a bucket, which its endpoint serves.
    S3,
}

/// The URL of a source, or of the endpoint that serves it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceUrl {
    /// Its scheme.
    pub scheme: SourceScheme,
    /// The host in lowercase, an IPv6 address without its brackets; the bucket for `s3`.
    pub host: String,
    /// The port it names.
    pub port: Option<u16>,
    /// The path, `/` first, without a query or a fragment.
    pub path: String,
    has_query: bool,
}

const WHAT: &str = "toolkit source";

impl SourceUrl {
    /// Parses `url`. Another scheme than `https` and `s3`, and a user in the address, are refused.
    pub fn parse(url: &str) -> Result<Self> {
        let Some((scheme, rest)) = url.split_once("://") else {
            return invalid(WHAT, "no absolute URL");
        };
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "https" => SourceScheme::Https,
            "s3" => SourceScheme::S3,
            _ => return invalid(WHAT, "its scheme is neither https nor s3"),
        };
        let bare = rest.split(['?', '#']).next().unwrap_or_default();
        if scheme == SourceScheme::S3 && bare.len() < rest.len() {
            return invalid(
                WHAT,
                "an s3 URL has no query and no fragment: a key holds `?` as %3F and `#` as %23",
            );
        }
        let (authority, path) = match bare.find('/') {
            Some(at) => bare.split_at(at),
            None => (bare, "/"),
        };
        if authority.contains('@') {
            return invalid(WHAT, "its address names a user");
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(literal) => {
                let Some((address, port)) = literal.split_once(']') else {
                    return invalid(WHAT, "its address has no end");
                };
                if address.parse::<std::net::Ipv6Addr>().is_err() {
                    return invalid(WHAT, "its address is no IPv6 address");
                }
                match port.strip_prefix(':') {
                    Some(port) => (address, Some(port)),
                    None if port.is_empty() => (address, None),
                    None => return invalid(WHAT, "its address goes on after its end"),
                }
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            },
        };
        let port = match port.map(str::parse::<u16>) {
            None => None,
            Some(Ok(port)) if port > 0 => Some(port),
            Some(_) => return invalid(WHAT, "its port is no port"),
        };
        if host.is_empty() {
            return invalid(WHAT, "it names no host");
        }
        Ok(SourceUrl {
            scheme,
            host: host.to_ascii_lowercase(),
            port,
            path: path.to_owned(),
            has_query: bare.len() < rest.len(),
        })
    }

    /// The last segment of the path: the name a single file takes in the image.
    pub fn file_name(&self) -> Option<&str> {
        self.path
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty() && *name != "." && *name != "..")
    }
}

/// The one server the source at `url` is read from: an `https` URL's own, and the `endpoint`'s
/// for an `s3` URL, whose own name is a bucket and no host.
pub fn fetch_host(url: &str, endpoint: Option<&str>) -> Result<SourceUrl> {
    let source = SourceUrl::parse(url)?;
    match (source.scheme, endpoint) {
        (SourceScheme::Https, None) => Ok(source),
        (SourceScheme::Https, Some(_)) => {
            invalid(WHAT, "an endpoint beside an https URL would not be read")
        }
        (SourceScheme::S3, None) => invalid(WHAT, "an s3 URL names its endpoint"),
        (SourceScheme::S3, Some(endpoint)) => {
            let server = SourceUrl::parse(endpoint)?;
            if server.scheme != SourceScheme::Https {
                return invalid(WHAT, "its endpoint is no https URL");
            }
            if server.path != "/" || server.has_query {
                return invalid(WHAT, "its endpoint names more than a server");
            }
            Ok(server)
        }
    }
}

/// Whether `name` may name an export, a directory below a sandbox's export path: 1 to 64 letters,
/// digits, `.`, `_` and `-`, and not `.` or `..`. The call that makes an export asks it, and so
/// does each later start of the sandbox: a name that one took and the other refused would leave a
/// sandbox that cannot start again.
pub fn check_export_name(name: &str) -> Result<()> {
    const WHAT: &str = "export name";
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-');
    if name.is_empty() || name.len() > 64 || !name.bytes().all(is_plain) {
        return invalid(WHAT, "it is not 1 to 64 letters, digits, `.`, `_` and `-`");
    }
    if matches!(name, "." | "..") {
        return invalid(WHAT, "it names no directory of its own");
    }
    Ok(())
}

#[cfg(test)]
#[path = "toolkit.test.rs"]
mod tests;
