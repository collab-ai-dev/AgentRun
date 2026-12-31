//! Toolkit images a node holds: one whole copy per digest under the artifact root's
//! `toolkits/`, each fetched from the durable origin through the remote process and kept only
//! once the SHA-256 of what was read is its digest. One fetch runs per digest at a time, and who
//! waits for it waits no longer than its own deadline; a fetch that fails removes its partial
//! file. An image that an earlier boot of the host left is read again before its next use, since
//! nothing flushed it. No peer serves an image.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use agentrun_domain::TOOLKIT_IMAGE_MAX_BYTES;
use agentrun_error::ErrorExt as _;
use agentrun_identity::ObjectDigest;
use agentrun_vmm_driver::Driver;
use sha2::{Digest, Sha256};

use crate::engine::Engine;
use crate::entry::reads::{ExportEntry, ExportsView};
use crate::entry::toolkit_flights::{self, Ended, Turn};
use crate::error::{EngineError, Result};
use crate::metrics::{ImageFetch, ImageLoss, METRICS};
use crate::subsystems::{
    ExportTableEntry, ExportTree, FetchPurpose, RemoteFile, RemoteStore, StatedObject,
};

/// The port of the export server on the guest's gateway.
pub const EXPORT_PORT: u16 = 2048;

/// The most toolkit mounts of a sandbox.
pub const MAX_TOOLKIT_MOUNTS: usize = 8;

/// The most exports of a sandbox.
pub const MAX_EXPORTS: usize = 16;

/// How a toolkit is mounted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolkitMode {
    /// A read-only bind.
    Ro,
    /// An overlay whose upper is the guest's.
    Rw,
}

/// One toolkit mount of a start: mount `i` takes index `i`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ToolkitMount {
    /// The toolkit's artifact ID.
    pub toolkit: String,
    /// Its image's digest, `sha256:<hex>`.
    pub digest: String,
    /// Its image's size in bytes.
    pub size_bytes: u64,
    /// The copy of its image at the durable origin, where the start names one: a node that
    /// does not hold the image fetches it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// The guest path.
    pub path: String,
    /// How it is mounted.
    pub mode: ToolkitMode,
    /// Its index in the export table.
    pub index: u32,
}

/// The toolkit mounts and the export path a start carries.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ToolkitStart {
    /// The toolkit mounts, mount `i` at index `i`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mounts: Vec<ToolkitMount>,
    /// The guest path exports land under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
    /// The exports a restored guest already holds under the export path, each at its index:
    /// a restore elsewhere serves the checkpoint's exports as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<ExportEntry>,
}

impl ToolkitStart {
    /// Whether the start carries neither.
    pub fn is_empty(&self) -> bool {
        self.mounts.is_empty() && self.export_path.is_none()
    }

    /// Checks the mounts again as the node takes them: at most 8, mount `i` at index `i`, no
    /// toolkit twice, each digest an image digest, and the guest paths (with `others`, the
    /// start's live mount paths and slots) none reserved, equal or nested.
    pub fn check<'a>(&'a self, others: impl IntoIterator<Item = &'a str>) -> Result<()> {
        if self.mounts.len() > MAX_TOOLKIT_MOUNTS {
            return Err(invalid("a start takes at most 8 toolkit mounts"));
        }
        let mut paths = Vec::new();
        for (at, mount) in self.mounts.iter().enumerate() {
            if mount.index as usize != at {
                return Err(invalid(format!("toolkit mount {at} takes index {at}")));
            }
            if self.mounts[..at]
                .iter()
                .any(|earlier| earlier.toolkit == mount.toolkit)
            {
                return Err(invalid(format!(
                    "toolkit {} is mounted twice",
                    mount.toolkit
                )));
            }
            digest_hex(&mount.digest)?;
            if mount.toolkit.is_empty() || mount.toolkit.contains('/') {
                return Err(invalid(format!("a toolkit ID `{}`", mount.toolkit)));
            }
            paths.push(mount.path.as_str());
        }
        if !self.exports.is_empty() && self.export_path.is_none() {
            return Err(invalid("exports need an export path"));
        }
        if self.exports.len() > MAX_EXPORTS {
            return Err(invalid("a sandbox holds at most 16 exports"));
        }
        for (at, export) in self.exports.iter().enumerate() {
            // An export takes the count of entries before it.
            let index = self.mounts.len() + at;
            if export.index as usize != index {
                return Err(invalid(format!(
                    "export `{}` takes index {index}",
                    export.name
                )));
            }
            digest_hex(&export.digest)?;
            agentrun_domain::check_export_name(&export.name)
                .map_err(|error| invalid(error.to_string()))?;
            if self.exports[..at].iter().any(|e| e.name == export.name) {
                return Err(invalid(format!("two exports named `{}`", export.name)));
            }
        }
        paths.extend(self.export_path.as_deref());
        paths.extend(others);
        let parsed = paths
            .iter()
            .map(|path| agentrun_domain::GuestPath::parse(path))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| invalid(error.to_string()))?;
        agentrun_domain::check_guest_paths(&parsed).map_err(|error| invalid(error.to_string()))
    }

    /// The images the start holds before its admission.
    pub fn images(&self) -> Vec<ToolkitImageRef> {
        let mut images: Vec<ToolkitImageRef> = Vec::new();
        let held = self
            .mounts
            .iter()
            .map(|mount| (&mount.digest, mount.size_bytes, &mount.copy))
            .chain(
                self.exports
                    .iter()
                    .map(|export| (&export.digest, export.size_bytes, &export.copy)),
            );
        for (digest, size_bytes, copy) in held {
            match images.iter_mut().find(|image| image.digest == *digest) {
                // One fetch per digest, at whichever copy an entry names.
                Some(image) if image.copy.is_none() => image.copy.clone_from(copy),
                Some(_) => {}
                None => images.push(ToolkitImageRef {
                    digest: digest.clone(),
                    size_bytes,
                    copy: copy.clone(),
                }),
            }
        }
        images
    }

    /// The export table the start's admission serves: each mount at its index, named by it;
    /// none where the start has neither a mount nor an export path.
    pub fn table(&self) -> Option<Vec<ExportTableEntry>> {
        if self.is_empty() {
            return None;
        }
        let mut table: Vec<ExportTableEntry> = self.mounts.iter().map(mount_entry).collect();
        table.extend(self.exports.iter().map(export_entry));
        Some(table)
    }

    /// The guest's toolkit mounts.
    pub fn guest_mounts(&self) -> Vec<agentrun_guest_wire::operations::ToolkitGuestMount> {
        use agentrun_guest_wire::operations::{ToolkitGuestMount, ToolkitGuestMountMode};
        self.mounts
            .iter()
            .map(|mount| ToolkitGuestMount {
                index: mount.index,
                path: mount.path.clone(),
                mode: match mount.mode {
                    ToolkitMode::Ro => ToolkitGuestMountMode::Ro,
                    ToolkitMode::Rw => ToolkitGuestMountMode::Rw,
                },
                toolkit: mount.toolkit.clone(),
            })
            .collect()
    }
}

fn mount_entry(mount: &ToolkitMount) -> ExportTableEntry {
    ExportTableEntry {
        index: mount.index,
        tree: ExportTree::Mounts,
        name: mount.index.to_string(),
        digest: mount.digest.clone(),
        size_bytes: mount.size_bytes,
        toolkit: mount.toolkit.clone(),
    }
}

/// The export table entry of an export.
pub(crate) fn export_entry(export: &ExportEntry) -> ExportTableEntry {
    ExportTableEntry {
        index: export.index,
        tree: ExportTree::Exports,
        name: export.name.clone(),
        digest: export.digest.clone(),
        size_bytes: export.size_bytes,
        toolkit: export.toolkit.clone(),
    }
}

/// The toolkit mounts a row keeps.
pub(crate) fn toolkits_of(entry: &agentrun_node_store::SandboxEntry) -> Vec<ToolkitMount> {
    entry
        .record
        .toolkits
        .as_ref()
        .and_then(|section| section.decode::<Vec<ToolkitMount>>().ok())
        .unwrap_or_default()
}

/// The export path and exports a row keeps.
pub(crate) fn exports_of(entry: &agentrun_node_store::SandboxEntry) -> ExportsView {
    entry
        .record
        .exports
        .as_ref()
        .and_then(|section| section.decode::<ExportsView>().ok())
        .unwrap_or_default()
}

/// The export table a row's run serves: its toolkit mounts, then its exports, each at its
/// index; none where the row has neither a toolkit mount nor an export path.
pub(crate) fn export_table_of(
    entry: &agentrun_node_store::SandboxEntry,
) -> Option<Vec<ExportTableEntry>> {
    let mounts = toolkits_of(entry);
    let exports = exports_of(entry);
    if mounts.is_empty() && exports.export_path.is_none() {
        return None;
    }
    let mut table: Vec<ExportTableEntry> = mounts.iter().map(mount_entry).collect();
    table.extend(exports.exports.iter().map(export_entry));
    Some(table)
}

/// The toolkit mounts, export path and exports of a row: what a capture of it keeps in its
/// checkpoint. None where the run had neither a toolkit mount nor an export path.
pub fn row_toolkits(entry: &agentrun_node_store::SandboxEntry) -> Option<ToolkitStart> {
    let exports = exports_of(entry);
    let start = ToolkitStart {
        mounts: toolkits_of(entry),
        export_path: exports.export_path,
        exports: exports.exports,
    };
    (!start.is_empty()).then_some(start)
}

/// The images a row names, those of its exports among them. An error where the row does not say:
/// one that does not read is never taken for one that names none.
pub(crate) fn images_of_row(
    entry: &agentrun_node_store::SandboxEntry,
) -> Result<Vec<ToolkitImageRef>> {
    let mounts = entry.record.toolkits.as_ref();
    let exports = entry.record.exports.as_ref();
    let exports = exports
        .map(|section| crate::engine::decode::<ExportsView>(section, "a row's exports"))
        .transpose()?
        .unwrap_or_default();
    let start = ToolkitStart {
        mounts: mounts
            .map(|section| crate::engine::decode(section, "a row's toolkits"))
            .transpose()?
            .unwrap_or_default(),
        export_path: exports.export_path,
        exports: exports.exports,
    };
    Ok(start.images())
}

/// The images `dir` holds that a start, a take, an export or a move used in the last `within`:
/// one that a start found is named by no row until the start is admitted.
pub(crate) fn lately_used(
    dir: &Path,
    within: std::time::Duration,
    now: std::time::SystemTime,
) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut used = Vec::new();
    for entry in entries {
        let entry = entry?;
        let digest = format!("sha256:{}", entry.file_name().to_string_lossy());
        if digest_hex(&digest).is_err() {
            continue;
        }
        let at = match entry.metadata().and_then(|meta| meta.modified()) {
            Ok(at) => at,
            // Evicted meanwhile.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if now.duration_since(at).is_ok_and(|age| age >= within) {
            continue;
        }
        used.push(digest);
    }
    Ok(used)
}

/// The row's `toolkits` and `exports` sections of a start.
pub(crate) fn sections_of(
    start: &ToolkitStart,
) -> Result<(
    Option<agentrun_node_store::Section>,
    Option<agentrun_node_store::Section>,
)> {
    let toolkits = if start.mounts.is_empty() {
        None
    } else {
        crate::engine::section(&start.mounts)?
    };
    let exports = match &start.export_path {
        Some(path) => crate::engine::section(&ExportsView {
            export_path: Some(path.clone()),
            exports: start.exports.clone(),
        })?,
        None => None,
    };
    Ok((toolkits, exports))
}

/// A toolkit image: its digest (`sha256:<hex>`), its size, and the copy of it at the durable
/// origin where one is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolkitImageRef {
    /// The image's digest.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
    /// The copy the image's build stored at the durable origin, 32 hex digits: the origin is
    /// read only at a copy, so an image that names none is served only where it is held.
    pub copy: Option<String>,
}

impl ToolkitImageRef {
    /// What the image is fetched by: the key of its copy at the origin
    /// (`objects/<digest>.<copy>`), else its digest alone.
    pub fn fetch_name(&self) -> Result<String> {
        digest_hex(&self.digest)?;
        match &self.copy {
            Some(copy)
                if copy.len() == 32
                    && copy.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
            {
                Ok(format!("objects/{}.{copy}", self.digest))
            }
            Some(copy) => Err(invalid(format!("a toolkit image copy `{copy}`"))),
            None => Ok(self.digest.clone()),
        }
    }
}

/// The directory, in the one of the images, that holds the builds in progress.
pub const BUILDS: &str = ".builds";
/// What the name of a fetch in progress starts with.
const FETCH: &str = ".fetch-";

/// Removes what builds and fetches of an earlier process left in `dir`. None of this process may
/// have begun.
pub(crate) fn sweep_unfinished(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != BUILDS && !name.starts_with(FETCH) {
            continue;
        }
        if let Err(error) = std::fs::remove_dir_all(entry.path()) {
            tracing::warn!(path = %entry.path().display(), %error, "an unfinished toolkit image stays");
        }
    }
}

/// How old the last use on record of a held image grows before a hold records another. An
/// eviction spares an image used in the last hour, so one that a start just found is still there
/// when the start's row names it.
const USE_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Records that the image at `path`, whose file is `meta`, is used now.
fn record_use(path: &Path, meta: &std::fs::Metadata) {
    let now = std::time::SystemTime::now();
    let is_recent = (meta.modified().ok())
        .and_then(|at| now.duration_since(at).ok())
        .is_none_or(|age| age < USE_EVERY);
    if is_recent {
        return;
    }
    if let Err(error) = std::fs::File::open(path).and_then(|file| file.set_modified(now)) {
        tracing::warn!(path = %path.display(), %error, "a toolkit image's use is not recorded");
    }
}

fn invalid(what: impl Into<String>) -> EngineError {
    EngineError::invalid(what)
}

fn io<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> EngineError + 'a {
    move |error| EngineError::Io {
        what,
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    }
}

/// The hex of a `sha256:<hex>` digest.
fn digest_hex(digest: &str) -> Result<&str> {
    match digest.strip_prefix("sha256:") {
        Some(hex)
            if hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Ok(hex)
        }
        _ => Err(invalid(format!("a toolkit image digest `{digest}`"))),
    }
}

/// The SHA-256 of a file, `sha256:<hex>`.
pub(crate) fn file_digest(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(io("open a toolkit image", path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let read = file
            .read(&mut buf)
            .map_err(io("read a toolkit image", path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(format!("sha256:{:x}", hasher.finalize()))
}

/// Where `dir` keeps the image `digest`.
pub fn toolkit_path(dir: &Path, digest: &str) -> Result<PathBuf> {
    Ok(dir.join(digest_hex(digest)?))
}

/// How long a resume may take to bring back the images the node does not hold any more.
const RESUME_HOLD: std::time::Duration = std::time::Duration::from_secs(10);

/// How long a check that the origin still holds an image may take, after its fetch failed.
const LACK_BOUND: std::time::Duration = std::time::Duration::from_secs(10);

/// The latest a hold waits for another's fetch: a deadline further away is as good as none.
const WAIT_AT_MOST: std::time::Duration = std::time::Duration::from_secs(3_600);

/// The images one start fetches at once.
const FETCHES_AT_ONCE: usize = 8;

/// What `dir` has of an image.
enum Standing {
    /// The image, whole.
    Held(std::fs::Metadata),
    /// A file of its length from an earlier boot of the host, whose bytes are not read yet.
    Doubted,
    /// Nothing that can be used.
    Absent,
}

fn standing(path: &Path, image: &ToolkitImageRef) -> Standing {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() != image.size_bytes => Standing::Absent,
        Ok(_) if toolkit_flights::is_doubted(path) => Standing::Doubted,
        Ok(meta) => Standing::Held(meta),
        Err(_) => Standing::Absent,
    }
}

/// Holds the image in `dir`: an image already held (whole, of its size) is answered; another
/// is fetched through `remote` at its copy before `deadline_unix_ms`, checked against its
/// digest and kept. A hold that finds another's fetch of it waits for that one, no longer than
/// its own deadline, and takes its outcome.
pub fn hold_image(
    remote: &dyn RemoteStore,
    dir: &Path,
    image: &ToolkitImageRef,
    deadline_unix_ms: u64,
) -> Result<PathBuf> {
    if image.size_bytes == 0 || image.size_bytes > TOOLKIT_IMAGE_MAX_BYTES {
        return Err(invalid(format!(
            "toolkit image {} of {} bytes: an image has 1 to {TOOLKIT_IMAGE_MAX_BYTES}",
            image.digest, image.size_bytes
        )));
    }
    let path = toolkit_path(dir, &image.digest)?;
    let left = std::time::Duration::from_millis(deadline_unix_ms.saturating_sub(unix_ms()));
    let until = Instant::now() + left.min(WAIT_AT_MOST);
    loop {
        if let Standing::Held(meta) = standing(&path, image) {
            record_use(&path, &meta);
            return Ok(path);
        }
        match toolkit_flights::join(&path, until) {
            Turn::Works(work) => {
                let brought = bring(remote, dir, &path, image, deadline_unix_ms);
                work.end(match &brought {
                    Ok(()) => Ended::Held,
                    Err(error) if error.is_retryable() && Instant::now() >= until => Ended::GaveUp,
                    Err(error) => Ended::Failed {
                        reason: error.to_string(),
                        retryable: error.is_retryable(),
                    },
                });
                return brought.map(|()| path);
            }
            Turn::Ended(Ended::Failed { reason, retryable }) => {
                return Err(EngineError::RemoteRefused {
                    what: format!("a fetch of toolkit image {}", image.digest),
                    reason,
                    retryable,
                    location: snafu::location!(),
                });
            }
            // It is there now, or this caller's turn may come.
            Turn::Ended(Ended::Held | Ended::GaveUp) if Instant::now() < until => {}
            Turn::Ended(_) | Turn::TooLate => {
                return Err(EngineError::ArtifactUnavailable {
                    what: format!(
                        "toolkit image {} is still being fetched for another",
                        image.digest
                    ),
                    location: snafu::location!(),
                });
            }
        }
    }
}

/// Holds each of `images`, those the node lacks some at once, and answers the first failure in
/// their order. What the others brought stays: another try finds it.
fn hold_each(
    remote: &dyn RemoteStore,
    dir: &Path,
    images: &[ToolkitImageRef],
    deadline_unix_ms: u64,
) -> Result<()> {
    let hold = |image: &ToolkitImageRef| hold_image(remote, dir, image, deadline_unix_ms).map(drop);
    let is_lacking = |image: &&ToolkitImageRef| {
        let path = toolkit_path(dir, &image.digest);
        !path.is_ok_and(|path| matches!(standing(&path, image), Standing::Held(_)))
    };
    let (lacking, held): (Vec<_>, Vec<_>) = images.iter().partition(is_lacking);
    held.into_iter().try_for_each(hold)?;
    if lacking.len() < 2 {
        return lacking.into_iter().try_for_each(hold);
    }
    let next = AtomicUsize::new(0);
    let ended: Vec<OnceLock<Result<()>>> = lacking.iter().map(|_| OnceLock::new()).collect();
    let work = || {
        while let at = next.fetch_add(1, Ordering::Relaxed)
            && let (Some(image), Some(end)) = (lacking.get(at), ended.get(at))
        {
            let _ = end.set(hold(image));
        }
    };
    std::thread::scope(|scope| {
        // This thread works too, so an image is held where the host gives no other.
        for _ in 1..lacking.len().min(FETCHES_AT_ONCE) {
            let _ = std::thread::Builder::new()
                .name("toolkit-fetch".to_owned())
                .spawn_scoped(scope, work);
        }
        work();
    });
    ended
        .into_iter()
        .filter_map(OnceLock::into_inner)
        .collect::<Result<()>>()
}

/// The work of a hold whose turn it is: the file of an earlier boot read, else the image fetched.
fn bring(
    remote: &dyn RemoteStore,
    dir: &Path,
    path: &Path,
    image: &ToolkitImageRef,
    deadline_unix_ms: u64,
) -> Result<()> {
    match standing(path, image) {
        // Another's work ended between the look and the turn.
        Standing::Held(_) => Ok(()),
        Standing::Doubted if prove(path, &image.digest) => Ok(()),
        Standing::Doubted | Standing::Absent => {
            let begun = Instant::now();
            let fetched = fetch(remote, dir, path, image, deadline_unix_ms);
            let outcome = match &fetched {
                Ok(()) => {
                    METRICS.toolkit_fetched_bytes_total.add(image.size_bytes);
                    ImageFetch::Held
                }
                Err(_) => ImageFetch::Failed,
            };
            let series = METRICS.toolkit_fetch_seconds.with(outcome);
            series.observe_duration(begun.elapsed());
            fetched
        }
    }
}

/// Reads the bytes of a file an earlier boot of the host left: one that is not its digest goes.
fn prove(path: &Path, digest: &str) -> bool {
    let read = file_digest(path);
    let whole = matches!(&read, Ok(read) if read == digest);
    if !whole {
        let read = read.unwrap_or_else(|error| error.to_string());
        tracing::warn!(path = %path.display(), %read, "a toolkit image did not outlive the host's last boot: it is fetched again");
        let _ = std::fs::remove_file(path);
    }
    toolkit_flights::settle(path);
    whole
}

/// Fetches the image at its copy into `path`. Bytes that are not its digest are never kept: what
/// the remote process holds of them is given up, and they are read once more from the origin.
fn fetch(
    remote: &dyn RemoteStore,
    dir: &Path,
    path: &Path,
    image: &ToolkitImageRef,
    deadline_unix_ms: u64,
) -> Result<()> {
    let name = image.fetch_name()?;
    std::fs::create_dir_all(dir).map_err(io("create the toolkits directory", dir))?;
    let staging = dir.join(format!("{FETCH}{}", digest_hex(&image.digest)?));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(io("create a toolkit fetch", &staging))?;
    let fetched = staging.join("image");
    let read_once = || -> Result<Option<String>> {
        remote
            .fetch(
                &[RemoteFile {
                    digest: name.clone(),
                    size: image.size_bytes,
                    name: "image".to_owned(),
                    source: None,
                }],
                &staging,
                deadline_unix_ms,
                None,
                // A start may join a push's fetch of an image, and would wait behind the fills.
                &FetchPurpose::start_waits(),
            )
            .map_err(|error| not_fetched(remote, image, &name, &error, deadline_unix_ms))?;
        let read = file_digest(&fetched)?;
        if read != image.digest {
            return Ok(Some(read));
        }
        std::fs::rename(&fetched, path).map_err(io("keep a toolkit image", path))?;
        toolkit_flights::settle(path);
        Ok(None)
    };
    let outcome = (|| {
        let Some(read) = read_once()? else {
            return Ok(());
        };
        tracing::warn!(image = %image.digest, %read, "a toolkit image was read as other bytes: it is read again");
        forget(remote, image, &name);
        let Some(read) = read_once()? else {
            return Ok(());
        };
        METRICS
            .toolkit_images_lost_total
            .with(ImageLoss::Damaged)
            .inc();
        tracing::error!(image = %image.digest, %read, "a toolkit image is damaged at the origin");
        Err(refused(
            image,
            format!("it was read as {read} twice"),
            false,
        ))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    outcome
}

/// Why a fetch failed. Where the origin answers that it holds no such object, no retry helps.
fn not_fetched(
    remote: &dyn RemoteStore,
    image: &ToolkitImageRef,
    name: &str,
    error: &agentrun_error::BoxError,
    deadline_unix_ms: u64,
) -> EngineError {
    let retryable = error.is_retryable();
    let by = unix_ms()
        .saturating_add(u64::try_from(LACK_BOUND.as_millis()).unwrap_or(0))
        .min(deadline_unix_ms);
    let lacks = retryable
        && image.copy.is_some()
        && by > unix_ms()
        && ObjectDigest::parse(&image.digest).is_ok_and(|digest| {
            let object = StatedObject {
                key: name.to_owned(),
                digest,
                size: image.size_bytes,
            };
            remote.lacks(&object, by).unwrap_or(false)
        });
    if !lacks {
        return refused(image, error.to_string(), retryable);
    }
    METRICS
        .toolkit_images_lost_total
        .with(ImageLoss::Missing)
        .inc();
    tracing::error!(image = %image.digest, %name, %error, "a toolkit image is gone from the origin");
    refused(
        image,
        format!("the origin does not hold it: {error}"),
        false,
    )
}

/// Has the remote process give up what it holds of the image.
fn forget(remote: &dyn RemoteStore, image: &ToolkitImageRef, name: &str) {
    use agentrun_node_channel::records::RecordVersion;
    use agentrun_node_channel::records::backing::LogicalExtent;
    use agentrun_node_channel::records::jobs::{ForgetRanges, HotRange, JobKind};
    let Ok(digest) = ObjectDigest::parse(&image.digest) else {
        return;
    };
    let ranges = ForgetRanges {
        version: RecordVersion::CURRENT,
        ranges: vec![HotRange {
            kind: JobKind::Rootfs,
            source: String::new(),
            blob: name.to_owned(),
            digest,
            size: image.size_bytes,
            extents: vec![LogicalExtent {
                offset: 0,
                length: image.size_bytes,
            }],
        }],
    };
    if let Err(error) = remote.forget(&ranges) {
        tracing::warn!(image = %image.digest, %error, "what the remote process holds of an image is not given up");
    }
}

fn refused(image: &ToolkitImageRef, reason: String, retryable: bool) -> EngineError {
    EngineError::RemoteRefused {
        what: format!("a fetch of toolkit image {}", image.digest),
        reason,
        retryable,
        location: snafu::location!(),
    }
}

/// The file, in the directory of the images, that names the boot of the host they were last whole
/// in.
const BOOT: &str = ".boot";

/// The host's boot, where the host tells it.
fn host_boot() -> Option<String> {
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let boot = boot.trim();
    (!boot.is_empty()).then(|| boot.to_owned())
}

/// Reads again, in the background, each image `dir` holds from an earlier boot of the host; a hold
/// of one reads it first.
pub(crate) fn doubt_after_boot(dir: &Path) {
    let Some(boot) = host_boot() else {
        return;
    };
    let doubted = doubt_from_another_boot(dir, &boot);
    let (dir, count) = (dir.to_owned(), doubted.len());
    let spawned = std::thread::Builder::new()
        .name("toolkit-proof".to_owned())
        .spawn(move || prove_doubted(&dir, &boot, &doubted));
    if let Err(error) = spawned {
        tracing::warn!(%error, count, "the toolkit images of the host's last boot are read at their next use");
    }
}

/// The images `dir` holds, each doubted, where the boot it was last whole in is not `boot`.
fn doubt_from_another_boot(dir: &Path, boot: &str) -> Vec<ToolkitImageRef> {
    if std::fs::read_to_string(dir.join(BOOT)).is_ok_and(|of| of == boot) {
        return Vec::new();
    }
    let held = held_images(dir);
    toolkit_flights::doubt(
        held.iter()
            .filter_map(|image| toolkit_path(dir, &image.digest).ok()),
    );
    held
}

/// Reads each of the doubted images nobody read meanwhile, then notes that `dir` is whole in
/// `boot`.
fn prove_doubted(dir: &Path, boot: &str, doubted: &[ToolkitImageRef]) {
    for image in doubted {
        let Ok(path) = toolkit_path(dir, &image.digest) else {
            continue;
        };
        if !toolkit_flights::is_doubted(&path) {
            continue;
        }
        if let Turn::Works(work) = toolkit_flights::join(&path, Instant::now() + WAIT_AT_MOST) {
            let whole = !toolkit_flights::is_doubted(&path) || prove(&path, &image.digest);
            work.end(if whole { Ended::Held } else { Ended::GaveUp });
        }
    }
    let noted = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(BOOT), boot));
    if let Err(error) = noted {
        tracing::warn!(dir = %dir.display(), %error, "the boot the toolkit images are whole in is not noted");
    }
}

/// The images `dir` holds whole, by digest; a held image names no copy.
pub fn held_images(dir: &Path) -> Vec<ToolkitImageRef> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut held: Vec<ToolkitImageRef> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let digest = format!("sha256:{name}");
            digest_hex(&digest).ok()?;
            let size_bytes = entry.metadata().ok()?.len();
            Some(ToolkitImageRef {
                digest,
                size_bytes,
                copy: None,
            })
        })
        .collect();
    held.sort_by(|a, b| a.digest.cmp(&b.digest));
    held
}

impl<D: Driver + 'static> Engine<D> {
    /// The directory the node keeps toolkit images in.
    pub fn toolkits_dir(&self) -> PathBuf {
        self.core.settings.toolkits_dir()
    }

    /// Holds a toolkit image before `deadline_unix_ms`: fetched from the durable origin where
    /// the node does not hold it, and checked against its digest.
    pub fn hold_toolkit(&self, image: &ToolkitImageRef, deadline_unix_ms: u64) -> Result<PathBuf> {
        self.core.check_alive()?;
        hold_image(
            self.core.remote.as_ref(),
            &self.toolkits_dir(),
            image,
            deadline_unix_ms,
        )
    }

    /// The toolkit images the node holds.
    pub fn held_toolkits(&self) -> Vec<ToolkitImageRef> {
        held_images(&self.toolkits_dir())
    }

    /// Holds each image a row names, for a run of it that brings no budget of its own.
    pub(crate) fn hold_row_toolkits(&self, row: &agentrun_node_store::SandboxEntry) -> Result<()> {
        self.hold_images(&images_of_row(row)?, RESUME_HOLD)
    }

    /// Holds each image a start's toolkit mounts and exports name before its network admission,
    /// one flight per digest, within `budget`.
    pub(crate) fn hold_start_toolkits(
        &self,
        start: &ToolkitStart,
        budget: std::time::Duration,
    ) -> Result<()> {
        self.hold_images(&start.images(), budget)
    }

    fn hold_images(&self, images: &[ToolkitImageRef], budget: std::time::Duration) -> Result<()> {
        self.core.check_alive()?;
        let deadline =
            unix_ms().saturating_add(u64::try_from(budget.as_millis()).unwrap_or(u64::MAX));
        hold_each(
            self.core.remote.as_ref(),
            &self.toolkits_dir(),
            images,
            deadline,
        )
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
#[path = "toolkits.test.rs"]
mod tests;
