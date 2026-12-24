//! The control process's toolkit builder: the source fetched into memory (at most
//! [`MAX_SOURCE_BYTES`]) from a host the build's allow list names, through a resolution that
//! answers no denied address and with no redirect followed, an S3 request signed with SigV4
//! where the source carries a key; `agentrund toolkit-build` run over the bytes as they were
//! fetched, as a confined child with no key; the image checked against its bound and its digest,
//! kept under the artifact root's `toolkits/` and stored in the durable origin as a new physical
//! copy through the remote process.
//!
//! This process opens no archive: the child does. A source of the
//! `directory` format is an S3 prefix (`s3://<bucket>/<prefix>` at its endpoint): it is listed
//! page by page with ListObjectsV2, each request signed with SigV4 where the source carries a key,
//! its sizes checked against the bounds before any object is read, and each object written into
//! the tar stream as a file of mode 0644 at its key below the prefix.

use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::{SourceUrl, fetch_host};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node_api::toolkits::{BuiltToolkit, ToolkitBuilder};
use sha2::Digest as _;

use crate::command::{Confinement, SourceForm};

/// The most bytes a source is fetched to.
pub const MAX_SOURCE_BYTES: u64 = 64 << 20;

/// The most entries a source holds.
pub const MAX_SOURCE_ENTRIES: usize = 65_536;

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

    /// The tar stream of a `directory` source: its prefix listed and each object an entry.
    fn fetch_directory(
        &self,
        _source: &internal::NodeToolkitSource,
        _deadline: Instant,
    ) -> Result<Vec<u8>, String> {
        Err("this build lists no directory source".to_owned())
    }
}

/// One page of a ListObjectsV2 listing: each object's key, its name below the prefix and its
/// size, and the token of the next page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingPage {
    /// `(key, name below the prefix, size)` of each object, the prefix's own marker and the
    /// markers of empty directories (keys ending in `/`) left out.
    pub objects: Vec<(String, String, u64)>,
    /// The token of the next page, where the listing is truncated.
    pub next: Option<String>,
}

/// Parses one ListObjectsV2 answer of the listing of `prefix`.
pub fn listing_page(xml: &str, prefix: &str) -> Result<ListingPage, String> {
    use agentrun_origin::xml;
    let mut objects = Vec::new();
    for entry in xml::elements(xml, "Contents") {
        let (Some(key), Some(size)) = (
            xml::text(entry, "Key"),
            xml::text(entry, "Size").and_then(|size| size.parse::<u64>().ok()),
        ) else {
            return Err("a listing names an object without its key or size".to_owned());
        };
        let Some(name) = key.strip_prefix(prefix) else {
            return Err(format!("a listing names {key}, outside its prefix"));
        };
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        objects.push((key.to_string(), name.to_owned(), size));
    }
    let truncated = xml::text(xml, "IsTruncated").is_some_and(|text| text == "true");
    let next = xml::text(xml, "NextContinuationToken").map(|text| text.into_owned());
    Ok(ListingPage {
        objects,
        next: if truncated { next } else { None },
    })
}

/// Checks a listing against `max_bytes` (the sum of its sizes) and `max_entries`.
pub fn check_listing(
    objects: &[(String, String, u64)],
    max_bytes: u64,
    max_entries: usize,
) -> Result<(), String> {
    if objects.len() > max_entries {
        return Err(format!(
            "the source lists {} entries, more than {max_entries}",
            objects.len()
        ));
    }
    let total = objects
        .iter()
        .fold(0u64, |total, (_, _, size)| total.saturating_add(*size));
    if total > max_bytes {
        return Err(format!("the source is {total} bytes, past {max_bytes}"));
    }
    Ok(())
}

/// The tar stream of a listed prefix: each object read by `read` (its key and listed size) and
/// written as a file of mode 0644 at its name. The listed sizes and the count are checked
/// against `max_bytes` and `max_entries` before any object is read; an object that is not its
/// listed size is refused.
pub fn directory_tar(
    objects: &[(String, String, u64)],
    max_bytes: u64,
    max_entries: usize,
    mut read: impl FnMut(&str, u64) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    check_listing(objects, max_bytes, max_entries)?;
    let mut builder = tar::Builder::new(Vec::new());
    for (key, name, size) in objects {
        let bytes = read(key, *size)?;
        if bytes.len() as u64 != *size {
            return Err(format!(
                "{key} is {} bytes, not the {size} its listing names",
                bytes.len()
            ));
        }
        let mut header = tar::Header::new_gnu();
        header.set_size(*size);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder
            .append_data(&mut header, name, bytes.as_slice())
            .map_err(|error| format!("the source's entry {name}: {error}"))?;
    }
    builder
        .into_inner()
        .map_err(|error| format!("the source's stream: {error}"))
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

/// What the fetched bytes of `request` are, for the child that reads them. A source kept as it is
/// has the name `name`; a `directory` source was made a tar stream as it was fetched.
pub fn source_form(request: &internal::NodeToolkitBuildRequest, name: &str) -> SourceForm {
    use internal::NodeToolkitFormat as F;
    match (request.format, request.extract) {
        (F::Tar, true) | (F::Directory, _) => SourceForm::Tar,
        (F::TarGz, true) => SourceForm::TarGz,
        (F::Zip, true) => SourceForm::Zip,
        (F::File, _) | (F::Tar | F::TarGz | F::Zip, false) => SourceForm::File(name.to_owned()),
    }
}

/// The command of a confined child: `agentrund` and how the child confines itself.
#[derive(Clone, Debug)]
pub struct ChildCommand {
    /// The `agentrund` binary.
    pub program: PathBuf,
    /// What the child gives up before it reads its input.
    pub confinement: Confinement,
}

impl ChildCommand {
    /// Gives `path` to the account the child runs as, so that the child can make files in it.
    fn give(&self, path: &Path) -> Result<(), String> {
        let Some(held) = &self.confinement.held else {
            return Ok(());
        };
        std::os::unix::fs::chown(path, Some(held.user.0), Some(held.user.1))
            .map_err(|error| format!("give {} to the build's account: {error}", path.display()))
    }

    /// Takes back the file at `path` that the child made: a regular file under that one name.
    /// Whatever else stands there is not opened.
    fn take(&self, path: &Path) -> Result<std::fs::File, String> {
        use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(nofollow())
            .open(path)
            .map_err(|error| format!("open {}: {error}", path.display()))?;
        let found = file
            .metadata()
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        if !found.is_file() || found.nlink() != 1 {
            return Err(format!("{} is not a file of its own", path.display()));
        }
        if self.confinement.held.is_some() {
            std::os::unix::fs::fchown(&file, Some(0), Some(0))
                .map_err(|error| format!("take {} back: {error}", path.display()))?;
        }
        Ok(file)
    }
}

/// The open flags that follow no link and wait for no writer of a pipe.
fn nofollow() -> i32 {
    use rustix::fs::OFlags;
    (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed()
}

/// What the child prints.
#[derive(Debug, serde::Deserialize)]
struct ChildReport {
    digest: String,
    size_bytes: u64,
}

/// The durable origin the images are stored in.
#[derive(Clone, Debug)]
pub struct ImageStore {
    /// The origin's configured ID.
    pub origin_id: String,
    /// The remote process, which writes to it.
    pub remote: RemoteChannel,
}

/// The image and the spill directory of a build, in its work directory.
const IMAGE: &str = "image.erofs";
const SPILL: &str = "tree";

/// Builds with the daemon's own parts.
pub struct DaemonToolkitBuilder {
    /// The fetch of the source.
    pub fetch: Arc<dyn SourceFetch>,
    /// The confined child.
    pub child: ChildCommand,
    /// Where the images are kept: the artifact root's `toolkits/`.
    pub toolkits: PathBuf,
    /// Where an image is stored for the other nodes; none where this node has no origin.
    pub store: Option<ImageStore>,
}

impl std::fmt::Debug for DaemonToolkitBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonToolkitBuilder")
            .field("child", &self.child)
            .field("toolkits", &self.toolkits)
            .finish_non_exhaustive()
    }
}

fn sha256_of(mut file: std::fs::File) -> Result<(String, u64), String> {
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("read the image: {error}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((format!("sha256:{}", hex::encode(hasher.finalize())), size))
}

impl DaemonToolkitBuilder {
    /// Runs the child in `work`, over the source in `source`. It is given names in that directory
    /// alone: its account reaches no path of the node.
    fn run_child(
        &self,
        request: &internal::NodeToolkitBuildRequest,
        source: std::fs::File,
        form: &SourceForm,
        work: &Path,
    ) -> Result<ChildReport, String> {
        let output = Command::new(&self.child.program)
            .current_dir(work)
            .arg("toolkit-build")
            .arg("--operation")
            .arg(request.operation_id.to_string())
            .args(["--out", IMAGE, "--work", SPILL])
            .args(form.words())
            .arg("--owner")
            .arg(format!("{}:{}", request.owner.uid, request.owner.gid))
            .arg("--max-image-bytes")
            .arg(request.max_image_bytes.to_string())
            .args(self.child.confinement.words())
            .stdin(Stdio::from(source))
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
        let server = server_of(&request.source)?;
        if !host_allowed(&server.host, &request.allowed_hosts) {
            return Err(format!("the source's host {} is not allowed", server.host));
        }
        let bytes = if request.format == internal::NodeToolkitFormat::Directory {
            self.fetch.fetch_directory(&request.source, deadline)?
        } else {
            self.fetch.fetch(&request.source, deadline)?
        };
        let url = SourceUrl::parse(&request.source.url).map_err(|error| error.to_string())?;
        let name = url.file_name().unwrap_or("toolkit");
        let form = source_form(request, name);
        let work = self
            .toolkits
            .join(".builds")
            .join(request.operation_id.to_string());
        std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
        let cleanup = WorkDir(work.clone());
        let input = work.join("source");
        std::fs::write(&input, &bytes).map_err(|error| format!("stage the source: {error}"))?;
        drop(bytes);
        let source = std::fs::File::open(&input)
            .map_err(|error| format!("open the staged source: {error}"))?;
        // The child makes its spill files in the directory it is given, and makes no directory.
        let spill = work.join(SPILL);
        std::fs::create_dir_all(&spill)
            .map_err(|error| format!("make the build's spill directory: {error}"))?;
        self.child.give(&spill)?;
        self.child.give(&work)?;
        let report = self.run_child(request, source, &form, &work)?;
        let image = work.join(IMAGE);
        let (digest, size) = sha256_of(self.child.take(&image)?)?;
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
        let store = self
            .store
            .as_ref()
            .ok_or_else(|| "this node has no durable origin: no image is stored".to_owned())?;
        let bound = deadline.saturating_duration_since(Instant::now());
        store
            .remote
            .store_file(&key, &kept, size, &digest, bound)
            .map_err(|error| format!("store the image: {error}"))?;
        drop(cleanup);
        Ok(BuiltToolkit {
            digest,
            size_bytes: size,
            origin_id: store.origin_id.clone(),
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

/// Checks that `host` resolves only to addresses a build reaches.
fn check_reachable(url: &SourceUrl) -> Result<(), String> {
    let addresses: Vec<_> = (url.host.as_str(), url.port.unwrap_or(443))
        .to_socket_addrs()
        .map_err(|error| format!("{} does not resolve: {error}", url.host))?
        .collect();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| !address_allowed(address.ip()))
    {
        return Err(format!(
            "{} resolves to an address no build reaches",
            url.host
        ));
    }
    Ok(())
}

/// The server a source is read from.
fn server_of(source: &internal::NodeToolkitSource) -> Result<SourceUrl, String> {
    fetch_host(&source.url, source.endpoint.as_deref()).map_err(|error| error.to_string())
}

/// The signer of a source that carries a key.
fn signer_of(source: &internal::NodeToolkitSource) -> Option<agentrun_origin::SigV4Authorizer> {
    source.access_key_id.as_ref().map(|key| {
        agentrun_origin::SigV4Authorizer::new(
            Arc::new(agentrun_origin::Credentials::new(
                key.clone(),
                source.secret_access_key.clone().unwrap_or_default(),
                source.session_token.clone(),
                None,
            )),
            source.region.as_deref().unwrap_or("us-east-1"),
            true,
        )
    })
}

/// One signed `GET` of `target`, at most `max` bytes of answer, before `deadline`.
async fn get(
    client: &agentrun_origin::OriginClient,
    signer: Option<&agentrun_origin::SigV4Authorizer>,
    target: &str,
    deadline: Instant,
    max: u64,
) -> Result<Vec<u8>, String> {
    let uri: http::Uri = target
        .parse()
        .map_err(|error| format!("the source's URI: {error}"))?;
    let mut request = agentrun_origin::OriginRequest::new(
        http::Method::GET,
        uri,
        SOURCE_TIMEOUT,
        "a toolkit's source",
    );
    request.deadline = Some(tokio::time::Instant::from_std(deadline));
    let auth = signer.map(|signer| signer as &dyn agentrun_origin::Authorize);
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
    if bytes.len() as u64 > max {
        return Err(format!("the source is past {max} bytes"));
    }
    Ok(bytes.to_vec())
}

fn client() -> Result<(tokio::runtime::Runtime, agentrun_origin::OriginClient), String> {
    let settings = agentrun_origin::ClientSettings {
        max_response_bytes: MAX_SOURCE_BYTES,
        max_redirects: 0,
        ..agentrun_origin::ClientSettings::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let client = runtime
        .block_on(async { agentrun_origin::OriginClient::new(settings) })
        .map_err(|error| error.to_string())?;
    Ok((runtime, client))
}

impl SourceFetch for HttpSourceFetch {
    fn fetch(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
    ) -> Result<Vec<u8>, String> {
        check_reachable(&server_of(source)?)?;
        let url = SourceUrl::parse(&source.url).map_err(|error| error.to_string())?;
        let target = match &source.endpoint {
            Some(endpoint) => format!(
                "{}/{}{}",
                endpoint.trim_end_matches('/'),
                url.host,
                url.path
            ),
            // With its query: the key of a presigned URL is in it.
            None => source.url.split('#').next().unwrap_or_default().to_owned(),
        };
        let signer = signer_of(source);
        let (runtime, client) = client()?;
        runtime.block_on(get(
            &client,
            signer.as_ref(),
            &target,
            deadline,
            MAX_SOURCE_BYTES,
        ))
    }

    fn fetch_directory(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
    ) -> Result<Vec<u8>, String> {
        check_reachable(&server_of(source)?)?;
        let url = SourceUrl::parse(&source.url).map_err(|error| error.to_string())?;
        let Some(endpoint) = &source.endpoint else {
            return Err("a directory source is a prefix of a bucket".to_owned());
        };
        let endpoint = endpoint.trim_end_matches('/').to_owned();
        let signer = signer_of(source);
        let prefix = url.path.trim_start_matches('/').to_owned();
        let bucket = agentrun_origin::sigv4::uri_encode(&url.host, true);
        let (runtime, client) = client()?;
        runtime.block_on(async {
            let mut objects = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let mut query = format!(
                    "list-type=2&prefix={}",
                    agentrun_origin::sigv4::uri_encode(&prefix, true)
                );
                if let Some(token) = &token {
                    query.push_str("&continuation-token=");
                    query.push_str(&agentrun_origin::sigv4::uri_encode(token, true));
                }
                let target = format!("{endpoint}/{bucket}?{query}");
                let answer = get(
                    &client,
                    signer.as_ref(),
                    &target,
                    deadline,
                    MAX_SOURCE_BYTES,
                )
                .await?;
                let text =
                    String::from_utf8(answer).map_err(|_| "a listing is not UTF-8".to_owned())?;
                let page = listing_page(&text, &prefix)?;
                objects.extend(page.objects);
                if objects.len() > MAX_SOURCE_ENTRIES {
                    return Err(format!(
                        "the source lists more than {MAX_SOURCE_ENTRIES} entries"
                    ));
                }
                match page.next {
                    Some(next) => token = Some(next),
                    None => break,
                }
            }
            check_listing(&objects, MAX_SOURCE_BYTES, MAX_SOURCE_ENTRIES)?;
            let mut reads = Vec::with_capacity(objects.len());
            for (key, _, size) in &objects {
                let target = format!(
                    "{endpoint}/{bucket}/{}",
                    agentrun_origin::sigv4::uri_encode(key, false)
                );
                reads.push(get(&client, signer.as_ref(), &target, deadline, *size).await);
            }
            let mut reads = reads.into_iter();
            directory_tar(&objects, MAX_SOURCE_BYTES, MAX_SOURCE_ENTRIES, |_, _| {
                reads
                    .next()
                    .unwrap_or_else(|| Err("an object went unread".to_owned()))
            })
        })
    }
}

#[cfg(test)]
#[path = "toolkit_builds.test.rs"]
mod tests;
