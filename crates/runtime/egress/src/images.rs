//! The NFSv3 read procedures inside an entry's image, read with the user-space EROFS reader:
//! `GETATTR`, `LOOKUP`, `ACCESS`, `READLINK`, `READ`, `READDIR`, `READDIRPLUS`, `FSSTAT`,
//! `FSINFO` and `PATHCONF`. A guest user's permissions are checked with its `AUTH_SYS` credential
//! against each inode's owner, group and mode; root reads everything and executes what anyone may.
//!
//! An image's directory gives each entry the cookie of the position, in the directory's data, of
//! the entry after it (the directory's size after the last), and a directory that omits `.`
//! lists it last, at the position of its size. The `..` of an image's root is its tree's root.
//! So file IDs, attributes and listing cookies are functions of the image.

use std::sync::Arc;

use crate::erofs::{
    BLOCK_SIZE, DirEntry, Erofs, Inode, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFREG,
    S_IFSOCK,
};
use crate::export::{Bytes, ExportEntry, ExportTables, Handle};
use crate::nfs::{
    ACCESS, FSINFO, FSSTAT, GETATTR, ImageFiles, LOOKUP, MAX_NAME, MAX_READ, NfsStatus, PATHCONF,
    READ, READDIR, READDIRPLUS, READLINK, fsinfo_body, pathconf_body, root_attributes,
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

/// The images of an export table, read for the guest's calls.
#[derive(Clone, Copy, Debug)]
pub struct TableImages<'a> {
    tables: &'a ExportTables,
}

impl<'a> TableImages<'a> {
    /// The images `tables` holds.
    pub fn new(tables: &'a ExportTables) -> Self {
        TableImages { tables }
    }

    fn image(&self, entry: &ExportEntry) -> Result<Arc<Erofs<Bytes>>, NfsStatus> {
        match self.tables.image(&entry.digest).map(|image| &image.reader) {
            Some(Ok(reader)) => Ok(Arc::clone(reader)),
            Some(Err(_)) => Err(NfsStatus::Io),
            None => Err(NfsStatus::Stale),
        }
    }
}

fn io(error: std::io::Error) -> NfsStatus {
    tracing::debug!(%error, "an export image read failed");
    NfsStatus::Io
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

/// One entry of a listing: its name, file ID, node and cookie.
struct Listed {
    name: Vec<u8>,
    file_id: u64,
    /// The node, or `None` for the tree's root.
    nid: Option<u64>,
    cookie: u64,
}

impl TableImages<'_> {
    fn listing(
        &self,
        image: &Erofs<Bytes>,
        entry: &ExportEntry,
        dir: &Inode,
    ) -> Result<Vec<Listed>, NfsStatus> {
        let mut entries: Vec<DirEntry> = image.read_dir(dir).map_err(io)?;
        entries.sort_by_key(|entry| entry.position);
        if !entries.iter().any(|entry| entry.name == b".") {
            entries.push(DirEntry {
                name: b".".to_vec(),
                nid: dir.nid,
                position: dir.size,
            });
        }
        let at_root = dir.nid == image.root_nid();
        let mut listed = Vec::with_capacity(entries.len());
        for (i, found) in entries.iter().enumerate() {
            let cookie = match entries.get(i + 1) {
                Some(next) => next.position,
                None if found.position >= dir.size => dir.size + 1,
                None => dir.size,
            };
            let (file_id, nid) = if at_root && found.name == b".." {
                (Handle::Root(entry.tree).file_id(), None)
            } else {
                (handle_of(entry, found.nid).file_id(), Some(found.nid))
            };
            listed.push(Listed {
                name: found.name.clone(),
                file_id,
                nid,
                cookie,
            });
        }
        Ok(listed)
    }

    #[allow(clippy::too_many_arguments)]
    fn readdir(
        &self,
        image: &Erofs<Bytes>,
        entry: &ExportEntry,
        dir: &Inode,
        auth: &AuthSys,
        arguments: &mut Xdr<'_>,
        plus: bool,
    ) -> Result<Vec<u8>, NfsStatus> {
        let (Some(cookie), Some(_verifier)) = (arguments.u64(), arguments.u64()) else {
            return Err(NfsStatus::Inval);
        };
        let count = if plus {
            let (Some(_dircount), Some(maxcount)) = (arguments.u32(), arguments.u32()) else {
                return Err(NfsStatus::Inval);
            };
            maxcount
        } else {
            arguments.u32().ok_or(NfsStatus::Inval)?
        };
        if !dir.is_dir() {
            return Err(NfsStatus::NotDir);
        }
        if permitted(dir, auth) & 0o4 == 0 {
            return Err(NfsStatus::Access);
        }
        let budget = (count as usize).min(MAX_READ as usize);
        let listing = self.listing(image, entry, dir)?;
        let mut out = XdrOut::default();
        post_op(&mut out, entry, dir);
        out.u64(0);
        let mut used = LISTING_FIXED;
        let mut written = 0usize;
        let mut eof = true;
        for listed in listing
            .iter()
            .filter(|listed| cookie == 0 || listed.cookie > cookie)
        {
            let mut cost = ENTRY_OVERHEAD + listed.name.len().next_multiple_of(4);
            if plus {
                cost += PLUS_OVERHEAD;
            }
            if used + cost > budget {
                eof = false;
                break;
            }
            used += cost;
            written += 1;
            out.u32(1)
                .u64(listed.file_id)
                .opaque(&listed.name)
                .u64(listed.cookie);
            if plus {
                match listed.nid {
                    Some(nid) => match image.inode(nid) {
                        Ok(inode) => {
                            post_op(&mut out, entry, &inode);
                            out.u32(1).opaque(&handle_of(entry, nid).encode());
                        }
                        Err(_) => {
                            out.u32(0).u32(0);
                        }
                    },
                    None => {
                        out.u32(1);
                        root_attributes(&mut out, entry.tree);
                        out.u32(1).opaque(&Handle::Root(entry.tree).encode());
                    }
                }
            }
        }
        if written == 0 && !eof {
            return Err(NfsStatus::TooSmall);
        }
        out.u32(0).u32(u32::from(eof));
        Ok(out.into_bytes())
    }

    fn lookup(
        &self,
        image: &Erofs<Bytes>,
        entry: &ExportEntry,
        dir: &Inode,
        auth: &AuthSys,
        arguments: &mut Xdr<'_>,
    ) -> Result<Vec<u8>, NfsStatus> {
        let name = arguments.opaque(MAX_NAME).ok_or(NfsStatus::NameTooLong)?;
        if !dir.is_dir() {
            return Err(NfsStatus::NotDir);
        }
        if permitted(dir, auth) & 0o1 == 0 {
            return Err(NfsStatus::Access);
        }
        let mut out = XdrOut::default();
        if name == b".." && dir.nid == image.root_nid() {
            out.opaque(&Handle::Root(entry.tree).encode()).u32(1);
            root_attributes(&mut out, entry.tree);
            post_op(&mut out, entry, dir);
            return Ok(out.into_bytes());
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
        post_op(&mut out, entry, &found);
        post_op(&mut out, entry, dir);
        Ok(out.into_bytes())
    }

    fn read(
        &self,
        image: &Erofs<Bytes>,
        entry: &ExportEntry,
        inode: &Inode,
        auth: &AuthSys,
        arguments: &mut Xdr<'_>,
    ) -> Result<Vec<u8>, NfsStatus> {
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
        let count = count.min(MAX_READ) as usize;
        let mut data = vec![0u8; count];
        let read = image.read(inode, offset, &mut data).map_err(io)?;
        data.truncate(read);
        let eof = offset.saturating_add(read as u64) >= inode.size;
        let mut out = XdrOut::default();
        post_op(&mut out, entry, inode);
        out.u32(read as u32).u32(u32::from(eof)).opaque(&data);
        Ok(out.into_bytes())
    }
}

impl ImageFiles for TableImages<'_> {
    fn root_inode(&self, entry: &ExportEntry) -> Result<u64, NfsStatus> {
        Ok(self.image(entry)?.root_nid())
    }

    fn attributes(&self, entry: &ExportEntry, nid: u64) -> Result<Vec<u8>, NfsStatus> {
        let image = self.image(entry)?;
        let inode = image.inode(nid).map_err(io)?;
        let mut out = XdrOut::default();
        attributes(&mut out, entry, &inode);
        Ok(out.into_bytes())
    }

    fn call(
        &self,
        entry: &ExportEntry,
        procedure: u32,
        nid: u64,
        arguments: &mut Xdr<'_>,
        auth: &AuthSys,
    ) -> Result<Vec<u8>, NfsStatus> {
        let image = self.image(entry)?;
        // A node the image does not hold is a handle no server of this image gave.
        let inode = image.inode(nid).map_err(|_| NfsStatus::Stale)?;
        let mut out = XdrOut::default();
        match procedure {
            GETATTR => attributes(&mut out, entry, &inode),
            LOOKUP => return self.lookup(&image, entry, &inode, auth, arguments),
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
                post_op(&mut out, entry, &inode);
                out.u32(asked & granted);
            }
            READLINK => {
                if !inode.is_symlink() {
                    return Err(NfsStatus::Inval);
                }
                let target = image.read_link(&inode).map_err(io)?;
                post_op(&mut out, entry, &inode);
                out.opaque(&target);
            }
            READ => return self.read(&image, entry, &inode, auth, arguments),
            READDIR => return self.readdir(&image, entry, &inode, auth, arguments, false),
            READDIRPLUS => return self.readdir(&image, entry, &inode, auth, arguments, true),
            FSSTAT => {
                let sb = image.superblock();
                post_op(&mut out, entry, &inode);
                out.u64(sb.blocks * BLOCK_SIZE)
                    .u64(0)
                    .u64(0)
                    .u64(sb.inodes)
                    .u64(0)
                    .u64(0)
                    .u32(0);
            }
            FSINFO => {
                post_op(&mut out, entry, &inode);
                fsinfo_body(&mut out);
            }
            PATHCONF => {
                post_op(&mut out, entry, &inode);
                pathconf_body(&mut out);
            }
            _ => return Err(NfsStatus::NotSupp),
        }
        Ok(out.into_bytes())
    }
}

#[cfg(test)]
#[path = "images.test.rs"]
mod tests;
