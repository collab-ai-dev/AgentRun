//! The programs a session's server answers on its one port, so the guest asks no port mapper:
//! MOUNT (`NULL`, `MNT` and `UMNT` of `/`, `UMNTALL`, `EXPORT`, `DUMP`) and NFSv3, every
//! procedure but the links, symlinks and devices the store cannot keep (`NFS3ERR_NOTSUPP`).
//!
//! A `WRITE` answers `FILE_SYNC` once the bytes are in the session's cache, and `COMMIT` has
//! nothing left to do: the server holds every write it answered. The write verifier is the
//! server's cookie, so a client of a restarted server sends again what it did not see committed.
//! Weak cache consistency data carries no attributes from before an operation, so a client
//! drops what it cached of a changed directory.

use crate::rpc::{Accept, CallRefusal, Xdr, XdrOut, accepted, denied, parse_call};
use crate::store::MAX_FILE_BYTES;
use crate::volume::{
    Attributes, Caller, CreateHow, Kind, MAX_NAME, SetAttributes, SetTime, Status, Time, Volume,
};

/// The MOUNT program.
pub const MOUNT_PROGRAM: u32 = 100_005;
/// The NFS program.
pub const NFS_PROGRAM: u32 = 100_003;
/// The version of both.
pub const VERSION: u32 = 3;
/// The largest `READ` and `WRITE`.
pub const MAX_IO: u32 = 1 << 20;
/// The longest MOUNT path.
pub const MAX_MOUNT_PATH: usize = 1_024;
/// The largest handle on the wire.
pub const MAX_HANDLE_WIRE: usize = 64;
/// The uid and gid of a call that carries no `AUTH_SYS` credential.
pub const NOBODY: u32 = 65_534;

const FILE_SYNC: u32 = 2;

/// Answers one call record with its reply record; `None` where no reply can name it.
pub async fn dispatch(volume: &Volume, record: &[u8]) -> Option<Vec<u8>> {
    let call = match parse_call(record) {
        Ok(call) => call,
        Err(refusal @ (CallRefusal::RpcMismatch(_) | CallRefusal::BadCredential(_))) => {
            return denied(refusal);
        }
        Err(CallRefusal::Garbage) => return None,
    };
    let caller = call.auth.as_ref().map_or(
        Caller {
            uid: NOBODY,
            gid: NOBODY,
        },
        |auth| Caller {
            uid: auth.uid,
            gid: auth.gid,
        },
    );
    let program = match call.program {
        MOUNT_PROGRAM | NFS_PROGRAM => call.program,
        _ => return Some(accepted(call.xid, Accept::ProgramUnavailable, &[])),
    };
    if call.version != VERSION {
        return Some(accepted(call.xid, Accept::ProgramMismatch, &[]));
    }
    let mut arguments = Xdr::new(call.arguments);
    let body = if program == MOUNT_PROGRAM {
        mount(volume, call.procedure, &mut arguments)
    } else {
        nfs(volume, call.procedure, &mut arguments, caller).await
    };
    Some(match body {
        Ok(body) => accepted(call.xid, Accept::Success, &body),
        Err(accept) => accepted(call.xid, accept, &[]),
    })
}

fn mount(volume: &Volume, procedure: u32, arguments: &mut Xdr<'_>) -> Result<Vec<u8>, Accept> {
    let mut out = XdrOut::default();
    match procedure {
        // NULL, UMNTALL
        0 | 4 => {}
        // MNT
        1 => {
            let path = arguments
                .string(MAX_MOUNT_PATH)
                .ok_or(Accept::GarbageArguments)?;
            if path == "/" {
                out.u32(0).opaque(&volume.handle(crate::volume::ROOT));
                // AUTH_SYS alone.
                out.u32(1).u32(crate::rpc::AUTH_SYS);
            } else {
                // MNT3ERR_NOENT
                out.u32(2);
            }
        }
        // DUMP: no list is kept.
        2 => {
            out.bool(false);
        }
        // UMNT
        3 => {
            arguments
                .string(MAX_MOUNT_PATH)
                .ok_or(Accept::GarbageArguments)?;
        }
        // EXPORT
        5 => {
            out.bool(true).opaque(b"/").bool(false).bool(false);
        }
        _ => return Err(Accept::ProcedureUnavailable),
    }
    Ok(out.into_bytes())
}

fn kind_code(kind: Kind) -> u32 {
    match kind {
        Kind::File => 1,
        Kind::Dir => 2,
    }
}

fn time(out: &mut XdrOut, at: Time) {
    out.u32(at.seconds).u32(at.nanos);
}

fn fattr(out: &mut XdrOut, volume: &Volume, a: &Attributes) {
    out.u32(kind_code(a.kind))
        .u32(a.mode)
        .u32(a.nlink)
        .u32(a.uid)
        .u32(a.gid)
        .u64(a.size)
        .u64(a.size.div_ceil(4096) * 4096)
        .u32(0)
        .u32(0)
        .u64(volume.fsid())
        .u64(a.fileid);
    time(out, a.atime);
    time(out, a.mtime);
    time(out, a.ctime);
}

fn post_op(out: &mut XdrOut, volume: &Volume, id: Option<u64>) {
    match id.and_then(|id| volume.attributes_if(id)) {
        Some(attributes) => {
            out.bool(true);
            fattr(out, volume, &attributes);
        }
        None => {
            out.bool(false);
        }
    }
}

fn wcc(out: &mut XdrOut, volume: &Volume, id: Option<u64>) {
    out.bool(false);
    post_op(out, volume, id);
}

fn post_op_fh(out: &mut XdrOut, volume: &Volume, id: u64) {
    out.bool(true).opaque(&volume.handle(id));
}

struct Args<'a, 'b>(&'b mut Xdr<'a>);

impl<'a> Args<'a, '_> {
    fn u32(&mut self) -> Result<u32, Accept> {
        self.0.u32().ok_or(Accept::GarbageArguments)
    }

    fn u64(&mut self) -> Result<u64, Accept> {
        self.0.u64().ok_or(Accept::GarbageArguments)
    }

    fn bool(&mut self) -> Result<bool, Accept> {
        self.0.bool().ok_or(Accept::GarbageArguments)
    }

    fn handle(&mut self) -> Result<&'a [u8], Accept> {
        self.0
            .opaque(MAX_HANDLE_WIRE)
            .ok_or(Accept::GarbageArguments)
    }

    fn name(&mut self) -> Result<std::result::Result<&'a str, Status>, Accept> {
        let bytes = self.0.opaque(4096).ok_or(Accept::GarbageArguments)?;
        if bytes.len() > MAX_NAME {
            return Ok(Err(Status::NameTooLong));
        }
        Ok(std::str::from_utf8(bytes).map_err(|_| Status::Inval))
    }

    fn fixed8(&mut self) -> Result<[u8; 8], Accept> {
        self.0
            .fixed(8)
            .and_then(|b| <[u8; 8]>::try_from(b).ok())
            .ok_or(Accept::GarbageArguments)
    }

    fn set_time(&mut self) -> Result<SetTime, Accept> {
        Ok(match self.u32()? {
            0 => SetTime::Keep,
            1 => SetTime::ServerNow,
            2 => SetTime::Client(Time {
                seconds: self.u32()?,
                nanos: self.u32()?,
            }),
            _ => return Err(Accept::GarbageArguments),
        })
    }

    fn sattr(&mut self) -> Result<SetAttributes, Accept> {
        let mode = if self.bool()? {
            Some(self.u32()?)
        } else {
            None
        };
        let uid = if self.bool()? {
            Some(self.u32()?)
        } else {
            None
        };
        let gid = if self.bool()? {
            Some(self.u32()?)
        } else {
            None
        };
        let size = if self.bool()? {
            Some(self.u64()?)
        } else {
            None
        };
        Ok(SetAttributes {
            mode,
            uid,
            gid,
            size,
            atime: self.set_time()?,
            mtime: self.set_time()?,
        })
    }
}

/// A procedure's failure: its status, then the body its shape gives a failure.
fn failed(status: Status, tail: impl FnOnce(&mut XdrOut)) -> Vec<u8> {
    let mut out = XdrOut::default();
    out.u32(status as u32);
    tail(&mut out);
    out.into_bytes()
}

async fn nfs(
    volume: &Volume,
    procedure: u32,
    arguments: &mut Xdr<'_>,
    caller: Caller,
) -> Result<Vec<u8>, Accept> {
    let mut a = Args(arguments);
    if procedure == 0 {
        return Ok(Vec::new());
    }
    if procedure > 21 {
        return Err(Accept::ProcedureUnavailable);
    }
    let handle = a.handle()?;
    let node = volume.node_of(handle);
    let mut out = XdrOut::default();
    match procedure {
        // GETATTR
        1 => match node.and_then(|id| volume.attributes(id)) {
            Ok(attributes) => {
                out.u32(0);
                fattr(&mut out, volume, &attributes);
            }
            Err(status) => return Ok(failed(status, |_| {})),
        },
        // SETATTR
        2 => {
            let set = a.sattr()?;
            let guard = if a.bool()? {
                Some(Time {
                    seconds: a.u32()?,
                    nanos: a.u32()?,
                })
            } else {
                None
            };
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, None))),
            };
            if let Some(ctime) = guard
                && volume.attributes(id).map(|a| a.ctime) != Ok(ctime)
            {
                return Ok(failed(Status::NotSync, |o| wcc(o, volume, Some(id))));
            }
            match volume.set_attributes(id, set).await {
                Ok(_) => {
                    out.u32(0);
                    wcc(&mut out, volume, Some(id));
                }
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, Some(id)))),
            }
        }
        // LOOKUP
        3 => {
            let name = a.name()?;
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            match name.and_then(|name| volume.lookup(dir, name)) {
                Ok(id) => {
                    out.u32(0).opaque(&volume.handle(id));
                    post_op(&mut out, volume, Some(id));
                    post_op(&mut out, volume, Some(dir));
                }
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, Some(dir)))),
            }
        }
        // ACCESS
        4 => {
            let wanted = a.u32()?;
            match node.and_then(|id| volume.access(id, caller, wanted).map(|bits| (id, bits))) {
                Ok((id, bits)) => {
                    out.u32(0);
                    post_op(&mut out, volume, Some(id));
                    out.u32(bits);
                }
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            }
        }
        // READLINK: no node is a link.
        5 => {
            return Ok(failed(Status::Inval, |o| post_op(o, volume, node.ok())));
        }
        // READ
        6 => {
            let offset = a.u64()?;
            let count = a.u32()?.min(MAX_IO);
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            match volume.read(id, offset, count).await {
                Ok((bytes, eof)) => {
                    out.u32(0);
                    post_op(&mut out, volume, Some(id));
                    out.u32(bytes.len() as u32).bool(eof).opaque(&bytes);
                }
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, Some(id)))),
            }
        }
        // WRITE
        7 => {
            let offset = a.u64()?;
            let count = a.u32()?;
            let _stable = a.u32()?;
            let data =
                a.0.opaque(MAX_IO as usize)
                    .ok_or(Accept::GarbageArguments)?;
            if data.len() != count as usize {
                return Err(Accept::GarbageArguments);
            }
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, None))),
            };
            match volume.write(id, offset, data).await {
                Ok(_) => {
                    out.u32(0);
                    wcc(&mut out, volume, Some(id));
                    out.u32(count).u32(FILE_SYNC).fixed(&volume.verifier());
                }
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, Some(id)))),
            }
        }
        // CREATE, MKDIR
        8 | 9 => {
            let name = a.name()?;
            let how = if procedure == 8 {
                match a.u32()? {
                    0 => Some(CreateHow::Unchecked(a.sattr()?)),
                    1 => Some(CreateHow::Guarded(a.sattr()?)),
                    2 => Some(CreateHow::Exclusive(a.fixed8()?)),
                    _ => return Err(Accept::GarbageArguments),
                }
            } else {
                None
            };
            let set = if procedure == 9 {
                a.sattr()?
            } else {
                SetAttributes::default()
            };
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, None))),
            };
            let made = match (name, how) {
                (Err(status), _) => Err(status),
                (Ok(name), Some(how)) => volume.create(dir, name, how, caller).await,
                (Ok(name), None) => volume.mkdir(dir, name, set, caller),
            };
            match made {
                Ok(id) => {
                    out.u32(0);
                    post_op_fh(&mut out, volume, id);
                    post_op(&mut out, volume, Some(id));
                    wcc(&mut out, volume, Some(dir));
                }
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, Some(dir)))),
            }
        }
        // SYMLINK, MKNOD: the store keeps neither.
        10 | 11 => {
            return Ok(failed(Status::NotSupp, |o| wcc(o, volume, node.ok())));
        }
        // REMOVE, RMDIR
        12 | 13 => {
            let name = a.name()?;
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, None))),
            };
            let removed = name.and_then(|name| {
                if procedure == 12 {
                    volume.remove(dir, name)
                } else {
                    volume.rmdir(dir, name)
                }
            });
            match removed {
                Ok(()) => {
                    out.u32(0);
                    wcc(&mut out, volume, Some(dir));
                }
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, Some(dir)))),
            }
        }
        // RENAME
        14 => {
            let from = a.name()?;
            let to_handle = a.handle()?;
            let to = a.name()?;
            let to_dir = volume.node_of(to_handle);
            let (from_dir, to_dir) = match (node, to_dir) {
                (Ok(f), Ok(t)) => (f, t),
                (Err(status), _) | (_, Err(status)) => {
                    return Ok(failed(status, |o| {
                        wcc(o, volume, None);
                        wcc(o, volume, None);
                    }));
                }
            };
            let renamed = match (from, to) {
                (Ok(from), Ok(to)) => volume.rename(from_dir, from, to_dir, to).await,
                (Err(status), _) | (_, Err(status)) => Err(status),
            };
            let status = renamed.err().map_or(0, |s| s as u32);
            out.u32(status);
            wcc(&mut out, volume, Some(from_dir));
            wcc(&mut out, volume, Some(to_dir));
        }
        // LINK
        15 => {
            return Ok(failed(Status::NotSupp, |o| {
                post_op(o, volume, node.ok());
                wcc(o, volume, None);
            }));
        }
        // READDIR, READDIRPLUS
        16 | 17 => {
            let cookie = a.u64()?;
            let _verifier = a.fixed8()?;
            let count = a.u32()?;
            let max = if procedure == 17 { a.u32()? } else { count };
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            let (entries, eof) = match volume.read_dir(dir, cookie, usize::MAX) {
                Ok(listed) => listed,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, Some(dir)))),
            };
            out.u32(0);
            post_op(&mut out, volume, Some(dir));
            out.fixed(&[0u8; 8]);
            let budget = (max as usize).saturating_sub(out.len() + 8);
            let mut used = 0usize;
            let mut complete = eof;
            let mut any = false;
            for entry in entries {
                let size = 4
                    + 8
                    + 4
                    + entry.name.len().div_ceil(4) * 4
                    + 8
                    + if procedure == 17 {
                        4 + 84 + 4 + 4 + 16
                    } else {
                        0
                    };
                if used + size > budget {
                    complete = false;
                    break;
                }
                used += size;
                any = true;
                out.bool(true)
                    .u64(entry.id)
                    .opaque(entry.name.as_bytes())
                    .u64(entry.cookie);
                if procedure == 17 {
                    out.bool(true);
                    fattr(&mut out, volume, &entry.attributes);
                    post_op_fh(&mut out, volume, entry.id);
                }
            }
            if !any && !complete {
                return Ok(failed(Status::TooSmall, |o| post_op(o, volume, Some(dir))));
            }
            out.bool(false).bool(complete);
        }
        // FSSTAT
        18 => {
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            out.u32(0);
            post_op(&mut out, volume, Some(id));
            let bytes = 1u64 << 50;
            let files = 1u64 << 32;
            out.u64(bytes).u64(bytes).u64(bytes);
            out.u64(files).u64(files).u64(files);
            out.u32(0);
        }
        // FSINFO
        19 => {
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            out.u32(0);
            post_op(&mut out, volume, Some(id));
            out.u32(MAX_IO).u32(MAX_IO).u32(4096);
            out.u32(MAX_IO).u32(MAX_IO).u32(4096);
            out.u32(64 << 10);
            out.u64(MAX_FILE_BYTES);
            out.u32(0).u32(1);
            // FSF3_HOMOGENEOUS | FSF3_CANSETTIME
            out.u32(0x0008 | 0x0010);
        }
        // PATHCONF
        20 => {
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            out.u32(0);
            post_op(&mut out, volume, Some(id));
            out.u32(1).u32(MAX_NAME as u32);
            out.bool(true).bool(false).bool(false).bool(true);
        }
        // COMMIT: every write answered is held already.
        21 => {
            let _offset = a.u64()?;
            let _count = a.u32()?;
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| wcc(o, volume, None))),
            };
            out.u32(0);
            wcc(&mut out, volume, Some(id));
            out.fixed(&volume.verifier());
        }
        _ => return Err(Accept::ProcedureUnavailable),
    }
    Ok(out.into_bytes())
}

#[cfg(test)]
#[path = "nfs.test.rs"]
mod tests;
