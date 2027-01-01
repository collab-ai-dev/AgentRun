//! Scratch disks: an `ephemeral` mount the VM gets as a drive after the root's, in name order.
//! Each is a local copy-on-write delta of its own over a shared base of its shape: a sparse
//! read-only file with an empty filesystem, built once under a lock of the shape and published
//! without a sync, so a teardown removes nothing of the base.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::MountSessionKind;
use agentrun_vmm_ir::{BlockSize, DataDisk, HostPath};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::declaration::{MountSet, ScratchFs, ScratchSpec};
use crate::error::{
    DescriptionSnafu, IoSnafu, NodeInfeasibleSnafu, Result, ScratchBaseSnafu, invalid, unsupported,
};
use crate::provider::{AcquireDisposition, AcquireRequest, Health, Provider, Release, wrong_kind};
use crate::session::{Endpoint, SessionIdentity, SessionRecord, prove_scratch_base};

/// One GiB: admission rounds a scratch disk up to whole GiB.
pub const GIB: u64 = agentrun_domain::SCRATCH_UNIT_BYTES;

/// The directory of the bases, under the first data directory.
pub const SCRATCH_BASES_DIR: &str = "scratch-bases";

/// How long after a base was last handed out the disk guard leaves it.
pub const BASE_EVICTION_GRACE: Duration = Duration::from_secs(5 * 60);

/// The longest message of a formatter's failure that a refusal carries.
const MAX_FORMAT_REASON_BYTES: usize = 512;

/// The shape of a scratch disk: what its base is shared by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScratchShape {
    fs: ScratchFs,
    size_gib: u32,
}

impl ScratchShape {
    /// A shape of whole GiB.
    pub fn new(fs: ScratchFs, size_gib: u32) -> Result<Self> {
        if size_gib == 0 {
            return invalid("a scratch disk", "a size of at least 1 GiB");
        }
        Ok(ScratchShape { fs, size_gib })
    }

    /// The shape a declaration's disk is admitted at: its size rounded up to whole GiB.
    pub fn of(spec: &ScratchSpec) -> Result<Self> {
        ScratchShape::of_size(spec.fs, spec.size_bytes)
    }

    /// The shape of a disk of `size_bytes`, rounded up to whole GiB.
    pub fn of_size(fs: ScratchFs, size_bytes: u64) -> Result<Self> {
        match u32::try_from(size_bytes.div_ceil(GIB)) {
            Ok(gib) => ScratchShape::new(fs, gib),
            Err(_) => invalid("a scratch disk", "a size too large to address"),
        }
    }

    /// The filesystem.
    pub const fn fs(&self) -> ScratchFs {
        self.fs
    }

    /// The size in whole GiB.
    pub const fn size_gib(&self) -> u32 {
        self.size_gib
    }

    /// The size in bytes.
    pub const fn size_bytes(&self) -> u64 {
        (self.size_gib as u64) << 30
    }

    /// The base's file name: `<fs>-<GiB>g.img`.
    pub fn base_name(&self) -> String {
        format!("{}-{}g.img", self.fs.as_str(), self.size_gib)
    }

    /// The shape a base's file name stands for.
    pub fn from_base_name(name: &str) -> Option<Self> {
        let stem = name.strip_suffix("g.img")?;
        let (fs, gib) = stem.split_once('-')?;
        let fs = match fs {
            "ext4" => ScratchFs::Ext4,
            "xfs" => ScratchFs::Xfs,
            _ => return None,
        };
        if gib.is_empty() || gib.starts_with('0') || !gib.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        ScratchShape::new(fs, gib.parse().ok()?).ok()
    }
}

/// What an eviction of the bases removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvictedBases {
    /// The shapes whose bases went.
    pub bases: Vec<ScratchShape>,
    /// Their bytes on disk.
    pub bytes: u64,
}

impl fmt::Display for ScratchShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} GiB", self.fs, self.size_gib)
    }
}

/// Admits a start's scratch disks: each rounded up to whole GiB and no larger than the guest
/// volume the node sells. Answers the bytes the disks charge to the guest volume.
pub fn admit_scratch(set: &MountSet, sellable_bytes: u64) -> Result<u64> {
    let mut total = 0u64;
    for declaration in set.scratch() {
        let Some(spec) = declaration.scratch() else {
            continue;
        };
        let shape = ScratchShape::of(spec)?;
        if shape.size_bytes() > sellable_bytes {
            return NodeInfeasibleSnafu {
                what: "a scratch disk",
                reason: format!(
                    "{} GiB is more than the {} bytes of guest volume the node sells",
                    shape.size_gib(),
                    sellable_bytes
                ),
            }
            .fail();
        }
        total = total.saturating_add(shape.size_bytes());
    }
    Ok(total)
}

/// The drive a scratch disk is to the VM: its delta, writable, scratch, 4096-byte blocks, and
/// whether it keeps versions.
pub fn scratch_data_disk(delta: &HostPath, shape: ScratchShape, keeps_versions: bool) -> DataDisk {
    DataDisk {
        path: delta.clone(),
        size_bytes: shape.size_bytes(),
        read_only: false,
        scratch: true,
        keeps_versions,
        block_size: BlockSize::B4096,
    }
}

/// Makes an empty filesystem on a base file.
pub trait BaseFormatter: Send + Sync + fmt::Debug {
    /// Formats `file` (sparse, of the shape's size) as `fs` with 4096-byte blocks; an error
    /// carries the formatter's reason.
    fn format(&self, fs: ScratchFs, file: &Path) -> std::result::Result<(), String>;
}

/// The host's `mkfs`: ext4 leaves its inode tables and journal unwritten (the guest mounts it
/// with `noinit_itable`); neither discards, so the base stays sparse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MkfsFormatter {
    pub mkfs_ext4: PathBuf,
    pub mkfs_xfs: PathBuf,
}

impl Default for MkfsFormatter {
    fn default() -> Self {
        MkfsFormatter {
            mkfs_ext4: PathBuf::from("/sbin/mkfs.ext4"),
            mkfs_xfs: PathBuf::from("/sbin/mkfs.xfs"),
        }
    }
}

impl MkfsFormatter {
    /// The program and arguments that format `file` as `fs`.
    pub fn command(&self, fs: ScratchFs, file: &Path) -> (PathBuf, Vec<String>) {
        let mut args: Vec<String> = match fs {
            ScratchFs::Ext4 => [
                "-q",
                "-F",
                "-b",
                "4096",
                "-E",
                "lazy_itable_init=1,lazy_journal_init=1,nodiscard",
            ]
            .map(String::from)
            .to_vec(),
            ScratchFs::Xfs => ["-q", "-f", "-b", "size=4096", "-K"]
                .map(String::from)
                .to_vec(),
        };
        args.push(file.display().to_string());
        let program = match fs {
            ScratchFs::Ext4 => self.mkfs_ext4.clone(),
            ScratchFs::Xfs => self.mkfs_xfs.clone(),
        };
        (program, args)
    }
}

impl BaseFormatter for MkfsFormatter {
    fn format(&self, fs: ScratchFs, file: &Path) -> std::result::Result<(), String> {
        let (program, args) = self.command(fs, file);
        let output = Command::new(&program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| format!("cannot run {}: {error}", program.display()))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        let start = stderr.len().saturating_sub(MAX_FORMAT_REASON_BYTES);
        let tail = stderr.get(start..).unwrap_or(stderr);
        Err(format!("{} {}: {tail}", program.display(), output.status))
    }
}

/// The per-sandbox delta of a scratch disk over its base.
pub trait ScratchDeltas: Send + Sync + fmt::Debug {
    /// Makes a fresh delta at `delta` over `base` (a file of `size_bytes`), replacing what a
    /// replayed start left there.
    fn create(&self, base: &HostPath, size_bytes: u64, delta: &HostPath) -> io::Result<()>;

    /// Removes a delta; one already gone is removed.
    fn remove(&self, delta: &HostPath) -> io::Result<()>;
}

/// Deltas as empty sparse files of the size: the disks of a backend whose guest mounts no
/// scratch disk (the simulated backend). A backend whose guest does links the copy-on-write
/// engine's deltas instead.
#[derive(Clone, Copy, Debug, Default)]
pub struct SparseDeltas;

impl ScratchDeltas for SparseDeltas {
    fn create(&self, _base: &HostPath, size_bytes: u64, delta: &HostPath) -> io::Result<()> {
        if let Some(parent) = delta.as_path().parent() {
            fs::create_dir_all(parent)?;
        }
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(delta.as_path())?;
        file.set_len(size_bytes)
    }

    fn remove(&self, delta: &HostPath) -> io::Result<()> {
        match fs::remove_file(delta.as_path()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// The scratch bases of a node, in `scratch-bases/` of its first data directory. The node
/// claims the directory per host incarnation, so a lock of the shape in this process is the
/// only lock a build needs.
#[derive(Debug)]
pub struct ScratchBases {
    dir: HostPath,
    formatter: Arc<dyn BaseFormatter>,
    locks: Mutex<HashMap<ScratchShape, Arc<Mutex<()>>>>,
    handed_out: Mutex<HashMap<ScratchShape, Instant>>,
}

impl ScratchBases {
    /// The bases in `dir`, formatted by `formatter`.
    pub fn new(dir: HostPath, formatter: Arc<dyn BaseFormatter>) -> Self {
        ScratchBases {
            dir,
            formatter,
            locks: Mutex::new(HashMap::new()),
            handed_out: Mutex::new(HashMap::new()),
        }
    }

    /// The directory of the bases.
    pub fn dir(&self) -> &HostPath {
        &self.dir
    }

    /// The path of a shape's base.
    pub fn path(&self, shape: ScratchShape) -> Result<HostPath> {
        self.dir.join(&shape.base_name()).context(DescriptionSnafu {
            what: "a scratch base's path",
        })
    }

    fn lock(&self, shape: ScratchShape) -> Arc<Mutex<()>> {
        Arc::clone(self.locks.lock().entry(shape).or_default())
    }

    /// The base of `shape`, built once: a sparse file of the size formatted with 4096-byte
    /// blocks, made read-only and renamed into place without a sync.
    pub fn base(&self, shape: ScratchShape) -> Result<Endpoint> {
        let path = self.path(shape)?;
        let lock = self.lock(shape);
        let _guard = lock.lock();
        if let Ok(endpoint) = prove_scratch_base(&path, shape.size_bytes()) {
            self.handed_out.lock().insert(shape, Instant::now());
            return Ok(endpoint);
        }
        self.build(shape, &path)?;
        let endpoint = prove_scratch_base(&path, shape.size_bytes())?;
        self.handed_out.lock().insert(shape, Instant::now());
        Ok(endpoint)
    }

    fn build(&self, shape: ScratchShape, path: &HostPath) -> Result<()> {
        let io = |what: &str| IoSnafu {
            what: format!("{what} the scratch base {shape}"),
        };
        fs::create_dir_all(self.dir.as_path()).context(io("make the directory of"))?;
        let building = self
            .dir
            .as_path()
            .join(format!(".{}.building", shape.base_name()));
        remove_if_present(&building).context(io("clear the leftover build of"))?;
        // A file a failed build or another layout left, of the wrong size or mode.
        remove_if_present(path.as_path()).context(io("clear the stale file of"))?;
        let file = fs::File::create(&building).context(io("create"))?;
        file.set_len(shape.size_bytes()).context(io("size"))?;
        drop(file);
        if let Err(reason) = self.formatter.format(shape.fs(), &building) {
            let _ = fs::remove_file(&building);
            return ScratchBaseSnafu {
                shape: shape.to_string(),
                reason,
            }
            .fail();
        }
        fs::set_permissions(&building, fs::Permissions::from_mode(0o444))
            .context(io("make read-only"))?;
        fs::rename(&building, path.as_path()).context(io("publish"))?;
        tracing::info!(%shape, base = %path, "built a scratch base");
        Ok(())
    }

    /// The disk guard's eviction: removes each base no sandbox or template uses (`in_use`) and
    /// not handed out within [`BASE_EVICTION_GRACE`] of `now`. One that a second hard link names
    /// stays: a disk's versions stand on it, and its bytes would stay with them.
    pub fn evict_unused(
        &self,
        in_use: &dyn Fn(ScratchShape) -> bool,
        now: Instant,
    ) -> Result<EvictedBases> {
        let entries = match fs::read_dir(self.dir.as_path()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(EvictedBases::default());
            }
            Err(error) => {
                return Err(error).context(IoSnafu {
                    what: "list the scratch bases",
                });
            }
        };
        let mut shapes: Vec<ScratchShape> = entries
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| ScratchShape::from_base_name(entry.file_name().to_str()?))
            .collect();
        shapes.sort();
        let mut evicted = EvictedBases::default();
        for shape in shapes {
            if in_use(shape) {
                continue;
            }
            let lock = self.lock(shape);
            let _guard = lock.lock();
            let recent = self
                .handed_out
                .lock()
                .get(&shape)
                .is_some_and(|at| now.saturating_duration_since(*at) < BASE_EVICTION_GRACE);
            if recent {
                continue;
            }
            let path = self.path(shape)?;
            let Ok(meta) = fs::symlink_metadata(path.as_path()) else {
                continue;
            };
            if meta.nlink() > 1 {
                continue;
            }
            remove_if_present(path.as_path()).context(IoSnafu {
                what: format!("evict the scratch base {shape}"),
            })?;
            self.handed_out.lock().remove(&shape);
            evicted.bases.push(shape);
            evicted.bytes = evicted
                .bytes
                .saturating_add(meta.blocks().saturating_mul(512));
        }
        Ok(evicted)
    }

    fn shape(session: &SessionRecord) -> std::result::Result<ScratchShape, BoxError> {
        match &session.identity {
            SessionIdentity::ScratchBase { shape } => Ok(*shape),
            _ => Err(BoxError::new(wrong_kind(
                session,
                MountSessionKind::ScratchBase,
            ))),
        }
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

impl Provider for ScratchBases {
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        self.base(Self::shape(request.session)?)
            .map_err(BoxError::new)
    }

    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, BoxError> {
        let shape = Self::shape(session)?;
        let path = self.path(shape).map_err(BoxError::new)?;
        Ok(match prove_scratch_base(&path, shape.size_bytes()) {
            Ok(endpoint) => AcquireDisposition::Applied(endpoint),
            Err(_) => AcquireDisposition::NotApplied,
        })
    }

    fn probe(&self, session: &SessionRecord) -> std::result::Result<Health, BoxError> {
        let shape = Self::shape(session)?;
        let path = self.path(shape).map_err(BoxError::new)?;
        Ok(match prove_scratch_base(&path, shape.size_bytes()) {
            Ok(_) => Health::Healthy,
            Err(_) if !path.as_path().exists() => Health::Missing,
            Err(_) => Health::Stale,
        })
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        self.acquire(request)
    }

    /// The base stays: the disk guard evicts it once unused.
    fn release(
        &self,
        _session: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<Release, BoxError> {
        Ok(Release::Done)
    }
}

/// A capture, as its scratch disks see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScratchCapture {
    /// A memory pause with archive target `none` and no move.
    LocalMemoryPause,
    /// An archived pause, or a move.
    ArchivedPauseOrMove,
    /// A pause to the disk alone: its resume is a boot.
    DiskOnlyPause,
    /// The capture of a fork source.
    ForkSource,
}

/// What the guest does with its scratch disks around a capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScratchGuestStep {
    /// Holds them mounted: the snapshot takes each file.
    HoldMounted,
    /// Unmounts each strictly before the stop.
    UnmountBeforeStop,
    /// Unmounts each strictly before the freeze.
    UnmountBeforeFreeze,
    /// Unmounts each strictly before the stop and mounts each again after.
    UnmountAndRemount,
}

/// A capture's fate for the scratch disks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScratchFate {
    /// Whether the checkpoint keeps the disks: then it restores only on this node.
    pub kept: bool,
    pub guest: ScratchGuestStep,
}

impl ScratchCapture {
    /// The capture's fate for the disks.
    pub const fn fate(self) -> ScratchFate {
        match self {
            ScratchCapture::LocalMemoryPause => ScratchFate {
                kept: true,
                guest: ScratchGuestStep::HoldMounted,
            },
            ScratchCapture::ArchivedPauseOrMove => ScratchFate {
                kept: false,
                guest: ScratchGuestStep::UnmountBeforeStop,
            },
            ScratchCapture::DiskOnlyPause => ScratchFate {
                kept: false,
                guest: ScratchGuestStep::UnmountBeforeFreeze,
            },
            ScratchCapture::ForkSource => ScratchFate {
                kept: false,
                guest: ScratchGuestStep::UnmountAndRemount,
            },
        }
    }
}

/// The bytes a start's scratch disks charge to the guest volume: while the guest runs, and
/// while paused only where its checkpoint keeps them.
pub fn charged_bytes(admitted_bytes: u64, running: bool, checkpoint_keeps: bool) -> u64 {
    if running || checkpoint_keeps {
        admitted_bytes
    } else {
        0
    }
}

/// Refuses a template published from the memory of a sandbox with a scratch disk.
pub fn check_template_from_memory(set: &MountSet) -> Result<()> {
    if set.scratch().next().is_some() {
        return unsupported(
            "a template publication",
            "no template is published from the memory of a sandbox with a scratch disk",
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "scratch.test.rs"]
mod tests;
