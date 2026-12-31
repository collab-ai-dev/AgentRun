//! The flat memory catalog: the images of every data directory's `flat-memory/`, one offered
//! for each chain, leased by the executions that map them.
//!
//! - The catalog starts empty and offers nothing until its one reconcile, which reads the files
//!   on disk ([`super::reconcile`]); a second call changes nothing. Leases of executions a
//!   restart adopted are taken before it ([`FlatCatalog::adopt`]), so the reconcile keeps what
//!   they hold.
//! - An offer names the offered image whose generations are the longest prefix of a chain.
//! - A lease and an eviction take one lock, so the two never both succeed for one image: a
//!   lease finds the image offered and present, or fails; an eviction takes only an image no
//!   lease holds and no other name links (evicting it would free nothing).
//! - An image that is not offered goes with its last lease.
//! - An image whose file another hand removed is a miss: the offer or the lease that finds it
//!   gone stops offering it, so a start plans its next source instead of failing on a name.
//! - An image goes by a rename under the lock to a name no entry has, then by its removal after
//!   the lock: a crash between the two leaves a name the next reconcile removes.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_chains::DataDirectory;
use agentrun_identity::ChainIdentity;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::error::{EngineError, Result};
use crate::flat::entry::{
    EntryFile, FlatEntry, GenerationNames, IMAGE_FILE, ImageId, ReadRun, STAGING_DIR,
};
use crate::flat::reconcile::{self, Decision, Kept};
use crate::metrics::METRICS;

/// What the reconcile did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Whether this call reconciled; every call after the first changes nothing.
    pub ran: bool,
    /// Images offered, one for each chain.
    pub offered: usize,
    /// Images kept only for the executions that hold them.
    pub held: usize,
    /// Image directories and other names removed.
    pub removed: usize,
    /// Removals that failed: the names stay, out of the catalog.
    pub failed: usize,
}

/// An image a restore may map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The image.
    pub id: ImageId,
    /// The image file.
    pub image: PathBuf,
    /// Its length.
    pub length: u64,
    /// How many of the chain's generations it holds, from the base.
    pub generations: usize,
    /// The runs a restore reads ahead.
    pub read_first: Vec<ReadRun>,
    /// Where the image holds a prefix of the chain: the filled part of the chain's newer
    /// generations a restore lays over it. None for an image of the whole chain.
    pub part: Option<crate::flat::FilledPart>,
    /// Where the image holds a prefix of the chain and the node holds no filled part: the remote
    /// part of the newer generations a restore maps from its device over the image.
    pub remote: Option<crate::flat::RemotePart>,
    /// The image is of the generations below the remote part a checkpoint's held chain lies
    /// over: the restore lays the held chain over it, `part` the part's filled copy where the
    /// node holds one.
    pub under_hold: bool,
}

/// An installed image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// The image is offered.
    Offered(ImageId),
    /// Its chain had an offered image already, which stays; the new one was removed.
    Duplicate(ImageId),
}

/// What an eviction took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// The images, in the order they went.
    pub images: Vec<ImageId>,
    /// The bytes they held on disk.
    pub bytes: u64,
}

/// One image as the catalog sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageView {
    /// The image.
    pub id: ImageId,
    /// Its directory.
    pub dir: PathBuf,
    /// The chain it was made of; none for a held directory with no entry.
    pub chain: Option<ChainIdentity>,
    /// How many generations it holds.
    pub generations: usize,
    /// Whether it holds anything a guest wrote: the empty base of a length is an image of its
    /// chain's first generation alone.
    pub has_data: bool,
    /// Whether it is offered.
    pub offered: bool,
    /// The leases that hold it.
    pub leases: u32,
}

/// One image the catalog keeps.
#[derive(Debug)]
struct Image {
    dir: PathBuf,
    entry: Option<FlatEntry>,
    offered: bool,
    leases: u32,
    /// When it was last leased, by the catalog's count of leases.
    used: u64,
}

#[derive(Debug, Default)]
struct State {
    reconciled: Option<ReconcileReport>,
    images: BTreeMap<ImageId, Image>,
    /// Leases taken before the reconcile, by image.
    adopted: AHashMap<ImageId, u32>,
    /// Leases taken since the catalog's start.
    leased: u64,
    /// The images staged in this catalog's life.
    staged: ahash::AHashSet<ImageId>,
    /// The chains a distribution asks a flat memory image of: their images go last.
    asked: ahash::AHashSet<ChainIdentity>,
}

impl State {
    fn leases(&self) -> u64 {
        let held: u64 = self
            .images
            .values()
            .map(|image| u64::from(image.leases))
            .sum();
        held + self.adopted.values().map(|n| u64::from(*n)).sum::<u64>()
    }

    /// Whether the offered image `id` lost its file since the catalog indexed it. A file that
    /// cannot be read for any other reason stays offered.
    fn gone(&self, id: ImageId) -> bool {
        let Some(image) = self.images.get(&id).filter(|image| image.offered) else {
            return false;
        };
        let Some(entry) = &image.entry else {
            return false;
        };
        fs::symlink_metadata(entry.image_path(&image.dir))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    }

    /// Stops offering image `id`, whose file is gone. One no lease holds leaves the catalog, and
    /// the answer is what to remove after the lock; a held one goes with its last lease.
    fn forget(&mut self, id: ImageId) -> Option<PathBuf> {
        let image = self.images.get_mut(&id)?;
        image.offered = false;
        if image.leases > 0 {
            return None;
        }
        self.images.remove(&id).map(|image| bury(&image.dir, id))
    }
}

/// The flat memory catalog of a node.
#[derive(Debug)]
pub struct FlatCatalog {
    roots: Vec<PathBuf>,
    state: Mutex<State>,
}

/// A lease of one image: it keeps the image while it lives; its drop gives it back, and an
/// image no longer offered goes with its last lease.
#[derive(Debug)]
pub struct FlatLease {
    catalog: Arc<FlatCatalog>,
    id: ImageId,
    /// The lease of the filled part the restore lays over the image, where it lays one.
    part: Option<crate::flat::PartLease>,
}

impl FlatLease {
    /// The image it holds.
    pub fn id(&self) -> ImageId {
        self.id
    }

    /// Holds `part` with the image, for as long as the image's lease lives.
    pub fn with_part(mut self, part: crate::flat::PartLease) -> Self {
        self.part = Some(part);
        self
    }
}

impl Drop for FlatLease {
    fn drop(&mut self) {
        self.catalog.release(self.id);
    }
}

impl FlatCatalog {
    /// The catalog of the data directories `data_dirs`, each `flat-memory/` and its staging
    /// directory created where absent. It offers nothing before its reconcile.
    pub fn open(data_dirs: &[PathBuf]) -> Result<Arc<Self>> {
        let mut roots = Vec::with_capacity(data_dirs.len());
        for dir in data_dirs {
            let root = DataDirectory::open(dir)
                .and_then(|data| data.flat_memory())
                .map_err(|source| EngineError::Chain {
                    what: "open a data directory's flat memory".to_owned(),
                    source,
                    location: snafu::location!(),
                })?;
            let staging = root.join(STAGING_DIR);
            fs::create_dir_all(&staging).map_err(|error| EngineError::Io {
                what: "create the flat memory staging directory",
                path: staging.clone(),
                error,
                location: snafu::location!(),
            })?;
            roots.push(root);
        }
        Ok(Arc::new(FlatCatalog {
            roots,
            state: Mutex::new(State::default()),
        }))
    }

    /// Each data directory's `flat-memory/`.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Whether the reconcile ran.
    pub fn reconciled(&self) -> bool {
        self.state.lock().reconciled.is_some()
    }

    /// Whether any image is offered: a restore asks for none of an empty catalog.
    pub fn offers_any(&self) -> bool {
        self.state.lock().images.values().any(|image| image.offered)
    }

    /// Reconciles the catalog with the files on disk, once in its life: it reads every entry of
    /// every root, then keeps, offers and removes by the reconcile's rules. Every later call
    /// changes nothing and answers `ran: false`.
    pub fn reconcile(&self) -> ReconcileReport {
        let mut state = self.state.lock();
        if state.reconciled.is_some() {
            return ReconcileReport::default();
        }
        let found = reconcile::read_all(&self.roots);
        let adopted = state.adopted.clone();
        let Decision {
            offered,
            held,
            removed,
        } = reconcile::decide(found, |id| adopted.get(&id).is_some_and(|n| *n > 0));
        let mut report = ReconcileReport {
            ran: true,
            offered: offered.len(),
            held: held.len(),
            ..ReconcileReport::default()
        };
        let kept = offered
            .into_iter()
            .map(|kept| (kept, true))
            .chain(held.into_iter().map(|kept| (kept, false)));
        for (Kept { id, dir, entry }, offered) in kept {
            let leases = state.adopted.remove(&id).unwrap_or(0);
            state.images.insert(
                id,
                Image {
                    dir,
                    entry,
                    offered,
                    leases,
                    used: 0,
                },
            );
        }
        // A lease adopted for an image the reconcile found no directory of holds nothing.
        state.adopted.clear();
        state.reconciled = Some(report);
        METRICS
            .flat_memory_leases
            .set(i64::try_from(state.leases()).unwrap_or(i64::MAX));
        drop(state);
        // The catalog names none of these, and an image of tens of GiB takes its time to go: no
        // restore waits for it.
        for path in &removed {
            let gone = match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
                Ok(_) => fs::remove_file(path),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            };
            match gone {
                Ok(()) => report.removed += 1,
                Err(error) => {
                    report.failed += 1;
                    tracing::warn!(path = %path.display(), %error, "a flat memory name was not removed");
                }
            }
        }
        self.state.lock().reconciled = Some(report);
        report
    }

    /// The lease of an execution a restart adopted, which maps image `id`. Before the reconcile
    /// it counts for the reconcile; after it, it holds the image where the catalog keeps it.
    pub fn adopt(self: &Arc<Self>, id: ImageId) -> FlatLease {
        let mut state = self.state.lock();
        if state.reconciled.is_none() {
            *state.adopted.entry(id).or_default() += 1;
        } else if let Some(image) = state.images.get_mut(&id) {
            image.leases += 1;
        }
        METRICS
            .flat_memory_leases
            .set(i64::try_from(state.leases()).unwrap_or(i64::MAX));
        FlatLease {
            catalog: Arc::clone(self),
            id,
            part: None,
        }
    }

    /// The offered image whose generations are the longest prefix of `generations`; none
    /// before the reconcile.
    pub fn offer(&self, generations: &[GenerationNames]) -> Option<Offer> {
        self.offer_among(generations, None)
    }

    /// [`FlatCatalog::offer`] among the images under the `flat-memory/` `root`, one of the
    /// catalog's: a restore maps only an image of its checkpoint's shard, so that it ties to one.
    pub fn offer_in(&self, generations: &[GenerationNames], root: &Path) -> Option<Offer> {
        self.offer_among(generations, Some(root))
    }

    /// The `flat-memory/` root of the data directory holding `path`: the only root where the
    /// catalog has one; else the innermost whose data directory is a prefix of `path`, by name
    /// and then by canonical path; else the first, so that a build always has a root. None only
    /// for a catalog of no root.
    pub fn root_for(&self, path: &Path) -> Option<&Path> {
        if let [only] = self.roots.as_slice() {
            return Some(only.as_path());
        }
        let innermost = |path: &Path, canonical: bool| {
            self.roots
                .iter()
                .filter_map(|root| {
                    let dir = root.parent()?;
                    let dir = if canonical {
                        dir.canonicalize().ok()?
                    } else {
                        dir.to_path_buf()
                    };
                    path.starts_with(&dir)
                        .then(|| (dir.as_os_str().len(), root.as_path()))
                })
                .max_by_key(|(length, _)| *length)
                .map(|(_, root)| root)
        };
        innermost(path, false)
            .or_else(|| innermost(&path.canonicalize().ok()?, true))
            .or_else(|| self.roots.first().map(PathBuf::as_path))
    }

    fn offer_among(&self, generations: &[GenerationNames], root: Option<&Path>) -> Option<Offer> {
        let mut graves = Vec::new();
        let offer = {
            let mut state = self.state.lock();
            state.reconciled?;
            loop {
                let chosen = state
                    .images
                    .iter()
                    .filter(|(_, image)| image.offered)
                    .filter(|(_, image)| root.is_none_or(|root| image.dir.starts_with(root)))
                    .filter_map(|(id, image)| {
                        let entry = image.entry.as_ref()?;
                        generations
                            .starts_with(&entry.generations)
                            .then_some((id, image, entry))
                    })
                    // The longest prefix, and of equal ones the lowest ID.
                    .max_by(|(a_id, _, a), (b_id, _, b)| {
                        a.generations
                            .len()
                            .cmp(&b.generations.len())
                            .then_with(|| b_id.cmp(a_id))
                    })
                    .map(|(id, image, entry)| Offer {
                        id: *id,
                        image: entry.image_path(&image.dir),
                        length: entry.length,
                        generations: entry.generations.len(),
                        read_first: entry.read_first.clone(),
                        part: None,
                        remote: None,
                        under_hold: false,
                    });
                // One stat of the image chosen: a file that went is a miss, and the next
                // longest prefix is offered in its place.
                match chosen {
                    Some(offer) if state.gone(offer.id) => {
                        graves.extend(state.forget(offer.id));
                    }
                    chosen => break chosen,
                }
            }
        };
        for grave in &graves {
            remove(grave);
        }
        offer
    }

    /// Leases image `id` for an execution that maps it; none where the image is no longer
    /// offered (evicted, a duplicate, or its file gone) or the reconcile has not run.
    pub fn lease(self: &Arc<Self>, id: ImageId) -> Option<FlatLease> {
        let mut state = self.state.lock();
        state.reconciled?;
        // A file that went since the offer leases nothing: the next plan misses the image.
        if state.gone(id) {
            let grave = state.forget(id);
            drop(state);
            if let Some(grave) = grave {
                remove(&grave);
            }
            return None;
        }
        state.leased += 1;
        let used = state.leased;
        let image = state.images.get_mut(&id).filter(|image| image.offered)?;
        image.leases += 1;
        image.used = used;
        METRICS
            .flat_memory_leases
            .set(i64::try_from(state.leases()).unwrap_or(i64::MAX));
        Some(FlatLease {
            catalog: Arc::clone(self),
            id,
            part: None,
        })
    }

    fn release(&self, id: ImageId) {
        let grave = {
            let mut state = self.state.lock();
            let grave = if state.reconciled.is_none() {
                if let Some(count) = state.adopted.get_mut(&id) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        state.adopted.remove(&id);
                    }
                }
                None
            } else {
                match state.images.get_mut(&id) {
                    Some(image) => {
                        image.leases = image.leases.saturating_sub(1);
                        if image.leases == 0 && !image.offered {
                            state.images.remove(&id).map(|image| bury(&image.dir, id))
                        } else {
                            None
                        }
                    }
                    None => None,
                }
            };
            METRICS
                .flat_memory_leases
                .set(i64::try_from(state.leases()).unwrap_or(i64::MAX));
            grave
        };
        if let Some(grave) = grave {
            remove(&grave);
        }
    }

    /// Evicts idle images of the roots on the filesystem `device` until they freed `need`
    /// bytes, least recently leased first. An image a lease holds, or that another name links,
    /// stays; so does one that allocates nothing (an empty base), whose removal would free
    /// nothing and cost the next restore of its length a new one. Nothing goes before the
    /// reconcile.
    pub fn evict(&self, device: u64, need: u64) -> Evicted {
        let mut evicted = Evicted::default();
        let mut graves = Vec::new();
        {
            let mut state = self.state.lock();
            if state.reconciled.is_none() {
                return evicted;
            }
            let mut candidates: Vec<((bool, u64), ImageId, u64)> = state
                .images
                .iter()
                .filter(|(_, image)| image.offered && image.leases == 0)
                .filter_map(|(id, image)| {
                    let entry = image.entry.as_ref()?;
                    let meta = fs::symlink_metadata(entry.image_path(&image.dir)).ok()?;
                    (meta.dev() == device && meta.nlink() == 1 && meta.blocks() > 0).then_some((
                        (state.asked.contains(&entry.chain), image.used),
                        *id,
                        meta.blocks().saturating_mul(512),
                    ))
                })
                .collect();
            // Unasked images first, then those a distribution asked for; each least recently
            // leased first.
            candidates.sort_unstable();
            for (_, id, bytes) in candidates {
                if evicted.bytes >= need {
                    break;
                }
                if let Some(image) = state.images.remove(&id) {
                    graves.push(bury(&image.dir, id));
                    evicted.images.push(id);
                    evicted.bytes = evicted.bytes.saturating_add(bytes);
                }
            }
        }
        for grave in &graves {
            remove(grave);
        }
        METRICS
            .flat_memory_evicted_total
            .add(u64::try_from(evicted.images.len()).unwrap_or(u64::MAX));
        METRICS.flat_memory_evicted_bytes_total.add(evicted.bytes);
        if !evicted.images.is_empty() {
            tracing::info!(
                images = evicted.images.len(),
                bytes = evicted.bytes,
                "flat memory images evicted"
            );
        }
        evicted
    }

    /// The chains a distribution asks a flat memory image of, replacing those it asked before:
    /// the disk guard evicts their images after every other.
    pub fn set_asked(&self, chains: impl IntoIterator<Item = ChainIdentity>) {
        self.state.lock().asked = chains.into_iter().collect();
    }

    /// A new image directory in the staging directory of the first root, for a build to write
    /// its image and then its entry into before [`FlatCatalog::install`].
    pub fn stage(&self) -> Result<(ImageId, PathBuf)> {
        let root = self.roots.first().ok_or_else(|| EngineError::Unsupported {
            what: "a flat memory image on a node of no data directory".to_owned(),
            location: snafu::location!(),
        })?;
        self.stage_in(root)
    }

    /// [`FlatCatalog::stage`] under the `flat-memory/` `root`, one of the catalog's: any other
    /// directory is refused.
    pub fn stage_in(&self, root: &Path) -> Result<(ImageId, PathBuf)> {
        if !self.roots.iter().any(|known| known == root) {
            return Err(EngineError::Unsupported {
                what: format!(
                    "a flat memory image staged under {}, which is no root of the catalog",
                    root.display()
                ),
                location: snafu::location!(),
            });
        }
        let id = ImageId::new();
        self.state.lock().staged.insert(id);
        let dir = root.join(STAGING_DIR).join(id.to_string());
        fs::create_dir(&dir).map_err(|error| EngineError::Io {
            what: "create a flat memory image's staging directory",
            path: dir.clone(),
            error,
            location: snafu::location!(),
        })?;
        Ok((id, dir))
    }

    /// Removes what the staging directories hold that this catalog's life did not stage: builds
    /// a previous life of the node left unfinished. Answers the names removed.
    pub fn clear_staging(&self) -> usize {
        let mut removed = 0;
        for root in &self.roots {
            let Ok(names) = fs::read_dir(root.join(STAGING_DIR)) else {
                continue;
            };
            for entry in names.flatten() {
                let ours = entry
                    .file_name()
                    .to_str()
                    .and_then(ImageId::parse)
                    .is_some_and(|id| self.state.lock().staged.contains(&id));
                if ours {
                    continue;
                }
                let path = entry.path();
                let gone = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                match gone {
                    Ok(()) => removed += 1,
                    Err(error) => {
                        tracing::warn!(path = %path.display(), %error, "a staged flat memory image was not removed")
                    }
                }
            }
        }
        removed
    }

    /// Installs the empty base of `length` bytes in the first data directory: see
    /// [`FlatCatalog::install_empty_in`].
    pub fn install_empty(
        &self,
        chain: ChainIdentity,
        empty: GenerationNames,
        length: u64,
    ) -> Result<Installed> {
        let root = self.roots.first().ok_or_else(|| EngineError::Unsupported {
            what: "the empty base on a node of no data directory".to_owned(),
            location: snafu::location!(),
        })?;
        self.install_empty_in(root, chain, empty, length)
    }

    /// Installs the empty base of `length` bytes under the `flat-memory/` `root`: an image of
    /// holes, read only, holding `empty`, the empty generation of that length, which `chain`
    /// starts with. Every chain of that length starts with the same generation, so one image
    /// serves them all, and a restore maps it with only the chain's newer generations from a
    /// device. Made at the first such restore of each length; one already offered is kept and
    /// answered.
    pub fn install_empty_in(
        &self,
        root: &Path,
        chain: ChainIdentity,
        empty: GenerationNames,
        length: u64,
    ) -> Result<Installed> {
        if let Some(offer) = self.offer_in(std::slice::from_ref(&empty), root)
            && offer.generations == 1
        {
            return Ok(Installed::Duplicate(offer.id));
        }
        if !self.roots.iter().any(|known| known == root) {
            return Err(EngineError::ArtifactUnavailable {
                what: format!(
                    "{} is not a flat memory directory of the node",
                    root.display()
                ),
                location: snafu::location!(),
            });
        }
        let (id, dir) = self.stage_in(root)?;
        let io = |what: &'static str, path: &Path| {
            let path = path.to_path_buf();
            move |error| EngineError::Io {
                what,
                path,
                error,
                location: snafu::location!(),
            }
        };
        let image = dir.join(IMAGE_FILE);
        let made = fs::File::create(&image)
            .and_then(|file| file.set_len(length))
            .map_err(io("make the empty base's holes", &image))
            .and_then(|()| {
                fs::set_permissions(&image, fs::Permissions::from_mode(0o444))
                    .map_err(io("seal the empty base", &image))
            })
            .and_then(|()| {
                FlatEntry::describe(&dir, id, chain, vec![empty], IMAGE_FILE, Vec::new())
                    .and_then(|entry| entry.write(&dir))
                    .map_err(io("write the empty base's entry", &dir))
            });
        if let Err(error) = made {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
        self.install(&dir)
    }

    /// Installs the image a build wrote into `staged` (a directory [`FlatCatalog::stage`]
    /// made, its entry written last): renamed into place, checked there (its entry names it,
    /// and its image has the recorded length and identity and no write bit), and offered,
    /// unless its chain has an offered image already. Refused before the reconcile.
    pub fn install(&self, staged: &Path) -> Result<Installed> {
        let invalid = |what: String| EngineError::ArtifactUnavailable {
            what,
            location: snafu::location!(),
        };
        let name = staged
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(ImageId::parse);
        let (Some(id), Some(root)) = (name, staged.parent().and_then(Path::parent)) else {
            return Err(invalid(format!(
                "{} is not a staged flat memory image",
                staged.display()
            )));
        };
        if !self.roots.iter().any(|known| known == root) {
            return Err(invalid(format!(
                "{} is not staged under a flat memory directory of the node",
                staged.display()
            )));
        }
        let mut state = self.state.lock();
        if state.reconciled.is_none() {
            return Err(EngineError::recovering(
                "the flat memory catalog's reconcile",
            ));
        }
        let dir = root.join(id.to_string());
        fs::rename(staged, &dir).map_err(|error| EngineError::Io {
            what: "rename a flat memory image into place",
            path: dir.clone(),
            error,
            location: snafu::location!(),
        })?;
        let entry = match FlatEntry::read(&dir) {
            EntryFile::Parsed(entry) if entry.complete(&dir, id) => entry,
            _ => {
                let grave = bury(&dir, id);
                drop(state);
                remove(&grave);
                return Err(invalid(format!(
                    "the flat memory image {id} is not complete in place"
                )));
            }
        };
        // A chain is offered once in each shard: its image in another shard is not this one's.
        let existing = state.images.iter().find_map(|(other, image)| {
            (image.offered
                && image.dir.starts_with(root)
                && image
                    .entry
                    .as_ref()
                    .is_some_and(|known| known.generations == entry.generations))
            .then_some(*other)
        });
        if let Some(existing) = existing {
            let grave = bury(&dir, id);
            drop(state);
            remove(&grave);
            return Ok(Installed::Duplicate(existing));
        }
        let bytes = fs::symlink_metadata(entry.image_path(&dir))
            .map_or(0, |meta| meta.blocks().saturating_mul(512));
        state.images.insert(
            id,
            Image {
                dir,
                entry: Some(entry),
                offered: true,
                leases: 0,
                used: 0,
            },
        );
        METRICS.flat_memory_installed_total.inc();
        METRICS.flat_memory_installed_bytes_total.add(bytes);
        Ok(Installed::Offered(id))
    }

    /// Every image the catalog keeps, by ID.
    pub fn view(&self) -> Vec<ImageView> {
        let state = self.state.lock();
        state
            .images
            .iter()
            .map(|(id, image)| ImageView {
                id: *id,
                dir: image.dir.clone(),
                chain: image.entry.as_ref().map(|entry| entry.chain),
                generations: image
                    .entry
                    .as_ref()
                    .map_or(0, |entry| entry.generations.len()),
                has_data: image
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.generations.iter().any(|g| g.data.is_some())),
                offered: image.offered,
                leases: image.leases,
            })
            .collect()
    }
}

/// Renames the image directory `dir` of image `id` to a name no entry has, beside it: the
/// catalog forgot it, and a crash before its removal leaves a name the next reconcile removes.
/// Answers what to remove.
fn bury(dir: &Path, id: ImageId) -> PathBuf {
    let grave = dir.with_file_name(format!("{id}.gone"));
    match fs::rename(dir, &grave) {
        Ok(()) => grave,
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "a flat memory image was not renamed for its removal");
            dir.to_path_buf()
        }
    }
}

fn remove(path: &Path) {
    if let Err(error) = fs::remove_dir_all(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(path = %path.display(), %error, "a flat memory image was not removed");
    }
}

#[cfg(test)]
#[path = "catalog.test.rs"]
mod tests;
