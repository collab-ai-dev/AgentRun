//! The HTTP/1.1 Cloud Hypervisor's API speaks on its Unix socket: a request's bytes, and the
//! parse of an answer as its bytes arrive. Pure over byte slices.
//!
//! A request is written as `ch-remote` writes it: the request line under `/api/v1/`, `Host` and
//! `Accept`, and `Content-Type` and `Content-Length` only where a body follows. An answer carries
//! its status line, its headers and a body of its `Content-Length`; one without the header is
//! read to the connection's end, except a `204`, `304` or `1xx`, which has no body. A chunked
//! answer is refused.

use std::fmt;

/// The path every endpoint lives under.
pub const API_PREFIX: &str = "/api/v1/";
/// The most header bytes an answer may carry.
pub const MAX_HEAD_BYTES: usize = 64 << 10;
/// The most body bytes an answer may carry.
pub const MAX_BODY_BYTES: usize = 16 << 20;

/// A request's method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Method {
    Get,
    Put,
}

impl Method {
    /// The method's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Put => "PUT",
        }
    }
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether an endpoint name is one the client writes: dot-separated lower-case words with `-`
/// and `_`, never a path.
pub fn valid_endpoint(endpoint: &str) -> bool {
    !endpoint.is_empty()
        && endpoint.len() <= 64
        && endpoint.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
        && !endpoint.starts_with('.')
        && !endpoint.contains("..")
}

/// The bytes of a request to `endpoint` with an optional JSON body.
pub fn encode_request(method: Method, endpoint: &str, body: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::with_capacity(128 + body.map_or(0, <[u8]>::len));
    out.extend_from_slice(method.as_str().as_bytes());
    out.push(b' ');
    out.extend_from_slice(API_PREFIX.as_bytes());
    out.extend_from_slice(endpoint.as_bytes());
    out.extend_from_slice(b" HTTP/1.1\r\nHost: localhost\r\nAccept: */*\r\n");
    match body {
        Some(body) => {
            out.extend_from_slice(b"Content-Type: application/json\r\nContent-Length: ");
            out.extend_from_slice(body.len().to_string().as_bytes());
            out.extend_from_slice(b"\r\n\r\n");
            out.extend_from_slice(body);
        }
        None => out.extend_from_slice(b"\r\n"),
    }
    out
}

/// A whole answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    /// Whether the status is a success (2xx).
    pub fn success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The body as text, invalid UTF-8 replaced and cut at 1 KiB, for an error's message.
    pub fn body_text(&self) -> String {
        let end = self.body.len().min(1024);
        String::from_utf8_lossy(&self.body[..end])
            .trim()
            .to_string()
    }
}

/// What the bytes read so far make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parse {
    /// More bytes are needed.
    Incomplete,
    /// A whole answer, and how many bytes it took.
    Complete { response: Response, consumed: usize },
    /// The bytes are not an answer the client reads.
    Malformed(String),
}

/// How the body's end is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyLength {
    Exactly(usize),
    None,
    UntilClose,
}

struct Head {
    status: u16,
    length: BodyLength,
    head_len: usize,
}

fn parse_head(buf: &[u8]) -> Result<Option<Head>, String> {
    let Some(end) = find(buf, b"\r\n\r\n") else {
        if buf.len() > MAX_HEAD_BYTES {
            return Err(format!("no end of the headers in {MAX_HEAD_BYTES} bytes"));
        }
        return Ok(None);
    };
    let head = std::str::from_utf8(&buf[..end]).map_err(|_| "headers that are not UTF-8")?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or_default();
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(format!("the status line {status_line:?}"));
    }
    let status: u16 = parts
        .next()
        .filter(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| format!("the status line {status_line:?}"))?;
    if !(100..600).contains(&status) {
        return Err(format!("the status {status}"));
    }
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err(format!("the header line {line:?}"));
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            let parsed: usize = value
                .parse()
                .map_err(|_| format!("the content length {value:?}"))?;
            if length.is_some_and(|known| known != parsed) {
                return Err("two content lengths".to_string());
            }
            length = Some(parsed);
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && !value.eq_ignore_ascii_case("identity")
        {
            return Err(format!("the transfer encoding {value:?}"));
        }
    }
    let no_body = status < 200 || status == 204 || status == 304;
    let length = match length {
        _ if no_body => BodyLength::None,
        Some(n) if n > MAX_BODY_BYTES => {
            return Err(format!("a body of {n} bytes, above {MAX_BODY_BYTES}"));
        }
        Some(n) => BodyLength::Exactly(n),
        None => BodyLength::UntilClose,
    };
    Ok(Some(Head {
        status,
        length,
        head_len: end + 4,
    }))
}

/// Parses the bytes read so far. `closed` says the connection has ended, which completes a body
/// read to the end.
pub fn parse_response(buf: &[u8], closed: bool) -> Parse {
    let head = match parse_head(buf) {
        Ok(Some(head)) => head,
        Ok(None) if closed && buf.is_empty() => {
            return Parse::Malformed("no byte before the connection closed".to_string());
        }
        Ok(None) if closed => {
            return Parse::Malformed("the connection closed inside the headers".to_string());
        }
        Ok(None) => return Parse::Incomplete,
        Err(reason) => return Parse::Malformed(reason),
    };
    let rest = &buf[head.head_len..];
    let (body, consumed) = match head.length {
        BodyLength::None => (Vec::new(), head.head_len),
        BodyLength::Exactly(n) if rest.len() >= n => (rest[..n].to_vec(), head.head_len + n),
        BodyLength::Exactly(n) if closed => {
            return Parse::Malformed(format!(
                "the connection closed after {} of {n} body bytes",
                rest.len()
            ));
        }
        BodyLength::Exactly(_) => return Parse::Incomplete,
        BodyLength::UntilClose if rest.len() > MAX_BODY_BYTES => {
            return Parse::Malformed(format!("a body above {MAX_BODY_BYTES} bytes"));
        }
        BodyLength::UntilClose if closed => (rest.to_vec(), buf.len()),
        BodyLength::UntilClose => return Parse::Incomplete,
    };
    Parse::Complete {
        response: Response {
            status: head.status,
            body,
        },
        consumed,
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
#[path = "http.test.rs"]
mod tests;
