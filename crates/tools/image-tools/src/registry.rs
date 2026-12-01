//! Pulling an image from a registry into an OCI layout, by the OCI distribution protocol.
//!
//! Anonymous only: a `401` with a `Bearer` challenge is answered by asking the challenge's realm
//! for a pull token, as Docker Hub and GHCR require. Every document and blob is checked against
//! its digest and size before it lands in the layout; a blob a registry redirects elsewhere is
//! fetched there without the registry's token. Transport errors and `408`, `425`, `429` and
//! `5xx` answers are tried again (4 attempts, 100, 200 and 400 ms apart); the head and each
//! frame of a body must arrive within the timeout.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use bytes::Bytes;
use http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, LOCATION, WWW_AUTHENTICATE};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::Serialize;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::io::AsyncWriteExt;

use crate::error::{
    IoSnafu, JsonSnafu, Result, StatusSnafu, TimeoutSnafu, TransportSnafu, invalid,
};
use crate::layout::{OciLayout, check_bytes, pick_platform};
use crate::oci::{
    ANNOTATION_CONTAINERD_NAME, ANNOTATION_REF_NAME, Descriptor, Document, ImageConfig,
    MAX_DOCUMENT_BYTES, MEDIA_DOCKER_LIST, MEDIA_DOCKER_MANIFEST, MEDIA_OCI_INDEX,
    MEDIA_OCI_MANIFEST, PlatformSpec, parse_digest, parse_document,
};

/// The registry Docker Hub's short names live in.
const DOCKER_HUB: &str = "docker.io";
/// The host that serves it.
const DOCKER_HUB_HOST: &str = "registry-1.docker.io";
/// Attempts of one request.
const ATTEMPTS: usize = 4;
/// The waits between attempts.
const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(200),
    Duration::from_millis(400),
];
/// Redirects one request follows.
const MAX_REDIRECTS: usize = 5;
/// The largest token answer read.
const MAX_TOKEN_BYTES: u64 = 1 << 20;

/// A reference to an image in a registry: `[registry/]repository[:tag][@sha256:…]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageReference {
    /// The registry (`docker.io` for a short name).
    pub registry: String,
    /// The repository (`library/` before a Docker Hub name of one component).
    pub repository: String,
    /// The tag; `latest` where neither a tag nor a digest is named.
    pub tag: Option<String>,
    /// The digest.
    pub digest: Option<ObjectDigest>,
}

impl ImageReference {
    /// Parses a reference as a container runtime normalizes it.
    pub fn parse(text: &str) -> Result<Self> {
        let (name, digest) = match text.split_once('@') {
            Some((name, digest)) => (name, Some(parse_digest(digest)?)),
            None => (text, None),
        };
        let (name, tag) = match name.rsplit_once(':') {
            Some((head, tag)) if !tag.contains('/') => (head, Some(tag.to_owned())),
            _ => (name, None),
        };
        let (registry, repository) = match name.split_once('/') {
            Some((first, rest))
                if first.contains('.') || first.contains(':') || first == "localhost" =>
            {
                (first.to_owned(), rest.to_owned())
            }
            _ => (DOCKER_HUB.to_owned(), name.to_owned()),
        };
        let repository = if registry == DOCKER_HUB && !repository.contains('/') {
            format!("library/{repository}")
        } else {
            repository
        };
        let valid_component = |c: &str| {
            !c.is_empty()
                && c.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
                })
        };
        if repository.len() > 255 || !repository.split('/').all(valid_component) {
            return invalid("an image reference", format!("`{text}`: a repository name"));
        }
        if let Some(tag) = &tag {
            let ok = tag.len() <= 128
                && tag
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                && tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
            if !ok {
                return invalid("an image reference", format!("`{text}`: a tag"));
            }
        }
        let tag = if tag.is_none() && digest.is_none() {
            Some("latest".to_owned())
        } else {
            tag
        };
        Ok(ImageReference {
            registry,
            repository,
            tag,
            digest,
        })
    }

    /// The host that serves the registry.
    pub fn host(&self) -> &str {
        if self.registry == DOCKER_HUB {
            DOCKER_HUB_HOST
        } else {
            &self.registry
        }
    }

    /// The reference a manifest request names: the digest where there is one, else the tag.
    pub fn reference(&self) -> String {
        match (&self.digest, &self.tag) {
            (Some(digest), _) => digest.to_string(),
            (None, Some(tag)) => tag.clone(),
            (None, None) => "latest".to_owned(),
        }
    }
}

impl fmt::Display for ImageReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.registry, self.repository)?;
        if let Some(tag) = &self.tag {
            write!(f, ":{tag}")?;
        }
        if let Some(digest) = &self.digest {
            write!(f, "@{digest}")?;
        }
        Ok(())
    }
}

/// What a pull needs besides its reference.
#[derive(Clone, Debug)]
pub struct PullOptions {
    /// The platform of a multi-platform image.
    pub platform: PlatformSpec,
    /// Speak plain HTTP to the registry (a local registry); HTTPS otherwise.
    pub plain_http: bool,
    /// The bound on a response's head and on each frame of its body.
    pub timeout: Duration,
}

/// What a pull did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PullReport {
    /// The image pulled.
    pub reference: String,
    /// Its manifest's digest.
    pub manifest_digest: String,
    /// Its platform.
    pub platform: String,
    /// Its layers.
    pub layers: usize,
    /// The bytes of every blob fetched.
    pub bytes: u64,
    /// The layout written.
    pub layout: PathBuf,
}

/// A `WWW-Authenticate` challenge's parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    /// The scheme (`Bearer`, `Basic`).
    pub scheme: String,
    /// Its parameters by lower-case name.
    pub params: BTreeMap<String, String>,
}

impl Challenge {
    /// Parses `Scheme key="value", key=value`.
    pub fn parse(header: &str) -> Option<Challenge> {
        let header = header.trim();
        let (scheme, rest) = header.split_once(' ').unwrap_or((header, ""));
        let mut params = BTreeMap::new();
        let mut rest = rest.trim();
        while !rest.is_empty() {
            let (key, after) = rest.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            let after = after.trim_start();
            let (value, remainder) = if let Some(quoted) = after.strip_prefix('"') {
                let end = quoted.find('"')?;
                (&quoted[..end], &quoted[end + 1..])
            } else {
                match after.find(',') {
                    Some(end) => (&after[..end], &after[end..]),
                    None => (after, ""),
                }
            };
            params.insert(key, value.to_owned());
            rest = remainder.trim_start().trim_start_matches(',').trim_start();
        }
        Some(Challenge {
            scheme: scheme.to_owned(),
            params,
        })
    }
}

/// Percent-encodes a query value.
fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

type Connector = HttpsConnector<HttpConnector>;

/// A client of one repository of one registry.
#[derive(Debug)]
pub struct Registry {
    client: Client<Connector, Empty<Bytes>>,
    base: String,
    repository: String,
    token: Option<String>,
    timeout: Duration,
}

impl Registry {
    /// A client of `reference`'s repository.
    pub fn new(reference: &ImageReference, options: &PullOptions) -> Result<Self> {
        let builder = if options.plain_http {
            HttpsConnectorBuilder::new().with_tls_config(
                rustls::ClientConfig::builder()
                    .with_root_certificates(rustls::RootCertStore::empty())
                    .with_no_client_auth(),
            )
        } else {
            match HttpsConnectorBuilder::new().with_native_roots() {
                Ok(builder) => builder,
                Err(error) => {
                    return TransportSnafu {
                        what: "the host's root certificates",
                        detail: error.to_string(),
                    }
                    .fail();
                }
            }
        };
        let connector = builder.https_or_http().enable_http1().build();
        let client = Client::builder(TokioExecutor::new()).build(connector);
        let scheme = if options.plain_http { "http" } else { "https" };
        Ok(Registry {
            client,
            base: format!("{scheme}://{}", reference.host()),
            repository: reference.repository.clone(),
            token: None,
            timeout: options.timeout,
        })
    }

    /// Sends one GET, answering a bearer challenge once, following redirects (without the
    /// registry's token off its host) and trying transient failures again.
    async fn get(
        &mut self,
        url: &str,
        accept: Option<&str>,
        what: &str,
    ) -> Result<Response<Incoming>> {
        let mut challenged = false;
        let mut target = url.to_owned();
        let mut redirects = 0;
        loop {
            let authorized = same_authority(&target, &self.base);
            let response = self.send(&target, accept, authorized, what).await?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED && authorized && !challenged {
                challenged = true;
                let challenge = response
                    .headers()
                    .get(WWW_AUTHENTICATE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(Challenge::parse);
                match challenge {
                    Some(c) if c.scheme.eq_ignore_ascii_case("bearer") => {
                        self.token = Some(self.fetch_token(&c).await?);
                        continue;
                    }
                    _ => {
                        return StatusSnafu {
                            what: format!("{what} (anonymous access refused)"),
                            status: 401u16,
                        }
                        .fail();
                    }
                }
            }
            if status.is_redirection() {
                redirects += 1;
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let Some(location) = location.filter(|_| redirects <= MAX_REDIRECTS) else {
                    return StatusSnafu {
                        what: format!("{what} (a redirect without a location, or too many)"),
                        status: status.as_u16(),
                    }
                    .fail();
                };
                target = resolve_location(&target, &location);
                continue;
            }
            if !status.is_success() {
                return StatusSnafu {
                    what: what.to_owned(),
                    status: status.as_u16(),
                }
                .fail();
            }
            return Ok(response);
        }
    }

    async fn send(
        &self,
        url: &str,
        accept: Option<&str>,
        authorized: bool,
        what: &str,
    ) -> Result<Response<Incoming>> {
        let uri: Uri = match url.parse() {
            Ok(uri) => uri,
            Err(_) => return invalid("a registry URL", url.to_owned()),
        };
        let mut attempt = 0;
        loop {
            let mut request = Request::builder().method(Method::GET).uri(uri.clone());
            if let Some(accept) = accept {
                request = request.header(ACCEPT, accept);
            }
            if authorized && let Some(token) = &self.token {
                request = request.header(AUTHORIZATION, format!("Bearer {token}"));
            }
            let request = match request.body(Empty::new()) {
                Ok(request) => request,
                Err(error) => return invalid("a registry request", error.to_string()),
            };
            let outcome = tokio::time::timeout(self.timeout, self.client.request(request)).await;
            let retry = match &outcome {
                Err(_) | Ok(Err(_)) => true,
                Ok(Ok(response)) => {
                    matches!(response.status().as_u16(), 408 | 425 | 429 | 500..=599)
                }
            };
            if retry && attempt + 1 < ATTEMPTS {
                tokio::time::sleep(RETRY_DELAYS[attempt]).await;
                attempt += 1;
                continue;
            }
            return match outcome {
                Err(_) => TimeoutSnafu { what }.fail(),
                Ok(Err(error)) => TransportSnafu {
                    what,
                    detail: error.to_string(),
                }
                .fail(),
                Ok(Ok(response)) => Ok(response),
            };
        }
    }

    async fn fetch_token(&self, challenge: &Challenge) -> Result<String> {
        let Some(realm) = challenge.params.get("realm") else {
            return invalid("a registry challenge", "a bearer challenge without a realm");
        };
        let mut url = realm.clone();
        let mut sep = if url.contains('?') { '&' } else { '?' };
        if let Some(service) = challenge.params.get("service") {
            url.push(sep);
            url.push_str(&format!("service={}", encode_query(service)));
            sep = '&';
        }
        let scope = challenge
            .params
            .get("scope")
            .cloned()
            .unwrap_or_else(|| format!("repository:{}:pull", self.repository));
        url.push(sep);
        url.push_str(&format!("scope={}", encode_query(&scope)));
        let response = self.send(&url, None, false, "a pull token").await?;
        if !response.status().is_success() {
            return StatusSnafu {
                what: "a pull token",
                status: response.status().as_u16(),
            }
            .fail();
        }
        let body = read_body(response, MAX_TOKEN_BYTES, self.timeout, "a pull token").await?;
        let value: serde_json::Value = serde_json::from_slice(&body).context(JsonSnafu {
            what: "a token answer",
        })?;
        match value
            .get("token")
            .or_else(|| value.get("access_token"))
            .and_then(|t| t.as_str())
        {
            Some(token) if !token.is_empty() => Ok(token.to_owned()),
            _ => invalid("a token answer", "no token"),
        }
    }

    /// Fetches a manifest or index by tag or digest: its bytes and its media type.
    pub async fn manifest(&mut self, reference: &str) -> Result<(Vec<u8>, Option<String>)> {
        let url = format!("{}/v2/{}/manifests/{reference}", self.base, self.repository);
        let accept = [
            MEDIA_OCI_INDEX,
            MEDIA_OCI_MANIFEST,
            MEDIA_DOCKER_LIST,
            MEDIA_DOCKER_MANIFEST,
        ]
        .join(", ");
        let what = format!("manifest {reference}");
        let response = self.get(&url, Some(&accept), &what).await?;
        let media = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(';').next().unwrap_or(v).trim().to_owned());
        let body = read_body(response, MAX_DOCUMENT_BYTES, self.timeout, &what).await?;
        Ok((body, media))
    }

    /// Fetches a small blob whole, checked against its descriptor.
    pub async fn blob_bytes(&mut self, descriptor: &Descriptor) -> Result<Vec<u8>> {
        let digest = descriptor.digest()?;
        if descriptor.size > MAX_DOCUMENT_BYTES {
            return invalid("a document", format!("{} past 4 MiB", descriptor.digest));
        }
        let url = format!(
            "{}/v2/{}/blobs/{}",
            self.base, self.repository, descriptor.digest
        );
        let what = format!("blob {}", descriptor.digest);
        let response = self.get(&url, None, &what).await?;
        let body = read_body(response, MAX_DOCUMENT_BYTES, self.timeout, &what).await?;
        check_bytes(&descriptor.digest, &digest, descriptor.size, &body)?;
        Ok(body)
    }

    /// Streams a blob to `path` (through a partial file), checked against its descriptor's
    /// digest and size; a broken transfer starts again, within the attempts.
    pub async fn blob_to(&mut self, descriptor: &Descriptor, path: &Path) -> Result<u64> {
        let digest = descriptor.digest()?;
        let url = format!(
            "{}/v2/{}/blobs/{}",
            self.base, self.repository, descriptor.digest
        );
        let what = format!("blob {}", descriptor.digest);
        let partial = path.with_extension("partial");
        let mut attempt = 0;
        loop {
            let outcome = self
                .stream_once(&url, &what, &partial, descriptor.size)
                .await;
            match outcome {
                Ok(actual) => {
                    if actual != *digest.as_bytes() {
                        let _ = tokio::fs::remove_file(&partial).await;
                        return crate::error::MismatchSnafu {
                            what,
                            expected: digest.to_string(),
                            actual: ObjectDigest::from_bytes(actual).to_string(),
                        }
                        .fail();
                    }
                    tokio::fs::rename(&partial, path).await.context(IoSnafu {
                        action: "rename into",
                        path,
                    })?;
                    return Ok(descriptor.size);
                }
                Err(error) if attempt + 1 < ATTEMPTS && retryable_transfer(&error) => {
                    tokio::time::sleep(RETRY_DELAYS[attempt]).await;
                    attempt += 1;
                }
                Err(error) => {
                    let _ = tokio::fs::remove_file(&partial).await;
                    return Err(error);
                }
            }
        }
    }

    async fn stream_once(
        &mut self,
        url: &str,
        what: &str,
        partial: &Path,
        size: u64,
    ) -> Result<[u8; 32]> {
        let response = self.get(url, None, what).await?;
        let mut file = tokio::fs::File::create(partial).await.context(IoSnafu {
            action: "create",
            path: partial,
        })?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let mut body = response.into_body();
        while let Some(frame) = next_frame(&mut body, self.timeout, what).await? {
            received += frame.len() as u64;
            if received > size {
                return crate::error::MismatchSnafu {
                    what: what.to_owned(),
                    expected: format!("{size} bytes"),
                    actual: format!("more than {size} bytes"),
                }
                .fail();
            }
            hasher.update(&frame);
            file.write_all(&frame).await.context(IoSnafu {
                action: "write",
                path: partial,
            })?;
        }
        file.flush().await.context(IoSnafu {
            action: "write",
            path: partial,
        })?;
        if received != size {
            return TransportSnafu {
                what: what.to_owned(),
                detail: format!("the body ended at {received} of {size} bytes"),
            }
            .fail();
        }
        Ok(hasher.finalize().into())
    }
}

fn retryable_transfer(error: &crate::error::ToolError) -> bool {
    matches!(
        error,
        crate::error::ToolError::Transport { .. } | crate::error::ToolError::Timeout { .. }
    )
}

async fn next_frame(body: &mut Incoming, timeout: Duration, what: &str) -> Result<Option<Bytes>> {
    loop {
        let frame = match tokio::time::timeout(timeout, body.frame()).await {
            Err(_) => return TimeoutSnafu { what }.fail(),
            Ok(None) => return Ok(None),
            Ok(Some(Err(error))) => {
                return TransportSnafu {
                    what,
                    detail: error.to_string(),
                }
                .fail();
            }
            Ok(Some(Ok(frame))) => frame,
        };
        if let Ok(data) = frame.into_data() {
            return Ok(Some(data));
        }
    }
}

async fn read_body(
    response: Response<Incoming>,
    limit: u64,
    timeout: Duration,
    what: &str,
) -> Result<Vec<u8>> {
    let mut body = response.into_body();
    let mut out = Vec::new();
    while let Some(frame) = next_frame(&mut body, timeout, what).await? {
        if out.len() as u64 + frame.len() as u64 > limit {
            return invalid("a registry answer", format!("{what} past {limit} bytes"));
        }
        out.extend_from_slice(&frame);
    }
    Ok(out)
}

fn authority(url: &str) -> Option<String> {
    let uri: Uri = url.parse().ok()?;
    Some(format!(
        "{}://{}",
        uri.scheme_str()?,
        uri.authority()?.as_str().to_ascii_lowercase()
    ))
}

fn same_authority(url: &str, base: &str) -> bool {
    authority(url).is_some_and(|a| Some(a) == authority(base))
}

fn resolve_location(current: &str, location: &str) -> String {
    if location.starts_with("http://") || location.starts_with("https://") {
        return location.to_owned();
    }
    match authority(current) {
        Some(origin) if location.starts_with('/') => format!("{origin}{location}"),
        Some(origin) => format!("{origin}/{location}"),
        None => location.to_owned(),
    }
}

/// Pulls `reference` into a new OCI layout at `layout_dir`: the manifest (through an index,
/// for the platform), its configuration and every layer, each checked against its digest and
/// size. The layout is written beside its place and renamed into it once whole; it never
/// writes over an existing directory.
pub async fn pull(
    reference: &ImageReference,
    layout_dir: &Path,
    options: &PullOptions,
) -> Result<PullReport> {
    if tokio::fs::symlink_metadata(layout_dir).await.is_ok() {
        return invalid(
            "the layout",
            format!(
                "`{}` exists; a pull never writes over it",
                layout_dir.display()
            ),
        );
    }
    let mut registry = Registry::new(reference, options)?;
    let (bytes, media) = registry.manifest(&reference.reference()).await?;
    let top = ObjectDigest::of_bytes(&bytes);
    if let Some(digest) = &reference.digest
        && *digest != top
    {
        return crate::error::MismatchSnafu {
            what: format!("the manifest of {reference}"),
            expected: digest.to_string(),
            actual: top.to_string(),
        }
        .fail();
    }
    let mut documents = vec![(top, bytes.clone())];
    let (descriptor, manifest) = match parse_document(&bytes, media.as_deref())? {
        Document::Index(index) => {
            let chosen = pick_platform(&index, &options.platform)?;
            let (manifest_bytes, _) = registry.manifest(&chosen.digest).await?;
            let digest = chosen.digest()?;
            check_bytes(&chosen.digest, &digest, chosen.size, &manifest_bytes)?;
            let Document::Manifest(manifest) =
                parse_document(&manifest_bytes, Some(&chosen.media_type))?
            else {
                return invalid("an image index", "a platform's entry is another index");
            };
            documents.push((digest, manifest_bytes));
            (chosen, manifest)
        }
        Document::Manifest(manifest) => {
            let media_type = media
                .clone()
                .or_else(|| manifest.media_type.clone())
                .unwrap_or_else(|| MEDIA_OCI_MANIFEST.to_owned());
            let descriptor = Descriptor {
                media_type,
                digest: top.to_string(),
                size: bytes.len() as u64,
                annotations: BTreeMap::new(),
                platform: None,
            };
            (descriptor, manifest)
        }
    };
    let config_bytes = registry.blob_bytes(&manifest.config).await?;
    let config = ImageConfig::parse(&config_bytes)?;
    if !options
        .platform
        .matches(&config.os, &config.architecture, config.variant.as_deref())
    {
        return invalid(
            "the image",
            format!(
                "{}/{}, not {}",
                config.os, config.architecture, options.platform
            ),
        );
    }
    if config.rootfs.diff_ids.len() != manifest.layers.len() {
        return invalid(
            "the image",
            "a layer count its configuration does not state",
        );
    }

    let staging = staging_path(layout_dir);
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let layout = OciLayout::create(&staging)?;
    let mut fetched = config_bytes.len() as u64;
    let outcome: Result<()> = async {
        for (digest, bytes) in &documents {
            layout.write_blob(digest, bytes)?;
            fetched += bytes.len() as u64;
        }
        layout.write_blob(&manifest.config.digest()?, &config_bytes)?;
        for layer in &manifest.layers {
            let digest = layer.digest()?;
            if !layout.has_blob(&digest, layer.size) {
                fetched += registry.blob_to(layer, &layout.blob_path(&digest)).await?;
            }
        }
        let mut annotations = BTreeMap::new();
        if let Some(tag) = &reference.tag {
            annotations.insert(ANNOTATION_REF_NAME.to_owned(), tag.clone());
        }
        annotations.insert(ANNOTATION_CONTAINERD_NAME.to_owned(), reference.to_string());
        let mut index = layout.index()?;
        index.manifests.push(Descriptor {
            annotations,
            platform: Some(crate::oci::OciPlatform {
                architecture: config.architecture.clone(),
                os: config.os.clone(),
                os_version: None,
                variant: config.variant.clone(),
            }),
            ..descriptor.clone()
        });
        layout.write_index(&index)?;
        Ok(())
    }
    .await;
    if let Err(error) = outcome {
        let _ = tokio::fs::remove_dir_all(&staging).await;
        return Err(error);
    }
    tokio::fs::rename(&staging, layout_dir)
        .await
        .context(IoSnafu {
            action: "rename the layout into",
            path: layout_dir,
        })?;
    Ok(PullReport {
        reference: reference.to_string(),
        manifest_digest: descriptor.digest.clone(),
        platform: PlatformSpec {
            os: config.os.clone(),
            architecture: config.architecture.clone(),
            variant: config.variant.clone(),
        }
        .to_string(),
        layers: manifest.layers.len(),
        bytes: fetched,
        layout: layout_dir.to_path_buf(),
    })
}

/// Where a pull writes before it renames: beside the layout, hidden.
fn staging_path(layout_dir: &Path) -> PathBuf {
    let name = layout_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "layout".to_owned());
    layout_dir.with_file_name(format!(".{name}.partial"))
}

#[cfg(test)]
#[path = "registry.test.rs"]
mod tests;
