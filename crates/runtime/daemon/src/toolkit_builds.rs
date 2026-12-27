//! The control process's toolkit builder: the source written to the build's directory as it
//! arrives (at most [`MAX_SOURCE_BYTES`]) from a host the build's allow list names, through a
//! resolution that answers no denied address and with no redirect followed, an S3 request signed
//! with SigV4 where the source carries a key; `agentrund toolkit-build` run over the bytes as they were
//! fetched, as a confined child with no key; the image checked against its bound and its digest,
//! kept under the artifact root's `toolkits/` and stored in the durable origin as a new physical
//! copy through the remote process.
//!
//! This process opens no archive: the child does. A source of the
//! `directory` format is an S3 prefix (`s3://<bucket>/<prefix>` at its endpoint): it is listed
//! page by page with ListObjectsV2, each request signed with SigV4 where the source carries a key,
//! its sizes checked against the bounds before any object is read, and each object written into
//! the tar stream as a file of mode 0644 at its key below the prefix. Of the source this process
//! holds in memory what a connection brings, and at most [`OBJECTS_AT_ONCE`] small objects of a
//! prefix.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::{SourceUrl, fetch_host, host_allowed};
use agentrun_internal_api::models as internal;
use agentrun_network_policy::DenySet;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node_api::toolkits::{BuiltToolkit, ToolkitBuilder};
use agentrun_origin::AddressFilter;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesOrdered;
use sha2::Digest as _;

use crate::command::{Confinement, SourceForm};

/// The most bytes a source is fetched to.
pub const MAX_SOURCE_BYTES: u64 = 64 << 20;

/// The most entries a source holds.
pub const MAX_SOURCE_ENTRIES: usize = 65_536;

/// The bound of one source request's head and of each frame of its body.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(30);

/// The most bytes of one page of a listing: a page names at most 1,000 keys of 1,024 bytes.
const MAX_LISTING_BYTES: u64 = 8 << 20;

/// Fetches a build's source.
pub trait SourceFetch: Send + Sync {
    /// Writes the source's bytes, at most [`MAX_SOURCE_BYTES`], to `into` as they arrive, before
    /// `deadline`.
    fn fetch(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
        into: &mut dyn Write,
    ) -> Result<(), String>;

    /// Writes the tar stream of a `directory` source: its prefix listed and each object an entry.
    fn fetch_directory(
        &self,
        _source: &internal::NodeToolkitSource,
        _deadline: Instant,
        _into: &mut dyn Write,
    ) -> Result<(), String> {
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

/// Writes the tar stream of a listed prefix to `into`: each object opened by `open` (by its key)
/// and copied as a file of mode 0644 at its name. The listed sizes and the count are checked
/// against `max_bytes` and `max_entries` before any object is opened; an object that is not its
/// listed size is refused.
pub fn directory_tar<R: Read>(
    objects: &[(String, String, u64)],
    max_bytes: u64,
    max_entries: usize,
    into: &mut dyn Write,
    mut open: impl FnMut(&str) -> Result<R, String>,
) -> Result<(), String> {
    check_listing(objects, max_bytes, max_entries)?;
    let mut builder = tar::Builder::new(into);
    for (key, name, size) in objects {
        // One byte past its size tells an object that is longer.
        let mut bytes = Counted(open(key)?.take(size + 1), 0);
        let mut header = tar::Header::new_gnu();
        header.set_size(*size);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder
            .append_data(&mut header, name, &mut bytes)
            .map_err(|error| format!("the source's entry {name}: {error}"))?;
        if bytes.1 != *size {
            return Err(format!("{key} is not the {size} bytes its listing names"));
        }
    }
    builder
        .finish()
        .map_err(|error| format!("the source's stream: {error}"))
}

/// A reader, and how much was read of it.
struct Counted<R>(R, u64);

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read(buffer)?;
        self.1 += read as u64;
        Ok(read)
    }
}

/// The addresses a build reads its source from: those a guest of this node could be allowed, so
/// never the node itself, the instance's metadata, or a private range the operator did not open.
pub fn reachable(deny: Arc<DenySet>) -> AddressFilter {
    AddressFilter::new(move |address| !deny.denies(address))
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

/// The most a child's standard output or error is read of.
const SAID_BYTES: u64 = 64 << 10;

/// How often a child that closed its output is asked whether it ended.
const ASK_EVERY: Duration = Duration::from_millis(5);

/// The first [`SAID_BYTES`] of `pipe`, read to its end: a child never waits for a reader.
fn said(pipe: Option<impl Read>) -> Vec<u8> {
    let mut text = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.by_ref().take(SAID_BYTES).read_to_end(&mut text);
        let _ = io::copy(&mut pipe, &mut io::sink());
    }
    text
}

/// Ends the child and whatever it started: it leads a process group of its own.
fn end(child: &mut std::process::Child) {
    use rustix::process::{Pid, Signal, kill_process_group};
    if let Some(group) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(group, Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl ChildCommand {
    /// Runs the subcommand `word` with what `ask` adds to it; answers what the child printed. It
    /// holds nothing of this process's environment, and past `deadline` it is ended.
    pub fn run(
        &self,
        word: &str,
        ask: impl FnOnce(&mut Command),
        deadline: Instant,
    ) -> Result<String, String> {
        use std::os::unix::process::CommandExt as _;
        let mut command = Command::new(&self.program);
        command.env_clear().process_group(0).arg(word);
        ask(&mut command);
        let mut child = command
            .args(self.confinement.words())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("the {word} child did not start: {error}"))?;
        let (output, errors) = (child.stdout.take(), child.stderr.take());
        let (open, closed) = std::sync::mpsc::channel::<()>();
        let (status, output, errors) = std::thread::scope(|scope| {
            let both = open.clone();
            let output = scope.spawn(move || {
                let _open = both;
                said(output)
            });
            let errors = scope.spawn(move || {
                let _open = open;
                said(errors)
            });
            // Nothing is sent: both pipes close as the child ends.
            let _ = closed.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) if Instant::now() < deadline => std::thread::sleep(ASK_EVERY),
                    _ => {
                        end(&mut child);
                        break None;
                    }
                }
            };
            (status, output.join(), errors.join())
        });
        let Some(status) = status else {
            return Err(format!("the {word} child ran past its deadline"));
        };
        if !status.success() {
            let errors = errors.unwrap_or_default();
            let errors = String::from_utf8_lossy(&errors);
            let last = errors.lines().last().unwrap_or_default();
            return Err(format!("the {word} child failed ({status}): {last}"));
        }
        Ok(String::from_utf8_lossy(&output.unwrap_or_default()).into_owned())
    }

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
        deadline: Instant,
    ) -> Result<ChildReport, String> {
        let ask = |command: &mut Command| {
            command
                .current_dir(work)
                .arg("--operation")
                .arg(request.operation_id.to_string())
                .args(["--out", IMAGE, "--work", SPILL])
                .args(form.words())
                .arg("--owner")
                .arg(format!("{}:{}", request.owner.uid, request.owner.gid))
                .arg("--max-image-bytes")
                .arg(request.max_image_bytes.to_string())
                .stdin(Stdio::from(source));
        };
        let line = self.child.run("toolkit-build", ask, deadline)?;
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
        let url = SourceUrl::parse(&request.source.url).map_err(|error| error.to_string())?;
        let name = url.file_name().unwrap_or("toolkit");
        let form = source_form(request, name);
        // Every attempt has a directory of its own: what an earlier one left is not in its way.
        let work = self
            .toolkits
            .join(agentrun_node::toolkits::BUILDS)
            .join(format!(
                "{}.{}",
                request.operation_id,
                agentrun_identity::Uuid::now_v7()
            ));
        std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
        let cleanup = WorkDir(work.clone());
        let input = work.join("source");
        let mut staged =
            std::fs::File::create(&input).map_err(|error| format!("stage the source: {error}"))?;
        if request.format == internal::NodeToolkitFormat::Directory {
            self.fetch
                .fetch_directory(&request.source, deadline, &mut staged)?;
        } else {
            self.fetch.fetch(&request.source, deadline, &mut staged)?;
        }
        drop(staged);
        let source = std::fs::File::open(&input)
            .map_err(|error| format!("open the staged source: {error}"))?;
        // The child makes its spill files in the directory it is given, and makes no directory.
        let spill = work.join(SPILL);
        std::fs::create_dir_all(&spill)
            .map_err(|error| format!("make the build's spill directory: {error}"))?;
        self.child.give(&spill)?;
        self.child.give(&work)?;
        let report = self.run_child(request, source, &form, &work, deadline)?;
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

/// The fetch over HTTPS of the origin client: only an address the node's guests could reach is
/// dialled, no redirect is followed, and a source with a key is signed with SigV4 (an `s3://`
/// source read path-style at its endpoint).
#[derive(Debug)]
pub struct HttpSourceFetch {
    reachable: AddressFilter,
}

impl HttpSourceFetch {
    /// A fetch that dials no address of `deny`.
    pub fn new(deny: Arc<DenySet>) -> Self {
        HttpSourceFetch {
            reachable: reachable(deny),
        }
    }

    fn client(&self) -> Result<(tokio::runtime::Runtime, agentrun_origin::OriginClient), String> {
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
            .block_on(async {
                agentrun_origin::OriginClient::within(settings, self.reachable.clone())
            })
            .map_err(|error| error.to_string())?;
        Ok((runtime, client))
    }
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

/// The answer of a source's server, read as its frames arrive.
struct SourceBody<'a> {
    runtime: &'a tokio::runtime::Runtime,
    body: agentrun_origin::ResponseBody,
    frame: bytes::Bytes,
}

impl Read for SourceBody<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.frame.is_empty() {
            let next = self.runtime.block_on(self.body.next_frame());
            self.frame = next.map_err(io::Error::other)?.unwrap_or_default();
        }
        let read = buffer.len().min(self.frame.len());
        buffer[..read].copy_from_slice(&self.frame.split_to(read));
        Ok(read)
    }
}

/// One signed `GET` of `target`, whose whole answer comes before `deadline`.
async fn ask(
    client: &agentrun_origin::OriginClient,
    signer: Option<&agentrun_origin::SigV4Authorizer>,
    target: &str,
    deadline: Instant,
) -> Result<agentrun_origin::ResponseBody, String> {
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
    let response = client.send(request, auth).await;
    let response = response.map_err(|error| error.to_string())?;
    let status = response.status.as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("the source answered {status}"));
    }
    Ok(response.body)
}

/// The answer of one [`ask`], read as it arrives.
fn get<'a>(
    (runtime, client): &'a (tokio::runtime::Runtime, agentrun_origin::OriginClient),
    signer: Option<&agentrun_origin::SigV4Authorizer>,
    target: &str,
    deadline: Instant,
) -> Result<SourceBody<'a>, String> {
    let body = runtime.block_on(ask(client, signer, target, deadline))?;
    Ok(SourceBody {
        runtime,
        body,
        frame: bytes::Bytes::new(),
    })
}

/// How many small objects of a prefix are asked for at once.
const OBJECTS_AT_ONCE: usize = 8;

/// The largest object that is read before its turn, and so held in memory until then.
const SMALL_OBJECT_BYTES: u64 = 256 << 10;

/// The objects of a listed prefix, opened in their order. The small ones ahead are read
/// meanwhile, so that a prefix of many files waits for few round trips; a larger one is read as
/// it is written, alone.
struct Objects<'a, T> {
    connection: &'a (tokio::runtime::Runtime, agentrun_origin::OriginClient),
    signer: Option<&'a agentrun_origin::SigV4Authorizer>,
    listed: &'a [(String, String, u64)],
    /// The target of a key.
    target: T,
    deadline: Instant,
    /// How many of `listed` were asked for.
    asked: usize,
    ahead: FuturesOrdered<BoxFuture<'a, Result<Vec<u8>, String>>>,
}

/// The bytes of one object: read already, or as they arrive.
enum Object<'a> {
    Held(io::Cursor<Vec<u8>>),
    Arriving(SourceBody<'a>),
}

impl Read for Object<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Object::Held(bytes) => bytes.read(buffer),
            Object::Arriving(body) => body.read(buffer),
        }
    }
}

impl<'a, T: Fn(&str) -> String> Objects<'a, T> {
    /// The next object of the listing.
    fn next(&mut self) -> Result<Object<'a>, String> {
        let (runtime, client) = self.connection;
        let (signer, deadline) = (self.signer, self.deadline);
        while self.ahead.len() < OBJECTS_AT_ONCE
            && let Some((key, _, size)) = self.listed.get(self.asked)
            && *size <= SMALL_OBJECT_BYTES
        {
            let (target, size) = ((self.target)(key), *size);
            self.asked += 1;
            self.ahead.push_back(Box::pin(async move {
                let mut body = ask(client, signer, &target, deadline).await?;
                let mut bytes = Vec::new();
                // What is longer than its listing says is refused by who copies it.
                while bytes.len() as u64 <= size
                    && let Some(frame) = (body.next_frame().await).map_err(|e| e.to_string())?
                {
                    bytes.extend_from_slice(&frame);
                }
                Ok(bytes)
            }));
        }
        if let Some(bytes) = runtime.block_on(self.ahead.next()) {
            return Ok(Object::Held(io::Cursor::new(bytes?)));
        }
        let Some((key, ..)) = self.listed.get(self.asked) else {
            return Err("the source lists no further object".to_owned());
        };
        self.asked += 1;
        get(self.connection, signer, &(self.target)(key), deadline).map(Object::Arriving)
    }
}

/// Writes the tar stream of the objects of `bucket` under `prefix`, listed at the server
/// `endpoint`, to `into`.
fn read_prefix(
    connection: &(tokio::runtime::Runtime, agentrun_origin::OriginClient),
    signer: Option<&agentrun_origin::SigV4Authorizer>,
    (endpoint, bucket, prefix): (&str, &str, &str),
    deadline: Instant,
    into: &mut dyn Write,
) -> Result<(), String> {
    let bucket = agentrun_origin::sigv4::uri_encode(bucket, true);
    let mut objects = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut query = format!(
            "list-type=2&prefix={}",
            agentrun_origin::sigv4::uri_encode(prefix, true)
        );
        if let Some(token) = &token {
            query.push_str("&continuation-token=");
            query.push_str(&agentrun_origin::sigv4::uri_encode(token, true));
        }
        let target = format!("{endpoint}/{bucket}?{query}");
        let page = get(connection, signer, &target, deadline)?;
        let mut text = String::new();
        page.take(MAX_LISTING_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|error| format!("read a listing: {error}"))?;
        if text.len() as u64 > MAX_LISTING_BYTES {
            return Err(format!("a listing is past {MAX_LISTING_BYTES} bytes"));
        }
        let page = listing_page(&text, prefix)?;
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
    if objects.is_empty() {
        return Err(format!("the source lists no object under {prefix:?}"));
    }
    let mut read = Objects {
        connection,
        signer,
        listed: &objects,
        target: |key: &str| {
            let key = agentrun_origin::sigv4::uri_encode(key, false);
            format!("{endpoint}/{bucket}/{key}")
        },
        deadline,
        asked: 0,
        ahead: FuturesOrdered::new(),
    };
    let mut into = io::BufWriter::new(into);
    directory_tar(
        &objects,
        MAX_SOURCE_BYTES,
        MAX_SOURCE_ENTRIES,
        &mut into,
        |_| read.next(),
    )?;
    into.flush()
        .map_err(|error| format!("stage the source: {error}"))
}

/// What is asked of `endpoint` for the one object that the `s3` URL `url` names.
fn object_target(endpoint: &str, url: &SourceUrl) -> String {
    use agentrun_origin::sigv4::uri_encode;
    let endpoint = endpoint.trim_end_matches('/');
    let (bucket, key) = (uri_encode(&url.host, true), uri_encode(&url.key, false));
    format!("{endpoint}/{bucket}/{key}")
}

/// What is asked of the server of an `https` source: the URL without its fragment.
fn https_target(url: &str) -> String {
    url.split('#').next().unwrap_or_default().to_owned()
}

impl SourceFetch for HttpSourceFetch {
    fn fetch(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
        into: &mut dyn Write,
    ) -> Result<(), String> {
        server_of(source)?;
        let url = SourceUrl::parse(&source.url).map_err(|error| error.to_string())?;
        let target = match &source.endpoint {
            Some(endpoint) => object_target(endpoint, &url),
            // With its query: the key of a presigned URL is in it.
            None => https_target(&source.url),
        };
        let signer = signer_of(source);
        let client = self.client()?;
        let body = get(&client, signer.as_ref(), &target, deadline)?;
        let copied = io::copy(&mut body.take(MAX_SOURCE_BYTES + 1), into)
            .map_err(|error| format!("read the source: {error}"))?;
        if copied > MAX_SOURCE_BYTES {
            return Err(format!("the source is past {MAX_SOURCE_BYTES} bytes"));
        }
        Ok(())
    }

    fn fetch_directory(
        &self,
        source: &internal::NodeToolkitSource,
        deadline: Instant,
        into: &mut dyn Write,
    ) -> Result<(), String> {
        server_of(source)?;
        let url = SourceUrl::parse(&source.url).map_err(|error| error.to_string())?;
        let Some(endpoint) = &source.endpoint else {
            return Err("a directory source is a prefix of a bucket".to_owned());
        };
        let place = (endpoint.trim_end_matches('/'), &*url.host, &*url.prefix());
        let signer = signer_of(source);
        read_prefix(&self.client()?, signer.as_ref(), place, deadline, into)
    }
}

#[cfg(test)]
#[path = "toolkit_builds.test.rs"]
mod tests;
