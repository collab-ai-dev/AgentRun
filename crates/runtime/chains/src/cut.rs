//! Drives, their first writer, the seal of a paused disk, and the cut: seal a disk's writer and
//! switch the guest to a new writer over it.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use agentrun_cow::DriveUpdate;
use agentrun_cow::delta::{MAX_LAYERS, ParentKind};
use agentrun_error::BoxError;
use snafu::{OptionExt, ResultExt, ensure};

use crate::chain::{DiskChain, header_of};
use crate::error::{
    ChainFullSnafu, IoSnafu, NotSealedSnafu, RefusedSnafu, Result, UnsettledSnafu, UpdateSnafu,
};
use crate::names::{
    VERSIONED_BASE, VERSIONED_ROOT_BASE, base_name, check_name, fold_name, index_name,
    is_writer_of, newest_writer_name, next_writer_name, sealed_name, writer_name,
};
use crate::root::{VmDir, link_once, make_read_only, point_symlink, remove_name};
use crate::writer::{Writer, WriterOptions, is_sealed};

/// The most times one capture's drives are moved on: a capture is taken again only after a stop
/// of the node.
const MOST_ATTEMPTS: u32 = 64;

/// What a drive update reaches: the VMM that serves the drive (its API in production, an
/// engine in a test).
pub trait DriveUpdater {
    /// Runs `update` on the drive: settles it, then seals its writer or switches it to a child.
    fn update(&mut self, update: &DriveUpdate) -> std::result::Result<(), BoxError>;

    /// Whether the VMM serves `file`, asked after an update whose answer was lost or refused.
    /// A VMM answers any request first, so that an earlier update of it has ended, and then its
    /// open files are read ([`served_by_process`]); where no VMM holds the drive, the seal of
    /// the old writer says it ([`served_by_seal`]).
    fn serves(&mut self, file: &Path) -> Served;
}

/// What a drive's chain stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseSource<'a> {
    /// A raw file a store holds: `drive-<i>.base` is a symlink to it.
    File(&'a Path),
    /// A device descriptor already in the VM's directory, under this name.
    Device(&'a str),
}

/// The name in `vm` of the raw file that drive `drive` stands on: the numbered name where it
/// is there, else the name that the chain of the drive's newest writer names. Every place that
/// finds a drive's base asks here: the data disk that keeps versions has a name of its own.
pub fn base_link(vm: &VmDir, drive: u32) -> PathBuf {
    let numbered = vm.file(&base_name(drive));
    if fs::symlink_metadata(&numbered).is_ok() {
        return numbered;
    }
    let writer = newest_writer_name(vm.path(), drive);
    let chain = DiskChain::from_writer(vm.path(), &writer)
        .or_else(|_| DiskChain::from_head(vm.path(), &writer));
    match chain {
        Ok(chain) if chain.base().0 == ParentKind::RawFile => vm.file(chain.base().1),
        _ => numbered,
    }
}

/// One drive of a VM: its chain directory, its index, and the symlink in the VM's run
/// directory that the VMM opens and that points at the drive's writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    vm: VmDir,
    index: u32,
    link: PathBuf,
}

impl Drive {
    /// Drive `index` of the VM whose chain directory is `vm`, attached by the symlink `link`.
    pub fn new(vm: VmDir, index: u32, link: &Path) -> Self {
        Drive {
            vm,
            index,
            link: link.to_path_buf(),
        }
    }

    /// The VM's chain directory.
    pub fn vm(&self) -> &VmDir {
        &self.vm
    }

    /// The drive's index.
    pub fn index(&self) -> u32 {
        self.index
    }

    /// The symlink the VMM opens.
    pub fn link(&self) -> &Path {
        &self.link
    }

    /// Creates the drive's first writer, `drive-<i>.cow`, over `base`, and points the drive's
    /// symlink at it.
    pub fn create(
        &self,
        base: BaseSource<'_>,
        size: u64,
        options: WriterOptions,
    ) -> Result<Writer> {
        let (kind, parent) = match base {
            BaseSource::File(path) => {
                let name = base_name(self.index);
                let link = self.vm.file(&name);
                std::os::unix::fs::symlink(path, &link).context(IoSnafu {
                    op: "link the base",
                    path: &link,
                })?;
                (ParentKind::RawFile, name)
            }
            BaseSource::Device(name) => (ParentKind::DeviceDescriptor, name.to_owned()),
        };
        self.create_over(kind, &parent, size, options)
    }

    /// Creates the first writer of a data disk that keeps versions over the file `base`, named
    /// [`VERSIONED_BASE`] and not by the drive's number, and points the drive's symlink at it.
    pub fn create_versioned(
        &self,
        base: &Path,
        size: u64,
        options: WriterOptions,
    ) -> Result<Writer> {
        self.create_named(VERSIONED_BASE, base, size, options)
    }

    /// [`Drive::create_versioned`] for a root that keeps versions: its base is named
    /// [`VERSIONED_ROOT_BASE`], since a VM may have both disks.
    pub fn create_versioned_root(
        &self,
        base: &Path,
        size: u64,
        options: WriterOptions,
    ) -> Result<Writer> {
        self.create_named(VERSIONED_ROOT_BASE, base, size, options)
    }

    fn create_named(
        &self,
        name: &str,
        base: &Path,
        size: u64,
        options: WriterOptions,
    ) -> Result<Writer> {
        let link = self.vm.file(name);
        std::os::unix::fs::symlink(base, &link).context(IoSnafu {
            op: "link the base",
            path: &link,
        })?;
        self.create_over(ParentKind::RawFile, name, size, options)
    }

    /// The name in the VM's directory of the raw file the drive's chain stands on, read from
    /// the chain and never made of the drive's number; `None` for a chain over a device.
    pub fn base_link(&self) -> Result<Option<PathBuf>> {
        let chain = self.chain()?;
        let (kind, name) = chain.base();
        Ok((kind == ParentKind::RawFile).then(|| self.vm.file(name)))
    }

    /// Creates the drive's first writer over the parent `parent` of kind `kind` in the VM's
    /// directory, and points the drive's symlink at it.
    pub fn create_over(
        &self,
        kind: ParentKind,
        parent: &str,
        size: u64,
        options: WriterOptions,
    ) -> Result<Writer> {
        let writer = Writer::create(
            self.vm.path(),
            &writer_name(self.index),
            kind,
            parent,
            size,
            options,
        )?;
        point_symlink(&self.link, &writer.path)?;
        Ok(writer)
    }

    /// The name of the writer the drive's symlink points at.
    pub fn writer_name(&self) -> Result<String> {
        let target = fs::read_link(&self.link).context(IoSnafu {
            op: "read the drive's symlink",
            path: &self.link,
        })?;
        target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .context(RefusedSnafu {
                reason: "the drive's symlink names no file",
            })
    }

    /// The drive's chain, walked from its writer.
    pub fn chain(&self) -> Result<DiskChain> {
        DiskChain::from_writer(self.vm.path(), &self.writer_name()?)
    }

    /// Points the drive's symlink at the writer `name`.
    pub fn point_at(&self, name: &str) -> Result<()> {
        point_symlink(&self.link, &self.vm.file(name))
    }

    /// Seals the writer of a paused disk where it is: the drive update seals it, the node checks
    /// it is sealed and gives it mode 0440.
    pub fn seal_in_place(&self, updater: &mut dyn DriveUpdater) -> Result<String> {
        let writer = self.writer_name()?;
        let path = self.vm.file(&writer);
        let result = updater.update(&DriveUpdate::Seal).context(UpdateSnafu);
        if !is_sealed(&path)? {
            result?;
            return NotSealedSnafu { name: writer }.fail();
        }
        make_read_only(&path)?;
        Ok(writer)
    }

    /// Seals the writer of a paused disk whose VMM is gone, the node in its place: a writer the
    /// VMM sealed is left as it is; one it left unsealed is sealed under its lock (its map
    /// rebuilt from its allocation and recorded zeros, which a seal may write again). Either is
    /// given mode 0440. Never called while a VMM may still hold the writer.
    pub fn seal_unheld(&self) -> Result<String> {
        let writer = self.writer_name()?;
        let path = self.vm.file(&writer);
        if !is_sealed(&path)? {
            crate::writer::seal(&path)?;
        }
        make_read_only(&path)?;
        Ok(writer)
    }
}

/// The names of a cut in flight, between its preparation and the drive update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingCut {
    /// The writer the cut seals.
    pub writer: String,
    /// The writer's sealed name, which its child names it by.
    pub sealed: String,
    /// The child writer the guest moves to.
    pub child: String,
}

/// A cut that stood: the writer sealed under its sealed name, and the guest on the child.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    /// The sealed writer's name.
    pub sealed: String,
    /// The child writer's name.
    pub child: String,
}

impl Cut {
    /// Steps before the drive update: refuses a chain with no room for one more sealed delta
    /// before the guest is touched, links the writer under `sealed`, creates the child writer
    /// over it, and points the drive's symlink at the child.
    pub fn prepare(drive: &Drive, sealed: &str, rebase: bool) -> Result<PendingCut> {
        check_name(sealed)?;
        let chain = drive.chain()?;
        chain.check_room_for_cut()?;
        let writer = chain
            .writer()
            .map(|w| w.name.clone())
            .context(RefusedSnafu {
                reason: "the drive's chain has no writer",
            })?;
        Self::stand_child(drive, writer, sealed, rebase)
    }

    /// Links `writer` under `sealed`, creates a child over that name, and points the drive's
    /// symlink at it.
    fn stand_child(
        drive: &Drive,
        writer: String,
        sealed: &str,
        rebase: bool,
    ) -> Result<PendingCut> {
        let vm = drive.vm();
        link_once(&vm.file(&writer), &vm.file(sealed))?;
        let child = next_writer_name(vm.path(), drive.index());
        let pending = PendingCut {
            writer,
            sealed: sealed.to_owned(),
            child,
        };
        let made = Writer::create_child(vm.path(), &pending.child, sealed, rebase)
            .and_then(|_| drive.point_at(&pending.child));
        if let Err(error) = made {
            let _ = Self::undo(drive, &pending);
            return Err(error);
        }
        Ok(pending)
    }

    /// The drive update and what follows it: the VMM seals the writer and serves the child, and
    /// the sealed file keeps the one name that its child knows it by. An update that fails, or
    /// that left the writer unsealed, is settled at once as a move that a stop left ([`settle`]):
    /// an answer that was lost may stand for a move that was made, and one that timed out for a
    /// move that the VMM still makes.
    pub fn send(
        drive: &Drive,
        pending: &PendingCut,
        updater: &mut dyn DriveUpdater,
    ) -> Result<Cut> {
        let vm = drive.vm();
        let result = updater
            .update(&DriveUpdate::Switch {
                child: vm.file(&pending.child),
            })
            .context(UpdateSnafu);
        let stood = || Cut {
            sealed: pending.sealed.clone(),
            child: pending.child.clone(),
        };
        if result.is_ok() && is_sealed(&vm.file(&pending.writer))? {
            make_read_only(&vm.file(&pending.writer))?;
            // Under its writer's name too, a fold that replaces the sealed file would free
            // nothing while the VM runs.
            if pending.sealed != pending.writer {
                remove_name(&vm.file(&pending.writer))?;
            }
            keep_first_name(vm, drive.index(), &pending.child)?;
            return Ok(stood());
        }
        let serves = std::cell::RefCell::new(updater);
        match settle(drive, &|file| serves.borrow_mut().serves(file))? {
            Settled::Stood { .. } => Ok(stood()),
            Settled::TakenBack { .. } | Settled::Nothing | Settled::NoProcess => {
                result?;
                NotSealedSnafu {
                    name: pending.writer.clone(),
                }
                .fail()
            }
        }
    }

    /// A whole cut: [`Cut::prepare`], then [`Cut::send`].
    pub fn run(
        drive: &Drive,
        sealed: &str,
        rebase: bool,
        updater: &mut dyn DriveUpdater,
    ) -> Result<Cut> {
        let pending = Self::prepare(drive, sealed, rebase)?;
        Self::send(drive, &pending, updater)
    }

    /// Moves the drive of a paused guest that runs on off a writer that a capture sealed, to a
    /// new writer over it: an engine takes no write after a seal. The sealed file gets a name of
    /// its own first, as a cut's has one: under a writer's name in the holds of later captures
    /// it would stand where a restore makes the writer of its VM. The name counts attempts from
    /// one, because `hold` itself keeps the name with none for its own capture, which may be
    /// taken again. Answers none for a drive whose writer is open: the capture did not reach it.
    pub fn move_on(
        drive: &Drive,
        hold: &str,
        updater: &mut dyn DriveUpdater,
    ) -> Result<Option<Cut>> {
        let vm = drive.vm();
        let writer = drive.writer_name()?;
        let path = vm.file(&writer);
        if !is_sealed(&path)? {
            return Ok(None);
        }
        let sealed = DiskChain::from_head(vm.path(), &writer)?.sealed().len();
        ensure!(sealed < MAX_LAYERS, ChainFullSnafu { sealed });
        let inode = inode_of(&path);
        let name = (1..=MOST_ATTEMPTS)
            .map(|attempt| sealed_name(hold, drive.index(), Some(attempt)))
            .find(|name| {
                let taken = inode_of(&vm.file(name));
                taken.is_none() || taken == inode
            })
            .context(RefusedSnafu {
                reason: "every name of the capture's sealed writer is taken",
            })?;
        check_name(&name)?;
        let pending = Self::stand_child(drive, writer, &name, true)?;
        Self::send(drive, &pending, updater).map(Some)
    }

    /// Points the drive back at the writer and removes the child and the sealed name.
    fn undo(drive: &Drive, pending: &PendingCut) -> Result<()> {
        let vm = drive.vm();
        drive.point_at(&pending.writer)?;
        remove_name(&vm.file(&pending.child))?;
        if pending.sealed != pending.writer {
            remove_name(&vm.file(&pending.sealed))?;
        }
        Ok(())
    }
}

/// What a VMM says of one file of a drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Served {
    /// It answered a request, and has the file open.
    Yes,
    /// It answered a request, and does not have it open.
    No,
    /// Nobody can say: it did not answer, or its files could not be read.
    Unknown,
    /// There is no VMM process any more.
    NoProcess,
}

/// What [`settle`] found of a drive and did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// No move was open.
    Nothing,
    /// The VMM serves the next writer: the cut stands, and the drive names the writer `child`.
    Stood {
        /// The writer the guest writes to.
        child: String,
    },
    /// The VMM serves the old writer: the drive names it again, and the next writer is gone.
    TakenBack {
        /// The writer the guest writes to.
        writer: String,
    },
    /// No VMM process is left: no request can be under way, and the row of the sandbox decides
    /// what becomes of the files.
    NoProcess,
}

/// A writer of a drive, as its directory has it.
struct Named {
    name: String,
    inode: u64,
    sealed: bool,
    /// The name it knows its parent by, where that is a sealed delta.
    parent: Option<String>,
}

/// The writers of drive `index` in `vm`, one of each file.
fn writers_of(vm: &VmDir, index: u32) -> Result<Vec<Named>> {
    let dir = vm.path();
    let entries = fs::read_dir(dir).context(IoSnafu {
        op: "list a VM's directory",
        path: dir,
    })?;
    let mut writers: Vec<Named> = Vec::new();
    for entry in entries {
        let entry = entry.context(IoSnafu {
            op: "list a VM's directory",
            path: dir,
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_writer_of(&name, index) {
            continue;
        }
        let path = dir.join(&name);
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_file() || writers.iter().any(|w| w.inode == metadata.ino()) {
            continue;
        }
        if metadata.len() == 0 {
            // A writer that a kill left before its header was written: no VMM was told of it.
            remove_name(&path)?;
            continue;
        }
        let header = header_of(&path)?;
        let parent =
            (header.parent_kind == ParentKind::SealedDelta).then(|| header.parent_name.clone());
        writers.push(Named {
            name,
            inode: metadata.ino(),
            sealed: header.sealed,
            parent,
        });
    }
    Ok(writers)
}

fn inode_of(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path).ok().map(|m| m.ino())
}

/// Settles a move of `drive` to a new writer that a stop of the node or a lost answer left open:
/// one function for a running and for a paused guest, before every cut and capture and when a
/// node adopts a VM.
///
/// A drive with one writer has no open move, and `serves` is not asked. Two writers of which one
/// stands on the other are the move: `serves` says which of them the VMM has, and the move is
/// finished or taken back. Where nobody can say, nothing is removed and the call fails: the
/// VMM may still go on to the next writer.
pub fn settle(drive: &Drive, serves: &dyn Fn(&Path) -> Served) -> Result<Settled> {
    let vm = drive.vm();
    let writers = writers_of(vm, drive.index())?;
    // The newest writer is the one no other stands on.
    let stands_on = |child: &Named, parent: &Named| {
        child
            .parent
            .as_ref()
            .is_some_and(|name| inode_of(&vm.file(name)) == Some(parent.inode))
    };
    let top = writers
        .iter()
        .find(|w| !writers.iter().any(|other| stands_on(other, w)));
    let old = top.and_then(|top| writers.iter().find(|w| stands_on(top, w)));
    let (Some(top), Some(old)) = (top, old) else {
        // One writer. A kill between the link of its sealed name and its child left that name: a
        // second name of a file that is still written, with which a later fold would free
        // nothing.
        if let [only] = writers.as_slice()
            && !only.sealed
        {
            remove_aliases(vm, only)?;
        }
        return Ok(Settled::Nothing);
    };
    let unsettled = |reason: &'static str| {
        crate::METRICS.move_unsettled();
        UnsettledSnafu {
            drive: drive.index(),
            reason,
        }
        .fail()
    };
    match serves(&vm.file(&top.name)) {
        Served::NoProcess => return Ok(Settled::NoProcess),
        Served::Unknown => return unsettled("nobody can say which writer the VMM serves"),
        Served::Yes if !old.sealed => {
            return unsettled("the VMM serves the next writer over a parent that is not sealed");
        }
        Served::Yes => {
            drive.point_at(&top.name)?;
            for sealed in writers.iter().filter(|w| w.inode != top.inode && w.sealed) {
                make_read_only(&vm.file(&sealed.name))?;
                // Its child knows it by another name: the writer's name goes.
                let known = writers
                    .iter()
                    .filter(|child| stands_on(child, sealed))
                    .filter_map(|child| child.parent.as_ref())
                    .any(|name| *name != sealed.name);
                if known {
                    remove_name(&vm.file(&sealed.name))?;
                }
            }
            keep_first_name(vm, drive.index(), &top.name)?;
            crate::METRICS.move_settled();
            return Ok(Settled::Stood {
                child: top.name.clone(),
            });
        }
        Served::No => {}
    }
    match serves(&vm.file(&old.name)) {
        Served::Yes => {}
        Served::NoProcess => return Ok(Settled::NoProcess),
        Served::No | Served::Unknown => {
            return unsettled("the VMM serves neither writer of the move");
        }
    }
    drive.point_at(&old.name)?;
    remove_name(&vm.file(&top.name))?;
    if let Some(sealed) = top.parent.as_ref().filter(|name| **name != old.name) {
        // Only the capture of a paused guest makes these before the move ends.
        remove_name(&vm.file(&index_name(sealed)))?;
        remove_name(&vm.file(&fold_name(drive.index(), sealed)))?;
        remove_name(&vm.file(sealed))?;
    }
    keep_first_name(vm, drive.index(), &old.name)?;
    crate::METRICS.move_settled();
    Ok(Settled::TakenBack {
        writer: old.name.clone(),
    })
}

/// Keeps the name of the drive's first writer, which a VM's description names its drive by,
/// once a cut took it from the file that it sealed: a symlink to the writer `writer` that the
/// guest writes, and no second link of a sealed file. A file under that name stays.
fn keep_first_name(vm: &VmDir, index: u32, writer: &str) -> Result<()> {
    let first = vm.file(&writer_name(index));
    let is_file = fs::symlink_metadata(&first).is_ok_and(|m| m.is_file());
    if is_file {
        return Ok(());
    }
    point_symlink(&first, Path::new(writer))
}

/// Removes each sealed delta's name in `vm` that is a second name of the writer `writer`.
fn remove_aliases(vm: &VmDir, writer: &Named) -> Result<()> {
    let dir = vm.path();
    let entries = fs::read_dir(dir).context(IoSnafu {
        op: "list a VM's directory",
        path: dir,
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_delta = name.ends_with(".cow") && !name.starts_with('.');
        if is_delta && name != writer.name && inode_of(&dir.join(&name)) == Some(writer.inode) {
            remove_name(&dir.join(&name))?;
        }
    }
    Ok(())
}

/// The sealed deltas of `drive`'s chain, as its names give them, that the process `pid` does not
/// have open: after a cut, the files that the VMM's engine did not take. An engine that cannot
/// stand on the names goes on with the list that it had and says nothing, so each such cut
/// brings its chain nearer to the limit and a fold frees nothing. Counted where any is named.
/// None where the files of the process cannot be read.
#[cfg(target_os = "linux")]
pub fn not_taken(drive: &Drive, pid: u32) -> Result<Option<Vec<String>>> {
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return Ok(None);
    };
    let open: std::collections::HashSet<(u64, u64)> = entries
        .flatten()
        .filter_map(|entry| fs::metadata(entry.path()).ok())
        .map(|meta| (meta.dev(), meta.ino()))
        .collect();
    let chain = drive.chain()?;
    let missing: Vec<String> = chain
        .sealed()
        .iter()
        .filter(|delta| !open.contains(&(delta.device, delta.inode)))
        .map(|delta| delta.name.clone())
        .collect();
    if !missing.is_empty() {
        crate::METRICS.rebase_missed();
    }
    Ok(Some(missing))
}

/// The sealed deltas that a process does not have open: only Linux shows the files of another
/// process.
#[cfg(not(target_os = "linux"))]
pub fn not_taken(_drive: &Drive, _pid: u32) -> Result<Option<Vec<String>>> {
    Ok(None)
}

/// What the seal of the old writer `writer` says of `file`, where no VMM holds the drive and
/// the node seals the writer itself at the move: the old writer is served until it is sealed,
/// and the next one from then on.
pub fn served_by_seal(writer: &Path, file: &Path) -> Served {
    let Ok(sealed) = is_sealed(writer) else {
        return Served::Unknown;
    };
    let old = inode_of(writer).is_some() && inode_of(writer) == inode_of(file);
    if old != sealed {
        Served::Yes
    } else {
        Served::No
    }
}

/// Whether the process `pid` has `file` open, by its device and inode: what a VMM that just
/// answered a request serves.
#[cfg(target_os = "linux")]
pub fn served_by_process(pid: u32, file: &Path) -> Served {
    let Ok(target) = fs::metadata(file) else {
        return Served::Unknown;
    };
    let fds = format!("/proc/{pid}/fd");
    let entries = match fs::read_dir(&fds) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Served::NoProcess,
        Err(_) => return Served::Unknown,
    };
    let mut unread = false;
    for entry in entries {
        match entry.and_then(|entry| fs::metadata(entry.path())) {
            Ok(open) if open.dev() == target.dev() && open.ino() == target.ino() => {
                return Served::Yes;
            }
            Ok(_) => {}
            // A descriptor that closed while the directory was read.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => unread = true,
        }
    }
    if unread { Served::Unknown } else { Served::No }
}

/// Whether the process `pid` has `file` open: only Linux shows the files of another process.
#[cfg(not(target_os = "linux"))]
pub fn served_by_process(_pid: u32, _file: &Path) -> Served {
    Served::Unknown
}

#[cfg(test)]
#[path = "cut.test.rs"]
mod tests;
