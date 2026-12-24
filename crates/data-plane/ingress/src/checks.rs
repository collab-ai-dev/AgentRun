//! The first step of every request: at most 64 KiB and 256 headers, exactly one `Host`, unambiguous
//! framing, at most one `Authorization`, and a WebSocket only as a complete handshake; an upgrade
//! to another protocol is not taken up.

use agentrun_tls::{HEAD_BYTES, HEAD_HEADERS, header_bytes};
use http::header::{
    AUTHORIZATION, CONNECTION, CONTENT_LENGTH, HOST, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION,
    TRANSFER_ENCODING, UPGRADE,
};
use http::{HeaderMap, Method, Version, request};

use crate::error::RequestError;

/// What the checks found of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    /// The `Host` header's value.
    pub host: String,
    /// The protocol of a WebSocket handshake (`websocket`), when the request is one.
    pub upgrade: Option<String>,
}

fn malformed(reason: &'static str) -> RequestError {
    RequestError::malformed(reason)
}

/// The tokens of every `Connection` header, lower case.
pub fn connection_tokens(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

fn head_bytes(parts: &request::Parts) -> usize {
    let uri = &parts.uri;
    let target = uri.scheme_str().map_or(0, |scheme| scheme.len() + 3)
        + uri
            .authority()
            .map_or(0, |authority| authority.as_str().len())
        + uri.path_and_query().map_or(0, |path| path.as_str().len());
    parts.method.as_str().len() + target + 12 + header_bytes(&parts.headers)
}

fn one<'a>(headers: &'a HeaderMap, name: &http::HeaderName) -> Result<Option<&'a str>, ()> {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(());
    }
    first.to_str().map(Some).map_err(|_| ())
}

fn check_framing(parts: &request::Parts) -> Result<(), RequestError> {
    let lengths: Vec<&str> = parts
        .headers
        .get_all(CONTENT_LENGTH)
        .iter()
        .map(|v| v.to_str().unwrap_or("x"))
        .collect();
    if lengths.len() > 1 {
        return Err(malformed("Content-Length is given more than once"));
    }
    if let Some(length) = lengths.first()
        && (length.is_empty() || !length.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(malformed("Content-Length is not a decimal length"));
    }
    let encodings: Vec<String> = parts
        .headers
        .get_all(TRANSFER_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().to_ascii_lowercase())
        .collect();
    if parts.headers.contains_key(TRANSFER_ENCODING) {
        if !lengths.is_empty() {
            return Err(malformed(
                "Content-Length and Transfer-Encoding are both given",
            ));
        }
        if encodings != ["chunked"] {
            return Err(malformed("Transfer-Encoding is not exactly chunked"));
        }
        if parts.version != Version::HTTP_11 {
            return Err(malformed("Transfer-Encoding on HTTP/1.0"));
        }
    }
    Ok(())
}

fn websocket_key(key: &str) -> bool {
    key.len() == 24
        && key.ends_with("==")
        && key[..22]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

fn check_upgrade(parts: &request::Parts) -> Result<Option<String>, RequestError> {
    let tokens = connection_tokens(&parts.headers);
    let asks = tokens.iter().any(|t| t == "upgrade") || parts.headers.contains_key(UPGRADE);
    if !asks {
        return Ok(None);
    }
    let websocket = parts.headers.get_all(UPGRADE).iter().any(|protocols| {
        let protocols = protocols.to_str().unwrap_or("websocket");
        let mut protocols = protocols.split(',').map(str::trim);
        protocols.any(|protocol| protocol.eq_ignore_ascii_case("websocket"))
    });
    if !websocket && !parts.headers.contains_key(SEC_WEBSOCKET_KEY) {
        // Another protocol, such as `h2c`: a server may answer as if it had not been asked
        // (RFC 9110, 7.8). The question goes no further than this hop.
        return Ok(None);
    }
    let incomplete = || malformed("an upgrade is not a complete WebSocket handshake");
    if parts.version != Version::HTTP_11 || parts.method != Method::GET {
        return Err(incomplete());
    }
    if !tokens.iter().any(|t| t == "upgrade") {
        return Err(incomplete());
    }
    let protocol = one(&parts.headers, &UPGRADE)
        .map_err(|()| incomplete())?
        .ok_or_else(incomplete)?;
    if !protocol.trim().eq_ignore_ascii_case("websocket") {
        return Err(incomplete());
    }
    let key = one(&parts.headers, &SEC_WEBSOCKET_KEY)
        .map_err(|()| incomplete())?
        .ok_or_else(incomplete)?;
    if !websocket_key(key.trim()) {
        return Err(incomplete());
    }
    let version = one(&parts.headers, &SEC_WEBSOCKET_VERSION)
        .map_err(|()| incomplete())?
        .ok_or_else(incomplete)?;
    if version.trim() != "13" {
        return Err(incomplete());
    }
    Ok(Some("websocket".to_owned()))
}

/// Checks a request's head.
pub fn check(parts: &request::Parts) -> Result<Shape, RequestError> {
    if parts.headers.len() > HEAD_HEADERS {
        return Err(malformed("the request has more than 256 headers"));
    }
    if head_bytes(parts) > HEAD_BYTES {
        return Err(malformed("the request's headers are larger than 64 KiB"));
    }
    let host = one(&parts.headers, &HOST)
        .map_err(|()| malformed("Host is given more than once or is not text"))?
        .ok_or_else(|| malformed("the request has no Host"))?;
    if host.trim().is_empty() {
        return Err(malformed("the request has an empty Host"));
    }
    check_framing(parts)?;
    if parts.headers.get_all(AUTHORIZATION).iter().count() > 1 {
        return Err(malformed("Authorization is given more than once"));
    }
    let upgrade = check_upgrade(parts)?;
    Ok(Shape {
        host: host.to_owned(),
        upgrade,
    })
}

#[cfg(test)]
#[path = "checks.test.rs"]
mod tests;
