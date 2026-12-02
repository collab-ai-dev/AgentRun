//! The control process's toolkit builder: the source fetched into memory (at most
//! [`MAX_SOURCE_BYTES`]) from a host the build's allow list names, through a resolution that
//! answers no denied address and with no redirect followed, an S3 request signed with SigV4
//! where the source carries a key; the fetched bytes made one tar stream by the source's format;
//! `agentrund toolkit-build` run over it as a confined child with no key; the image checked
//! against its bound and its digest, kept under the artifact root's `toolkits/` and stored in the
//! durable origin as a new physical copy through the remote process.
//!
//! A `zip` source is read through its central directory into the tar stream. A source of the
//! `directory` format (an S3 prefix listed as a tar stream) is refused: this build lists no
//! prefix.

use std::io::{Read, Write};
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node_api::toolkits::{BuiltToolkit, ToolkitBuilder};
use sha2::Digest as _;

/// The most bytes a source is fetched to.
pub const MAX_SOURCE_BYTES: u64 = 64 << 20;

/// The bound of one source request's head and of each frame of its body.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(30);

/// Fetches a build's source.
pub trait SourceFetch: Send + Sync {
    /// The source's bytes, at most [`MAX_SOURCE_BYTES`], before `deadline`.
    fn fetch(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
    ) -> Result<Vec<u8>, String>;
}

/// The source's URL as a build reads it: its scheme, host, port and path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceUrl {
    /// `http`, `https` or `s3`.
    pub scheme: String,
    /// The host (for `s3`, the bucket).
    pub host: String,
    /// The port named, if any.
    pub port: Option<u16>,
    /// The path, `/` first.
    pub path: String,
}

impl SourceUrl {
    /// Parses `url`; a query or a fragment is dropped (no record keeps either).
    pub fn parse(url: &str) -> Result<SourceUrl, String> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| "the source is no absolute URL".to_owned())?;
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "http" | "https" | "s3") {
            return Err(format!("a source of scheme {scheme} is not fetched"));
        }
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        if authority.contains('@') {
            return Err("a source URL names no user".to_owned());
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !host.ends_with(']') || authority.starts_with('[') => {
                let port = port
                    .parse::<u16>()
                    .map_err(|_| format!("{port:?} is no port"))?;
                (host, Some(port))
            }
            _ => (authority, None),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host.is_empty() {
            return Err("the source names no host".to_owned());
        }
        Ok(SourceUrl {
            scheme,
            host: host.to_ascii_lowercase(),
            port,
            path: path.to_owned(),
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

/// Whether the build's allow list names `host` (a name or an address, case aside).
pub fn host_allowed(host: &str, allowed: &[String]) -> bool {
    allowed.iter().any(|entry| entry.eq_ignore_ascii_case(host))
}

/// Whether a build may reach `address`: never loopback, link-local (the instance metadata
/// address included), unspecified, multicast or broadcast, in either family.
pub fn address_allowed(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            !(v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast())
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return address_allowed(IpAddr::V4(mapped));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

/// The source's bytes as one tar stream, by its format: a tar as it is, a gzipped tar or a zip
/// archive unpacked, a file (or an archive not extracted) as the one entry `name`, mode 0644.
pub fn tar_of(
    bytes: Vec<u8>,
    format: internal::NodeToolkitFormat,
    extract: bool,
    name: &str,
) -> Result<Vec<u8>, String> {
    use internal::NodeToolkitFormat as F;
    let one_file = |bytes: Vec<u8>| -> Result<Vec<u8>, String> {
        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder
            .append_data(&mut header, name, bytes.as_slice())
            .map_err(|error| format!("the source's entry: {error}"))?;
        builder
            .into_inner()
            .map_err(|error| format!("the source's stream: {error}"))
    };
    match (format, extract) {
        (F::File, _) | (F::Tar | F::TarGz | F::Zip, false) => one_file(bytes),
        (F::Tar, true) => Ok(bytes),
        (F::TarGz, true) => {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(bytes.as_slice())
                .take(MAX_SOURCE_BYTES.saturating_mul(4))
                .read_to_end(&mut out)
                .map_err(|error| format!("the source does not gunzip: {error}"))?;
            Ok(out)
        }
        (F::Zip, true) => {
            crate::toolkit_zip::tar_of_zip(&bytes, MAX_SOURCE_BYTES.saturating_mul(4))
        }
        (F::Directory, _) => {
            Err("a directory source (an S3 prefix) is not listed by this build".to_owned())
        }
    }
}

/// The confined child's command: `agentrund toolkit-build` and its confinement.
#[derive(Clone, Debug)]
pub struct ChildCommand {
    /// The `agentrund` binary.
    pub program: PathBuf,
    /// The confinement words (`--netns`, `--user`, `--heap-mib`).
    pub confinement: Vec<String>,
}

/// What the child prints.
#[derive(Debug, serde::Deserialize)]
struct ChildReport {
    digest: String,
    size_bytes: u64,
}

/// Builds with the daemon's own parts.
pub struct DaemonToolkitBuilder {
    /// The fetch of the source.
    pub fetch: Arc<dyn SourceFetch>,
    /// The confined child.
    pub child: ChildCommand,
    /// Where the images are kept: the artifact root's `toolkits/`.
    pub toolkits: PathBuf,
    /// The remote process, which stores the image in the durable origin.
    pub remote: Option<RemoteChannel>,
}

impl std::fmt::Debug for DaemonToolkitBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonToolkitBuilder")
            .field("child", &self.child)
            .field("toolkits", &self.toolkits)
            .finish_non_exhaustive()
    }
}

fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((format!("sha256:{}", hex::encode(hasher.finalize())), size))
}

impl DaemonToolkitBuilder {
    fn run_child(
        &self,
        request: &internal::NodeToolkitBuildRequest,
        stream: &Path,
        out: &Path,
        work: &Path,
    ) -> Result<ChildReport, String> {
        let stdin = std::fs::File::open(stream).map_err(|error| error.to_string())?;
        let output = Command::new(&self.child.program)
            .arg("toolkit-build")
            .arg("--operation")
            .arg(request.operation_id.to_string())
            .arg("--out")
            .arg(out)
            .arg("--work")
            .arg(work)
            .arg("--owner")
            .arg(format!("{}:{}", request.owner.uid, request.owner.gid))
            .arg("--max-image-bytes")
            .arg(request.max_image_bytes.to_string())
            .args(&self.child.confinement)
            .stdin(Stdio::from(stdin))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| format!("the build's child did not start: {error}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let last = stderr.lines().last().unwrap_or_default();
            return Err(format!(
                "the build's child failed ({}): {last}",
                output.status
            ));
        }
        let line = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(line.trim())
            .map_err(|error| format!("the build's child printed no report: {error}"))
    }
}

impl ToolkitBuilder for DaemonToolkitBuilder {
    fn build(
        &self,
        request: &internal::NodeToolkitBuildRequest,
        deadline: Instant,
    ) -> Result<BuiltToolkit, String> {
        let url = SourceUrl::parse(&request.source.url)?;
        if !host_allowed(&url.host, &request.allowed_hosts) {
            return Err(format!("the source's host {} is not allowed", url.host));
        }
        if let Some(endpoint) = &request.source.endpoint {
            let endpoint = SourceUrl::parse(endpoint)?;
            if !host_allowed(&endpoint.host, &request.allowed_hosts) {
                return Err(format!(
                    "the source's endpoint {} is not allowed",
                    endpoint.host
                ));
            }
        }
        let bytes = self.fetch.fetch(&request.source, deadline)?;
        let name = url.file_name().unwrap_or("toolkit");
        let stream = tar_of(bytes, request.format, request.extract, name)?;
        let work = self
            .toolkits
            .join(".builds")
            .join(request.operation_id.to_string());
        std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
        let cleanup = WorkDir(work.clone());
        let input = work.join("source.tar");
        std::fs::File::create(&input)
            .and_then(|mut file| file.write_all(&stream))
            .map_err(|error| format!("stage the source: {error}"))?;
        drop(stream);
        let image = work.join("image.erofs");
        let report = self.run_child(request, &input, &image, &work.join("tree"))?;
        let (digest, size) = sha256_file(&image)?;
        if digest != report.digest || size != report.size_bytes {
            return Err("the image is not what the build's child reported".to_owned());
        }
        if size > request.max_image_bytes {
            return Err(format!(
                "the image is {size} bytes, past its bound of {}",
                request.max_image_bytes
            ));
        }
        let kept = agentrun_node::toolkits::toolkit_path(&self.toolkits, &digest)
            .map_err(|error| error.to_string())?;
        std::fs::rename(&image, &kept).map_err(|error| format!("keep the image: {error}"))?;
        let name = agentrun_origin::ObjectName::parse(&digest)
            .map_err(|error| format!("the image's name: {error}"))?;
        let copy = agentrun_origin::PhysicalCopy::mint(name);
        let key = copy.key();
        let remote = self
            .remote
            .as_ref()
            .ok_or_else(|| "this node runs no remote process: no image is stored".to_owned())?;
        let bound = deadline.saturating_duration_since(Instant::now());
        remote
            .store_file(&key, &kept, size, &digest, bound)
            .map_err(|error| format!("store the image: {error}"))?;
        drop(cleanup);
        Ok(BuiltToolkit {
            digest,
            size_bytes: size,
            origin: key,
        })
    }
}

/// Removes a build's work directory when dropped.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The fetch over HTTP(S) of the origin client: each address the host resolves to is checked
/// first, no redirect is followed, and a source with a key is signed with SigV4 (an `s3://`
/// source read path-style at its endpoint).
#[derive(Debug, Default)]
pub struct HttpSourceFetch;

impl SourceFetch for HttpSourceFetch {
    fn fetch(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
    ) -> Result<Vec<u8>, String> {
        let url = SourceUrl::parse(&source.url)?;
        let target = match url.scheme.as_str() {
            "s3" => {
                let endpoint = source
                    .endpoint
                    .as_deref()
                    .ok_or_else(|| "an s3 source names its endpoint".to_owned())?;
                format!(
                    "{}/{}{}",
                    endpoint.trim_end_matches('/'),
                    url.host,
                    url.path
                )
            }
            _ => source
                .url
                .split(['?', '#'])
                .next()
                .unwrap_or_default()
                .to_owned(),
        };
        let reached = SourceUrl::parse(&target)?;
        let port = reached
            .port
            .unwrap_or(if reached.scheme == "http" { 80 } else { 443 });
        let addresses: Vec<_> = (reached.host.as_str(), port)
            .to_socket_addrs()
            .map_err(|error| format!("{} does not resolve: {error}", reached.host))?
            .collect();
        if addresses.is_empty()
            || addresses
                .iter()
                .any(|address| !address_allowed(address.ip()))
        {
            return Err(format!(
                "{} resolves to an address no build reaches",
                reached.host
            ));
        }
        let uri: http::Uri = target
            .parse()
            .map_err(|error| format!("the source's URI: {error}"))?;
        let settings = agentrun_origin::ClientSettings {
            max_response_bytes: MAX_SOURCE_BYTES,
            max_redirects: 0,
            ..agentrun_origin::ClientSettings::default()
        };
        let signer = source.access_key_id.as_ref().map(|key| {
            agentrun_origin::SigV4Authorizer::new(
                Arc::new(agentrun_origin::Credentials::new(
                    key.clone(),
                    source.secret_access_key.clone().unwrap_or_default(),
                    source.session_token.clone(),
                    None,
                )),
                source.region.as_deref().unwrap_or("us-east-1"),
                reached.scheme == "https",
            )
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        runtime.block_on(async move {
            let client =
                agentrun_origin::OriginClient::new(settings).map_err(|error| error.to_string())?;
            let mut request = agentrun_origin::OriginRequest::new(
                http::Method::GET,
                uri,
                SOURCE_TIMEOUT,
                "a toolkit's source",
            );
            request.deadline = Some(tokio::time::Instant::from_std(deadline));
            let auth = signer
                .as_ref()
                .map(|signer| signer as &dyn agentrun_origin::Authorize);
            let mut response = client
                .send(request, auth)
                .await
                .map_err(|error| error.to_string())?;
            let status = response.status.as_u16();
            if !(200..300).contains(&status) {
                return Err(format!("the source answered {status}"));
            }
            let bytes = response
                .body
                .collect()
                .await
                .map_err(|error| error.to_string())?;
            if bytes.len() as u64 > MAX_SOURCE_BYTES {
                return Err(format!("the source is past {MAX_SOURCE_BYTES} bytes"));
            }
            Ok(bytes.to_vec())
        })
    }
}

#[cfg(test)]
#[path = "toolkit_builds.test.rs"]
mod tests;
