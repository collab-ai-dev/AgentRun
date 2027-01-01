//! Holds and pins: directories of links that keep sealed deltas alive. No registry names a
//! sealed delta and nothing counts its holders: a delta lives while a chain directory links it,
//! and the filesystem frees it with its last link.

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_cow::delta::{MAX_LAYERS, ParentKind};
use agentrun_cow::device::{DeviceDescriptor, DeviceRecord};
use snafu::{ResultExt, ensure};

use crate::chain::DiskChain;
use crate::copy::{LinkOutcome, link_or_copy};
use crate::cut::{BaseSource, Drive};
use crate::error::{FormatSnafu, IoSnafu, RefusedSnafu, Result};
use crate::index::ensure_index;
use crate::names::{
    VERSIONED_BASE, VERSIONED_ROOT_BASE, base_name, check_name, index_name, temporary_name,
    writer_name,
};
use crate::root::{
    DataDirectory, DeltaRoot, RETAINED, VmDir, create_dir, link_once, remove_tree, rename,
};
use crate::writer::{Writer, WriterOptions};

/// The sealed deltas that a capture's folds leave in a hold, unless the node file names another
/// count (`local_cow.hold_most`).
pub const HOLD_MOST: usize = 16;

/// The deepest hold a restore lays out: over it and its writer there is room for one more cut, or
/// for the move of a drive off a seal. A hold passes [`HOLD_MOST`] where a fold of its capture
/// failed.
pub const LAY_OUT_MOST: usize = MAX_LAYERS - 2;

/// The name of the symlink to the owner of a hold or of a pin.
pub const OWNER: &str = ".owner";

/// A hold: a link of each sealed delta of one checkpoint's chains, the chain index of the
/// newest, the device record of a chain that stands on a device, and `.owner`, a symlink to the
/// checkpoint's directory. A hold never changes after its capture publishes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    dir: PathBuf,
    name: String,
}

impl Hold {
    /// Creates the hold `name` under `root`, owned by the checkpoint directory `owner`.
    pub fn create(root: &DeltaRoot, name: &str, owner: &Path) -> Result<Self> {
        check_name(name)?;
        let dir = root.holds().join(name);
        fs::create_dir(&dir).context(IoSnafu {
            op: "create a hold",
            path: &dir,
        })?;
        let link = dir.join(OWNER);
        std::os::unix::fs::symlink(owner, &link).context(IoSnafu {
            op: "name a hold's owner",
            path: &link,
        })?;
        Ok(Hold {
            dir,
            name: name.to_owned(),
        })
    }

    /// The existing hold `name` under `root`.
    pub fn open(root: &DeltaRoot, name: &str) -> Result<Self> {
        check_name(name)?;
        let dir = root.holds().join(name);
        ensure!(
            dir.is_dir(),
            RefusedSnafu {
                reason: "no hold of that name",
            }
        );
        Ok(Hold {
            dir,
            name: name.to_owned(),
        })
    }

    /// The hold's directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The hold's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Links each sealed delta of the chain `head` heads in `from` into the hold, under the
    /// names its children name them by; returns the chain as the hold holds it. The oldest goes
    /// first and the head last, so a head in the hold says that its whole chain is there: a
    /// stop between two links leaves no head, and the next attempt passes over each link that
    /// stands.
    pub fn link_chain(&self, from: &Path, head: &str) -> Result<DiskChain> {
        let chain = DiskChain::from_head(from, head)?;
        for sealed in chain.sealed().iter().rev() {
            link_once(&from.join(&sealed.name), &self.dir.join(&sealed.name))?;
        }
        self.chain(head)
    }

    /// Links a paused drive's sealed writer `writer` in `from` into the hold as `sealed`, and
    /// each sealed delta below it under its own name: oldest first and `sealed` last, as
    /// [`Hold::link_chain`] does.
    pub fn link_paused(&self, from: &Path, writer: &str, sealed: &str) -> Result<DiskChain> {
        check_name(sealed)?;
        let chain = DiskChain::from_head(from, writer)?;
        for delta in chain.sealed().iter().skip(1).rev() {
            link_once(&from.join(&delta.name), &self.dir.join(&delta.name))?;
        }
        link_once(&from.join(writer), &self.dir.join(sealed))?;
        self.chain(sealed)
    }

    /// Writes the device record a chain stands on in place of its descriptor, under the
    /// descriptor's name: it names no device, so it is no lease.
    pub fn put_device_record(&self, name: &str, record: &DeviceRecord) -> Result<()> {
        check_name(name)?;
        let bytes = record.encode().context(FormatSnafu)?;
        let staged = self.dir.join(temporary_name(name, "record"));
        fs::write(&staged, bytes).context(IoSnafu {
            op: "write a device record",
            path: &staged,
        })?;
        rename(&staged, &self.dir.join(name))
    }

    /// The chain `head` heads in the hold.
    pub fn chain(&self, head: &str) -> Result<DiskChain> {
        DiskChain::from_head(&self.dir, head)
    }

    /// Whether the checkpoint directory `.owner` names exists.
    pub fn owner_exists(&self) -> bool {
        fs::metadata(self.dir.join(OWNER)).is_ok()
    }

    /// Removes the hold. Each delta's bytes go with its last link.
    pub fn release(self) -> Result<()> {
        remove_tree(&self.dir)
    }
}

/// A pin: the chain of one cut, which a publication reads while the cut's VM may end. A file
/// base is kept by a hard link in the pin's own directory of `retained-bases/` of a data
/// directory, or across disks a copy, which the pin reaches by a symlink and which goes with
/// it; a served device's by a link of its descriptor. `.owner`, a symlink to the publication's
/// directory, lets a pin outlive the process that made it for as long as that directory stands. A
/// pin never changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    dir: PathBuf,
}

impl Pin {
    /// Creates the pin `name` under `root`, owned by the directory `owner` of a publication.
    pub fn create(root: &DeltaRoot, name: &str, owner: &Path) -> Result<Self> {
        check_name(name)?;
        let dir = root.pins().join(name);
        fs::create_dir(&dir).context(IoSnafu {
            op: "create a pin",
            path: &dir,
        })?;
        let link = dir.join(OWNER);
        std::os::unix::fs::symlink(owner, &link).context(IoSnafu {
            op: "name a pin's owner",
            path: &link,
        })?;
        Ok(Pin { dir })
    }

    /// The existing pin `name` under `root`; none where there is none.
    pub fn open(root: &DeltaRoot, name: &str) -> Result<Option<Self>> {
        check_name(name)?;
        let dir = root.pins().join(name);
        Ok(dir.is_dir().then_some(Pin { dir }))
    }

    /// The pin's directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Links each sealed delta of the chain `head` heads in `from` into the pin, oldest first.
    pub fn link_chain(&self, from: &Path, head: &str) -> Result<DiskChain> {
        let chain = DiskChain::from_head(from, head)?;
        for sealed in chain.sealed().iter().rev() {
            link_once(&from.join(&sealed.name), &self.dir.join(&sealed.name))?;
        }
        DiskChain::from_head(&self.dir, head)
    }

    /// Retains the file base `base` for the pin: a hard link `retained-bases/<pin>/<name>` of
    /// `data` (or across disks a copy, counted), which the pin reaches by the symlink `name`.
    /// The symlink comes first, so a stop between the two leaves nothing that no pin names.
    pub fn retain_base(
        &self,
        data: &DataDirectory,
        base: &Path,
        name: &str,
    ) -> Result<LinkOutcome> {
        check_name(name)?;
        let own = data
            .retained_bases()?
            .join(self.dir.file_name().unwrap_or_default());
        let retained = own.join(name);
        let link = self.dir.join(name);
        std::os::unix::fs::symlink(&retained, &link).context(IoSnafu {
            op: "name a retained base",
            path: &link,
        })?;
        create_dir(&own, 0o700)?;
        link_or_copy(base, &retained)
    }

    /// Keeps the served device a chain in `from` stands on for the pin: a link of its
    /// descriptor `descriptor` (the lease the serving process keeps the device by) and, under
    /// the alias the descriptor names, the same device: a link of the alias where it is a node
    /// of the device (which a jailed VMM's start makes it), else a symlink to the node it links.
    /// Either way the pin names nothing that goes with the VM's directory. Answers the alias in
    /// the pin, which reads as the device.
    pub fn keep_device(&self, from: &Path, descriptor: &str) -> Result<PathBuf> {
        check_name(descriptor)?;
        let path = from.join(descriptor);
        let bytes = fs::read(&path).context(IoSnafu {
            op: "read a device descriptor",
            path: &path,
        })?;
        let alias = DeviceDescriptor::decode(&bytes).context(FormatSnafu)?.name;
        let named = from.join(&alias);
        let linked = fs::symlink_metadata(&named)
            .context(IoSnafu {
                op: "read a served device's alias",
                path: &named,
            })?
            .file_type()
            .is_symlink();
        let node = if linked {
            Some(from.join(fs::read_link(&named).context(IoSnafu {
                op: "read a served device's alias",
                path: &named,
            })?))
        } else {
            None
        };
        link_once(&path, &self.dir.join(descriptor))?;
        let kept = self.dir.join(&alias);
        match node {
            Some(node) => std::os::unix::fs::symlink(&node, &kept).context(IoSnafu {
                op: "name a pinned device",
                path: &kept,
            })?,
            None => link_once(&named, &kept)?,
        }
        Ok(kept)
    }

    /// Removes the pin and the bases it retains.
    pub fn release(self) -> Result<()> {
        remove_pin(&self.dir)
    }
}

/// Removes the pin at `dir`: first the directory of `retained-bases/` that is the pin's own,
/// which one of its symlinks names, then the pin. What another symlink of it leads to, a served
/// device's node, is not the pin's and stays.
pub(crate) fn remove_pin(dir: &Path) -> Result<()> {
    let list = |path: &Path| IoSnafu {
        op: "read a pin",
        path: path.to_path_buf(),
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context(list(dir)),
    };
    for entry in entries {
        let entry = entry.context(list(dir))?;
        if !entry.file_type().context(list(dir))?.is_symlink() {
            continue;
        }
        let target = fs::read_link(entry.path()).context(list(&entry.path()))?;
        let own = target.parent().filter(|own| {
            let store = own.parent().and_then(Path::file_name);
            own.file_name() == dir.file_name() && store.is_some_and(|store| store == RETAINED)
        });
        if let Some(own) = own {
            remove_tree(own)?;
        }
    }
    remove_tree(dir)
}

/// Lays out a start of drive `drive` from the chain `head` heads in `hold`, the hold of a
/// checkpoint or of a disk version: links each sealed delta and the chain's index into the VM's
/// directory, names the base, and creates a writer over the head. Merges nothing, and writes
/// nothing in the hold but an index that is missing or names other files; refuses a hold
/// deeper than [`LAY_OUT_MOST`].
pub fn lay_out(
    hold: &Hold,
    head: &str,
    drive: &Drive,
    base: BaseSource<'_>,
    options: WriterOptions,
) -> Result<Writer> {
    let chain = hold.chain(head)?;
    ensure!(
        chain.sealed().len() <= LAY_OUT_MOST,
        RefusedSnafu {
            reason: "the hold is deeper than a restore lays out",
        }
    );
    let vm: &VmDir = drive.vm();
    for sealed in chain.sealed() {
        link_once(&hold.dir().join(&sealed.name), &vm.file(&sealed.name))?;
    }
    // An engine opens the index of its writer's parent or fails: one that a stop kept from
    // being written, or that names other files, is built again in the hold first.
    if !chain.sealed().is_empty() {
        ensure_index(&chain)?;
        let index = index_name(head);
        link_once(&hold.dir().join(&index), &vm.file(&index))?;
    }
    let (kind, base_parent) = chain.base();
    match (kind, base) {
        (ParentKind::RawFile, BaseSource::File(path)) => {
            // The numbered name of this drive, or the fixed name of a disk that keeps versions,
            // which a clone may have at another place than its source had it.
            ensure!(
                base_parent == base_name(drive.index())
                    || [VERSIONED_BASE, VERSIONED_ROOT_BASE].contains(&base_parent),
                RefusedSnafu {
                    reason: "the chain's base is not the drive's base name",
                }
            );
            let link = vm.file(base_parent);
            std::os::unix::fs::symlink(path, &link).context(IoSnafu {
                op: "link the base",
                path: &link,
            })?;
        }
        (ParentKind::DeviceDescriptor, BaseSource::Device(name)) => {
            ensure!(
                base_parent == name,
                RefusedSnafu {
                    reason: "the chain stands on another device descriptor",
                }
            );
        }
        _ => {
            return RefusedSnafu {
                reason: "the base given is not the kind the chain stands on",
            }
            .fail();
        }
    }
    let writer = Writer::create(
        vm.path(),
        &writer_name(drive.index()),
        ParentKind::SealedDelta,
        head,
        chain.size(),
        options,
    )?;
    drive.point_at(&writer_name(drive.index()))?;
    Ok(writer)
}

#[cfg(test)]
#[path = "hold.test.rs"]
mod tests;
