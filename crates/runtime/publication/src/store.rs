//! The publication store: laid-out closures under `published/`, and the objects a publication
//! stores under `published/objects/<name>`.
//!
//! - A closure is laid out by copying the checkpoint directory's data extents into
//!   `published/.<artifact>.<operation>.staging/`, then one rename makes it
//!   `published/<artifact>/`. A retried step that finds that directory answers from it and never
//!   reads the source again.
//! - An object goes in by a hard link; a link that fails for any reason but an existing name
//!   falls back to a copy checked at its size. A name found at another size before the link is
//!   moved aside as torn and published again; a name that appears at another size while this
//!   node links refuses the step. The store holds an object where a regular file of its size
//!   stands under its name.
//! - The canonical root a publication stored is kept under `published/roots/<digest>`, where the
//!   node's range provider finds roots, and `published/<artifact>.root` names its digest; the
//!   artifact's release takes both.
//! - Nothing here syncs: a retried step redoes what a crash lost.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agentrun_artifact_format::{ChainObject, ObjectName, SizedObject, root_name};
use agentrun_block_sys::ExtentCopy;
use agentrun_identity::{ArtifactId, ObjectDigest, OperationId, Uuid};
use agentrun_layer_codec::{ByteSource, FramePool, ZFileEncoder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use snafu::ResultExt;

use crate::error::{
    CopySnafu, EncodeSnafu, GoneSnafu, IoSnafu, ReadSnafu, Result, SourceError, TornSnafu, changed,
};
use crate::metrics::METRICS;
use crate::record::{AnyCompressor, LayoutEntry};
use crate::stop::Stop;

/// The directory of a store's objects.
pub const OBJECTS_DIR: &str = "objects";
/// The directory of the canonical roots the node keeps for its peers.
pub const ROOTS_DIR: &str = "roots";
/// The directory of objects in the making and of torn names moved aside.
const STAGING_DIR: &str = ".staging";
/// The directory, beside the objects, of the notes of new layers: an empty file for each layer
/// that an encode named and that no index entry names yet.
const NEW_LAYERS_DIR: &str = ".new-layers";

/// How an object reached the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    /// A hard link of the source.
    Linked,
    /// A copy of the source, checked at its size.
    Copied,
    /// The store held it already.
    Present,
}

/// An object the store holds for a publication.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredObject {
    /// Its name.
    #[serde(with = "crate::record::object_name_text")]
    pub name: ObjectName,
    /// Its size.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
}

impl StoredObject {
    /// The object named with its size, as a root names it.
    pub fn sized(&self) -> SizedObject {
        SizedObject {
            name: self.name,
            size: self.size,
        }
    }

    /// The object as a chain document names it.
    pub fn chain_object(&self) -> ChainObject {
        ChainObject {
            media_type: self.media_type.clone(),
            name: self.name,
            size: self.size,
        }
    }
}

/// A laid-out closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaidOut {
    /// `published/<artifact>/`.
    pub dir: PathBuf,
    /// Whether an earlier attempt laid it out.
    pub reused: bool,
    /// The bytes of data extents this attempt copied.
    pub copied_bytes: u64,
}

/// The publication store of one artifact root.
#[derive(Clone, Debug)]
pub struct PublicationStore {
    root: PathBuf,
    /// The threads that compress the frames of what is encoded into the store; none leaves each
    /// frame to who encodes.
    frames: Option<Arc<FramePool>>,
}

/// The file name of the record of what `encode` made of `artifact`'s closure.
pub(crate) fn encoded_name(artifact: &ArtifactId) -> String {
    format!("{artifact}.encoded.json")
}

impl PublicationStore {
    /// Opens the store at `root` (`<artifact root>/published`), making its directories.
    pub fn open(root: &Path) -> Result<Self> {
        let store = PublicationStore::at(root);
        store.make_dirs()?;
        Ok(store)
    }

    /// The store at `root`, whose directories its user makes ([`Self::make_dirs`]).
    pub fn at(root: &Path) -> Self {
        PublicationStore {
            root: root.to_path_buf(),
            frames: None,
        }
    }

    /// Makes the store's directories where they are not there.
    pub fn make_dirs(&self) -> Result<()> {
        for dir in [
            self.root.clone(),
            self.objects(),
            self.staging(),
            self.roots(),
        ] {
            fs::create_dir_all(&dir).context(IoSnafu {
                op: "make the directory",
                path: &dir,
            })?;
        }
        Ok(())
    }

    /// The same store for encodes that a stopped guest waits for: the threads of `frames` compress
    /// what they write. The objects are the same bytes.
    #[must_use]
    pub fn compressing_on(&self, frames: &Arc<FramePool>) -> Self {
        PublicationStore {
            root: self.root.clone(),
            frames: Some(Arc::clone(frames)),
        }
    }

    /// A ZFile of `block_size` blocks into `sink`, compressed by `compressor` or, where the store
    /// has threads for it, by them.
    pub(crate) fn zfile<W: Write>(
        &self,
        sink: W,
        block_size: u32,
        compressor: AnyCompressor,
    ) -> agentrun_layer_codec::Result<ZFileEncoder<W, AnyCompressor>> {
        let zfile = ZFileEncoder::with_compressor(sink, block_size, compressor, u64::MAX)?;
        match &self.frames {
            Some(frames) => zfile.on_pool(frames),
            None => Ok(zfile),
        }
    }

    /// The store's root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The directory of objects.
    pub fn objects(&self) -> PathBuf {
        self.root.join(OBJECTS_DIR)
    }

    fn staging(&self) -> PathBuf {
        self.objects().join(STAGING_DIR)
    }

    /// The directory of kept roots, each named by its digest.
    pub fn roots(&self) -> PathBuf {
        self.root.join(ROOTS_DIR)
    }

    /// Where the store keeps the root `digest`.
    pub fn root_path(&self, digest: &ObjectDigest) -> PathBuf {
        self.roots().join(digest.to_string())
    }

    fn root_record(&self, artifact: &ArtifactId) -> PathBuf {
        self.root.join(format!("{artifact}.root"))
    }

    /// Keeps `bytes`, the canonical root of `artifact`, where the node's range provider finds
    /// roots, and answers its digest. A root kept for the artifact before under another digest
    /// goes.
    pub fn keep_root(&self, artifact: &ArtifactId, bytes: &[u8]) -> Result<ObjectDigest> {
        let digest = root_name(bytes);
        let before = self.kept_root(artifact);
        write_whole(&self.root_path(&digest), bytes)?;
        write_whole(&self.root_record(artifact), digest.to_string().as_bytes())?;
        if let Some(before) = before
            && before != digest
        {
            remove_if_present(&self.root_path(&before))?;
        }
        Ok(digest)
    }

    /// The digest of the root kept for `artifact`, if one is.
    pub fn kept_root(&self, artifact: &ArtifactId) -> Option<ObjectDigest> {
        let text = fs::read_to_string(self.root_record(artifact)).ok()?;
        ObjectDigest::parse(text.trim()).ok()
    }

    fn new_layers_dir(&self) -> PathBuf {
        self.objects().join(NEW_LAYERS_DIR)
    }

    /// Notes that an encode is about to name the layer `name`: until the layer's index entry
    /// names it too, an encode that ends here leaves an object that only this note tells of.
    pub(crate) fn note_new_layer(&self, name: &ObjectName) -> Result<()> {
        let dir = self.new_layers_dir();
        fs::create_dir_all(&dir).context(IoSnafu {
            op: "make the directory",
            path: &dir,
        })?;
        let path = dir.join(name.to_string());
        File::create(&path).map(drop).context(IoSnafu {
            op: "note the new layer",
            path,
        })
    }

    /// Takes the note of the layer `name` away: something names the layer now.
    pub fn forget_new_layer(&self, name: &ObjectName) -> Result<()> {
        remove_if_present(&self.new_layers_dir().join(name.to_string()))
    }

    /// The layers that an encode named and whose notes stand: with no encoder at work
    /// ([`PublicationStore::reclaiming`]), those that encodes left on their way.
    pub fn new_layers(&self) -> Result<Vec<ObjectName>> {
        let dir = self.new_layers_dir();
        let listed = |error| {
            Err(error).context(IoSnafu {
                op: "list",
                path: &dir,
            })
        };
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return listed(error),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => return listed(error),
            };
            let name = entry.file_name();
            names.extend(name.to_str().and_then(|name| ObjectName::parse(name).ok()));
        }
        Ok(names)
    }

    /// Where the store holds `name`.
    pub fn object_path(&self, name: &ObjectName) -> PathBuf {
        self.objects().join(name.to_string())
    }

    /// Whether the store holds `name` at `size`.
    pub fn holds(&self, name: &ObjectName, size: u64) -> bool {
        fs::symlink_metadata(self.object_path(name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == size)
    }

    /// Holds the activity lock shared, as a disk encoder does across its encode and the commit of
    /// what it encoded: none while reclamation holds it.
    pub fn encoding(&self) -> Result<Option<Activity>> {
        self.activity(true)
    }

    /// As [`encoding`](Self::encoding), waiting up to `wait` for a reclamation to end; an error
    /// once `stop` is raised.
    pub fn encoding_within(&self, wait: Duration, stop: &Stop) -> Result<Option<Activity>> {
        let until = Instant::now() + wait;
        loop {
            if let Some(activity) = self.encoding()? {
                return Ok(Some(activity));
            }
            stop.check()?;
            if Instant::now() >= until {
                return Ok(None);
            }
            std::thread::sleep(RECLAIM_LOOK);
        }
    }

    /// Holds the activity lock exclusive, as reclamation does: none while an encoder holds it.
    pub fn reclaiming(&self) -> Result<Option<Activity>> {
        self.activity(false)
    }

    fn activity(&self, shared: bool) -> Result<Option<Activity>> {
        let path = self.root.join(ACTIVITY_LOCK);
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .context(IoSnafu {
                op: "open the activity lock",
                path: &path,
            })?;
        let held = if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        match held {
            Ok(()) => Ok(Some(Activity { _file: file })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(error).context(IoSnafu {
                op: "take the activity lock",
                path: &path,
            }),
        }
    }

    /// The laid-out closure of `artifact`.
    pub fn closure_dir(&self, artifact: &ArtifactId) -> PathBuf {
        self.root.join(artifact.to_string())
    }

    /// The record of what `encode` made of `artifact`'s closure.
    pub fn encoded_path(&self, artifact: &ArtifactId) -> PathBuf {
        self.root.join(encoded_name(artifact))
    }

    fn staging_closure(&self, artifact: &ArtifactId, operation: &OperationId) -> PathBuf {
        self.root.join(format!(".{artifact}.{operation}.staging"))
    }

    /// Lays out `artifact`'s closure from `source`, checking it against the seal's `layout`
    /// before anything is copied, and the copy after. `chained` names the files that a chain
    /// stands for: the encode reads the chain where it lies and nobody reads the file, which may
    /// be a whole disk, so it is not copied.
    pub fn lay_out(
        &self,
        artifact: &ArtifactId,
        operation: &OperationId,
        source: &Path,
        layout: &[LayoutEntry],
        chained: &[&str],
    ) -> Result<LaidOut> {
        let dir = self.closure_dir(artifact);
        // An attempt with another plan may have left out a file that this one reads.
        let lacks = dir.is_dir()
            && layout.iter().any(|entry| {
                !chained.contains(&entry.name.as_str())
                    && fs::symlink_metadata(dir.join(&entry.name))
                        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            });
        if dir.is_dir() && !lacks {
            compare_laid_out(&dir, layout, chained)?;
            return Ok(LaidOut {
                dir,
                reused: true,
                copied_bytes: 0,
            });
        }
        if !source.is_dir() {
            return GoneSnafu {
                what: format!("the checkpoint directory {}", source.display()),
            }
            .fail();
        }
        compare_layout(source, layout)?;
        let staging = self.staging_closure(artifact, operation);
        if staging.exists() {
            fs::remove_dir_all(&staging).context(IoSnafu {
                op: "remove the stale staging directory",
                path: &staging,
            })?;
        }
        fs::create_dir(&staging).context(IoSnafu {
            op: "make the staging directory",
            path: &staging,
        })?;
        let mut copied_bytes = 0u64;
        let copy = ExtentCopy::new();
        let copied = |entry: &&LayoutEntry| !chained.contains(&entry.name.as_str());
        for entry in layout.iter().filter(copied) {
            let from = source.join(&entry.name);
            let to = staging.join(&entry.name);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).context(IoSnafu {
                    op: "make the directory",
                    path: parent,
                })?;
            }
            let source_file = File::open(&from).context(IoSnafu {
                op: "open",
                path: &from,
            })?;
            let target = File::options()
                .write(true)
                .create_new(true)
                .open(&to)
                .context(IoSnafu {
                    op: "create",
                    path: &to,
                })?;
            let report = copy
                .copy(&source_file, &target)
                .context(CopySnafu { path: &from })?;
            if report.length != entry.size {
                return changed(format!(
                    "{} was {} bytes when sealed and {} when copied",
                    entry.name, entry.size, report.length
                ));
            }
            copied_bytes += report.data_bytes;
        }
        compare_laid_out(&staging, layout, chained)?;
        if lacks {
            fs::remove_dir_all(&dir).context(IoSnafu {
                op: "remove the closure laid out for another plan",
                path: &dir,
            })?;
        }
        match fs::rename(&staging, &dir) {
            Ok(()) => {}
            // Another attempt laid it out meanwhile: its copy stands.
            Err(error) if dir.is_dir() => {
                tracing::warn!(%artifact, %error, "a laid-out closure appeared during the layout");
                let _ = fs::remove_dir_all(&staging);
                compare_laid_out(&dir, layout, chained)?;
            }
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "rename the laid-out closure",
                    path: &dir,
                });
            }
        }
        METRICS.laid_out_bytes_total.add(copied_bytes);
        Ok(LaidOut {
            dir,
            reused: false,
            copied_bytes,
        })
    }

    /// Puts the file `from` (`size` bytes) into the store as `name`.
    pub fn link_object(&self, name: &ObjectName, from: &Path, size: u64) -> Result<Placed> {
        let target = self.object_path(name);
        if self.clear_torn(&target, size)? {
            return Ok(Placed::Present);
        }
        match fs::hard_link(from, &target) {
            Ok(()) => {
                let length = fs::metadata(&target)
                    .context(IoSnafu {
                        op: "stat",
                        path: &target,
                    })?
                    .len();
                if length != size {
                    // The source is not the object it names.
                    let _ = fs::remove_file(&target);
                    return changed(format!(
                        "{} holds {length} bytes, not the {size} of {name}",
                        from.display()
                    ));
                }
                Ok(Placed::Linked)
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                self.existing(&target, size)
            }
            Err(error) => {
                tracing::debug!(%name, %error, "a link into the store failed; copying");
                self.copy_object(name, from, size)
            }
        }
    }

    /// Writes `bytes` into the store as `name`.
    pub fn write_object(&self, name: &ObjectName, bytes: &[u8]) -> Result<Placed> {
        let target = self.object_path(name);
        if self.clear_torn(&target, bytes.len() as u64)? {
            return Ok(Placed::Present);
        }
        let staged = self.staged_path("object");
        let outcome = (|| {
            let mut file = File::options()
                .write(true)
                .create_new(true)
                .open(&staged)
                .context(IoSnafu {
                    op: "create",
                    path: &staged,
                })?;
            file.write_all(bytes).context(IoSnafu {
                op: "write",
                path: &staged,
            })?;
            self.place(&staged, &target, bytes.len() as u64)
        })();
        let _ = fs::remove_file(&staged);
        outcome
    }

    /// A new file in the store's staging directory, for an object whose name is known once it
    /// is written; [`PublicationStore::commit`] names it.
    pub fn create_staged(&self, what: &str) -> Result<(PathBuf, File)> {
        let path = self.staged_path(what);
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .context(IoSnafu {
                op: "create",
                path: &path,
            })?;
        Ok((path, file))
    }

    /// Names the staged file at `staged` (`size` bytes) as `name`; the staged name goes either
    /// way.
    pub fn commit(&self, staged: &Path, name: &ObjectName, size: u64) -> Result<Placed> {
        let target = self.object_path(name);
        let outcome = match self.clear_torn(&target, size) {
            Ok(true) => Ok(Placed::Present),
            Ok(false) => self.place(staged, &target, size),
            Err(error) => Err(error),
        };
        let _ = fs::remove_file(staged);
        outcome
    }

    /// Links `staged` to `target`; an existing name is checked at `size`.
    fn place(&self, staged: &Path, target: &Path, size: u64) -> Result<Placed> {
        match fs::hard_link(staged, target) {
            Ok(()) => Ok(Placed::Copied),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                self.existing(target, size)
            }
            Err(error) => Err(error).context(IoSnafu {
                op: "name the object",
                path: target,
            }),
        }
    }

    fn copy_object(&self, name: &ObjectName, from: &Path, size: u64) -> Result<Placed> {
        let staged = self.staged_path("copy");
        let outcome = (|| {
            let report = ExtentCopy::new()
                .copy_to(from, &staged)
                .context(CopySnafu { path: from })?;
            if report.length != size {
                return changed(format!(
                    "{} holds {} bytes, not the {size} of {name}",
                    from.display(),
                    report.length
                ));
            }
            self.place(&staged, &self.object_path(name), size)
        })();
        let _ = fs::remove_file(&staged);
        outcome
    }

    /// A name that stands at `size` answers present; one at another size while this node
    /// links refuses the step.
    fn existing(&self, target: &Path, size: u64) -> Result<Placed> {
        let meta = fs::symlink_metadata(target).context(IoSnafu {
            op: "stat",
            path: target,
        })?;
        if meta.is_file() && meta.len() == size {
            return Ok(Placed::Present);
        }
        TornSnafu { path: target }.fail()
    }

    /// Whether the store already holds `target` at `size`; a name at another size is moved
    /// aside, with a warning.
    fn clear_torn(&self, target: &Path, size: u64) -> Result<bool> {
        let meta = match fs::symlink_metadata(target) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "stat",
                    path: target,
                });
            }
        };
        if meta.is_file() && meta.len() == size {
            return Ok(true);
        }
        tracing::warn!(
            path = %target.display(),
            found = meta.len(),
            expected = size,
            "an object of another size stands under its name"
        );
        self.move_aside(target)?;
        Ok(false)
    }

    /// Whether the object that the store holds as `name` has the bytes that a name by content
    /// says; a name its writer gave says nothing of them. One with others is moved aside.
    pub(crate) fn has_its_content(&self, name: &ObjectName) -> Result<bool> {
        let Some(digest) = name.content() else {
            return Ok(true);
        };
        let path = self.object_path(name);
        if crate::disk::hash_file(&path)? == digest {
            return Ok(true);
        }
        self.move_aside(&path)?;
        Ok(false)
    }

    /// Moves the object at `target`, which is not the one its name says, to
    /// `.staging/<name>.<uuidv7>.torn`: the next encode makes the object again.
    pub(crate) fn move_aside(&self, target: &Path) -> Result<()> {
        let file_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let aside = self
            .staging()
            .join(format!("{file_name}.{}.torn", Uuid::now_v7()));
        tracing::warn!(path = %target.display(), aside = %aside.display(), "a torn object was moved aside");
        fs::rename(target, &aside).context(IoSnafu {
            op: "move aside the torn object",
            path: target,
        })?;
        METRICS.torn_objects_total.inc();
        Ok(())
    }

    /// What a writer of the store left half made and nobody wrote to for `kept`: objects on their
    /// way, torn ones moved aside, staged records and roots, and the closures that were being laid
    /// out. Whoever removes them holds the store ([`Self::reclaiming`]).
    pub fn left_half_made(&self, kept: Duration) -> Result<Vec<PathBuf>> {
        let now = SystemTime::now();
        let mut left = Vec::new();
        let mut look = |dir: &Path, takes: fn(&str) -> bool| -> Result<()> {
            let listed = IoSnafu {
                op: "list",
                path: dir,
            };
            let entries = match fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error).context(listed),
            };
            for entry in entries {
                let entry = entry.context(listed)?;
                // One that went meanwhile is not left.
                let Ok(written) = entry.metadata().and_then(|meta| meta.modified()) else {
                    continue;
                };
                let is_old = now.duration_since(written).is_ok_and(|age| age >= kept);
                if is_old && entry.file_name().to_str().is_some_and(takes) {
                    left.push(entry.path());
                }
            }
            Ok(())
        };
        look(&self.staging(), |_| true)?;
        look(&self.roots(), |name| name.ends_with(".partial"))?;
        look(&self.root, |name| {
            name.ends_with(".partial") || name.starts_with('.') && name.ends_with(".staging")
        })?;
        Ok(left)
    }

    fn staged_path(&self, what: &str) -> PathBuf {
        self.staging()
            .join(format!("{what}.{}.partial", Uuid::now_v7()))
    }

    /// Reads the JSON record at `path`; `None` where there is none, or one that does not read.
    ///
    /// A record is renamed into place and not synced, so a power loss may leave it empty or cut
    /// short under its name. Every record says what can be found out or done again, so such a one
    /// is no record: the step runs again and writes it anew.
    pub(crate) fn read_record<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).context(IoSnafu { op: "read", path });
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(record) => Ok(Some(record)),
            Err(error) => {
                tracing::warn!(path = %path.display(), bytes = bytes.len(), %error, "a publication's record does not read: what it said is made again");
                Ok(None)
            }
        }
    }

    /// Writes the JSON record at `path` whole: a staged file renamed over it.
    pub(crate) fn write_record<T: Serialize>(path: &Path, record: &T) -> Result<()> {
        let bytes = serde_json::to_vec(record).context(EncodeSnafu)?;
        write_whole(path, &bytes)
    }

    /// Removes the laid-out closure of `artifact`, its record and its kept root; the objects
    /// stay while anything names them.
    pub fn release(&self, artifact: &ArtifactId) -> Result<()> {
        if let Some(root) = self.kept_root(artifact) {
            remove_if_present(&self.root_path(&root))?;
        }
        remove_if_present(&self.root_record(artifact))?;
        let dir = self.closure_dir(artifact);
        match fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "remove the laid-out closure",
                    path: &dir,
                });
            }
        }
        remove_if_present(&self.encoded_path(artifact))
    }
}

/// The lock file at the store's root that orders the disk encoders and reclamation: an encoder
/// holds it shared and may wait a moment for it, reclamation exclusive and never waiting.
pub const ACTIVITY_LOCK: &str = ".disk-activity.lock";

/// How long the encode of a publication waits for a reclamation of the store to end. A step that
/// fails is tried again many seconds later, and the guest of a handoff is stopped meanwhile.
pub const RECLAIM_WAIT: Duration = Duration::from_secs(10);

/// How often a waiting encoder looks at the lock.
const RECLAIM_LOOK: Duration = Duration::from_millis(5);

/// A hold of the store's activity lock; dropped, it lets the lock go.
#[derive(Debug)]
pub struct Activity {
    _file: File,
}

/// Writes `bytes` at `path` whole: a staged file beside it, renamed over it.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let staged = path.with_extension(format!("{}.partial", Uuid::now_v7()));
    let outcome = (|| {
        let mut file = File::create(&staged).context(IoSnafu {
            op: "create",
            path: &staged,
        })?;
        file.write_all(bytes).context(IoSnafu {
            op: "write",
            path: &staged,
        })?;
        fs::rename(&staged, path).context(IoSnafu { op: "rename", path })
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(&staged);
    }
    outcome
}

/// Removes `path` where it stands.
pub(crate) fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(IoSnafu { op: "remove", path }),
    }
}

/// Compares the files under `dir` with the seal's `layout`: the same names, each a regular file
/// of its sealed length. A file gone, added or of another length, a symlink or a special file
/// ends the step.
pub fn compare_layout(dir: &Path, layout: &[LayoutEntry]) -> Result<()> {
    compare_laid_out(dir, layout, &[])
}

/// [`compare_layout`], of a copy that may lack the files `chained` names.
fn compare_laid_out(dir: &Path, layout: &[LayoutEntry], chained: &[&str]) -> Result<()> {
    let mut found = BTreeSet::new();
    walk(dir, dir, &mut found)?;
    let expected: BTreeSet<&str> = layout.iter().map(|e| e.name.as_str()).collect();
    if let Some(extra) = found.iter().find(|n| !expected.contains(n.as_str())) {
        return changed(format!("{extra} was added"));
    }
    for entry in layout {
        if !found.contains(&entry.name) {
            if chained.contains(&entry.name.as_str()) {
                continue;
            }
            return changed(format!("{} is gone", entry.name));
        }
        let path = dir.join(&entry.name);
        let length = fs::symlink_metadata(&path)
            .context(IoSnafu {
                op: "stat",
                path: &path,
            })?
            .len();
        if length != entry.size {
            return changed(format!(
                "{} was {} bytes when sealed and is {length}",
                entry.name, entry.size
            ));
        }
    }
    Ok(())
}

fn walk(root: &Path, dir: &Path, found: &mut BTreeSet<String>) -> Result<()> {
    let entries = fs::read_dir(dir).context(IoSnafu {
        op: "list",
        path: dir,
    })?;
    for entry in entries {
        let entry = entry.context(IoSnafu {
            op: "list",
            path: dir,
        })?;
        let path = entry.path();
        let kind = entry.file_type().context(IoSnafu {
            op: "stat",
            path: &path,
        })?;
        let relative = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if kind.is_dir() {
            walk(root, &path, found)?;
        } else if kind.is_file() {
            found.insert(relative);
        } else {
            return changed(format!("{relative} is a symlink or a special file"));
        }
    }
    Ok(())
}

/// The key of the immutable file that `file`, opened at `path`, is:
/// `<dev>-<ino>-<len>-<mtime>.<mtime_nsec>`. The descriptor gives it: the path may name another
/// file by now.
pub(crate) fn file_key(file: &File, path: &Path) -> Result<String> {
    let meta = file.metadata().context(IoSnafu { op: "stat", path })?;
    Ok(format!(
        "{}-{}-{}-{}.{}",
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec()
    ))
}

/// A local file read through the layer codec.
#[derive(Debug)]
pub struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    /// Opens the file at `path`.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).context(IoSnafu { op: "open", path })?;
        let len = file.metadata().context(IoSnafu { op: "stat", path })?.len();
        Ok(FileSource { file, len })
    }
}

impl ByteSource for FileSource {
    type Error = SourceError;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        self.file.read_exact_at(buf, offset).context(ReadSnafu {
            offset,
            length: buf.len() as u64,
            size: self.len,
        })
    }
}

/// Hashes what is written through it, so that a file is named without being read again.
pub(crate) struct Hashed<W> {
    inner: W,
    hasher: Sha256,
    len: u64,
}

impl<W: Write> Hashed<W> {
    pub(crate) fn new(inner: W) -> Self {
        Hashed {
            inner,
            hasher: Sha256::new(),
            len: 0,
        }
    }

    /// The SHA-256 of the bytes written, and their number.
    pub(crate) fn finish(self) -> (ObjectDigest, u64) {
        let digest = ObjectDigest::from_bytes(self.hasher.finalize().into());
        (digest, self.len)
    }
}

impl<W: Write> Write for Hashed<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.len += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
