//! The page's assets: loaded whole from one directory before the gateway serves, immutable after,
//! served from the gateway's own origin with headers that keep the page to itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::body::{Body, Bytes};
use axum::response::Response;
use http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_NONE_MATCH, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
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

struct Asset {
    body: Bytes,
    content_type: HeaderValue,
    etag: HeaderValue,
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
        let mut files = HashMap::new();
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
                let Some(kind) = content_type(name) else {
                    return refuse(format!("{file} has no known type"));
                };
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
                let digest = Sha256::digest(&body);
                let tag = digest[..16]
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                let asset = Asset {
                    body: Bytes::from(body),
                    content_type: HeaderValue::from_static(kind),
                    etag: header(&format!("\"{tag}\""))?,
                };
                files.insert(file, asset);
            }
        }
        if !files.contains_key(INDEX) {
            return refuse("there is no index.html".to_string());
        }
        let content_security_policy = header(&format!(
            "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self' {socket_origin}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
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

    /// The answer to a `GET` or `HEAD` of `path`: the file, `304` where `If-None-Match` names
    /// it, `404` where there is none.
    pub fn serve(&self, method: &Method, path: &str, headers: &HeaderMap) -> Response {
        let path = if path == "/" { INDEX } else { path };
        let Some(asset) = self.files.get(path) else {
            return self.answer(StatusCode::NOT_FOUND, None, Body::empty());
        };
        let unchanged = headers
            .get(IF_NONE_MATCH)
            .is_some_and(|tags| tags.as_bytes() == asset.etag.as_bytes());
        if unchanged {
            return self.answer(StatusCode::NOT_MODIFIED, Some(asset), Body::empty());
        }
        let body = if method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(asset.body.clone())
        };
        self.answer(StatusCode::OK, Some(asset), body)
    }

    fn answer(&self, status: StatusCode, asset: Option<&Asset>, body: Body) -> Response {
        let mut response = Response::new(body);
        *response.status_mut() = status;
        let headers = response.headers_mut();
        if let Some(asset) = asset {
            headers.insert(CONTENT_TYPE, asset.content_type.clone());
            headers.insert(ETAG, asset.etag.clone());
        }
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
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
        response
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
