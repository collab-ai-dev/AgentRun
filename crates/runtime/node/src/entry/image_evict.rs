//! The images that the disk guard takes: decoded template images and scratch bases, which the
//! node can make again, before any checkpoint, which it cannot.
//!
//! A decoded image has no holder that counts it. A guest's disk reaches its base by a symbolic
//! link, a VM and a checkpoint name their overlay images by path, and an image that goes under
//! one of them fails it later: at its next cut, its pause or its restore. So the guard first
//! gathers every name that is still wanted ([`Named`]), and what it cannot read stops the pass:
//!
//! - the images of each template that is wanted: one the node was configured with, one the
//!   cell's last push names, one that warm stock is built of, and one that a sandbox row that
//!   has not ended or an artifact names. A managed node that heard no push yet wants every
//!   template it holds;
//! - what the VMs that run and the checkpoints of the artifact rows name as their images, and
//!   the images of the closures they are served from;
//! - what a symbolic link in a delta root or a checkpoint's directory leads to: the base of a
//!   run, a hold, a cut, a pin or a disk's versions.
//!
//! What a start, a pull or a layout looked up lately is kept beside those
//! ([`super::image_uses`]): it may be named by nothing yet. An image that has a second hard link
//! is kept too, since its bytes would stay.
//!
//! Of the rest go, on each filesystem above `capacity.disk.evict_above` and toward
//! `capacity.disk.evict_to`, first the images that no template names, then the templates, each
//! group the least recently used first. A template's record goes before its images, so a start
//! that comes finds no template and pulls it. An image that another template names stays until
//! the last of them goes.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_chains::names::{is_temporary, temporary_name};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::VmSpec;
use ahash::{AHashMap, AHashSet};
use snafu::ResultExt;

use super::StartSource;
use super::image_uses::{last_use, unless_used};
use super::owners::unreadable;
use crate::engine::{Core, Engine};
use crate::error::{Result, StoreSnafu};
use crate::subsystems::{HeldTemplate, ServedClosure, chain_documents};

/// The directory of a data directory's decoded images.
const DECODED: &str = "decoded";

/// What one pass took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ImagesEvicted {
    /// Templates let go.
    pub(crate) templates: usize,
    /// Decoded images removed.
    pub(crate) images: usize,
    /// Their bytes on disk.
    pub(crate) bytes: u64,
}

/// What is wanted: the templates by reference, and the images by file name, which each decoded
/// store of the node keeps an image under.
#[derive(Debug, Default)]
struct Named {
    templates: AHashSet<String>,
    /// No push was heard yet: every template may be one that the cell wants.
    every_template: bool,
    images: AHashSet<OsString>,
}

impl Named {
    fn image(&mut self, path: &Path) {
        if let Some(name) = path.file_name() {
            self.images.insert(name.to_os_string());
        }
    }

    fn spec(&mut self, spec: &VmSpec) {
        for image in super::register::images_of(spec) {
            self.image(image.as_path());
        }
    }

    /// The images `closure` is served from, and those of the lowest layers of its disks, which a
    /// device may read in place of them, by the names their decodes have. One whose chain does not
    /// decode is served by nobody.
    fn closure(&mut self, closure: &ServedClosure) {
        for disk in &closure.disks {
            if let Ok(document) = DiskChainDocument::decode(disk.chain.manifest.as_bytes()) {
                let assemblies = document.lowest_assemblies();
                let names = (assemblies.iter())
                    .map(|assembly| chain_documents::decoded_name(assembly.as_bytes()).into());
                self.images.extend(names);
            }
        }
        for image in &closure.images {
            if let Ok(document) = DiskChainDocument::decode(image.manifest.as_bytes()) {
                let assembly = document.assembly_digest();
                self.image(&chain_documents::decoded_image(
                    Path::new(""),
                    assembly.as_bytes(),
                ));
            }
        }
    }

    fn wants(&self, template: &HeldTemplate) -> bool {
        self.every_template || self.templates.contains(&template.reference)
    }
}

/// A file of a decoded store.
#[derive(Clone, Debug)]
struct Image {
    path: PathBuf,
    device: u64,
    /// When it was last looked up, else written.
    used: SystemTime,
}

/// The last use of what stands at `path`, `written` at that time, on the wall clock.
fn last_used(path: &Path, written: SystemTime) -> SystemTime {
    last_use(path)
        .and_then(|at| SystemTime::now().checked_sub(at.elapsed()))
        .map_or(written, |at| at.max(written))
}

/// The images that the decoded stores of `dirs` hold on the filesystems `short`.
fn images_on(dirs: &[PathBuf], short: &BTreeMap<u64, u64>) -> io::Result<Vec<Image>> {
    let mut images = Vec::new();
    for dir in dirs {
        let entries = match std::fs::read_dir(dir.join(DECODED)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let is_image = path.extension().is_some_and(|extension| extension == "img")
                && !is_temporary(&entry.file_name().to_string_lossy());
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            // A base of holes takes no block, and gives none back.
            if !is_image
                || !meta.is_file()
                || meta.blocks() == 0
                || !short.contains_key(&meta.dev())
            {
                continue;
            }
            let written = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            images.push(Image {
                used: last_used(&path, written),
                device: meta.dev(),
                path,
            });
        }
    }
    images.sort_by(|a, b| (a.used, &a.path).cmp(&(b.used, &b.path)));
    Ok(images)
}

/// Removes `image` unless it was used since a while before `since`; answers the bytes that
/// freed. It loses its name under the lock of the uses and its blocks after it: a large file
/// takes long to go.
fn take(image: &Path, since: Instant) -> u64 {
    let name = image.file_name().unwrap_or_default().to_string_lossy();
    let aside = image.with_file_name(temporary_name(&name, "evicted"));
    let moved = unless_used(image, since, || -> io::Result<Option<u64>> {
        let meta = std::fs::symlink_metadata(image)?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Ok(None);
        }
        std::fs::rename(image, &aside)?;
        Ok(Some(meta.blocks().saturating_mul(512)))
    });
    let removed = match moved {
        None | Some(Ok(None)) => return 0,
        Some(Ok(Some(bytes))) => std::fs::remove_file(&aside).map(|()| bytes),
        Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => return 0,
        Some(Err(error)) => Err(error),
    };
    match removed {
        Ok(bytes) => {
            tracing::info!(image = %image.display(), bytes, "a decoded image is taken under disk pressure");
            bytes
        }
        Err(error) => {
            tracing::warn!(image = %image.display(), %error, "a decoded image was not taken");
            0
        }
    }
}

/// Adds to `names` the file name of what each symbolic link under `dir` leads to, where that is
/// a file of the directory `store` of a data directory.
fn linked(dir: &Path, store: &str, names: &mut AHashSet<OsString>) -> io::Result<()> {
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            // It went since its parent was read, and its links with it.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_symlink() {
                let target = match std::fs::read_link(entry.path()) {
                    Ok(target) => target,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                };
                let in_store = target.parent().and_then(Path::file_name);
                if in_store.is_some_and(|parent| parent == store)
                    && let Some(name) = target.file_name()
                {
                    names.insert(name.to_os_string());
                }
            }
        }
    }
    Ok(())
}

/// What nothing wants: decoded images and templates, each the least recently used first.
#[derive(Debug)]
struct Unwanted {
    images: Vec<Image>,
    templates: Vec<HeldTemplate>,
}

/// One pass over the decoded images.
#[derive(Debug)]
struct Pass {
    /// The bytes that each filesystem above the watermark is still to give up, by device.
    short: BTreeMap<u64, u64>,
    /// A moment before anything was read: what is looked up from there on is in use.
    since: Instant,
    evicted: ImagesEvicted,
}

impl Pass {
    fn is_short(&self, image: &Image) -> bool {
        self.short.get(&image.device).is_some_and(|need| *need > 0)
    }

    /// Takes `image` where its filesystem still needs bytes.
    fn take(&mut self, image: &Image) {
        if !self.is_short(image) {
            return;
        }
        let bytes = take(&image.path, self.since);
        if bytes == 0 {
            return;
        }
        if let Some(need) = self.short.get_mut(&image.device) {
            *need = need.saturating_sub(bytes);
        }
        self.evicted.images += 1;
        self.evicted.bytes = self.evicted.bytes.saturating_add(bytes);
    }
}

impl<D: Driver + 'static> Core<D> {
    /// The names in the stores `store` of the node's data directories that a symbolic link of a
    /// run, a hold, a pin, a disk's versions or a checkpoint leads to.
    fn linked_into(&self, store: &str) -> Result<AHashSet<OsString>> {
        let mut names = AHashSet::new();
        let shards = self.settings.shard_dirs();
        for dir in shards
            .iter()
            .flat_map(|dir| [dir.join("deltas"), dir.join("snapshots")])
        {
            linked(&dir, store, &mut names).map_err(|error| {
                unreadable(format!("the links under {}", dir.display()), &error)
            })?;
        }
        Ok(names)
    }

    /// Everything that wants a template or a decoded image, `held` being the templates that the
    /// node holds. A run is read before the checkpoint that a capture of it leaves.
    fn named(&self, held: &[HeldTemplate]) -> Result<Named> {
        let mut named = Named::default();
        let mut described = AHashSet::new();
        for (sandbox, _, _) in self.live.sandboxes() {
            let description = self
                .live
                .with(&sandbox, |live| self.driver.vm_description(&live.vm));
            if let Some(description) = description.flatten() {
                named.spec(description.spec());
                described.insert(sandbox);
            }
        }
        for entry in self.store.live_rows() {
            let template = entry.record.start.template_version.as_ref();
            named.templates.extend(template.cloned());
            let is_held = template
                .is_some_and(|template| held.iter().any(|held| held.reference == *template));
            // Its checkpoint names what a paused one stands on.
            if entry.state != NodeState::Paused
                && !is_held
                && !described.contains(&entry.sandbox_id)
            {
                return Err(unreadable(
                    format!("the images of {}", entry.sandbox_id),
                    &"its VM does not tell of them now",
                ));
            }
        }
        let runs = self.assembly.standing_closures();
        let runs = runs.map_err(|error| unreadable("a VM's served closure".to_owned(), &error))?;
        for (_, closure) in &runs {
            named.closure(closure);
        }
        let (configured, artifacts) = self
            .store
            .node()
            .read(|view| Ok((view.templates()?, view.artifacts()?)))
            .context(StoreSnafu)?;
        named
            .templates
            .extend(configured.into_iter().map(|row| row.name));
        for row in &artifacts {
            let who = || format!("the checkpoint {}", row.artifact_id);
            let record =
                super::create::checkpoint_of_row(row).map_err(|error| unreadable(who(), &error))?;
            let directory = Path::new(&record.directory);
            named.templates.extend(record.template);
            // One whose files are gone, or that no restore can read, stands on no image.
            if let Some(description) = crate::restore::describe(self, directory) {
                named.spec(description.spec());
            }
            let closure = ServedClosure::read(directory);
            let closure = closure.map_err(|error| unreadable(who(), &error))?;
            if let Some(closure) = &closure {
                named.closure(closure);
            }
        }
        for profile in self.warm_profiles.lock().iter() {
            match &profile.create.source {
                StartSource::Template { reference } => {
                    named.templates.insert(reference.clone());
                }
                StartSource::Startup { template } => {
                    named.templates.insert(template.clone());
                }
                StartSource::Checkpoint { .. } => {}
            }
        }
        match &*self.pushed_templates.lock() {
            Some(pushed) => named.templates.extend(pushed.iter().cloned()),
            None => named.every_template = self.settings.managed,
        }
        named.images.extend(self.linked_into(DECODED)?);
        Ok(named)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The cell's push names `references`: the disk guard takes none of these templates.
    pub fn keep_templates(&self, references: impl IntoIterator<Item = String>) {
        *self.core.pushed_templates.lock() = Some(references.into_iter().collect());
    }

    /// The step of the disk guard before the checkpoints' relief: on each filesystem that is
    /// still above `capacity.disk.evict_above`, the decoded images that nothing wants go, and
    /// the templates that nothing wants with theirs.
    pub(crate) fn guard_images(&self) -> ImagesEvicted {
        let core = &self.core;
        let since = Instant::now();
        let dirs = core.settings.shard_dirs();
        let mut pass = Pass {
            short: BTreeMap::new(),
            since,
            evicted: ImagesEvicted::default(),
        };
        for dir in &dirs {
            let store = dir.join(DECODED);
            let Ok(meta) = std::fs::metadata(&store) else {
                continue;
            };
            if pass.short.contains_key(&meta.dev()) {
                continue;
            }
            let need = core.disk.measure(&store).and_then(|reading| {
                crate::flat::eviction_need(reading, core.settings.disk_watermarks)
            });
            if let Some(need) = need {
                pass.short.insert(meta.dev(), need);
            }
        }
        if pass.short.is_empty() {
            return pass.evicted;
        }
        match self.unwanted_images(&dirs, &pass.short) {
            Ok(Some(unwanted)) => self.take_images(&mut pass, unwanted),
            Ok(None) => return pass.evicted,
            Err(error) => {
                tracing::warn!(%error, "no decoded image is taken: what still needs one is not known");
                return pass.evicted;
            }
        }
        if pass.evicted != ImagesEvicted::default() {
            crate::metrics::METRICS
                .decoded_images_evicted_total
                .add(u64::try_from(pass.evicted.images).unwrap_or(u64::MAX));
            // The jobs that warm an image are derived only while the node does not hold it.
            core.hydration.wake();
            core.moves.note();
        }
        pass.evicted
    }

    /// The images of the filesystems `short` in the stores of `dirs`, and the templates, that
    /// nothing wants; none where those filesystems hold no image.
    fn unwanted_images(
        &self,
        dirs: &[PathBuf],
        short: &BTreeMap<u64, u64>,
    ) -> Result<Option<Unwanted>> {
        let core = &self.core;
        let mut images = images_on(dirs, short)
            .map_err(|error| unreadable("the decoded stores".to_owned(), &error))?;
        if images.is_empty() {
            return Ok(None);
        }
        let held = core.assembly.held_templates();
        let held = held.map_err(|error| unreadable("a template".to_owned(), &error))?;
        let mut named = core.named(&held)?;
        let (wanted, mut templates): (Vec<_>, Vec<_>) =
            held.into_iter().partition(|template| named.wants(template));
        for image in wanted.iter().flat_map(|template| &template.images) {
            named.image(image);
        }
        images.retain(|image| {
            let name = image.path.file_name().unwrap_or_default();
            !named.images.contains(name)
        });
        templates.sort_by_cached_key(|template| {
            let used = last_used(&template.record, template.installed);
            (used, template.reference.clone())
        });
        Ok(Some(Unwanted { images, templates }))
    }

    /// Takes of `unwanted` what `pass` still needs: the images that no template names, then the
    /// templates in their order.
    fn take_images(&self, pass: &mut Pass, unwanted: Unwanted) {
        // The templates that name an image and are still to go.
        let mut left: AHashMap<OsString, usize> = AHashMap::new();
        for template in &unwanted.templates {
            for name in names_of(template) {
                *left.entry(name).or_default() += 1;
            }
        }
        let mut of_templates: AHashMap<OsString, Vec<Image>> = AHashMap::new();
        for image in unwanted.images {
            let name = image.path.file_name().unwrap_or_default().to_os_string();
            if left.contains_key(&name) {
                of_templates.entry(name).or_default().push(image);
            } else {
                pass.take(&image);
            }
        }
        for template in &unwanted.templates {
            // One whose images all stay, or are where there is room by now, frees nothing.
            let names = names_of(template);
            let mut images = names.iter().filter_map(|name| of_templates.get(name));
            if !images.any(|images| images.iter().any(|image| pass.is_short(image))) {
                continue;
            }
            let reference = &template.reference;
            let gone = unless_used(&template.record, pass.since, || {
                self.core.assembly.let_go_template(reference)
            });
            match gone {
                // A start found it lately: it stays, and its images with it.
                None => continue,
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    tracing::warn!(template = %reference, %error, "a template was not let go");
                    continue;
                }
            }
            pass.evicted.templates += 1;
            tracing::info!(template = %reference, "a template that nothing wants is let go under disk pressure: its next start pulls it");
            for name in &names {
                let Some(count) = left.get_mut(name) else {
                    continue;
                };
                *count -= 1;
                if *count == 0 {
                    for image in of_templates.get(name).into_iter().flatten() {
                        pass.take(image);
                    }
                }
            }
        }
    }

    /// The step of the disk guard over the scratch bases, where their filesystem is above
    /// `capacity.disk.evict_above`: each that no mount session, no link and no template names,
    /// and that was not handed out lately. Answers how many went and their bytes.
    pub(crate) fn guard_scratch_bases(&self) -> (usize, u64) {
        let core = &self.core;
        let dir = core
            .settings
            .data_dir
            .join(agentrun_mounts::scratch::SCRATCH_BASES_DIR);
        let need = core
            .disk
            .measure(&dir)
            .and_then(|reading| crate::flat::eviction_need(reading, core.settings.disk_watermarks));
        if need.is_none() || !dir.is_dir() {
            return (0, 0);
        }
        let evicted = core
            .linked_into(agentrun_mounts::scratch::SCRATCH_BASES_DIR)
            .and_then(|mut names| {
                let held = core.assembly.held_templates();
                let held = held.map_err(|error| unreadable("a template".to_owned(), &error))?;
                names.extend(held.iter().flat_map(names_of));
                core.mounts
                    .evict_scratch_bases(&|name| names.contains(std::ffi::OsStr::new(name)))
                    .map_err(|error| {
                        Core::<D>::subsystem("mount plane", "evict scratch bases", error)
                    })
            });
        evicted.unwrap_or_else(|error| {
            tracing::warn!(%error, "no scratch base is taken");
            (0, 0)
        })
    }
}

/// The file names of the images of `template`, each once.
fn names_of(template: &HeldTemplate) -> AHashSet<OsString> {
    let names = template.images.iter().filter_map(|image| image.file_name());
    names.map(std::ffi::OsStr::to_os_string).collect()
}

#[cfg(test)]
#[path = "image_evict.test.rs"]
mod tests;
