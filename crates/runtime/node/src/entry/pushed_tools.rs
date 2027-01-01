//! The files a cell pushes to a node and what the node lets go of them: tools images and guest
//! kernels in the tools pool (`<data dir>/tools/<hex>.img`), toolkit images under the artifact
//! root's `toolkits/` (`<hex>`).
//!
//! The node's configured drives are copied into the pool at its start, and guests open the pool's
//! file: what is written at the configured path later reaches no guest that runs or is restored.
//!
//! A pushed pool file is held through the fetch a start's pull makes: a file held whole is not
//! fetched again, and a fetched one is hashed against its digest before the pool takes it. A
//! pushed toolkit image is held as a start holds it.
//!
//! An eviction removes each file of a store whose name is a digest, that nothing keeps and that
//! is older than its bound. The caller names what its push and its template targets keep; every
//! sandbox row of the node that has not ended keeps the tools image and the toolkit images it
//! names, so a restore of it here finds them, and the kernel its template pins, which a cold boot
//! of its disks opens; the tools pool also keeps the node's configured drive, by digest and by
//! inode. A guest that has a removed file open keeps reading it. A name
//! that is not a digest (a staging directory, a drive placed under another name) is never
//! removed.
//!
//! A restore or a cold boot whose recorded drive the pool let go (a checkpoint no row names: an
//! archive, a fork source, a checkpoint fetched from elsewhere) fetches it again by digest, at
//! the copy its served closure grants or the one the pool fetched it at before (recorded beside
//! the pool file as `<hex>.copy`, which no eviction removes). Restores that name one image the
//! pool lacks fetch it once: the first runs the fetch, the others wait no later than their own
//! deadlines and then find it held; where the first fails, the next waiter fetches it itself.

use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use agentrun_identity::ObjectDigest;
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::{HostPath, ToolsDrive};
use ahash::AHashSet;

use crate::engine::{Core, Engine};
use crate::entry::registered::PoolPin;
use crate::error::{EngineError, Result};
use crate::subsystems::{FetchPurpose, RemoteStore};

/// How long a fetched file is kept though nothing keeps it.
pub const KEEP_UNNAMED: Duration = Duration::from_secs(3_600);

/// The suffix of a file of the tools pool.
const POOL_SUFFIX: &str = ".img";

/// The suffix of the record of the copy at the durable origin a pool file was fetched at.
const COPY_SUFFIX: &str = ".copy";

/// The pool files a restore's fetch runs for; a restore that finds its file here waits.
static FETCHING: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(Vec::new());

/// Told each time a fetch of [`FETCHING`] ends, held or not.
static FETCH_ENDED: parking_lot::Condvar = parking_lot::Condvar::new();

/// What one eviction removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// The files removed.
    pub files: usize,
    /// Their bytes.
    pub bytes: u64,
}

impl Evicted {
    /// Both evictions' sums.
    pub fn and(self, other: Evicted) -> Evicted {
        Evicted {
            files: self.files + other.files,
            bytes: self.bytes.saturating_add(other.bytes),
        }
    }
}

/// The hex digest a store's file is named by, `<64 lower-case hex><suffix>`; none for any other
/// name.
pub(crate) fn named_digest<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let hex = name.strip_suffix(suffix)?;
    (hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then_some(hex)
}

/// The hex of a `sha256:<hex>` digest; any other text as it is.
pub(crate) fn hex_of(digest: &str) -> &str {
    digest.strip_prefix("sha256:").unwrap_or(digest)
}

/// Removes from `dir` every regular file named by a digest (`<hex><suffix>`) that `keep` does
/// not hold, whose device and inode `spared` does not name, and whose last change is at least
/// `older_than` before `now`. A file whose time is ahead of `now` is kept.
pub(crate) fn evict_unkept(
    dir: &Path,
    suffix: &str,
    keep: &AHashSet<String>,
    spared: &[(u64, u64)],
    older_than: Duration,
    now: SystemTime,
) -> Evicted {
    let mut evicted = Evicted::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return evicted;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(hex) = name.to_str().and_then(|name| named_digest(name, suffix)) else {
            continue;
        };
        if keep.contains(hex) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || spared.contains(&(meta.dev(), meta.ino())) {
            continue;
        }
        let old = meta
            .modified()
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age >= older_than);
        if !old {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                evicted.files += 1;
                evicted.bytes = evicted.bytes.saturating_add(meta.len());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "an unkept file was not removed");
            }
        }
    }
    evicted
}

/// Holds `pin` in the tools pool under `data_dir`, fetched through `remote` before
/// `deadline_unix_ms` where the pool does not hold it whole; answers its path.
pub(crate) fn hold_pool_file(
    remote: &dyn RemoteStore,
    data_dir: &Path,
    origin: &str,
    pin: &PoolPin,
    deadline_unix_ms: u64,
) -> Result<PathBuf> {
    crate::entry::pull::hold_pool(
        remote,
        data_dir,
        origin,
        std::slice::from_ref(pin),
        deadline_unix_ms,
        &FetchPurpose::start_waits(),
    )?;
    Ok(pin.path(data_dir))
}

/// Holds the configured drive `tools` in the tools pool under `data_dir`, and names the pool's file
/// in it. A file of its digest and size that the pool holds is the pool's: its bytes were read at
/// the first start since the host's.
pub(crate) fn hold_configured(data_dir: &Path, tools: &mut ToolsDrive) -> Result<()> {
    let image = &mut tools.image;
    let pin = PoolPin {
        digest: image.digest,
        size: image.size_bytes,
        copy: None,
    };
    let path = pin.path(data_dir);
    let io = |what: &'static str, at: &Path| {
        let path = at.to_path_buf();
        move |error: std::io::Error| EngineError::Io {
            what,
            path,
            error,
            location: snafu::location!(),
        }
    };
    if !std::fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() == pin.size) {
        // One control process of the node makes it: what an earlier one left half made goes.
        let staged = path.with_extension("part");
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io("create the tools pool", dir))?;
        }
        match std::fs::remove_file(&staged) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(io("remove a half made tools image", &staged)(error));
            }
            _ => {}
        }
        std::fs::copy(image.path.as_path(), &staged)
            .map_err(io("copy a tools drive", image.path.as_path()))?;
        let copied = crate::entry::toolkits::file_digest(&staged)?;
        if copied != pin.digest.to_string() {
            return Err(EngineError::invalid(format!(
                "the tools drive {} was written to while the node started: it read as {} before \
                 and as {copied} now",
                image.path.as_path().display(),
                pin.digest
            )));
        }
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o444))
            .map_err(io("make a tools image read-only", &staged))?;
        std::fs::rename(&staged, &path).map_err(io("place a tools image", &path))?;
    }
    image.path =
        HostPath::from_path(&path).map_err(|error| EngineError::invalid(error.to_string()))?;
    Ok(())
}

/// Where the record of the copy the pool fetched `digest` at stands under `data_dir`.
fn copy_record(data_dir: &Path, digest: &ObjectDigest) -> PathBuf {
    data_dir
        .join("tools")
        .join(format!("{}{COPY_SUFFIX}", hex_of(&digest.to_string())))
}

/// Records beside the pool file of `pin` the copy it was fetched at, where it names one: a
/// restore whose drive the pool let go fetches that copy again. Best effort and unsynced: a
/// record lost to a crash costs a later fetch its copy, never a start.
pub(crate) fn record_copy(data_dir: &Path, pin: &PoolPin) {
    let Some(copy) = &pin.copy else {
        return;
    };
    let path = copy_record(data_dir, &pin.digest);
    if std::fs::read_to_string(&path).is_ok_and(|held| held == *copy) {
        return;
    }
    if let Err(error) = std::fs::write(&path, copy) {
        tracing::debug!(path = %path.display(), %error, "a pool file's copy was not recorded");
    }
}

/// The copy a restore fetches the tools image `digest` at: the one the served closure of the
/// checkpoint in `checkpoint` grants, else the one the pool fetched it at before; none fetches
/// it by its name alone.
pub(crate) fn copy_of(
    data_dir: &Path,
    checkpoint: Option<&Path>,
    digest: &ObjectDigest,
) -> Option<String> {
    let text = digest.to_string();
    let hex = hex_of(&text);
    let granted = checkpoint
        .and_then(|directory| {
            crate::subsystems::ServedClosure::read(directory)
                .ok()
                .flatten()
        })
        .and_then(|served| {
            served
                .grants
                .into_iter()
                .find(|grant| hex_of(&grant.blob) == hex)
                .map(|grant| grant.copy.to_string())
        });
    granted.or_else(|| {
        std::fs::read_to_string(copy_record(data_dir, digest))
            .ok()
            .filter(|copy| agentrun_identity::CopyId::parse(copy).is_ok())
    })
}

/// Whether the drive `tools` names is a pool file that no longer stands: named by its digest
/// (`<hex>.img`) and not a regular file of its size. A drive named otherwise (a configured
/// drive at its own path) is the node's to keep, and is left as named.
fn pool_file_gone(tools: &ToolsDrive) -> bool {
    let named = tools.image.path.as_path();
    let digest = tools.image.digest.to_string();
    let pooled = named
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| named_digest(name, POOL_SUFFIX))
        == Some(hex_of(&digest));
    pooled
        && !std::fs::metadata(named)
            .is_ok_and(|meta| meta.is_file() && meta.len() == tools.image.size_bytes)
}

/// Reads each file of the tools pool `pool` whose name is a digest, where the boot they were last
/// whole in is not `boot`, and removes each that does not have its digest: a file is not synced,
/// and one that a reset of the host cut short has its length. The files are few, and nothing may
/// boot from one before. Answers how many went.
pub fn prove_pool(pool: &Path, boot: &str) -> Result<usize> {
    if agentrun_chains::boot_of(pool).is_some_and(|named| named == boot) {
        return Ok(0);
    }
    let failed = |path: &Path, error: std::io::Error| EngineError::Io {
        what: "check the tools pool",
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    };
    std::fs::create_dir_all(pool).map_err(|error| failed(pool, error))?;
    let mut removed = 0;
    for entry in std::fs::read_dir(pool).map_err(|error| failed(pool, error))? {
        let entry = entry.map_err(|error| failed(pool, error))?;
        let (name, path) = (entry.file_name(), entry.path());
        let Some(hex) = name
            .to_str()
            .and_then(|name| named_digest(name, POOL_SUFFIX))
        else {
            continue;
        };
        if crate::entry::toolkits::file_digest(&path)? == format!("sha256:{hex}") {
            continue;
        }
        tracing::warn!(path = %path.display(), "a tools image did not outlive the host's last boot: it is fetched again");
        std::fs::remove_file(&path).map_err(|error| failed(&path, error))?;
        removed += 1;
    }
    agentrun_chains::name_boot(pool, boot)
        .map_err(|error| EngineError::invalid(error.to_string()))?;
    Ok(removed)
}

/// The Unix milliseconds of `deadline`.
fn unix_ms(deadline: Instant) -> u64 {
    let at = SystemTime::now() + deadline.saturating_duration_since(Instant::now());
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Runs `fetch` of the pool file `path` once among the restores that ask for it: a restore that
/// finds the fetch running waits for its end, no later than `deadline`, and then finds the file
/// held (`held`), or fetches it itself where that fetch failed.
pub(crate) fn fetch_once(
    path: &Path,
    deadline: Instant,
    held: &dyn Fn() -> bool,
    fetch: &dyn Fn() -> Result<()>,
) -> Result<()> {
    /// Ends this restore's fetch, whatever ends it, and tells the waiters.
    struct Running<'a>(&'a Path);
    impl Drop for Running<'_> {
        fn drop(&mut self) {
            FETCHING.lock().retain(|running| running != self.0);
            FETCH_ENDED.notify_all();
        }
    }
    loop {
        if held() {
            return Ok(());
        }
        let mut fetching = FETCHING.lock();
        if !fetching.iter().any(|running| running == path) {
            fetching.push(path.to_path_buf());
            drop(fetching);
            let _running = Running(path);
            return fetch();
        }
        if FETCH_ENDED.wait_until(&mut fetching, deadline).timed_out() {
            return Err(EngineError::ArtifactUnavailable {
                what: format!(
                    "the tools image {} is still being fetched by another restore",
                    path.display()
                ),
                location: snafu::location!(),
            });
        }
    }
}

/// Points a restored or cold-booted run's recorded tools drive at this node's pool, where the
/// pool holds the image whole. Where the drive is named by its pool name and neither the pool
/// nor the named path holds it (the push owner let it go), fetches it again by digest through
/// `remote` into the pool before `deadline`, once among the restores that ask for it, at the
/// copy [`copy_of`] finds. A drive named outside any pool is left as named.
pub(crate) fn hold_recorded_tools_from(
    remote: &dyn RemoteStore,
    data_dir: &Path,
    origin: &str,
    tools: &mut ToolsDrive,
    checkpoint: Option<&Path>,
    deadline: Instant,
) -> Result<()> {
    crate::entry::registered::localize_tools(tools, data_dir);
    if !pool_file_gone(tools) {
        return Ok(());
    }
    let pin = PoolPin {
        digest: tools.image.digest,
        size: tools.image.size_bytes,
        copy: copy_of(data_dir, checkpoint, &tools.image.digest),
    };
    let path = pin.path(data_dir);
    tracing::info!(digest = %pin.digest, key = %pin.key(), "a restore's tools drive was let go: it is fetched again");
    let held = || std::fs::metadata(&path).is_ok_and(|meta| meta.len() == pin.size);
    let fetch = || hold_pool_file(remote, data_dir, origin, &pin, unix_ms(deadline)).map(drop);
    fetch_once(&path, deadline, &held, &fetch)?;
    tools.image.path =
        HostPath::from_path(&path).map_err(|error| EngineError::invalid(error.to_string()))?;
    Ok(())
}

/// [`hold_recorded_tools_from`] through the node's remote process and durable origin.
pub(crate) fn hold_recorded_tools<D: Driver + 'static>(
    core: &Core<D>,
    tools: &mut ToolsDrive,
    checkpoint: Option<&Path>,
    deadline: Instant,
) -> Result<()> {
    let origin = core
        .settings
        .durable_origin
        .as_deref()
        .unwrap_or("the node's origin");
    hold_recorded_tools_from(
        core.remote.as_ref(),
        &core.settings.data_dir,
        origin,
        tools,
        checkpoint,
        deadline,
    )
}

impl<D: Driver + 'static> Engine<D> {
    /// Holds a pushed tools image or kernel in the tools pool before `deadline_unix_ms`: fetched
    /// at its copy where the pool does not hold it whole, and hashed before the pool takes it.
    pub fn hold_pool_file(&self, pin: &PoolPin, deadline_unix_ms: u64) -> Result<PathBuf> {
        let core = &self.core;
        core.check_alive()?;
        let origin = core
            .settings
            .durable_origin
            .as_deref()
            .unwrap_or("the node's origin");
        hold_pool_file(
            core.remote.as_ref(),
            &core.settings.data_dir,
            origin,
            pin,
            deadline_unix_ms,
        )
    }

    /// The tools images, by hex digest, that the node's sandbox rows that have not ended name.
    fn tools_of_rows(&self) -> AHashSet<String> {
        let rows = self.core.store.live_rows();
        let images = rows
            .iter()
            .filter_map(|row| row.record.tools_image.as_ref());
        images.map(|image| hex_of(image).to_owned()).collect()
    }

    /// The toolkit images, by hex digest, that the node's sandbox rows that have not ended name.
    fn toolkits_of_rows(&self) -> Result<AHashSet<String>> {
        let mut named = AHashSet::new();
        for entry in self.core.store.live_rows() {
            let images = crate::entry::toolkits::images_of_row(&entry)?;
            named.extend(images.iter().map(|image| hex_of(&image.digest).to_owned()));
        }
        Ok(named)
    }

    /// The kernels of the held templates that the node's sandbox rows that have not ended run.
    fn kernels_of_rows(&self) -> Vec<HostPath> {
        let running: AHashSet<String> = self
            .core
            .store
            .live_rows()
            .iter()
            .filter_map(|entry| entry.record.start.template_version.clone())
            .collect();
        running
            .iter()
            .filter_map(|template| self.core.assembly.resolve_template(template).ok()?.kernel)
            .collect()
    }

    /// Removes from the tools pool every file older than `older_than` that `keep` does not
    /// name, no sandbox row of the node names or cold boots with, and that is not the node's
    /// configured drive.
    pub fn evict_tools_pool(&self, keep: &[ObjectDigest], older_than: Duration) -> Evicted {
        let core = &self.core;
        let mut kept = self.tools_of_rows();
        kept.extend(
            keep.iter()
                .map(|digest| hex_of(&digest.to_string()).to_owned()),
        );
        let kernels = self.kernels_of_rows();
        let mut configured: Vec<&Path> = kernels.iter().map(|kernel| kernel.as_path()).collect();
        if let Some(kit) = &core.settings.guest {
            for drive in std::iter::once(&kit.tools).chain(kit.sdk.as_ref().map(|sdk| &sdk.tools)) {
                kept.insert(hex_of(&drive.image.digest.to_string()).to_owned());
                configured.push(drive.image.path.as_path());
            }
            configured.extend(kit.kernel.as_ref().map(|kernel| kernel.as_path()));
        }
        if let Some(base) = &core.settings.guest_base {
            configured.extend(base.kernel.as_ref().map(|kernel| kernel.as_path()));
        }
        let spared: Vec<(u64, u64)> = configured
            .into_iter()
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| (meta.dev(), meta.ino()))
            .collect();
        evict_unkept(
            &core.settings.data_dir.join("tools"),
            POOL_SUFFIX,
            &kept,
            &spared,
            older_than,
            SystemTime::now(),
        )
    }

    /// Removes from the toolkits directory every image older than `older_than` that `keep`
    /// (`sha256:<hex>` digests) does not name and no sandbox row of the node names.
    pub fn evict_toolkits(&self, keep: &[String], older_than: Duration) -> Evicted {
        let mut kept = match self.toolkits_of_rows() {
            Ok(kept) => kept,
            Err(error) => {
                tracing::error!(%error, "no toolkit image is evicted: a row does not say which it uses");
                return Evicted::default();
            }
        };
        kept.extend(keep.iter().map(|digest| hex_of(digest).to_owned()));
        evict_unkept(
            &self.toolkits_dir(),
            "",
            &kept,
            &[],
            older_than,
            SystemTime::now(),
        )
    }
}

#[cfg(test)]
#[path = "pushed_tools.test.rs"]
mod tests;
