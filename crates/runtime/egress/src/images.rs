//! The NFSv3 read procedures inside an entry's image, read with the user-space EROFS reader:
//! `GETATTR`, `LOOKUP`, `ACCESS`, `READLINK`, `READ`, `READDIR`, `READDIRPLUS`, `FSSTAT`,
//! `FSINFO` and `PATHCONF`. A guest user's permissions are checked with its `AUTH_SYS` credential
//! against each inode's owner, group and mode; root reads everything and executes what anyone may.
//!
//! An image's directory gives each entry the cookie of the position, in the directory's data, of
//! the entry after it (the directory's size after the last), and a directory that omits `.`
//! lists it last, at the position of its size. The `..` of an image's root is its tree's root.
//! So file IDs, attributes and listing cookies are functions of the image.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::erofs::{
    BLOCK_SIZE, DirEntry, Erofs, ImageBytes, Inode, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK,
    S_IFREG, S_IFSOCK,
};
use crate::export::{Bytes, ExportEntry, ExportTable, Handle, Tree};
use crate::nfs::{
    ACCESS, FSINFO, FSSTAT, GETATTR, ImageFiles, LOOKUP, MAX_NAME, MAX_READ, NfsStatus, PATHCONF,
    READ, READDIR, READDIRPLUS, READLINK, fsinfo_body, listing_arguments, pathconf_body,
    root_attributes,
};
use crate::rpc::{AuthSys, Xdr, XdrOut};

/// The access bits of `ACCESS`.
const ACCESS_READ: u32 = 0x01;
const ACCESS_LOOKUP: u32 = 0x02;
const ACCESS_EXECUTE: u32 = 0x20;

/// The bytes one listing entry costs a reply beside its name: the list's flag, the file ID, the
/// name's length and the cookie.
const ENTRY_OVERHEAD: usize = 4 + 8 + 4 + 8;
/// What a `READDIRPLUS` entry adds: attributes and a handle.
const PLUS_OVERHEAD: usize = 4 + 84 + 4 + 4 + 32;
/// The fixed part of a listing's reply: attributes, the verifier, the end.
const LISTING_FIXED: usize = 4 + 84 + 8 + 8;

/// The most bytes of a file that a call reads from the host's memory with no thread of its own.
pub const HELD_READ: u32 = 64 << 10;

/// The images of an export table, read for the guest's calls.
#[derive(Clone, Copy, Debug)]
pub struct TableImages<'a> {
    table: &'a ExportTable,
    /// Set where a read of the held images was not held; none where a read may wait for the disk.
    missed: Option<&'a AtomicBool>,
}

/// An image's bytes as a call reads them.
#[derive(Debug)]
struct View<'a> {
    bytes: &'a Bytes,
    missed: Option<&'a AtomicBool>,
}

impl ImageBytes for View<'_> {
    fn len(&self) -> u64 {
        self.bytes.len()
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let Some(missed) = self.missed else {
            return self.bytes.read_exact_at(offset, buf);
        };
        let read = self.bytes.read_held_at(offset, buf);
        if matches!(&read, Err(error) if error.kind() == std::io::ErrorKind::WouldBlock) {
            missed.store(true, Ordering::Relaxed);
        }
        read
    }
}

impl<'a> TableImages<'a> {
    /// The images `table` names.
    pub fn new(table: &'a ExportTable) -> Self {
        TableImages {
            table,
            missed: None,
        }
    }

    /// The images `table` names, read from the host's memory alone and for a short while: a
    /// listing and a read past [`HELD_READ`] are not for these. A call that needs what is not
    /// there, or that takes longer, sets `missed`, and what it answered is no answer.
    pub fn held(table: &'a ExportTable, missed: &'a AtomicBool) -> Self {
        TableImages {
            table,
            missed: Some(missed),
        }
    }

    fn image(&self, entry: &ExportEntry) -> Result<Erofs<View<'a>>, NfsStatus> {
        let image = self.table.image(entry).ok_or(NfsStatus::Stale)?;
        let reader = match self.missed {
            None => image.reader(),
            Some(missed) => image.opened().ok_or_else(|| {
                missed.store(true, Ordering::Relaxed);
                NfsStatus::Io
            })?,
        };
        let missed = self.missed;
        let reader = reader.map_err(|_| NfsStatus::Io)?;
        Ok(reader.through(|bytes| View { bytes, missed }))
    }

    /// Refuses a call that is not `quick` where only a quick one is answered.
    fn is_quick(&self, quick: bool) -> Result<(), NfsStatus> {
        match self.missed {
            Some(missed) if !quick => {
                missed.store(true, Ordering::Relaxed);
                Err(NfsStatus::Io)
            }
            _ => Ok(()),
        }
    }

    /// The attributes of the root of `tree`, behind the word that says they are there.
    fn post_op_root(&self, out: &mut XdrOut, tree: Tree) {
        out.u32(1);
        root_attributes(out, tree, self.table.count(tree));
    }
}

fn io(error: std::io::Error) -> NfsStatus {
    tracing::debug!(%error, "an export image read failed");
    NfsStatus::Io
}

/// What an inode that did not read answers: a node the image does not hold is a handle that no
/// server of this image gave, and a disk that does not read is no fault of the handle.
fn no_inode(error: std::io::Error) -> NfsStatus {
    if error.kind() == std::io::ErrorKind::InvalidData {
        return NfsStatus::Stale;
    }
    io(error)
}

/// The NFS type of a mode.
fn file_type(mode: u16) -> u32 {
    match mode & crate::erofs::S_IFMT {
        S_IFREG => 1,
        S_IFDIR => 2,
        S_IFBLK => 3,
        S_IFCHR => 4,
        S_IFLNK => 5,
        S_IFSOCK => 6,
        S_IFIFO => 7,
        _ => 1,
    }
}

fn handle_of(entry: &ExportEntry, nid: u64) -> Handle {
    Handle::File {
        index: entry.index,
        digest_prefix: entry.digest_prefix(),
        inode: nid,
    }
}

/// An inode's `fattr3`, in its entry's tree.
fn attributes(out: &mut XdrOut, entry: &ExportEntry, inode: &Inode) {
    let (major, minor) = (
        (inode.rdev & 0xf_ff00) >> 8,
        (inode.rdev & 0xff) | ((inode.rdev >> 12) & 0xf_ff00),
    );
    out.u32(file_type(inode.mode))
        .u32(u32::from(inode.mode & 0o7777))
        .u32(inode.nlink)
        .u32(inode.uid)
        .u32(inode.gid)
        .u64(inode.size)
        .u64(inode.used())
        .u32(major)
        .u32(minor)
        .u64(entry.tree.fsid())
        .u64(handle_of(entry, inode.nid).file_id());
    let seconds = u32::try_from(inode.mtime.max(0)).unwrap_or(u32::MAX);
    for _ in 0..3 {
        out.u32(seconds).u32(inode.mtime_nsec);
    }
}

/// Post-operation attributes: present.
fn post_op(out: &mut XdrOut, entry: &ExportEntry, inode: &Inode) {
    out.u32(1);
    attributes(out, entry, inode);
}

/// The permission bits (read 4, write 2, execute 1) `auth` holds on `inode`.
fn permitted(inode: &Inode, auth: &AuthSys) -> u16 {
    let mode = inode.mode;
    if auth.uid == 0 {
        let any_execute = mode & 0o111 != 0 || inode.is_dir();
        return 0o6 | u16::from(any_execute);
    }
    if auth.uid == inode.uid {
        (mode >> 6) & 0o7
    } else if auth.gid == inode.gid || auth.groups.contains(&inode.gid) {
        (mode >> 3) & 0o7
    } else {
        mode & 0o7
    }
}

/// The most entries of one reply that carries their attributes: each reads an inode, from a disk
/// that may be cold.
const MAX_PLUS_ENTRIES: usize = 1_024;

/// A listing as it is written.
struct Page<'a> {
    images: TableImages<'a>,
    image: &'a Erofs<View<'a>>,
    entry: &'a ExportEntry,
    /// Whether the listed directory is the image's root, whose `..` is its tree's.
    at_root: bool,
    plus: bool,
    budget: usize,
    used: usize,
    written: usize,
}

impl Page<'_> {
    /// Writes `found` where the page has room for it; answers whether it had.
    fn add(&mut self, out: &mut XdrOut, found: &DirEntry<'_>) -> bool {
        let mut cost = ENTRY_OVERHEAD + found.name.len().next_multiple_of(4);
        if self.plus {
            cost += PLUS_OVERHEAD;
        }
        if self.used + cost > self.budget || (self.plus && self.written == MAX_PLUS_ENTRIES) {
            return false;
        }
        self.used += cost;
        self.written += 1;
        let tree = self.entry.tree;
        let handle = if self.at_root && found.name == b".." {
            Handle::Root(tree)
        } else {
            handle_of(self.entry, found.nid)
        };
        out.u32(1)
            .u64(handle.file_id())
            .opaque(found.name)
            .u64(found.next);
        if !self.plus {
            return true;
        }
        match handle {
            Handle::Root(_) => self.images.post_op_root(out, tree),
            Handle::File { inode, .. } => match self.image.inode(inode) {
                Ok(inode) => post_op(out, self.entry, &inode),
                Err(_) => {
                    out.u32(0).u32(0);
                    return true;
                }
            },
        }
        out.u32(1).opaque(&handle.encode());
        true
    }
}

impl TableImages<'_> {
    #[allow(clippy::too_many_arguments)]
    fn readdir(
        &self,
        image: &Erofs<View<'_>>,
        entry: &ExportEntry,
        dir: &Inode,
        auth: &AuthSys,
        arguments: &mut Xdr<'_>,
        plus: bool,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        self.is_quick(false)?;
        let (cookie, budget) = listing_arguments(plus, arguments)?;
        if !dir.is_dir() {
            return Err(NfsStatus::NotDir);
        }
        if permitted(dir, auth) & 0o4 == 0 {
            return Err(NfsStatus::Access);
        }
        post_op(out, entry, dir);
        out.u64(0);
        let mut page = Page {
            images: *self,
            image,
            entry,
            at_root: dir.nid == image.root_nid(),
            plus,
            budget,
            used: LISTING_FIXED,
            written: 0,
        };
        let mut eof = image
            .list(dir, cookie, |found| page.add(out, &found))
            .map_err(io)?;
        // The cookie of a `.` that the directory omits is past its size.
        if eof && cookie <= dir.size && image.lookup(dir, b".").map_err(io)?.is_none() {
            let itself = DirEntry {
                name: b".",
                nid: dir.nid,
                position: dir.size,
                next: dir.size + 1,
            };
            eof = page.add(out, &itself);
        }
        if page.written == 0 && !eof {
            return Err(NfsStatus::TooSmall);
        }
        out.u32(0).u32(u32::from(eof));
        Ok(())
    }

    fn lookup(
        &self,
        image: &Erofs<View<'_>>,
        entry: &ExportEntry,
        dir: &Inode,
        auth: &AuthSys,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        let name = arguments.opaque(MAX_NAME).ok_or(NfsStatus::NameTooLong)?;
        if !dir.is_dir() {
            return Err(NfsStatus::NotDir);
        }
        if permitted(dir, auth) & 0o1 == 0 {
            return Err(NfsStatus::Access);
        }
        if name == b".." && dir.nid == image.root_nid() {
            out.opaque(&Handle::Root(entry.tree).encode());
            self.post_op_root(out, entry.tree);
            post_op(out, entry, dir);
            return Ok(());
        }
        let nid = if name == b"." {
            dir.nid
        } else {
            image
                .lookup(dir, name)
                .map_err(io)?
                .ok_or(NfsStatus::NoEnt)?
        };
        let found = image.inode(nid).map_err(io)?;
        out.opaque(&handle_of(entry, nid).encode());
        post_op(out, entry, &found);
        post_op(out, entry, dir);
        Ok(())
    }

    fn read(
        &self,
        image: &Erofs<View<'_>>,
        entry: &ExportEntry,
        inode: &Inode,
        auth: &AuthSys,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        let (Some(offset), Some(count)) = (arguments.u64(), arguments.u32()) else {
            return Err(NfsStatus::Inval);
        };
        if inode.is_dir() {
            return Err(NfsStatus::IsDir);
        }
        if !inode.is_file() {
            return Err(NfsStatus::Inval);
        }
        // The owner reads its own file whatever its mode, as a kernel server lets it.
        if auth.uid != inode.uid && permitted(inode, auth) & 0o5 == 0 {
            return Err(NfsStatus::Access);
        }
        let left = inode.size.saturating_sub(offset);
        // At most 1 MiB.
        let count = u64::from(count.min(MAX_READ)).min(left) as u32;
        self.is_quick(count <= HELD_READ)?;
        post_op(out, entry, inode);
        out.u32(count).u32(u32::from(u64::from(count) == left));
        // The data goes from the image to its place in the reply.
        out.opaque_with(count as usize, |data| {
            image.read(inode, offset, data).map(|_read| ())
        })
        .map_err(io)
    }
}

impl ImageFiles for TableImages<'_> {
    fn root_inode(&self, entry: &ExportEntry) -> Result<u64, NfsStatus> {
        Ok(self.image(entry)?.root_nid())
    }

    fn attributes(&self, entry: &ExportEntry, nid: u64, out: &mut XdrOut) -> Result<(), NfsStatus> {
        let inode = self.image(entry)?.inode(nid).map_err(io)?;
        attributes(out, entry, &inode);
        Ok(())
    }

    fn call(
        &self,
        entry: &ExportEntry,
        procedure: u32,
        nid: u64,
        arguments: &mut Xdr<'_>,
        auth: &AuthSys,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        let image = &self.image(entry)?;
        let inode = image.inode(nid).map_err(no_inode)?;
        match procedure {
            GETATTR => attributes(out, entry, &inode),
            LOOKUP => return self.lookup(image, entry, &inode, auth, arguments, out),
            ACCESS => {
                let asked = arguments.u32().ok_or(NfsStatus::Inval)?;
                let bits = permitted(&inode, auth);
                let mut granted = 0;
                if bits & 0o4 != 0 {
                    granted |= ACCESS_READ;
                }
                if bits & 0o1 != 0 {
                    granted |= if inode.is_dir() {
                        ACCESS_LOOKUP
                    } else {
                        ACCESS_EXECUTE
                    };
                }
                post_op(out, entry, &inode);
                out.u32(asked & granted);
            }
            READLINK => {
                if !inode.is_symlink() {
                    return Err(NfsStatus::Inval);
                }
                let target = image.read_link(&inode).map_err(io)?;
                post_op(out, entry, &inode);
                out.opaque(&target);
            }
            READ => return self.read(image, entry, &inode, auth, arguments, out),
            READDIR => return self.readdir(image, entry, &inode, auth, arguments, false, out),
            READDIRPLUS => return self.readdir(image, entry, &inode, auth, arguments, true, out),
            FSSTAT => {
                let sb = image.superblock();
                post_op(out, entry, &inode);
                out.u64(sb.blocks * BLOCK_SIZE)
                    .u64(0)
                    .u64(0)
                    .u64(sb.inodes)
                    .u64(0)
                    .u64(0)
                    .u32(0);
            }
            FSINFO => {
                post_op(out, entry, &inode);
                fsinfo_body(out);
            }
            PATHCONF => {
                post_op(out, entry, &inode);
                pathconf_body(out);
            }
            _ => return Err(NfsStatus::NotSupp),
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "images.test.rs"]
mod tests;
