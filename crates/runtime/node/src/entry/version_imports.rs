//! The disk version that a start's data disk begins as, where the node's own files of it will
//! not do: it is durable and lies at the origin, or it lies in another data directory than the
//! one the start's root is tied to. The node then makes an import of it, one for all starts, in
//! the data directory where they land.
//!
//! Making one is a job of the node and no part of a start: a start asks what it lacks before it
//! has a row, waits for the job as long as it may, and asks again. The job goes on when every
//! start that waited has gone.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_chains::versions::{BaseIdentity, begin_import, leave_imports, remove_left_imports};
use agentrun_chains::{DeltaRoot, Hold};
use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{CopyId, DiskVersionId, ObjectDigest, SandboxId, TenantId, Uuid};
use agentrun_launch::{Refusal, RefusalCode, RefusalSubject};
use agentrun_vmm_driver::Driver;

use crate::StartSource;
use crate::engine::{Core, Engine, ObjectRead};
use crate::entry::{CreateRequest, StartOptions};
use crate::error::{EngineError, Result};
use crate::ledger::{Charge, Need};
use crate::metrics::{METRICS, VersionImportEnd};
use crate::subsystems::disk_import::DiskContent;
use crate::subsystems::{FetchPurpose, RemoteFile};
use crate::versions::imports::{import_dir_name, origin_head};
use crate::versions::{Disk, Import, ImportKey, ImportedFrom, Shared, import_kept};

/// The shortest time an import may take, and what it has for each GiB that it fetches.
const LEAST_BUDGET: Duration = Duration::from_secs(600);
const BUDGET_FOR_A_GIB: u64 = 10;

/// A version of a data disk as the origin has it, which a start brings along: what a node needs
/// that has no file of the version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DurableVersion {
    /// The version.
    pub version: DiskVersionId,
    /// The size of its disk.
    pub size_bytes: u64,
    /// The origin that has it.
    pub origin: String,
    /// The name of its chain document.
    pub document: String,
    /// The document and every layer it names.
    pub objects: Vec<DurableObject>,
}

impl DurableVersion {
    /// The size of its chain document, where its record names the document.
    pub(crate) fn document_bytes(&self) -> Option<u64> {
        (self.objects.iter())
            .find(|object| object.name == self.document)
            .map(|object| object.bytes)
    }
}

/// One object of a durable version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DurableObject {
    /// Its name.
    pub name: String,
    /// Its size.
    pub bytes: u64,
    /// Its copy at the origin; none where the origin lost it.
    pub copy: Option<CopyId>,
}

/// An import that a start waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionImport {
    key: ImportKey,
    size_bytes: u64,
    tenant: TenantId,
    from: Source,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Origin(DurableVersion),
    Node(DiskVersionId),
}

impl VersionImport {
    /// What names it: two starts that lack the same import wait for the same job.
    pub fn name(&self) -> String {
        let content = match &self.key.from {
            ImportedFrom::Origin(document) => document.clone(),
            ImportedFrom::Node(version) => version.to_string(),
        };
        format!("disk version {content} in {}", self.key.root.display())
    }

    /// The origin it is read from; none where it is copied from another data directory.
    pub fn origin(&self) -> Option<&str> {
        match &self.from {
            Source::Origin(durable) => Some(&durable.origin),
            Source::Node(_) => None,
        }
    }

    /// The time it has, whoever waits.
    pub fn budget(&self) -> Duration {
        let bytes = match &self.from {
            Source::Origin(durable) => (durable.objects.iter())
                .map(|object| object.bytes)
                .fold(0, u64::saturating_add),
            Source::Node(_) => self.size_bytes,
        };
        LEAST_BUDGET.max(Duration::from_secs(
            bytes.div_ceil(1 << 30) * BUDGET_FOR_A_GIB,
        ))
    }
}

/// What a data disk begins as here.
pub(crate) enum DataOrigin {
    /// The version in the store of its sandbox.
    Store(Shared),
    /// An import.
    Import(ImportKey),
    /// Nothing yet: this import has to be made.
    Lacks(ImportKey),
}

/// The version a data disk is to begin as.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wanted<'a> {
    pub(crate) version: DiskVersionId,
    pub(crate) size_bytes: u64,
    /// Its document at the origin, where the start brought it along.
    pub(crate) document: Option<&'a str>,
}

fn not_here(error: &EngineError) -> bool {
    error.status_code() == StatusCode::Internal(InternalCode::DiskVersionNotFound)
}

/// The refusal of a version that the origin has no longer whole, or not as its record says.
fn damaged(durable: &DurableVersion, why: impl std::fmt::Display) -> EngineError {
    EngineError::ArtifactUnavailable {
        what: format!("disk version {} at the origin: {why}", durable.version),
        location: snafu::location!(),
    }
}

pub(crate) fn another_size(version: DiskVersionId, bytes: u64) -> EngineError {
    EngineError::invalid(format!(
        "disk version {version} is of a data disk of {} GiB: a disk that begins as it has that \
         size",
        bytes >> 30
    ))
}

impl<D: Driver + 'static> Core<D> {
    fn unix_ms(&self) -> u64 {
        u64::try_from(self.now_ms()).unwrap_or(0)
    }

    fn root_at(&self, path: &Path) -> Option<&DeltaRoot> {
        self.shards.roots().find(|root| root.path() == path)
    }

    /// The delta root that a boot of the template `reference` lands in, whatever its data disk
    /// begins as: where the version `root_from` of its root lies, else where the image of its
    /// root lies. None where neither ties it.
    pub(crate) fn tied_root(
        &self,
        reference: &str,
        root_from: Option<DiskVersionId>,
    ) -> Result<Option<&DeltaRoot>> {
        if let Some(root) = root_from.and_then(|version| self.store_root(version.sandbox())) {
            return Ok(Some(root));
        }
        let tied = (self.assembly.boot_root(reference))
            .map_err(|error| Self::subsystem("start assembly", "find where a boot lands", error))?;
        Ok(tied.and_then(|path| self.root_at(&path)))
    }

    /// What a data disk of `sandbox` that is to begin as `wanted` finds here, for a boot that
    /// lands in `tied`. A version that the node has is preferred, also where a record of it came
    /// along: its own files where the boot may land beside them, else an import of them.
    pub(crate) fn data_origin(
        &self,
        sandbox: SandboxId,
        wanted: Wanted<'_>,
        tied: Option<&DeltaRoot>,
    ) -> Result<DataOrigin> {
        let now = self.unix_ms();
        let found = |key: ImportKey| match self.imports.find(&key, now) {
            Some(import) if import.size_bytes != wanted.size_bytes => {
                Err(another_size(wanted.version, import.size_bytes))
            }
            Some(_) => Ok(DataOrigin::Import(key)),
            None => Ok(DataOrigin::Lacks(key)),
        };
        let key = |from: ImportedFrom, root: &DeltaRoot| ImportKey {
            from,
            root: root.path().to_path_buf(),
        };
        match self.origin_store(sandbox, wanted.version, wanted.size_bytes) {
            Ok(store) => {
                let beside = store.lock().root().path().to_path_buf();
                match tied.filter(|root| root.path() != beside) {
                    None => Ok(DataOrigin::Store(store)),
                    Some(root) => found(key(ImportedFrom::Node(wanted.version), root)),
                }
            }
            Err(error) => {
                let document = match wanted.document {
                    Some(document) if not_here(&error) => document,
                    _ => return Err(error),
                };
                let from = || ImportedFrom::Origin(document.to_owned());
                if let Some(root) = tied {
                    return found(key(from(), root));
                }
                // Nothing ties the boot: it lands where the import is, or is to be.
                let mut roots = self.shards.roots();
                let there = roots.find(|root| self.imports.find(&key(from(), root), now).is_some());
                let room = crate::flat::DiskRoom::new(
                    std::sync::Arc::clone(&self.disk_readings) as _,
                    self.settings.disk_pressure_ppm.1,
                );
                let root = there.unwrap_or_else(|| {
                    (self.shards).for_new(document.as_bytes(), |dir| room.has_room(dir))
                });
                found(key(from(), root))
            }
        }
    }

    /// Refuses a version that is durable at another origin than the one this node reads.
    fn check_version_origin(&self, origin: &str) -> Result<()> {
        match &self.settings.durable_origin {
            Some(ours) if ours == origin => Ok(()),
            _ => Err(EngineError::refused(
                Refusal::new(
                    RefusalCode::NodeInfeasible,
                    format!(
                        "the version is durable at origin {origin}, which this node does not read"
                    ),
                )
                .with_subject(RefusalSubject::Origin(origin.to_owned())),
            )),
        }
    }

    /// Room for `need` in `root`, before `deadline`.
    fn import_room(&self, root: &DeltaRoot, need: Need, deadline: Instant) -> Result<Charge<'_>> {
        (self.ledger.foreground(root.path(), &need, deadline)).map_err(|refused| {
            EngineError::Refused {
                refusal: Refusal::busy(
                    format!("a disk version cannot be brought here: {refused}"),
                    agentrun_domain::BUSY_RETRY_AFTER_MS,
                ),
                location: snafu::location!(),
            }
        })
    }

    /// Writes `content` as the file `head` of the import directory `dir` in `root`.
    fn write_import(
        &self,
        root: &DeltaRoot,
        dir: &Path,
        head: &str,
        size_bytes: u64,
        content: DiskContent<'_>,
        deadline: Instant,
    ) -> Result<()> {
        // Held until the file is there: what the disk then measures has it.
        let mut charge: Option<Charge<'_>> = None;
        let mut room = |bytes: u64| -> Result<(), BoxError> {
            let need = Need {
                output: bytes.min(size_bytes),
                ..Need::default()
            };
            charge = Some(
                self.import_room(root, need, deadline)
                    .map_err(BoxError::new)?,
            );
            Ok(())
        };
        (self.assembly)
            .import_disk(dir, head, size_bytes, content, &mut room)
            .map_err(|error| Self::subsystem("start assembly", "write a disk version", error))
    }

    /// Brings the version `durable` from the origin into `dir`, by way of `staging`, where its
    /// objects go.
    fn import_from_origin(
        &self,
        durable: &DurableVersion,
        root: &DeltaRoot,
        dir: &Path,
        staging: &Path,
        budget: Duration,
    ) -> Result<String> {
        let deadline = Instant::now() + budget;
        let deadline_ms = self.unix_ms() + u64::try_from(budget.as_millis()).unwrap_or(u64::MAX);
        self.check_version_origin(&durable.origin)?;
        let mut reads = Vec::with_capacity(durable.objects.len());
        let mut files = Vec::with_capacity(durable.objects.len());
        for (at, object) in durable.objects.iter().enumerate() {
            let copy = object
                .copy
                .ok_or_else(|| damaged(durable, format!("{} was lost there", object.name)))?;
            let key = format!("objects/{}.{copy}", object.name);
            reads.push(ObjectRead::of_key(&key));
            files.push(RemoteFile {
                digest: key,
                size: object.bytes,
                name: format!("object-{at}"),
                source: None,
            });
        }
        // Claimed from before the first byte is asked until the last was read, between the
        // fetches too: the collector of the origin takes none of them meanwhile.
        let _claimed = self.reads.admit(reads)?;
        let fetch = |files: &[RemoteFile]| {
            self.remote
                .fetch(
                    files,
                    staging,
                    deadline_ms,
                    Some(durable.version.tenant()),
                    &FetchPurpose::start_waits(),
                )
                .map_err(|error| Self::subsystem("remote process", "fetch a disk version", error))
        };
        let place = |name: &str| {
            durable
                .objects
                .iter()
                .position(|object| object.name == name)
        };
        let file = |name: &str| place(name).and_then(|at| files.get(at));

        let named = file(&durable.document)
            .ok_or_else(|| damaged(durable, "its record names no document"))?;
        fetch(std::slice::from_ref(named))?;
        let bytes = std::fs::read(staging.join(&named.name)).map_err(|error| EngineError::Io {
            what: "read a disk version's document",
            path: staging.join(&named.name),
            error,
            location: snafu::location!(),
        })?;
        if bytes.len() as u64 != named.size
            || ObjectDigest::of_bytes(&bytes).to_string() != durable.document
        {
            return Err(damaged(
                durable,
                "its document is not the one that was recorded",
            ));
        }
        let document = DiskChainDocument::decode(&bytes)
            .map_err(|error| damaged(durable, format!("its document does not read: {error}")))?;
        if document.virtual_size != durable.size_bytes {
            return Err(damaged(
                durable,
                format!(
                    "its document is of a disk of {} bytes and its record of {}",
                    document.virtual_size, durable.size_bytes
                ),
            ));
        }
        let mut layers = Vec::with_capacity(document.lowers.len());
        for layer in &document.lowers {
            let named = file(&layer.name.to_string())
                .filter(|file| file.size == layer.encoded_size)
                .ok_or_else(|| {
                    damaged(durable, format!("its record does not have {}", layer.name))
                })?;
            layers.push(named.clone());
        }
        let encoded = (layers.iter()).fold(0u64, |sum, layer| sum.saturating_add(layer.size));
        let need = Need {
            staging: encoded,
            ..Need::default()
        };
        let _staged = self.import_room(root, need, deadline)?;
        fetch(&layers)?;
        let paths: Vec<PathBuf> = layers
            .iter()
            .map(|layer| staging.join(&layer.name))
            .collect();
        for (path, layer) in paths.iter().zip(&layers) {
            if !std::fs::metadata(path).is_ok_and(|meta| meta.len() == layer.size) {
                return Err(damaged(
                    durable,
                    "a layer is not as long as its record says",
                ));
            }
        }
        let head = origin_head(&durable.document);
        let content = DiskContent::Layers {
            document: &document,
            layers: &paths,
        };
        self.write_import(root, dir, &head, durable.size_bytes, content, deadline)?;
        Ok(head)
    }

    /// Joins the chain of the version `version`, which lies in another data directory, into one
    /// file in `dir`. The file has the name of the version's head: it is the same content.
    fn import_from_node(
        &self,
        version: DiskVersionId,
        root: &DeltaRoot,
        dir: &Path,
        size_bytes: u64,
        deadline: Instant,
    ) -> Result<String> {
        let store = self.store_of_version(version)?;
        let (held, base) = {
            let store = store.lock();
            let base = (store.base_of(Disk::Data)).ok_or_else(|| {
                EngineError::invalid(format!("disk version {version} has no data disk"))
            })?;
            let held = store
                .check_out(
                    version,
                    Disk::Data,
                    base,
                    &Uuid::now_v7().to_string(),
                    self.unix_ms(),
                )
                .map_err(|error| super::disk_versions::store_error("hold a version", error))?;
            (held, store.dir().file(&Disk::Data.base_name()))
        };
        let head = held.head.clone();
        let content = DiskContent::Chain {
            dir: Hold::dir(&held.hold),
            head: &head,
            base: &base,
        };
        let written = self.write_import(root, dir, &head, size_bytes, content, deadline);
        if let Err(error) = held.release() {
            tracing::warn!(%version, %error, "the hold of a copy of a disk version stays; the sweep of holds takes it");
        }
        written.map(|()| head)
    }

    /// Lets the imports go that no start used for a while, sooner where the disk's last reading
    /// was high.
    pub(crate) fn sweep_imports(&self) {
        let kept = import_kept(self.pressure.lock().disk_level());
        let kept = u64::try_from(kept.as_millis()).unwrap_or(u64::MAX);
        for dir in self.imports.let_go(self.unix_ms().saturating_sub(kept)) {
            remove_import(&dir);
        }
    }

    /// Moves the imports of the process before this one aside, before any start is admitted, and
    /// removes them behind it: nothing says any more what each of them has.
    pub(crate) fn leave_old_imports(&self) {
        let mut left = Vec::new();
        for root in self.shards.roots() {
            match leave_imports(root) {
                Ok(count) if count > 0 => {
                    tracing::info!(root = %root.path().display(), count, "the disk versions that were brought here before are moved aside");
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(root = %root.path().display(), %error, "a disk version that was brought here before stays in its place; no start uses it");
                }
            }
            left.push(root.clone());
        }
        let removal = move || {
            for root in &left {
                if let Err(error) = remove_left_imports(root) {
                    tracing::warn!(root = %root.path().display(), %error, "old imports of disk versions stay; the next start removes them");
                }
            }
        };
        let spawned = std::thread::Builder::new()
            .name("left-imports".to_owned())
            .spawn(removal);
        if let Err(error) = spawned {
            tracing::warn!(%error, "old imports of disk versions are not removed now; the next start removes them");
        }
    }
}

fn remove_import(dir: &Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "an import of a disk version was not removed; the next start removes it");
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The import that the data disk of a placed boot needs and this node has not: none where it
    /// has all, and none where the boot will be refused for another reason. A boot asks once its
    /// template is here, since the template's image decides where the disk has to be.
    pub fn lacks_version(
        &self,
        create: &CreateRequest,
        options: &StartOptions,
    ) -> Result<Option<VersionImport>> {
        let core = &self.core;
        let StartSource::Template { reference } = &create.source else {
            return Ok(None);
        };
        let disk = (options.mounts.mounts.iter()).find_map(|mount| {
            let disk = mount.scratch().filter(|disk| disk.versioned())?;
            Some((disk.from_version?, disk.size_bytes))
        });
        let Some((version, size_bytes)) = disk else {
            return Ok(None);
        };
        // A start that ran is answered as it was, whatever became of the version since.
        if core.row_any(&create.sandbox_id)?.is_some() {
            return Ok(None);
        }
        let durable = options.durable_of(version);
        if let Some(durable) = durable
            && durable.size_bytes != size_bytes
        {
            return Err(another_size(version, durable.size_bytes));
        }
        let root_from = options
            .disk_versions
            .and_then(|spec| spec.root_from_version);
        let tied = core.tied_root(reference, root_from)?;
        let wanted = Wanted {
            version,
            size_bytes,
            document: durable.map(|durable| durable.document.as_str()),
        };
        let DataOrigin::Lacks(key) = core.data_origin(create.sandbox_id, wanted, tied)? else {
            return Ok(None);
        };
        let from = match (&key.from, durable) {
            (ImportedFrom::Node(version), _) => Source::Node(*version),
            (ImportedFrom::Origin(_), Some(durable)) => {
                core.check_version_origin(&durable.origin)?;
                Source::Origin(durable.clone())
            }
            (ImportedFrom::Origin(_), None) => return Ok(None),
        };
        Ok(Some(VersionImport {
            key,
            size_bytes,
            tenant: create.sandbox_id.tenant(),
            from,
        }))
    }

    /// Makes `import`, within its own budget; where it is there already, nothing. A failure
    /// leaves no import and nothing of what it had fetched.
    pub fn import_version(&self, import: &VersionImport) -> Result<()> {
        let core = &self.core;
        core.check_alive()?;
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        if core.imports.find(&import.key, core.unix_ms()).is_some() {
            return Ok(());
        }
        let root = core.root_at(&import.key.root).ok_or_else(|| {
            EngineError::invalid("an import into a data directory this node has not")
        })?;
        let started = Instant::now();
        let budget = import.budget();
        let name = import_dir_name(&import.key.from);
        let begun = |source| EngineError::Chain {
            what: "make a directory for a disk version".to_owned(),
            source,
            location: snafu::location!(),
        };
        let dir = begin_import(root, &name).map_err(begun)?;
        let (made, end) = match &import.from {
            Source::Origin(durable) => {
                let staging = root.merging().join(format!("import-{name}"));
                let made = std::fs::create_dir(&staging)
                    .map_err(|error| EngineError::Io {
                        what: "stage a disk version",
                        path: staging.clone(),
                        error,
                        location: snafu::location!(),
                    })
                    .and_then(|()| core.import_from_origin(durable, root, &dir, &staging, budget));
                remove_import(&staging);
                (made, VersionImportEnd::Fetched)
            }
            Source::Node(version) => {
                let deadline = started + budget;
                let bytes = import.size_bytes;
                let made = core.import_from_node(*version, root, &dir, bytes, deadline);
                (made, VersionImportEnd::Copied)
            }
        };
        METRICS
            .disk_version_import_seconds
            .observe_duration(started.elapsed());
        let head = match made {
            Ok(head) => head,
            Err(error) => {
                remove_import(&dir);
                let ends = &METRICS.disk_version_imports_ended_total;
                ends.with(VersionImportEnd::Failed).inc();
                tracing::warn!(import = import.name(), tenant = %import.tenant, %error, "a disk version was not brought here");
                return Err(error);
            }
        };
        METRICS.disk_version_imports_ended_total.with(end).inc();
        let made = Import {
            dir,
            head,
            size_bytes: import.size_bytes,
        };
        if let Some(second) = core.imports.add(import.key.clone(), made, core.unix_ms()) {
            remove_import(&second);
        }
        Ok(())
    }
}

/// The file that a data disk of `size_bytes` stands on where the version it begins as stands on
/// `base`: the image of holes in the data directory of `beside` for one that stands on holes.
pub(crate) fn base_under<D: Driver + 'static>(
    core: &Core<D>,
    base: Option<&BaseIdentity>,
    size_bytes: u64,
    beside: &Path,
) -> Result<Option<PathBuf>> {
    if !matches!(base, Some(BaseIdentity::Holes { .. })) {
        return Ok(None);
    }
    let holes = core.assembly.holes(size_bytes, beside);
    holes
        .map(Some)
        .map_err(|error| Core::<D>::subsystem("start assembly", "name an image of holes", error))
}

#[cfg(test)]
#[path = "version_imports.test.rs"]
pub(crate) mod tests;
