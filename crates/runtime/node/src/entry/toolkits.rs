//! Toolkit images a node holds: one whole copy per digest under the artifact root's
//! `toolkits/`, each fetched from the durable origin through the remote process and kept only
//! once the SHA-256 of what was read is its digest. One fetch runs per digest at a time; a
//! fetch that fails removes its partial file. No peer serves an image.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

use crate::engine::Engine;
use crate::entry::reads::{ExportEntry, ExportsView};
use crate::error::{EngineError, Result};
use crate::subsystems::{ExportTableEntry, ExportTree, RemoteFile, RemoteStore};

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

/// The one hold of an image path at a time; what is kept of it goes with its last holder.
struct Flight {
    path: PathBuf,
    one: Arc<Mutex<()>>,
}

impl Flight {
    fn of(path: &Path) -> Self {
        let one = Arc::clone(flights().lock().entry(path.to_owned()).or_default());
        Flight {
            path: path.to_owned(),
            one,
        }
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        let mut flights = flights().lock();
        // The map's own and this one: nobody else waits for it, and none comes under the lock.
        if Arc::strong_count(&self.one) <= 2 {
            flights.remove(&self.path);
        }
    }
}

fn flights() -> &'static Mutex<AHashMap<PathBuf, Arc<Mutex<()>>>> {
    static FLIGHTS: OnceLock<Mutex<AHashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    FLIGHTS.get_or_init(|| Mutex::new(AHashMap::new()))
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
fn file_digest(path: &Path) -> Result<String> {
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

/// Holds the image in `dir`: an image already held (whole, of its size) is answered; another
/// is fetched through `remote` at its copy before `deadline_unix_ms`, checked against its
/// digest and kept.
pub fn hold_image(
    remote: &dyn RemoteStore,
    dir: &Path,
    image: &ToolkitImageRef,
    deadline_unix_ms: u64,
) -> Result<PathBuf> {
    let path = toolkit_path(dir, &image.digest)?;
    let flight = Flight::of(&path);
    let _one = flight.one.lock();
    if let Some(meta) = std::fs::metadata(&path)
        .ok()
        .filter(|meta| meta.len() == image.size_bytes)
    {
        record_use(&path, &meta);
        return Ok(path);
    }
    let name = image.fetch_name()?;
    std::fs::create_dir_all(dir).map_err(io("create the toolkits directory", dir))?;
    let staging = dir.join(format!("{FETCH}{}", digest_hex(&image.digest)?));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(io("create a toolkit fetch", &staging))?;
    let outcome = (|| {
        remote
            .fetch(
                &[RemoteFile {
                    digest: name,
                    size: image.size_bytes,
                    name: "image".to_owned(),
                }],
                &staging,
                deadline_unix_ms,
                None,
            )
            .map_err(|error| EngineError::RemoteRefused {
                what: format!("a fetch of toolkit image {}", image.digest),
                reason: error.to_string(),
                retryable: true,
                location: snafu::location!(),
            })?;
        let fetched = staging.join("image");
        let read = file_digest(&fetched)?;
        if read != image.digest {
            return Err(invalid(format!(
                "a toolkit image read as {read}, not {}",
                image.digest
            )));
        }
        std::fs::rename(&fetched, &path).map_err(io("keep a toolkit image", &path))?;
        Ok(path.clone())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    outcome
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

    /// Holds each image a start's toolkit mounts name before its network admission, one
    /// flight per digest, within `budget`.
    pub(crate) fn hold_start_toolkits(
        &self,
        start: &ToolkitStart,
        budget: std::time::Duration,
    ) -> Result<()> {
        let deadline =
            unix_ms().saturating_add(u64::try_from(budget.as_millis()).unwrap_or(u64::MAX));
        for image in start.images() {
            self.hold_toolkit(&image, deadline)?;
        }
        Ok(())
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
