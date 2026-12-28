//! The programs a session's server answers on its one port, so the guest asks no port mapper:
//! MOUNT (`NULL`, `MNT` and `UMNT` of `/`, `UMNTALL`, `EXPORT`, `DUMP`) and NFSv3, every
//! procedure but the hard links and devices that the store cannot keep (`NFS3ERR_PERM`).
//!
//! A `WRITE` answers `FILE_SYNC` once the bytes are in the session's cache, and `COMMIT` has
//! nothing left to do: the server holds every write it answered, and the one that starts again
//! after it for the session does too, under the same write verifier.
//! Weak cache consistency data carries the attributes from before a node's last change, taken
//! with that change, so a client keeps what it cached of a node that it alone changed. An answer
//! leaves the attributes of a node out whose object was not read for them yet: a client asks for
//! those it needs, and waits then.
//!
//! `ACCESS` alone checks a mode: the guest's kernel holds its own users to it, and the server
//! trusts the one guest that reaches it.

use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::rpc::{
    Accept, CallRefusal, REPLY_HEAD_BYTES, Xdr, XdrOut, answered, denied, parse_call, unanswered,
};
use crate::store::MAX_FILE_BYTES;
use crate::volume::{
    Attributes, Caller, CreateHow, HANDLE_BYTES, Kind, MAX_NAME, SetAttributes, SetTime, Status,
    Time, Told, Volume,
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

/// The bytes of a listing's entry with a name of one letter.
const SHORTEST_ENTRY: usize = 28;

/// The bytes of an entry's attributes and handle in a listing that carries them.
const PLUS_BYTES: usize = 4 + 84 + 4 + 4 + HANDLE_BYTES;

/// A connection's places for calls whose data is in memory: a `WRITE` while it is at work, and
/// the reply of a `READ` until it is sent. A `READ` that waits for the store holds none yet.
#[derive(Clone, Debug)]
pub struct DataPlaces(Arc<Semaphore>);

/// One of them, held.
pub type DataPlace = Option<OwnedSemaphorePermit>;

impl DataPlaces {
    /// `count` places.
    pub fn new(count: usize) -> Self {
        DataPlaces(Arc::new(Semaphore::new(count)))
    }

    /// Waits for one.
    pub async fn take(&self) -> DataPlace {
        Arc::clone(&self.0).acquire_owned().await.ok()
    }
}

/// Answers one call record with its reply record; `None` where no reply can name it. The reply
/// of a `READ` takes one of `places`, which `held` keeps until the caller sent it.
pub async fn dispatch(
    volume: &Volume,
    record: &[u8],
    places: &DataPlaces,
    held: &mut DataPlace,
) -> Option<Vec<u8>> {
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
    let groups = call.auth.as_ref().map_or(&[][..], |auth| &auth.groups);
    let program = match call.program {
        MOUNT_PROGRAM | NFS_PROGRAM => call.program,
        _ => return Some(unanswered(call.xid, Accept::ProgramUnavailable)),
    };
    if call.version != VERSION {
        return Some(unanswered(call.xid, Accept::ProgramMismatch));
    }
    let mut arguments = Xdr::new(call.arguments);
    let body = if program == MOUNT_PROGRAM {
        mount(volume, call.procedure, &mut arguments)
    } else {
        // The namespace is held as fresh as somebody asks for it.
        if call.procedure != 0 {
            volume.is_asked();
        }
        let data = (places, held);
        nfs(volume, call.procedure, &mut arguments, caller, groups, data).await
    };
    Some(match body {
        Ok(body) => answered(call.xid, Accept::Success, body),
        Err(accept) => unanswered(call.xid, accept),
    })
}

fn mount(volume: &Volume, procedure: u32, arguments: &mut Xdr<'_>) -> Result<XdrOut, Accept> {
    let mut out = XdrOut::answer();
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
    Ok(out)
}

fn kind_code(kind: Kind) -> u32 {
    match kind {
        Kind::File => 1,
        Kind::Dir => 2,
        Kind::Link => 5,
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

/// What an operation that failed says of a node it did not change.
fn unchanged(out: &mut XdrOut, volume: &Volume, id: Option<u64>) {
    out.bool(false);
    post_op(out, volume, id);
}

/// What an operation that changed a node says of it.
fn changed(out: &mut XdrOut, volume: &Volume, id: u64) {
    let Some((before, attributes)) = volume.change_if(id) else {
        out.bool(false).bool(false);
        return;
    };
    match before {
        Some(before) => {
            out.bool(true).u64(before.size);
            time(out, before.mtime);
            time(out, before.ctime);
        }
        None => {
            out.bool(false);
        }
    }
    out.bool(true);
    fattr(out, volume, &attributes);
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
fn failed(status: Status, tail: impl FnOnce(&mut XdrOut)) -> XdrOut {
    let mut out = XdrOut::answer();
    out.u32(status as u32);
    tail(&mut out);
    out
}

async fn nfs(
    volume: &Volume,
    procedure: u32,
    arguments: &mut Xdr<'_>,
    caller: Caller,
    groups: &[u32],
    (places, held): (&DataPlaces, &mut DataPlace),
) -> Result<XdrOut, Accept> {
    let mut a = Args(arguments);
    if procedure == 0 {
        return Ok(XdrOut::answer());
    }
    if procedure > 21 {
        return Err(Accept::ProcedureUnavailable);
    }
    let handle = a.handle()?;
    let node = volume.resolve(handle).await;
    let mut out = XdrOut::answer();
    match procedure {
        // GETATTR
        1 => {
            let asked = match node {
                Ok(id) => volume.asked(id).await,
                Err(status) => Err(status),
            };
            match asked {
                Ok(attributes) => {
                    out.u32(0);
                    fattr(&mut out, volume, &attributes);
                }
                Err(status) => return Ok(failed(status, |_| {})),
            }
        }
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
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, None))),
            };
            match volume.set_attributes(id, set, guard).await {
                Ok(_) => {
                    out.u32(0);
                    changed(&mut out, volume, id);
                }
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, Some(id)))),
            }
        }
        // LOOKUP
        3 => {
            let name = a.name()?;
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            let found = match name {
                Ok(name) => volume.find(dir, name).await,
                Err(status) => Err(status),
            };
            match found {
                Ok(id) => {
                    volume.hand([id]);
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
            let granted = match node {
                Ok(id) => volume.access(id, caller, groups, wanted).await,
                Err(status) => Err(status),
            };
            match granted {
                Ok(bits) => {
                    out.u32(0);
                    post_op(&mut out, volume, node.ok());
                    out.u32(bits);
                }
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            }
        }
        // READLINK
        5 => {
            let target = match node {
                Ok(id) => volume.read_link(id).await,
                Err(status) => Err(status),
            };
            match target {
                Ok(target) => {
                    out.u32(0);
                    post_op(&mut out, volume, node.ok());
                    out.opaque(&target);
                }
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, node.ok()))),
            }
        }
        // READ
        6 => {
            let offset = a.u64()?;
            let count = a.u32()?.min(MAX_IO);
            let id = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            let reading = match volume.is_file(id) {
                Ok(()) => volume.reading(id, offset, count).await,
                Err(status) => Err(status),
            };
            let read = match reading {
                Ok(reading) => {
                    if held.is_none() {
                        *held = places.take().await;
                    }
                    out.u32(0);
                    post_op(&mut out, volume, Some(id));
                    out.u32(reading.length).bool(reading.eof);
                    // The data goes from the cache to its place in the reply.
                    out.opaque_with(reading.length, |data| reading.fill(data))
                }
                Err(status) => Err(status),
            };
            if let Err(status) = read {
                return Ok(failed(status, |o| post_op(o, volume, Some(id))));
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
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, None))),
            };
            match volume.write(id, offset, data).await {
                Ok(_) => {
                    out.u32(0);
                    changed(&mut out, volume, id);
                    out.u32(count).u32(FILE_SYNC).fixed(&volume.verifier());
                }
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, Some(id)))),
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
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, None))),
            };
            let made = match (name, how) {
                (Err(status), _) => Err(status),
                (Ok(name), Some(how)) => volume.create(dir, name, how, caller).await,
                (Ok(name), None) => volume.mkdir(dir, name, set, caller).await,
            };
            match made {
                Ok(id) => {
                    out.u32(0);
                    post_op_fh(&mut out, volume, id);
                    post_op(&mut out, volume, Some(id));
                    changed(&mut out, volume, dir);
                }
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, Some(dir)))),
            }
        }
        // SYMLINK
        10 => {
            let name = a.name()?;
            let set = a.sattr()?;
            let target = a.0.opaque(MAX_IO as usize);
            let target = target.ok_or(Accept::GarbageArguments)?;
            let made = match (node, name) {
                (Ok(dir), Ok(name)) => volume.symlink(dir, name, target, set, caller).await,
                (Err(status), _) | (_, Err(status)) => Err(status),
            };
            match (made, node) {
                (Ok(id), Ok(dir)) => {
                    out.u32(0);
                    post_op_fh(&mut out, volume, id);
                    post_op(&mut out, volume, Some(id));
                    changed(&mut out, volume, dir);
                }
                (Err(status), _) | (_, Err(status)) => {
                    return Ok(failed(status, |o| unchanged(o, volume, node.ok())));
                }
            }
        }
        // MKNOD: the store keeps no device. A program is told what it is of a file system without
        // them (`EPERM`); Linux has no error of its own for `NOTSUPP`.
        11 => {
            return Ok(failed(Status::Perm, |o| unchanged(o, volume, node.ok())));
        }
        // REMOVE, RMDIR
        12 | 13 => {
            let name = a.name()?;
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, None))),
            };
            let removed = match name {
                Ok(name) if procedure == 12 => volume.remove(dir, name).await,
                Ok(name) => volume.rmdir(dir, name).await,
                Err(status) => Err(status),
            };
            match removed {
                Ok(()) => {
                    out.u32(0);
                    changed(&mut out, volume, dir);
                }
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, Some(dir)))),
            }
        }
        // RENAME
        14 => {
            let from = a.name()?;
            let to_handle = a.handle()?;
            let to = a.name()?;
            let to_dir = volume.resolve(to_handle).await;
            let (from_dir, to_dir) = match (node, to_dir) {
                (Ok(f), Ok(t)) => (f, t),
                (Err(status), _) | (_, Err(status)) => {
                    return Ok(failed(status, |o| {
                        unchanged(o, volume, None);
                        unchanged(o, volume, None);
                    }));
                }
            };
            let renamed = match (from, to) {
                (Ok(from), Ok(to)) => volume.rename(from_dir, from, to_dir, to).await,
                (Err(status), _) | (_, Err(status)) => Err(status),
            };
            if let Err(status) = renamed {
                return Ok(failed(status, |o| {
                    unchanged(o, volume, Some(from_dir));
                    unchanged(o, volume, Some(to_dir));
                }));
            }
            out.u32(0);
            changed(&mut out, volume, from_dir);
            changed(&mut out, volume, to_dir);
        }
        // LINK
        15 => {
            return Ok(failed(Status::Perm, |o| {
                post_op(o, volume, node.ok());
                unchanged(o, volume, None);
            }));
        }
        // READDIR, READDIRPLUS
        16 | 17 => {
            let cookie = a.u64()?;
            let verifier = a.fixed8()?;
            let count = a.u32()?;
            let max = if procedure == 17 { a.u32()? } else { count };
            let dir = match node {
                Ok(id) => id,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, None))),
            };
            // A cookie of another session's listing names no place in this one's.
            if cookie != 0 && verifier != volume.verifier() {
                return Ok(failed(Status::BadCookie, |o| post_op(o, volume, Some(dir))));
            }
            // No more entries than the shortest names would fill the page with.
            let page = max.min(MAX_IO) as usize;
            let beside = if procedure == 17 { PLUS_BYTES } else { 0 };
            let most = page / (SHORTEST_ENTRY + beside) + 1;
            let (entries, eof) = match volume.read_dir(dir, cookie, most).await {
                Ok(listed) => listed,
                Err(status) => return Ok(failed(status, |o| post_op(o, volume, Some(dir)))),
            };
            if procedure == 17 && cookie == 0 {
                volume.lists(dir);
            }
            out.u32(0);
            post_op(&mut out, volume, Some(dir));
            out.fixed(&volume.verifier());
            let budget = page.saturating_sub(out.len() - REPLY_HEAD_BYTES + 8);
            let mut used = 0usize;
            let mut complete = eof;
            let mut any = false;
            if procedure == 17 {
                let known = entries.iter().filter(|entry| entry.told == Told::All);
                volume.hand(known.map(|entry| entry.id));
            }
            for entry in entries {
                let size = 4 + 8 + 4 + entry.name.len().div_ceil(4) * 4 + 8 + beside;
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
                    // Without a handle a client takes the kind from the attributes and nothing
                    // else, and asks for the rest where a program wants it.
                    out.bool(entry.told != Told::Nothing);
                    if entry.told != Told::Nothing {
                        fattr(&mut out, volume, &entry.attributes);
                    }
                    if entry.told == Told::All {
                        post_op_fh(&mut out, volume, entry.id);
                    } else {
                        out.bool(false);
                    }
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
            out.u32(MAX_IO);
            out.u64(MAX_FILE_BYTES);
            out.u32(0).u32(1);
            // FSF3_SYMLINK, FSF3_HOMOGENEOUS | FSF3_CANSETTIME
            let links = if volume.keeps_attributes() { 0x0002 } else { 0 };
            out.u32(links | 0x0008 | 0x0010);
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
                Err(status) => return Ok(failed(status, |o| unchanged(o, volume, None))),
            };
            out.u32(0);
            unchanged(&mut out, volume, Some(id));
            out.fixed(&volume.verifier());
        }
        _ => return Err(Accept::ProcedureUnavailable),
    }
    Ok(out)
}

#[cfg(test)]
#[path = "nfs.test.rs"]
mod tests;
