//! IPC namespaces, the ID registry of each kind, and the permission record with its checks.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::mq::MqDir;
use super::msg::MsgQueue;
use super::sem::SemSet;
use super::shm::Segment;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, SysResult};
use crate::task::Credentials;
use crate::task::cred::{CAP_IPC_OWNER, CAP_SYS_ADMIN};
use crate::task::userns::{
    NsRef as UserNsRef, gid_munged, to_kernel_gid, to_kernel_uid, uid_munged,
};

/// The private key: every `get` of it makes an object.
pub const IPC_PRIVATE: i32 = 0;
pub const IPC_CREAT: i32 = 0o1000;
pub const IPC_EXCL: i32 = 0o2000;
pub const IPC_NOWAIT: i32 = 0o4000;

pub const IPC_RMID: i32 = 0;
pub const IPC_SET: i32 = 1;
pub const IPC_STAT: i32 = 2;
pub const IPC_INFO: i32 = 3;

/// The bits of an index in an ID.
pub const INDEX_SHIFT: u32 = 15;
/// Indexes of one kind in one namespace.
pub const MAX_INDEX: usize = 1 << INDEX_SHIFT;
/// The sequence restarts at 0 when it reaches this.
pub const SEQ_WRAP: u32 = 65_535;
/// Made IPC namespaces alive at once.
pub const MAX_MADE: usize = 1024;

/// Read and write rights, as `ipcperms` asks them.
pub const READ: u16 = 0o444;
pub const WRITE: u16 = 0o222;
pub const EXEC: u16 = 0o111;

/// The size of the permission record.
pub const PERM_SIZE: usize = 48;

/// An object's permission record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Perm {
    pub key: i32,
    pub uid: u32,
    pub gid: u32,
    pub cuid: u32,
    pub cgid: u32,
    /// The mode bits, with a kind's own marks above `0777` (`SHM_DEST`, `SHM_LOCKED`).
    pub mode: u16,
    pub seq: u16,
}

impl Perm {
    /// The record of a new object of `creds` with the low 9 bits of `flags`.
    pub fn new(key: i32, flags: i32, creds: &Credentials) -> Perm {
        Perm {
            key,
            uid: creds.euid,
            gid: creds.egid,
            cuid: creds.euid,
            cgid: creds.egid,
            mode: (flags & 0o777) as u16,
            seq: 0,
        }
    }

    /// The mode check: the owner bits for the owner or creator, the group bits for a member of
    /// the owner's or creator's group, else the others'; `CAP_IPC_OWNER` over the namespace's
    /// owner passes.
    pub fn allows(&self, creds: &Credentials, owner: &UserNsRef, requested: u16) -> bool {
        let requested = (requested >> 6 | requested >> 3 | requested) & 0o7;
        let mut granted = self.mode;
        if creds.euid == self.cuid || creds.euid == self.uid {
            granted >>= 6;
        } else if in_group(creds, self.cgid) || in_group(creds, self.gid) {
            granted >>= 3;
        }
        requested & !granted & 0o7 == 0 || creds.capable_over(owner, CAP_IPC_OWNER)
    }

    /// The check of a change (`IPC_SET`, `IPC_RMID`): the owner or creator, or `CAP_SYS_ADMIN`
    /// over the namespace's owner.
    pub fn may_change(&self, creds: &Credentials, owner: &UserNsRef) -> bool {
        creds.euid == self.cuid
            || creds.euid == self.uid
            || creds.capable_over(owner, CAP_SYS_ADMIN)
    }

    /// The 48-byte record, the IDs as a reader in user namespace `reader` sees them (the
    /// overflow ID where it maps none).
    pub fn encode(&self, out: &mut [u8], reader: &UserNsRef) {
        put_i32(out, 0, self.key);
        put_u32(out, 4, uid_munged(reader, self.uid));
        put_u32(out, 8, gid_munged(reader, self.gid));
        put_u32(out, 12, uid_munged(reader, self.cuid));
        put_u32(out, 16, gid_munged(reader, self.cgid));
        put_u16(out, 20, self.mode);
        put_u16(out, 24, self.seq);
    }

    /// `IPC_SET`: the owner, group and `mode & 0777` from a record, its IDs of the caller's user
    /// namespace `caller`; an ID that maps to no user answers `EINVAL`.
    pub fn set_from(&mut self, record: &[u8], caller: &UserNsRef) -> SysResult<()> {
        let uid = get_u32(record, 4);
        let gid = get_u32(record, 8);
        if uid == u32::MAX || gid == u32::MAX {
            return Err(Errno::EINVAL);
        }
        let uid = to_kernel_uid(caller, uid).ok_or(Errno::EINVAL)?;
        let gid = to_kernel_gid(caller, gid).ok_or(Errno::EINVAL)?;
        let mode = get_u16(record, 20);
        self.uid = uid;
        self.gid = gid;
        self.mode = (self.mode & !0o777) | (mode & 0o777);
        Ok(())
    }
}

fn in_group(creds: &Credentials, gid: u32) -> bool {
    creds.egid == gid || creds.groups.binary_search(&gid).is_ok()
}

pub(crate) fn put_u16(out: &mut [u8], at: usize, v: u16) {
    if let Some(s) = out.get_mut(at..at + 2) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}

pub(crate) fn put_u32(out: &mut [u8], at: usize, v: u32) {
    if let Some(s) = out.get_mut(at..at + 4) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}

pub(crate) fn put_i32(out: &mut [u8], at: usize, v: i32) {
    put_u32(out, at, v as u32);
}

pub(crate) fn put_u64(out: &mut [u8], at: usize, v: u64) {
    if let Some(s) = out.get_mut(at..at + 8) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}

pub(crate) fn put_i64(out: &mut [u8], at: usize, v: i64) {
    put_u64(out, at, v as u64);
}

pub(crate) fn get_u16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

pub(crate) fn get_u32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

pub(crate) fn get_i64(b: &[u8], at: usize) -> i64 {
    b.get(at..at + 8)
        .and_then(|s| s.try_into().ok())
        .map_or(0, i64::from_le_bytes)
}

pub(crate) fn get_u64(b: &[u8], at: usize) -> u64 {
    get_i64(b, at) as u64
}

/// An object's state under its lock.
#[derive(Debug)]
pub struct ObjState<S> {
    pub perm: Perm,
    pub removed: bool,
    pub inner: S,
}

/// One object of a kind: its ID and its state under one lock.
#[derive(Debug)]
pub struct Obj<S> {
    pub id: i32,
    pub state: Lock<ObjState<S>>,
}

impl<S> Obj<S> {
    /// The index of the object's ID.
    pub fn index(&self) -> usize {
        (self.id as u32 & (MAX_INDEX as u32 - 1)) as usize
    }
}

/// The objects of one kind in one namespace, by index and by key.
#[derive(Debug)]
pub struct Registry<S> {
    slots: Vec<Option<Arc<Obj<S>>>>,
    keys: FastMap<i32, usize>,
    in_use: usize,
    last: Option<usize>,
    seq: u32,
    /// Objects at most (`SHMMNI`, `SEMMNI`, `MSGMNI`).
    limit: usize,
}

impl<S> Registry<S> {
    pub fn new(limit: usize) -> Registry<S> {
        Registry {
            slots: Vec::new(),
            keys: fast_map(),
            in_use: 0,
            last: None,
            seq: 0,
            limit,
        }
    }

    /// The objects in use.
    pub fn in_use(&self) -> usize {
        self.in_use
    }

    /// The highest index in use, 0 when there is none.
    pub fn max_index(&self) -> usize {
        self.slots.iter().rposition(Option::is_some).unwrap_or(0)
    }

    /// The object of a whole ID: its index and its sequence must both match (`EINVAL`).
    pub fn by_id(&self, id: i32) -> SysResult<Arc<Obj<S>>> {
        if id < 0 {
            return Err(Errno::EINVAL);
        }
        let index = (id as u32 & (MAX_INDEX as u32 - 1)) as usize;
        match self.slots.get(index) {
            Some(Some(o)) if o.id == id => Ok(Arc::clone(o)),
            _ => Err(Errno::EINVAL),
        }
    }

    /// The object at an index, its low 15 bits only.
    pub fn by_index(&self, index: i32) -> SysResult<Arc<Obj<S>>> {
        let index = (index as u32 & (MAX_INDEX as u32 - 1)) as usize;
        match self.slots.get(index) {
            Some(Some(o)) => Ok(Arc::clone(o)),
            _ => Err(Errno::EINVAL),
        }
    }

    /// The object of a key.
    pub fn by_key(&self, key: i32) -> Option<Arc<Obj<S>>> {
        let index = *self.keys.get(&key)?;
        self.slots.get(index).and_then(Clone::clone)
    }

    /// Every object, for a sweep.
    pub fn all(&self) -> impl Iterator<Item = &Arc<Obj<S>>> {
        self.slots.iter().flatten()
    }

    /// Enters a new object: the next free index after the last, the sequence raised when the
    /// indexes start over; a full table answers `ENOSPC`.
    pub fn insert(&mut self, mut perm: Perm, inner: S) -> SysResult<Arc<Obj<S>>> {
        if self.in_use >= self.limit {
            return Err(Errno::ENOSPC);
        }
        let start = self.last.map_or(0, |l| (l + 1) % MAX_INDEX);
        let mut index = None;
        for k in 0..MAX_INDEX {
            let i = (start + k) % MAX_INDEX;
            if self.slots.get(i).is_none_or(Option::is_none) {
                index = Some(i);
                break;
            }
        }
        let index = index.ok_or(Errno::ENOSPC)?;
        if self.last.is_some_and(|l| index <= l) {
            self.seq += 1;
            if self.seq >= SEQ_WRAP {
                self.seq = 0;
            }
        }
        self.last = Some(index);
        perm.seq = self.seq as u16;
        let id = ((self.seq << INDEX_SHIFT) as i32) + index as i32;
        let key = perm.key;
        let obj = Arc::new(Obj {
            id,
            state: Lock::new(ObjState {
                perm,
                removed: false,
                inner,
            }),
        });
        if self.slots.len() <= index {
            self.slots.resize_with(index + 1, || None);
        }
        self.slots[index] = Some(Arc::clone(&obj));
        if key != IPC_PRIVATE {
            self.keys.insert(key, index);
        }
        self.in_use += 1;
        Ok(obj)
    }

    /// Takes an object out; the caller marks it removed under its own lock.
    pub fn remove(&mut self, obj: &Obj<S>) {
        let index = obj.index();
        if let Some(slot) = self.slots.get_mut(index)
            && slot.as_ref().is_some_and(|o| o.id == obj.id)
        {
            *slot = None;
            self.in_use -= 1;
            self.keys.retain(|_, i| *i != index);
        }
    }

    /// Makes an object's key private: a later `get` of the key finds none.
    pub fn forget_key(&mut self, obj: &Obj<S>) {
        let index = obj.index();
        self.keys.retain(|_, i| *i != index);
    }
}

/// The sentry-wide bounds every IPC namespace shares.
#[derive(Debug, Default)]
pub struct Shared {
    /// Semaphores of all namespaces.
    pub semaphores: AtomicU64,
    /// Bytes of messages of all namespaces, 48 a message included.
    pub message_room: AtomicU64,
    /// Made namespaces alive.
    pub made: AtomicUsize,
    /// The next namespace ID.
    pub next_id: AtomicU64,
    /// POSIX queue charges by real uid.
    pub mq_charges: Lock<FastMap<u32, u64>>,
}

/// One IPC namespace.
pub struct IpcNamespace {
    id: u64,
    number: crate::task::nsnum::NsNumber,
    /// The filesystem uid of the process that made it, 0 for the first.
    creator_uid: u32,
    first: bool,
    pub(crate) shared: Arc<Shared>,
    pub(crate) msg: Lock<Registry<MsgQueue>>,
    pub(crate) sem: Lock<Registry<SemSet>>,
    pub(crate) shm: Lock<Registry<Segment>>,
    /// The namespace's semaphores.
    pub(crate) semaphores: AtomicU64,
    /// The namespace's pages of shared memory.
    pub(crate) shm_pages: AtomicU64,
    pub(crate) mq: Lock<MqDir>,
    /// The user namespace that owns it, set once at its making (unset: the first).
    owner: std::sync::OnceLock<UserNsRef>,
}

impl IpcNamespace {
    /// The user namespace that owns it.
    pub fn owner(&self) -> UserNsRef {
        self.owner.get().cloned().unwrap_or(None)
    }

    /// Records the owner of a namespace a process made.
    pub fn set_owner(&self, owner: UserNsRef) {
        let _ = self.owner.set(owner);
    }

    /// The first namespace.
    pub fn first(shared: Arc<Shared>) -> Arc<IpcNamespace> {
        Arc::new(IpcNamespace::with(shared, 0, true, 0))
    }

    /// A namespace a process made: `ENOSPC` while 1,024 live.
    pub fn made(shared: &Arc<Shared>, creator_uid: u32) -> SysResult<Arc<IpcNamespace>> {
        shared
            .made
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_MADE).then_some(n + 1)
            })
            .map_err(|_| Errno::ENOSPC)?;
        let id = shared.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(Arc::new(IpcNamespace::with(
            Arc::clone(shared),
            id,
            false,
            creator_uid,
        )))
    }

    fn with(shared: Arc<Shared>, id: u64, first: bool, creator_uid: u32) -> IpcNamespace {
        IpcNamespace {
            id,
            number: Default::default(),
            creator_uid,
            first,
            shared,
            msg: Lock::with_class(Registry::new(super::msg::MSGMNI), "ipc::msg::registry"),
            sem: Lock::with_class(Registry::new(super::sem::SEMMNI), "ipc::sem::registry"),
            shm: Lock::with_class(Registry::new(super::shm::SHMMNI), "ipc::shm::registry"),
            semaphores: AtomicU64::new(0),
            shm_pages: AtomicU64::new(0),
            mq: Lock::new(MqDir::default()),
            owner: std::sync::OnceLock::new(),
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// The number `/proc/<pid>/ns/ipc` shows of a namespace a process made.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    pub fn creator_uid(&self) -> u32 {
        self.creator_uid
    }

    pub fn is_first(&self) -> bool {
        self.first
    }
}

impl Drop for IpcNamespace {
    fn drop(&mut self) {
        // The objects of a namespace that ends give back what they hold of the shared bounds.
        let sems = *self.semaphores.get_mut();
        self.shared.semaphores.fetch_sub(sems, Ordering::AcqRel);
        let room: u64 = self
            .msg
            .get_mut()
            .all()
            .map(|q| q.state.lock().inner.room())
            .sum();
        self.shared.message_room.fetch_sub(room, Ordering::AcqRel);
        self.mq.get_mut().give_back(&self.shared);
        if !self.first {
            self.shared.made.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl fmt::Debug for IpcNamespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IpcNamespace")
            .field("id", &self.id)
            .field("creator_uid", &self.creator_uid)
            .finish()
    }
}

/// What `get` makes or finds.
#[allow(missing_debug_implementations)]
pub struct GetRules<'a, S> {
    pub key: i32,
    pub flags: i32,
    /// The namespace's owner, for `CAP_IPC_OWNER`.
    pub owner: &'a UserNsRef,
    /// The kind's own check of an existing object (a size): `EINVAL`.
    pub check: &'a dyn Fn(&S) -> SysResult<()>,
}

/// `get` in the kernel's order: a private key makes an object; a key that names none makes one
/// with `IPC_CREAT`, else `ENOENT`; an existing object with `IPC_CREAT | IPC_EXCL` answers
/// `EEXIST`, then the kind's check, then the mode check (`EACCES`).
pub fn get<S>(
    registry: &Lock<Registry<S>>,
    creds: &Credentials,
    rules: GetRules<'_, S>,
    make: impl FnOnce(&mut Registry<S>) -> SysResult<i32>,
) -> SysResult<i32> {
    let mut reg = registry.lock();
    if rules.key == IPC_PRIVATE {
        return make(&mut reg);
    }
    let Some(obj) = reg.by_key(rules.key) else {
        if rules.flags & IPC_CREAT == 0 {
            return Err(Errno::ENOENT);
        }
        return make(&mut reg);
    };
    if rules.flags & (IPC_CREAT | IPC_EXCL) == IPC_CREAT | IPC_EXCL {
        return Err(Errno::EEXIST);
    }
    let s = obj.state.lock();
    (rules.check)(&s.inner)?;
    if !s
        .perm
        .allows(creds, rules.owner, (rules.flags & 0o777) as u16)
    {
        return Err(Errno::EACCES);
    }
    Ok(obj.id)
}

#[cfg(test)]
#[path = "ns.test.rs"]
mod tests;
