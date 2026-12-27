//! The export server's programs: MOUNT (`NULL`, `MNT`, `UMNT`, `UMNTALL`, `EXPORT`) for
//! `/mounts` and `/exports`, and NFSv3. Every write procedure answers `NFS3ERR_ROFS`; the
//! trees' roots are answered from the export table; reads inside an image go to [`ImageFiles`].
//! `FSINFO` answers the properties `LINK`, `SYMLINK` and `HOMOGENEOUS`; the READDIR cookie
//! verifier is always 0.

use crate::export::{ExportEntry, ExportTable, HANDLE_BYTES, Handle, Tree};
use crate::metrics::Procedure;
use crate::rpc::{AUTH_SYS, Accept, AuthSys, Call, Xdr, XdrOut, accepted};

/// The MOUNT program.
pub const MOUNT_PROGRAM: u32 = 100_005;
/// The NFS program.
pub const NFS_PROGRAM: u32 = 100_003;
/// The version of both.
pub const VERSION: u32 = 3;
/// The longest MOUNT path.
pub const MAX_MOUNT_PATH: usize = 1_024;
/// The longest name.
pub const MAX_NAME: usize = 255;
/// The largest handle on the wire.
pub const MAX_HANDLE_WIRE: usize = 64;
/// The largest READ.
pub const MAX_READ: u32 = 1 << 20;

/// What `call` asks, as the metrics name it.
pub(crate) fn procedure_of(call: &Call<'_>) -> Procedure {
    match (call.program, call.procedure) {
        (NFS_PROGRAM, GETATTR) => Procedure::Getattr,
        (NFS_PROGRAM, LOOKUP) => Procedure::Lookup,
        (NFS_PROGRAM, ACCESS) => Procedure::Access,
        (NFS_PROGRAM, READLINK) => Procedure::Readlink,
        (NFS_PROGRAM, READ) => Procedure::Read,
        (NFS_PROGRAM, READDIR) => Procedure::Readdir,
        (NFS_PROGRAM, READDIRPLUS) => Procedure::Readdirplus,
        _ => Procedure::Other,
    }
}

/// An NFSv3 status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NfsStatus {
    Ok = 0,
    NoEnt = 2,
    Io = 5,
    Access = 13,
    NotDir = 20,
    IsDir = 21,
    Inval = 22,
    Rofs = 30,
    NameTooLong = 63,
    Stale = 70,
    BadHandle = 10_001,
    NotSupp = 10_004,
    TooSmall = 10_005,
}

/// Reads inside an entry's image: every NFSv3 read procedure on a file handle. Each writes into
/// the reply; what it wrote before it failed is taken back.
pub trait ImageFiles {
    /// The root inode of an entry's image.
    fn root_inode(&self, entry: &ExportEntry) -> Result<u64, NfsStatus>;

    /// Writes the `fattr3` of `inode` of an entry's image.
    fn attributes(
        &self,
        _entry: &ExportEntry,
        _inode: u64,
        _out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        Err(NfsStatus::NotSupp)
    }

    /// Answers `procedure` on `inode` of `entry`'s image: writes the reply's body after the
    /// status, or answers the status of a failure.
    fn call(
        &self,
        entry: &ExportEntry,
        procedure: u32,
        inode: u64,
        arguments: &mut Xdr<'_>,
        auth: &AuthSys,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus>;
}

/// The export server of one admission's table.
#[derive(Debug)]
pub struct ExportServer<'a, F> {
    table: &'a ExportTable,
    files: &'a F,
}

const WRITE_PROCEDURES: [(u32, usize); 11] = [
    (2, 8),   // SETATTR: wcc_data
    (7, 8),   // WRITE
    (8, 8),   // CREATE: dir_wcc
    (9, 8),   // MKDIR
    (10, 8),  // SYMLINK
    (11, 8),  // MKNOD
    (12, 8),  // REMOVE
    (13, 8),  // RMDIR
    (14, 16), // RENAME: fromdir_wcc, todir_wcc
    (15, 12), // LINK: file_attributes, linkdir_wcc
    (21, 8),  // COMMIT
];

pub(crate) const GETATTR: u32 = 1;
pub(crate) const LOOKUP: u32 = 3;
pub(crate) const ACCESS: u32 = 4;
pub(crate) const READLINK: u32 = 5;
pub(crate) const READ: u32 = 6;
pub(crate) const READDIR: u32 = 16;
pub(crate) const READDIRPLUS: u32 = 17;
pub(crate) const FSSTAT: u32 = 18;
pub(crate) const FSINFO: u32 = 19;
pub(crate) const PATHCONF: u32 = 20;

impl<'a, F: ImageFiles> ExportServer<'a, F> {
    /// The server of `table`.
    pub fn new(table: &'a ExportTable, files: &'a F) -> Self {
        ExportServer { table, files }
    }

    /// The record-marked reply to `call`.
    pub fn dispatch(&self, call: &Call<'_>) -> Vec<u8> {
        let mut arguments = Xdr::new(call.arguments);
        let mut out = accepted(call.xid, Accept::Success);
        let answered = match (call.program, call.version) {
            (MOUNT_PROGRAM, VERSION) => mount(call, &mut arguments, &mut out),
            (NFS_PROGRAM, VERSION) => self.nfs(call, &mut arguments, &mut out),
            (MOUNT_PROGRAM | NFS_PROGRAM, _) => Err(Accept::ProgramMismatch),
            _ => Err(Accept::ProgramUnavailable),
        };
        if let Err(refused) = answered {
            out = accepted(call.xid, refused);
        }
        out.into_record()
    }

    fn nfs(
        &self,
        call: &Call<'_>,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<(), Accept> {
        if call.procedure == 0 {
            return Ok(());
        }
        if call.procedure > 21 {
            return Err(Accept::ProcedureUnavailable);
        }
        if let Some((_, zeros)) = WRITE_PROCEDURES
            .iter()
            .find(|(procedure, _)| *procedure == call.procedure)
        {
            out.u32(NfsStatus::Rofs as u32);
            for _ in 0..zeros / 4 {
                out.u32(0);
            }
            return Ok(());
        }
        let body = out.len();
        if let Err(status) = self.read_only(call, arguments, out)? {
            out.truncate(body);
            out.u32(status as u32);
            // Every other refusal says that it has no attributes to give.
            if call.procedure != GETATTR {
                out.u32(0);
            }
        }
        Ok(())
    }

    fn read_only(
        &self,
        call: &Call<'_>,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<Result<(), NfsStatus>, Accept> {
        // Only AUTH_SYS reaches the trees: a guest user's permissions are checked with it.
        let Some(auth) = &call.auth else {
            return Ok(Err(NfsStatus::Access));
        };
        let Some(handle_bytes) = arguments.opaque(MAX_HANDLE_WIRE) else {
            return Err(Accept::GarbageArguments);
        };
        Ok(match Handle::decode(handle_bytes) {
            None if handle_bytes.len() != HANDLE_BYTES => Err(NfsStatus::BadHandle),
            None => Err(NfsStatus::Stale),
            Some(Handle::Root(tree)) => self.root(call.procedure, tree, arguments, out),
            Some(handle @ Handle::File { inode, .. }) => match self.table.resolve(&handle) {
                None => Err(NfsStatus::Stale),
                Some(entry) => {
                    out.u32(NfsStatus::Ok as u32);
                    self.files
                        .call(entry, call.procedure, inode, arguments, auth, out)
                }
            },
        })
    }

    /// The attributes of `tree`'s root, behind the word that says they are there.
    fn post_op_root(&self, out: &mut XdrOut, tree: Tree) {
        out.u32(1);
        root_attributes(out, tree, self.table.count(tree));
    }

    fn root(
        &self,
        procedure: u32,
        tree: Tree,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        match procedure {
            GETATTR => {
                out.u32(NfsStatus::Ok as u32);
                root_attributes(out, tree, self.table.count(tree));
            }
            ACCESS => {
                let asked = arguments.u32().ok_or(NfsStatus::Inval)?;
                out.u32(NfsStatus::Ok as u32);
                self.post_op_root(out, tree);
                // A tree's root is a read-only directory anyone lists and enters.
                out.u32(asked & (0x01 | 0x02 | 0x20));
            }
            FSSTAT => {
                out.u32(NfsStatus::Ok as u32);
                self.post_op_root(out, tree);
                out.u64(0).u64(0).u64(0).u64(0).u64(0).u64(0).u32(0);
            }
            FSINFO => {
                out.u32(NfsStatus::Ok as u32);
                self.post_op_root(out, tree);
                fsinfo_body(out);
            }
            PATHCONF => {
                out.u32(NfsStatus::Ok as u32);
                self.post_op_root(out, tree);
                pathconf_body(out);
            }
            READ => return Err(NfsStatus::IsDir),
            LOOKUP => return self.look_up_in_root(tree, arguments, out),
            READDIR => return self.list_root(false, tree, arguments, out),
            READDIRPLUS => return self.list_root(true, tree, arguments, out),
            _ => return Err(NfsStatus::NotSupp),
        }
        Ok(())
    }

    fn look_up_in_root(
        &self,
        tree: Tree,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        let name = arguments.opaque(MAX_NAME).ok_or(NfsStatus::NameTooLong)?;
        // No entry has a name that is no text.
        let name = std::str::from_utf8(name).unwrap_or_default();
        if name == "." || name == ".." {
            out.u32(NfsStatus::Ok as u32)
                .opaque(&Handle::Root(tree).encode());
            self.post_op_root(out, tree);
        } else if let Some(entry) = self.table.named(tree, name) {
            let inode = self.files.root_inode(entry)?;
            let handle = Handle::File {
                index: entry.index,
                digest_prefix: entry.digest_prefix(),
                inode,
            };
            out.u32(NfsStatus::Ok as u32).opaque(&handle.encode());
            self.post_op_entry(out, entry, inode);
        } else {
            out.u32(NfsStatus::NoEnt as u32);
        }
        self.post_op_root(out, tree);
        Ok(())
    }

    /// The attributes of `inode` of an entry's image, or the word that says there are none.
    fn post_op_entry(&self, out: &mut XdrOut, entry: &ExportEntry, inode: u64) -> bool {
        let at = out.len();
        out.u32(1);
        let written = self.files.attributes(entry, inode, out).is_ok();
        if !written {
            out.truncate(at);
            out.u32(0);
        }
        written
    }

    fn list_root(
        &self,
        plus: bool,
        tree: Tree,
        arguments: &mut Xdr<'_>,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        let body = out.len();
        let (cookie, budget) = listing_arguments(plus, arguments)?;
        out.u32(NfsStatus::Ok as u32);
        self.post_op_root(out, tree);
        out.u64(0);
        let listing = self.table.list_root(tree, cookie, |entry| {
            self.files.root_inode(entry).unwrap_or(0)
        });
        let (mut written, mut eof) = (0, true);
        for listed in listing {
            let at = out.len();
            out.u32(1)
                .u64(listed.handle.file_id())
                .opaque(listed.name.as_bytes())
                .u64(listed.cookie);
            if plus {
                let known = match (listed.entry, listed.handle) {
                    (Some(entry), Handle::File { inode, .. }) => {
                        self.post_op_entry(out, entry, inode)
                    }
                    // `.` and `..`: the root itself.
                    _ => {
                        self.post_op_root(out, tree);
                        true
                    }
                };
                if known {
                    out.u32(1).opaque(&listed.handle.encode());
                } else {
                    out.u32(0);
                }
            }
            // The end of the list takes 8 bytes.
            if out.len() - body + 8 > budget {
                out.truncate(at);
                eof = false;
                break;
            }
            written += 1;
        }
        if written == 0 && !eof {
            return Err(NfsStatus::TooSmall);
        }
        out.u32(0).u32(u32::from(eof));
        Ok(())
    }
}

/// The cookie a listing goes on from, and the most bytes of its reply. The client's bound on the
/// names alone (`dircount`) is not kept: it has room for the whole reply, and a page that ended
/// at that bound would take it more calls.
pub(crate) fn listing_arguments(
    plus: bool,
    arguments: &mut Xdr<'_>,
) -> Result<(u64, usize), NfsStatus> {
    let mut read = || {
        let cookie = arguments.u64()?;
        let _verifier = arguments.u64()?;
        if plus {
            let _dircount = arguments.u32()?;
        }
        Some((cookie, arguments.u32()?.min(MAX_READ) as usize))
    };
    read().ok_or(NfsStatus::Inval)
}

fn mount(call: &Call<'_>, arguments: &mut Xdr<'_>, out: &mut XdrOut) -> Result<(), Accept> {
    match call.procedure {
        0 | 4 => {}
        1 => {
            let path = arguments
                .string(MAX_MOUNT_PATH)
                .ok_or(Accept::GarbageArguments)?;
            match Tree::of_path(path) {
                Some(tree) => {
                    out.u32(0)
                        .opaque(&Handle::Root(tree).encode())
                        .u32(1)
                        .u32(AUTH_SYS);
                }
                None => {
                    out.u32(2);
                }
            }
        }
        3 => {
            arguments
                .string(MAX_MOUNT_PATH)
                .ok_or(Accept::GarbageArguments)?;
        }
        5 => {
            for tree in [Tree::Mounts, Tree::Exports] {
                out.u32(1).opaque(tree.path().as_bytes()).u32(0);
            }
            out.u32(0);
        }
        _ => return Err(Accept::ProcedureUnavailable),
    }
    Ok(())
}

/// The body of `FSINFO` after its attributes: reads, writes and listings of at most 1 MiB, the
/// properties `LINK`, `SYMLINK` and `HOMOGENEOUS`.
pub(crate) fn fsinfo_body(out: &mut XdrOut) {
    out.u32(MAX_READ).u32(MAX_READ).u32(4_096);
    out.u32(MAX_READ).u32(MAX_READ).u32(4_096);
    out.u32(MAX_READ).u64(u64::MAX >> 1).u32(0).u32(1);
    out.u32(0x1 | 0x2 | 0x8);
}

/// The body of `PATHCONF` after its attributes.
pub(crate) fn pathconf_body(out: &mut XdrOut) {
    out.u32(u32::MAX)
        .u32(MAX_NAME as u32)
        .u32(1)
        .u32(1)
        .u32(0)
        .u32(1);
}

/// The attributes of the root of a tree with `entries` entries: a read-only directory whose file
/// ID is 1, in the tree's `fsid`. Its links, its size and its times follow from that number, so a
/// guest that listed the tree sees that an entry came and lists it again; the same entries answer
/// the same attributes on every node.
pub(crate) fn root_attributes(out: &mut XdrOut, tree: Tree, entries: u32) {
    let size = 4_096 * (u64::from(entries) + 1);
    out.u32(2).u32(0o555).u32(entries + 2).u32(0).u32(0);
    out.u64(size).u64(size).u32(0).u32(0);
    out.u64(tree.fsid()).u64(1);
    for _ in 0..3 {
        out.u32(entries).u32(0);
    }
}

#[cfg(test)]
#[path = "nfs.test.rs"]
mod tests;
