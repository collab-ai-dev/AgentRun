//! The page's assets: loaded whole from one directory before the gateway serves, immutable after,
//! served from the gateway's own origin with headers that keep the page to itself.
//!
//! The build of the page compresses its files: `client.wasm.br` and `client.wasm.gz` beside
//! `client.wasm` are other forms of the one file, each with an entity tag of its own. A file whose
//! name holds a part of its own digest (`client-0123456789ab.wasm`) never changes under that name,
//! so a browser that has it asks for it no more.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::body::{Body, Bytes};
use axum::response::Response;
use http::header::{
    ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG,
    IF_NONE_MATCH, REFERRER_POLICY, VARY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use sha2::{Digest, Sha256};

use crate::error::{AssetsSnafu, Result};

/// The most files an asset directory holds.
pub const MAX_ASSET_FILES: usize = 1_024;

/// The most bytes an asset directory holds.
pub const MAX_ASSET_BYTES: u64 = 64 << 20;

/// The deepest an asset lies below its directory.
const MAX_DEPTH: usize = 8;

/// The page every path without a file of its own serves at `/`.
const INDEX: &str = "/index.html";

/// The permissions the page never uses: no clipboard, camera, microphone or screen capture.
const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), clipboard-read=(), clipboard-write=(), display-capture=(), geolocation=(), usb=(), serial=(), hid=(), bluetooth=(), payment=()";

/// The least digits of a digest that a file's name may hold.
const MIN_DIGEST_DIGITS: usize = 12;

/// The compressed forms, the one served first in front.
const ENCODINGS: [(&str, &str); 2] = [("br", ".br"), ("gzip", ".gz")];

/// One form of a file.
struct Form {
    body: Bytes,
    etag: HeaderValue,
}

impl Form {
    fn new(body: Vec<u8>, suffix: &str) -> Result<Self> {
        let digest = hex(&Sha256::digest(&body)[..16]);
        Ok(Form {
            body: Bytes::from(body),
            etag: header(&format!("\"{digest}{suffix}\""))?,
        })
    }
}

struct Asset {
    content_type: HeaderValue,
    /// Whether the name holds the digest of the bytes.
    is_named_by_digest: bool,
    plain: Form,
    /// By the place in [`ENCODINGS`].
    compressed: [Option<Form>; 2],
}

impl Asset {
    /// The form for a client that takes `accepted`, and its encoding.
    fn form(&self, accepted: &HeaderMap) -> (&Form, Option<&'static str>) {
        for (form, (name, _)) in self.compressed.iter().zip(ENCODINGS) {
            if let Some(form) = form
                && takes(accepted, name)
            {
                return (form, Some(name));
            }
        }
        (&self.plain, None)
    }
}

/// The page's assets by path (`/index.html`), and the headers every answer carries.
pub struct Assets {
    files: HashMap<String, Asset>,
    content_security_policy: HeaderValue,
}

impl std::fmt::Debug for Assets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut paths: Vec<&String> = self.files.keys().collect();
        paths.sort();
        f.debug_struct("Assets").field("paths", &paths).finish()
    }
}

fn content_type(name: &str) -> Option<&'static str> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension)?;
    Some(match extension {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The values of a header that lists them, over every line of it.
fn listed(headers: &HeaderMap, name: HeaderName) -> impl Iterator<Item = &str> {
    (headers.get_all(name).iter())
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
}

/// Whether the client takes the encoding `name`: it names it, with no weight of zero.
fn takes(headers: &HeaderMap, name: &str) -> bool {
    listed(headers, ACCEPT_ENCODING).any(|item| {
        let mut parts = item.split(';').map(str::trim);
        let is_named = parts
            .next()
            .is_some_and(|coding| coding.eq_ignore_ascii_case(name));
        let weight = parts.find_map(|part| part.strip_prefix("q=").or(part.strip_prefix("Q=")));
        let is_refused =
            weight.is_some_and(|weight| !weight.parse::<f32>().is_ok_and(|weight| weight > 0.0));
        is_named && !is_refused
    })
}

/// Whether the client has the form with `etag`. The comparison is the weak one: a proxy that
/// compresses an answer on its way marks its tag as weak.
fn has(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    listed(headers, IF_NONE_MATCH).any(|tag| {
        tag == "*" || tag.strip_prefix("W/").unwrap_or(tag).as_bytes() == etag.as_bytes()
    })
}

/// Whether a part of the name of 12 digits or more is the beginning of `digest`.
fn holds_digest(path: &str, digest: &str) -> bool {
    path.split(['/', '-', '.', '_'])
        .any(|part| part.len() >= MIN_DIGEST_DIGITS && digest.starts_with(part))
}

fn safe_segment(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

impl Assets {
    /// Loads every file of `dir`: regular files only (a symbolic link is refused), names of
    /// letters, digits, `.`, `-` and `_` with a known type, at most 1,024 files and 64 MiB, and an
    /// `index.html`. `socket_origin` is the origin of the gateway's WebSocket, which the page may
    /// connect to.
    pub fn load(dir: &Path, socket_origin: &str) -> Result<Self> {
        let refuse = |reason: String| AssetsSnafu { dir, reason }.fail();
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        let mut total = 0u64;
        let mut pending: Vec<(PathBuf, String, usize)> =
            vec![(dir.to_path_buf(), String::new(), 0)];
        while let Some((path, prefix, depth)) = pending.pop() {
            let entries = match std::fs::read_dir(&path) {
                Ok(entries) => entries,
                Err(error) => return refuse(format!("cannot list {}: {error}", path.display())),
            };
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        return refuse(format!("cannot list {}: {error}", path.display()));
                    }
                };
                let name = entry.file_name();
                let Some(name) = name.to_str().filter(|name| safe_segment(name)) else {
                    return refuse(format!("{:?} is not a safe asset name", entry.file_name()));
                };
                let file = format!("{prefix}/{name}");
                let metadata = match std::fs::symlink_metadata(entry.path()) {
                    Ok(metadata) => metadata,
                    Err(error) => return refuse(format!("cannot read {file}: {error}")),
                };
                if metadata.is_dir() {
                    if depth + 1 > MAX_DEPTH {
                        return refuse(format!("{file} lies deeper than {MAX_DEPTH} directories"));
                    }
                    pending.push((entry.path(), file, depth + 1));
                    continue;
                }
                if !metadata.is_file() {
                    return refuse(format!("{file} is not a regular file"));
                }
                total += metadata.len();
                if total > MAX_ASSET_BYTES || files.len() >= MAX_ASSET_FILES {
                    return refuse(format!(
                        "the assets are over {MAX_ASSET_FILES} files or {MAX_ASSET_BYTES} bytes"
                    ));
                }
                let body = match std::fs::read(entry.path()) {
                    Ok(body) => body,
                    Err(error) => return refuse(format!("cannot read {file}: {error}")),
                };
                files.insert(file, body);
            }
        }
        let mut compressed = [HashMap::new(), HashMap::new()];
        for (forms, (_, suffix)) in compressed.iter_mut().zip(ENCODINGS) {
            *forms = files.extract_if(|name, _| name.ends_with(suffix)).collect();
        }
        let mut assets = HashMap::with_capacity(files.len());
        for (name, body) in files {
            let Some(kind) = content_type(&name) else {
                return refuse(format!("{name} has no known type"));
            };
            let [br, gzip] = &mut compressed;
            let form = |forms: &mut HashMap<String, Vec<u8>>, suffix: &str, tag: &str| {
                let body = forms.remove(&format!("{name}{suffix}"));
                body.map(|body| Form::new(body, tag)).transpose()
            };
            let asset = Asset {
                content_type: HeaderValue::from_static(kind),
                is_named_by_digest: holds_digest(&name, &hex(&Sha256::digest(&body))),
                compressed: [form(br, ".br", "-br")?, form(gzip, ".gz", "-gz")?],
                plain: Form::new(body, "")?,
            };
            assets.insert(name, asset);
        }
        if let Some(orphan) = compressed.iter().flat_map(HashMap::keys).next() {
            return refuse(format!("{orphan} has no file that it is a form of"));
        }
        let files = assets;
        if !files.contains_key(INDEX) {
            return refuse("there is no index.html".to_string());
        }
        // The page's RDP component writes its styles into the page. An inline style runs no code;
        // an inline script would, and stays refused.
        let content_security_policy = header(&format!(
            "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self' {socket_origin}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
        ))?;
        Ok(Assets {
            files,
            content_security_policy,
        })
    }

    /// How many files there are.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The answer to a `GET` of `path`: the file in the best form that the client takes, `304`
    /// where it has that already, `404` where there is no file.
    pub fn serve(&self, path: &str, asked: &HeaderMap) -> Response {
        let path = if path == "/" { INDEX } else { path };
        let mut response = Response::new(Body::empty());
        match self.files.get(path) {
            None => *response.status_mut() = StatusCode::NOT_FOUND,
            Some(asset) => {
                let (form, encoding) = asset.form(asked);
                let has = has(asked, &form.etag);
                match has {
                    true => *response.status_mut() = StatusCode::NOT_MODIFIED,
                    false => *response.body_mut() = Body::from(form.body.clone()),
                }
                let headers = response.headers_mut();
                headers.insert(ETAG, form.etag.clone());
                headers.insert(VARY, HeaderValue::from_static("accept-encoding"));
                if !has {
                    headers.insert(CONTENT_TYPE, asset.content_type.clone());
                    if let Some(encoding) = encoding {
                        headers.insert(CONTENT_ENCODING, HeaderValue::from_static(encoding));
                    }
                }
                if asset.is_named_by_digest {
                    let forever = HeaderValue::from_static("public, max-age=31536000, immutable");
                    headers.insert(CACHE_CONTROL, forever);
                }
            }
        }
        self.guard(response.headers_mut());
        response
    }

    /// What every answer says beside its file.
    fn guard(&self, headers: &mut HeaderMap) {
        headers
            .entry(CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-cache"));
        headers.insert(
            CONTENT_SECURITY_POLICY,
            self.content_security_policy.clone(),
        );
        headers.insert(
            "permissions-policy",
            HeaderValue::from_static(PERMISSIONS_POLICY),
        );
        headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
        headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        headers.insert(
            "cross-origin-opener-policy",
            HeaderValue::from_static("same-origin"),
        );
        headers.insert(
            "cross-origin-resource-policy",
            HeaderValue::from_static("same-origin"),
        );
    }
}

fn header(text: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(text).map_err(|_| {
        AssetsSnafu {
            dir: PathBuf::new(),
            reason: format!("{text:?} is not a header value"),
        }
        .build()
    })
}

#[cfg(test)]
#[path = "assets.test.rs"]
mod tests;
