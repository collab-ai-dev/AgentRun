//! Drives, their first writer, the seal of a paused disk, and the cut: seal a disk's writer and
//! switch the guest to a new writer over it.

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_cow::DriveUpdate;
use agentrun_cow::delta::ParentKind;
use agentrun_error::BoxError;
use snafu::{OptionExt, ResultExt, ensure};

use crate::chain::DiskChain;
use crate::error::{IoSnafu, NotSealedSnafu, RefusedSnafu, Result, UpdateSnafu};
use crate::names::{base_name, check_name, next_writer_name, writer_name};
use crate::root::{VmDir, link_once, make_read_only, point_symlink, remove_name};
use crate::writer::{Writer, WriterOptions, is_sealed};

/// What a drive update reaches: the VMM that serves the drive (its API in production, an
/// engine in a test).
pub trait DriveUpdater {
    /// Runs `update` on the drive: settles it, then seals its writer or switches it to a child.
    fn update(&mut self, update: &DriveUpdate) -> std::result::Result<(), BoxError>;
}

/// What a drive's chain stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseSource<'a> {
    /// A raw file a store holds: `drive-<i>.base` is a symlink to it.
    File(&'a Path),
    /// A device descriptor already in the VM's directory, under this name.
    Device(&'a str),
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

/// The names of a cut in flight. The node keeps them until the cut ends, so that after a crash
/// it reads the writer's `sealed` byte and finishes or undoes the cut.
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

/// What the recovery of an interrupted cut did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutRecovery {
    /// The writer was sealed: the cut stands, and the drive names the child.
    Stood,
    /// The writer was not sealed: the drive names the writer again; the child and the sealed
    /// name are gone.
    Undone,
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

    /// The drive update and what follows it: the VMM seals the writer and serves the child; the
    /// node checks the writer is sealed, and if it is not, points the drive back at the writer
    /// and removes the child.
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
        if is_sealed(&vm.file(&pending.writer))? {
            // The answer may be lost while the cut stood.
            make_read_only(&vm.file(&pending.writer))?;
            return Ok(Cut {
                sealed: pending.sealed.clone(),
                child: pending.child.clone(),
            });
        }
        Self::undo(drive, pending)?;
        result?;
        NotSealedSnafu {
            name: pending.writer.clone(),
        }
        .fail()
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

    /// Recovers a cut a crash interrupted: reads the writer's `sealed` byte, and finishes the
    /// cut (sealed) or undoes it (not sealed).
    pub fn recover(drive: &Drive, pending: &PendingCut) -> Result<CutRecovery> {
        let vm = drive.vm();
        let writer = vm.file(&pending.writer);
        if is_sealed(&writer)? {
            ensure!(
                vm.file(&pending.child).exists(),
                RefusedSnafu {
                    reason: "the writer is sealed but the cut's child is gone",
                }
            );
            drive.point_at(&pending.child)?;
            make_read_only(&writer)?;
            return Ok(CutRecovery::Stood);
        }
        Self::undo(drive, pending)?;
        Ok(CutRecovery::Undone)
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

#[cfg(test)]
#[path = "cut.test.rs"]
mod tests;
