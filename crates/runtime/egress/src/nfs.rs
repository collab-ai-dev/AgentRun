//! The export server's programs: MOUNT (`NULL`, `MNT`, `UMNT`, `UMNTALL`, `EXPORT`) for
//! `/mounts` and `/exports`, and NFSv3. Every write procedure answers `NFS3ERR_ROFS`; the
//! trees' roots are answered from the export table; reads inside an image go to [`ImageFiles`].
//! `FSINFO` answers the properties `LINK`, `SYMLINK` and `HOMOGENEOUS`; the READDIR cookie
//! verifier is always 0.

use crate::admission::AdmissionKey;
use crate::export::{ExportEntry, ExportTables, HANDLE_BYTES, Handle, Tree};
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

/// Reads inside an entry's image: every NFSv3 read procedure on a file handle.
pub trait ImageFiles {
    /// The root inode of an entry's image.
    fn root_inode(&self, entry: &ExportEntry) -> Result<u64, NfsStatus>;

    /// The `fattr3` of `inode` of an entry's image.
    fn attributes(&self, _entry: &ExportEntry, _inode: u64) -> Result<Vec<u8>, NfsStatus> {
        Err(NfsStatus::NotSupp)
    }

    /// Answers `procedure` on `inode` of `entry`'s image: the reply body after the status, or
    /// the status of a failure.
    fn call(
        &self,
        entry: &ExportEntry,
        procedure: u32,
        inode: u64,
        arguments: &mut Xdr<'_>,
        auth: &AuthSys,
    ) -> Result<Vec<u8>, NfsStatus>;
}

/// The export server of one admission.
#[derive(Debug)]
pub struct ExportServer<'a, F> {
    tables: &'a ExportTables,
    key: &'a AdmissionKey,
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
    /// The server of `key`'s table.
    pub fn new(tables: &'a ExportTables, key: &'a AdmissionKey, files: &'a F) -> Self {
        ExportServer { tables, key, files }
    }

    /// The record-marked reply to `call`.
    pub fn dispatch(&self, call: &Call<'_>) -> Vec<u8> {
        let mut arguments = Xdr::new(call.arguments);
        match (call.program, call.version) {
            (MOUNT_PROGRAM, VERSION) => self.mount(call, &mut arguments),
            (NFS_PROGRAM, VERSION) => self.nfs(call, &mut arguments),
            (MOUNT_PROGRAM | NFS_PROGRAM, _) => accepted(call.xid, Accept::ProgramMismatch, &[]),
            _ => accepted(call.xid, Accept::ProgramUnavailable, &[]),
        }
    }

    fn mount(&self, call: &Call<'_>, arguments: &mut Xdr<'_>) -> Vec<u8> {
        let mut body = XdrOut::default();
        match call.procedure {
            0 | 4 => {}
            1 => {
                let Some(path) = arguments.string(MAX_MOUNT_PATH) else {
                    return accepted(call.xid, Accept::GarbageArguments, &[]);
                };
                match Tree::of_path(path) {
                    Some(tree) => {
                        body.u32(0)
                            .opaque(&Handle::Root(tree).encode())
                            .u32(1)
                            .u32(AUTH_SYS);
                    }
                    None => {
                        body.u32(2);
                    }
                }
            }
            3 => {
                if arguments.string(MAX_MOUNT_PATH).is_none() {
                    return accepted(call.xid, Accept::GarbageArguments, &[]);
                }
            }
            5 => {
                for tree in [Tree::Mounts, Tree::Exports] {
                    body.u32(1).opaque(tree.path().as_bytes()).u32(0);
                }
                body.u32(0);
            }
            _ => return accepted(call.xid, Accept::ProcedureUnavailable, &[]),
        }
        accepted(call.xid, Accept::Success, &body.into_bytes())
    }

    fn nfs(&self, call: &Call<'_>, arguments: &mut Xdr<'_>) -> Vec<u8> {
        if call.procedure == 0 {
            return accepted(call.xid, Accept::Success, &[]);
        }
        if call.procedure > 21 {
            return accepted(call.xid, Accept::ProcedureUnavailable, &[]);
        }
        if let Some((_, zeros)) = WRITE_PROCEDURES
            .iter()
            .find(|(procedure, _)| *procedure == call.procedure)
        {
            let mut body = XdrOut::default();
            body.u32(NfsStatus::Rofs as u32);
            for _ in 0..zeros / 4 {
                body.u32(0);
            }
            return accepted(call.xid, Accept::Success, &body.into_bytes());
        }
        let Some(auth) = &call.auth else {
            // Only AUTH_SYS reaches the trees: a guest user's permissions are checked with it.
            let mut body = XdrOut::default();
            body.u32(NfsStatus::Access as u32).u32(0);
            return accepted(call.xid, Accept::Success, &body.into_bytes());
        };
        let Some(handle_bytes) = arguments.opaque(MAX_HANDLE_WIRE) else {
            return accepted(call.xid, Accept::GarbageArguments, &[]);
        };
        let body = match Handle::decode(handle_bytes) {
            None if handle_bytes.len() != HANDLE_BYTES => status_only(NfsStatus::BadHandle),
            None => status_only(NfsStatus::Stale),
            Some(Handle::Root(tree)) => self.root(call.procedure, tree, arguments),
            Some(handle @ Handle::File { inode, .. }) => match self
                .tables
                .resolve(self.key, &handle)
            {
                None => status_only(NfsStatus::Stale),
                Some(entry) => match self
                    .files
                    .call(entry, call.procedure, inode, arguments, auth)
                {
                    Ok(body) => {
                        let mut out = XdrOut::default();
                        out.u32(NfsStatus::Ok as u32);
                        let mut bytes = out.into_bytes();
                        bytes.extend_from_slice(&body);
                        bytes
                    }
                    Err(status) => status_only(status),
                },
            },
        };
        accepted(call.xid, Accept::Success, &body)
    }

    fn root(&self, procedure: u32, tree: Tree, arguments: &mut Xdr<'_>) -> Vec<u8> {
        let mut body = XdrOut::default();
        match procedure {
            GETATTR => {
                body.u32(NfsStatus::Ok as u32);
                root_attributes(&mut body, tree);
            }
            ACCESS => {
                let Some(asked) = arguments.u32() else {
                    return status_only(NfsStatus::Inval);
                };
                body.u32(NfsStatus::Ok as u32).u32(1);
                root_attributes(&mut body, tree);
                // A tree's root is a read-only directory anyone lists and enters.
                body.u32(asked & (0x01 | 0x02 | 0x20));
            }
            FSSTAT => {
                body.u32(NfsStatus::Ok as u32).u32(1);
                root_attributes(&mut body, tree);
                body.u64(0).u64(0).u64(0).u64(0).u64(0).u64(0).u32(0);
            }
            FSINFO => {
                body.u32(NfsStatus::Ok as u32).u32(1);
                root_attributes(&mut body, tree);
                fsinfo_body(&mut body);
            }
            PATHCONF => {
                body.u32(NfsStatus::Ok as u32).u32(1);
                root_attributes(&mut body, tree);
                pathconf_body(&mut body);
            }
            LOOKUP => {
                let Some(name) = arguments.string(MAX_NAME) else {
                    return status_only(NfsStatus::Inval);
                };
                if name == "." || name == ".." {
                    body.u32(NfsStatus::Ok as u32)
                        .opaque(&Handle::Root(tree).encode())
                        .u32(1);
                    root_attributes(&mut body, tree);
                    body.u32(1);
                    root_attributes(&mut body, tree);
                    return body.into_bytes();
                }
                let found = self
                    .tables
                    .table(self.key)
                    .iter()
                    .find(|entry| entry.tree == tree && entry.name == name);
                let Some(entry) = found else {
                    body.u32(NfsStatus::NoEnt as u32).u32(1);
                    root_attributes(&mut body, tree);
                    return body.into_bytes();
                };
                let inode = match self.files.root_inode(entry) {
                    Ok(inode) => inode,
                    Err(status) => return status_only(status),
                };
                let handle = Handle::File {
                    index: entry.index,
                    digest_prefix: entry.digest_prefix(),
                    inode,
                };
                body.u32(NfsStatus::Ok as u32).opaque(&handle.encode());
                match self.files.attributes(entry, inode) {
                    Ok(attributes) => {
                        body.u32(1);
                        let mut bytes = body.into_bytes();
                        bytes.extend_from_slice(&attributes);
                        body = XdrOut::default();
                        body.u32(1);
                        root_attributes(&mut body, tree);
                        bytes.extend_from_slice(&body.into_bytes());
                        return bytes;
                    }
                    Err(_) => {
                        body.u32(0).u32(1);
                        root_attributes(&mut body, tree);
                    }
                }
            }
            READDIR | READDIRPLUS => {
                let plus = procedure == READDIRPLUS;
                let (Some(cookie), Some(_verifier)) = (arguments.u64(), arguments.u64()) else {
                    return status_only(NfsStatus::Inval);
                };
                let budget = if plus {
                    let (Some(_dircount), Some(maxcount)) = (arguments.u32(), arguments.u32())
                    else {
                        return status_only(NfsStatus::Inval);
                    };
                    maxcount
                } else {
                    let Some(count) = arguments.u32() else {
                        return status_only(NfsStatus::Inval);
                    };
                    count
                };
                let budget = (budget as usize).min(MAX_READ as usize);
                body.u32(NfsStatus::Ok as u32).u32(1);
                root_attributes(&mut body, tree);
                body.u64(0);
                let listing = self.tables.list_root(self.key, tree, cookie, |entry| {
                    self.files.root_inode(entry).unwrap_or(0)
                });
                let mut eof = true;
                let mut bytes = body.into_bytes();
                for (name, file_id, at) in listing {
                    let mut item = XdrOut::default();
                    item.u32(1).u64(file_id).opaque(name.as_bytes()).u64(at);
                    if plus {
                        let entry = self
                            .tables
                            .table(self.key)
                            .iter()
                            .find(|entry| entry.tree == tree && entry.name == name);
                        match entry {
                            None => {
                                // `.` and `..`: the root itself.
                                item.u32(1);
                                root_attributes(&mut item, tree);
                                item.u32(1).opaque(&Handle::Root(tree).encode());
                            }
                            Some(entry) => {
                                let inode = self.files.root_inode(entry);
                                let attributes =
                                    inode.and_then(|inode| self.files.attributes(entry, inode));
                                match (inode, attributes) {
                                    (Ok(inode), Ok(attributes)) => {
                                        item.u32(1);
                                        let mut item_bytes = item.into_bytes();
                                        item_bytes.extend_from_slice(&attributes);
                                        item = XdrOut::default();
                                        item.u32(1).opaque(
                                            &Handle::File {
                                                index: entry.index,
                                                digest_prefix: entry.digest_prefix(),
                                                inode,
                                            }
                                            .encode(),
                                        );
                                        item_bytes.extend_from_slice(&item.into_bytes());
                                        if bytes.len() + item_bytes.len() + 8 > budget {
                                            eof = false;
                                            break;
                                        }
                                        bytes.extend_from_slice(&item_bytes);
                                        continue;
                                    }
                                    _ => {
                                        item.u32(0).u32(0);
                                    }
                                }
                            }
                        }
                    }
                    let item = item.into_bytes();
                    if bytes.len() + item.len() + 8 > budget {
                        eof = false;
                        break;
                    }
                    bytes.extend_from_slice(&item);
                }
                let mut end = XdrOut::default();
                end.u32(0).u32(u32::from(eof));
                bytes.extend_from_slice(&end.into_bytes());
                return bytes;
            }
            _ => {
                body.u32(NfsStatus::NotSupp as u32).u32(0);
            }
        }
        body.into_bytes()
    }
}

/// The body of `FSINFO` after its attributes: reads and writes of at most 1 MiB, the properties
/// `LINK`, `SYMLINK` and `HOMOGENEOUS`.
pub(crate) fn fsinfo_body(out: &mut XdrOut) {
    out.u32(MAX_READ).u32(MAX_READ).u32(4_096);
    out.u32(MAX_READ).u32(MAX_READ).u32(4_096);
    out.u32(64 * 1024).u64(u64::MAX >> 1).u32(0).u32(1);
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

fn status_only(status: NfsStatus) -> Vec<u8> {
    let mut body = XdrOut::default();
    body.u32(status as u32).u32(0);
    body.into_bytes()
}

/// A tree root's attributes: a read-only directory whose file ID is 1, in the tree's `fsid`.
pub(crate) fn root_attributes(out: &mut XdrOut, tree: Tree) {
    out.u32(2).u32(0o555).u32(2).u32(0).u32(0);
    out.u64(4_096).u64(4_096).u32(0).u32(0);
    out.u64(tree.fsid()).u64(1);
    for _ in 0..3 {
        out.u32(0).u32(0);
    }
}

/// Image reads where no image reader is built: every read inside an image is unsupported.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoImageReader;

impl ImageFiles for NoImageReader {
    fn root_inode(&self, _entry: &ExportEntry) -> Result<u64, NfsStatus> {
        Err(NfsStatus::NotSupp)
    }

    fn call(
        &self,
        _entry: &ExportEntry,
        _procedure: u32,
        _inode: u64,
        _arguments: &mut Xdr<'_>,
        _auth: &AuthSys,
    ) -> Result<Vec<u8>, NfsStatus> {
        Err(NfsStatus::NotSupp)
    }
}

#[cfg(test)]
#[path = "nfs.test.rs"]
mod tests;
