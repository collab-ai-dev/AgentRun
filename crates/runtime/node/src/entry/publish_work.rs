//! The work of a template publication on the disk: the directory `publications/<operation>/` of
//! the node's data directory, which holds the publication's streams and images and the record of
//! what is done. It stands until the publication's outcome is journaled, so a control process that
//! starts again goes on where the last one stopped when the cell asks for the same operation:
//!
//! - the cut is made once: its pin names the directory as its owner, and stays as long;
//! - the streams of the change are whole once the record says so, and the cut is let go then;
//! - an object's copy is on record before its upload, so an upload that runs again stores the same
//!   copy. The images are built again: the same streams give the same images, so the same objects;
//! - the images' outcome is kept while the version's startup checkpoint is made.
//!
//! The record is written beside itself and renamed into place, and never synced: a host that
//! starts again ended the sandboxes and every cut, and the record of another incarnation of the
//! node counts as none. The process that works holds the directory's lock.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentrun_domain::Size;
use agentrun_error::BoxError;
use agentrun_identity::{CopyId, InstanceId, OperationId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_vmm_driver::Driver;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::entry::publish_template::{LayerPlan, TemplateOrder};
use crate::error::{ChainSnafu, EngineError, Result};

/// The directory of the publications' work in the data directory.
const WORKS: &str = "publications";
/// The record of what is done.
const DONE: &str = "done.json";
/// The copies of the objects, each on record before its upload.
const COPIES: &str = "copies.json";
/// What the working process holds locked.
const LOCK: &str = ".lock";

/// How long after its last step the work of a publication stays that nobody asks for again: more
/// than a publication may take.
const KEPT: Duration = Duration::from_secs(2 * 3_600);

/// The cut that a publication made, and what its pin keeps of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MadeCut {
    /// What the encode reads.
    pub plan: LayerPlan,
    /// The disk's size.
    pub size: u64,
    /// The execution generation of the run that was cut.
    pub generation: u64,
    /// The descriptor in the pin of the served device that the encode reads; none reads a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

/// What a publication has done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Done {
    sandbox: SandboxId,
    /// The digest of what was asked.
    digest: String,
    version: String,
    /// The node's incarnation, which a start of the host ends.
    instance: InstanceId,
    /// The sandbox's size, which the version's startup build takes.
    size: Size,
    /// The cut, until its streams are whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<MadeCut>,
    /// The disk's size, once the streams of the change are whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streams_of: Option<u64>,
    /// The version's images, once all are stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<internal::NodeTemplatePublished>,
}

/// The copy of an object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Copy {
    copy: String,
    stored: bool,
}

/// A publication's directory, held by the process that works in it.
#[derive(Debug)]
pub(crate) struct Work {
    dir: PathBuf,
    operation: OperationId,
    pub(crate) done: Done,
    _lock: File,
}

fn io<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> EngineError + 'a {
    move |error| EngineError::Io {
        what,
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    }
}

/// The name of the pin of the cut of `operation`.
pub(crate) fn pin_name(operation: OperationId) -> String {
    format!("publish-{operation}")
}

fn dir_of<D: Driver + 'static>(core: &Core<D>, operation: OperationId) -> PathBuf {
    core.settings
        .data_dir
        .join(WORKS)
        .join(operation.to_string())
}

/// What the file at `path` records; none where there is none that reads.
fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|error| EngineError::Record {
        what: "a publication's work",
        error,
        location: snafu::location!(),
    })?;
    let staged = path.with_extension("new");
    fs::write(&staged, bytes).map_err(io("record a publication's work", &staged))?;
    fs::rename(&staged, path).map_err(io("record a publication's work", path))
}

/// Takes the lock of the work in `dir`; none where another holds it.
fn lock(dir: &Path) -> std::io::Result<Option<File>> {
    use rustix::fs::{FlockOperation, flock};
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))?;
    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Lets go of the pin of `operation`, in whichever data directory it is.
fn release_pin<D: Driver + 'static>(core: &Core<D>, operation: OperationId) -> Result<()> {
    let name = pin_name(operation);
    for root in core.shards.roots() {
        let released = agentrun_chains::Pin::open(root, &name)
            .and_then(|pin| pin.map_or(Ok(()), agentrun_chains::Pin::release));
        released.context(ChainSnafu {
            what: "release a publication's pin",
        })?;
    }
    Ok(())
}

/// Removes the work in `dir` and the pin of `operation`. The pin goes first: the directory is
/// its owner. What does not go is left to the lifecycle sweep.
fn remove<D: Driver + 'static>(core: &Core<D>, operation: OperationId, dir: &Path) {
    let removed = release_pin(core, operation).map_err(BoxError::new);
    let removed = removed.and_then(|()| match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(BoxError::new(io("remove a publication's work", dir)(error)))
        }
        _ => Ok(()),
    });
    if let Err(error) = removed {
        tracing::warn!(%operation, %error, "a publication's work stays; the lifecycle sweep removes it");
    }
}

impl Work {
    /// The work of `order`, whose sandbox has `size`: what an earlier process left of the same
    /// order, or nothing done yet. Refused, retryable, while another holds it.
    pub(crate) fn take<D: Driver + 'static>(
        core: &Core<D>,
        order: &TemplateOrder,
        size: impl FnOnce() -> Result<Size>,
    ) -> Result<Self> {
        let operation = order.mutation.operation_id;
        let dir = dir_of(core, operation);
        fs::create_dir_all(&dir).map_err(io("create a publication's directory", &dir))?;
        let locked = lock(&dir).map_err(io("lock a publication's work", &dir))?;
        let Some(lock) = locked else {
            return Err(EngineError::refused(agentrun_launch::Refusal::capacity(
                "the publication runs already",
            )));
        };
        let (digest, version) = (order.mutation.digest.to_string(), order.version.to_string());
        let instance = core.identity.instance();
        let left = read::<Done>(&dir.join(DONE)).filter(|done| {
            done.sandbox == order.sandbox
                && done.digest == digest
                && done.version == version
                && done.instance == instance
        });
        let again = left.is_some();
        let done = match left {
            Some(done) => done,
            None => match size() {
                Ok(size) => Done {
                    sandbox: order.sandbox,
                    digest,
                    version,
                    instance,
                    size,
                    cut: None,
                    streams_of: None,
                    published: None,
                },
                Err(error) => {
                    remove(core, operation, &dir);
                    return Err(error);
                }
            },
        };
        let work = Work {
            dir,
            operation,
            done,
            _lock: lock,
        };
        if again {
            tracing::info!(
                sandbox = %order.sandbox,
                %operation,
                cut = work.done.cut.is_some(),
                streams = work.done.streams_of.is_some(),
                images = work.done.published.is_some(),
                "a template publication goes on where its node stopped"
            );
        } else {
            let _ = fs::remove_file(work.dir.join(COPIES));
            work.save()?;
        }
        Ok(work)
    }

    /// The publication's directory.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    fn save(&self) -> Result<()> {
        write(&self.dir.join(DONE), &self.done)
    }

    /// The cut is made, and pinned.
    pub(crate) fn cut(&mut self, cut: MadeCut) -> Result<()> {
        self.done.cut = Some(cut);
        self.save()
    }

    /// The streams of the change, of a disk of `size`, are whole.
    pub(crate) fn encoded(&mut self, size: u64) -> Result<()> {
        self.done.streams_of = Some(size);
        self.done.cut = None;
        self.save()
    }

    /// The version's images are stored. Nothing but the record is needed from here on.
    pub(crate) fn published(&mut self, published: &internal::NodeTemplatePublished) -> Result<()> {
        self.done.published = Some(published.clone());
        self.save()?;
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name == DONE || name == LOCK {
                continue;
            }
            let path = entry.path();
            let removed = match entry.file_type() {
                Ok(kind) if kind.is_dir() => fs::remove_dir_all(&path),
                _ => fs::remove_file(&path),
            };
            if let Err(error) = removed {
                tracing::debug!(path = %path.display(), %error, "a publication's file stays until its outcome is journaled");
            }
        }
        Ok(())
    }

    /// A new, empty directory `name` in the publication's.
    pub(crate) fn fresh_dir(&self, name: &str) -> Result<PathBuf> {
        let dir = self.dir.join(name);
        match fs::remove_dir_all(&dir) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(io("empty a publication's directory", &dir)(error));
            }
            _ => {}
        }
        fs::create_dir(&dir).map_err(io("create a publication's directory", &dir))?;
        Ok(dir)
    }

    /// The path of the file `name` in the publication's directory, where none is.
    pub(crate) fn fresh_file(&self, name: &str) -> Result<PathBuf> {
        let path = self.dir.join(name);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(io("remove a publication's file", &path)(error))
            }
            _ => Ok(path),
        }
    }

    /// Lets go of the cut's pin: one that a process left before it recorded its cut, or one whose
    /// streams are whole.
    pub(crate) fn release_pin<D: Driver + 'static>(&self, core: &Core<D>) -> Result<()> {
        release_pin(core, self.operation)
    }

    /// Ends the work: nobody goes on with it.
    pub(crate) fn end<D: Driver + 'static>(self, core: &Core<D>) {
        remove(core, self.operation, &self.dir);
    }

    /// The copies of the objects that the publication uploads.
    pub(crate) fn copies(&self) -> Copies {
        Copies::at(self.dir.join(COPIES))
    }
}

/// The copies of the objects that a publication uploads, each on record before its upload.
#[derive(Debug)]
pub(crate) struct Copies {
    path: PathBuf,
    copies: BTreeMap<String, Copy>,
}

impl Copies {
    /// The copies on record at `path`, none where there is no record.
    pub(crate) fn at(path: PathBuf) -> Self {
        Copies {
            copies: read(&path).unwrap_or_default(),
            path,
        }
    }

    /// The copy that the object `name` is uploaded as, and whether it is stored already. It is on
    /// record when this answers.
    pub(crate) fn of(&mut self, name: &str) -> Result<(String, bool)> {
        if let Some(known) = self.copies.get(name) {
            return Ok((known.copy.clone(), known.stored));
        }
        let copy = CopyId::new_v7().to_string();
        let minted = Copy {
            copy: copy.clone(),
            stored: false,
        };
        self.copies.insert(name.to_owned(), minted);
        write(&self.path, &self.copies)?;
        Ok((copy, false))
    }

    /// The copy of the object `name` is stored.
    pub(crate) fn stored(&mut self, name: &str) -> Result<()> {
        if let Some(known) = self.copies.get_mut(name) {
            known.stored = true;
        }
        write(&self.path, &self.copies)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The size of the sandbox that the publication `operation` is of: as its work has it, where
    /// it is under way, since the sandbox may have ended after its cut; else the sandbox's.
    pub fn publication_size(&self, sandbox: SandboxId, operation: OperationId) -> Result<Size> {
        let core = &self.core;
        let done = read::<Done>(&dir_of(core, operation).join(DONE));
        let known = done
            .filter(|done| done.sandbox == sandbox && done.instance == core.identity.instance());
        match known {
            Some(done) => Ok(done.size),
            None => Ok(self.get(sandbox)?.entry().record.size),
        }
    }

    /// Removes the work of the publication `operation`, whose outcome is known: nobody asks for it
    /// again.
    pub fn forget_publication(&self, operation: OperationId) {
        let dir = dir_of(&self.core, operation);
        if dir.exists() {
            remove(&self.core, operation, &dir);
        }
    }

    /// Removes the work of each publication that nobody goes on with: its outcome is journaled, it
    /// is of an earlier incarnation of the node, or nobody asked for it since [`KEPT`].
    pub(crate) fn sweep_publications(&self) {
        let core = &self.core;
        let works = core.settings.data_dir.join(WORKS);
        for entry in fs::read_dir(&works).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Ok(operation) = OperationId::parse(&name.to_string_lossy()) else {
                continue;
            };
            let dir = entry.path();
            // Who works in it holds its lock.
            let Ok(Some(_lock)) = lock(&dir) else {
                continue;
            };
            let done = read::<Done>(&dir.join(DONE));
            let is_over = done.is_some_and(|done| {
                let journal = core.store.shard_for(&done.sandbox).journal();
                done.instance != core.identity.instance()
                    || journal.get(&operation).is_ok_and(|entry| entry.is_some())
            });
            let touched = [dir.join(DONE), dir.clone()]
                .iter()
                .find_map(|path| fs::metadata(path).and_then(|meta| meta.modified()).ok());
            let is_old = touched
                .and_then(|at| SystemTime::now().duration_since(at).ok())
                .is_some_and(|age| age > KEPT);
            if is_over || is_old {
                tracing::info!(%operation, "the work of a publication that ended is removed");
                remove(core, operation, &dir);
            }
        }
    }
}

#[cfg(test)]
#[path = "publish_work.test.rs"]
mod tests;
