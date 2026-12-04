//! Keys: `keyctl` with four commands over keyrings that hold no key. A keyring has a random
//! serial, a description, an owner and a group (IDs of the first user namespace: the real IDs of
//! the thread that made it), a permission word and the user namespace that made it. The table
//! holds each keyring weakly: one that no thread holds ends, and gives its quota back.
//!
//! Each thread holds its own session keyring, made at its first use; a clone copies it, an exec
//! and an unshare keep it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::io::user;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_SYS_ADMIN;

pub const KEYCTL_GET_KEYRING_ID: u32 = 0;
pub const KEYCTL_JOIN_SESSION_KEYRING: u32 = 1;
pub const KEYCTL_SETPERM: u32 = 5;
pub const KEYCTL_DESCRIBE: u32 = 6;

/// The special serials.
pub const KEY_SPEC_SESSION_KEYRING: i32 = -3;
pub const KEY_SPEC_GROUP_KEYRING: i32 = -6;
pub const KEY_SPEC_REQUESTOR_KEYRING: i32 = -8;

/// The rights of one class.
pub const KEY_VIEW: u32 = 0x01;
pub const KEY_READ: u32 = 0x02;
pub const KEY_WRITE: u32 = 0x04;
pub const KEY_SEARCH: u32 = 0x08;
pub const KEY_LINK: u32 = 0x10;
pub const KEY_SETATTR: u32 = 0x20;
/// Every right of every class: possessor, owner, group, others.
pub const KEY_PERM_ALL: u32 = 0x3f3f_3f3f;
/// The permissions of an unnamed session keyring, and of a named one.
pub const PERM_UNNAMED: u32 = 0x3f03_0000;
pub const PERM_NAMED: u32 = 0x3f13_0000;

/// The longest description, its NUL past it.
pub const KEY_MAX_DESC: usize = 4095;
/// The quotas of a user, and of root: keyrings and their descriptions' bytes with each NUL.
pub const MAXKEYS: u32 = 200;
pub const MAXBYTES: u32 = 20_000;
pub const ROOT_MAXKEYS: u32 = 1_000_000;
pub const ROOT_MAXBYTES: u32 = 25_000_000;

/// The description of an unnamed session keyring.
const UNNAMED: &[u8] = b"_ses";

/// What every keyring shares: the table of serials and the users' quota counts.
#[derive(Debug)]
struct Shared {
    table: Lock<BTreeMap<i32, Weak<Keyring>>>,
    quota: Lock<FastMap<u32, (u32, u32)>>,
}

/// The sentry-wide keys.
#[derive(Debug)]
pub struct Keys {
    shared: Arc<Shared>,
}

impl Default for Keys {
    fn default() -> Keys {
        Keys {
            shared: Arc::new(Shared {
                table: Lock::with_class(BTreeMap::new(), "keyring table"),
                quota: Lock::with_class(fast_map(), "key quota"),
            }),
        }
    }
}

impl Keys {
    /// The live keyring of `serial`.
    fn find(&self, serial: i32) -> Option<Arc<Keyring>> {
        self.shared
            .table
            .lock()
            .get(&serial)
            .and_then(Weak::upgrade)
    }

    /// The live keyrings.
    fn all(&self) -> Vec<Arc<Keyring>> {
        self.shared
            .table
            .lock()
            .values()
            .filter_map(Weak::upgrade)
            .collect()
    }

    /// The count of live keyrings of `uid` and their bytes.
    pub fn usage(&self, uid: u32) -> (u32, u32) {
        self.shared
            .quota
            .lock()
            .get(&uid)
            .copied()
            .unwrap_or((0, 0))
    }

    /// Makes a keyring: charged to its owner (`EDQUOT` past the quota unless `overrun`), given a
    /// random serial of 31 bits, at least 3, unused.
    fn make(
        &self,
        ctx: &ThreadContext,
        desc: &[u8],
        perm: u32,
        overrun: bool,
    ) -> SysResult<Arc<Keyring>> {
        let creds = ctx.thread.creds.get();
        let (uid, gid) = (creds.ruid, creds.rgid);
        let bytes = desc.len() as u32 + 1;
        {
            let mut q = self.shared.quota.lock();
            let e = q.entry(uid).or_insert((0, 0));
            let (max_keys, max_bytes) = if uid == 0 {
                (ROOT_MAXKEYS, ROOT_MAXBYTES)
            } else {
                (MAXKEYS, MAXBYTES)
            };
            if !overrun && (e.0 + 1 > max_keys || e.1 + bytes > max_bytes) {
                return Err(Errno::EDQUOT);
            }
            e.0 += 1;
            e.1 += bytes;
        }
        let mut seed = [0u8; 4];
        let _ = ctx.kernel.host().exec_random(&mut seed);
        let mut serial = (u32::from_le_bytes(seed) >> 1) as i32;
        if serial < 3 {
            serial += 3;
        }
        let mut table = self.shared.table.lock();
        table.retain(|_, w| w.strong_count() > 0);
        while table.contains_key(&serial) {
            serial = if serial == i32::MAX { 3 } else { serial + 1 };
        }
        let k = Arc::new(Keyring {
            serial,
            desc: desc.to_vec(),
            uid,
            gid,
            perm: AtomicU32::new(perm),
            userns: crate::proc::userns::thread_userns_id(&ctx.thread),
            shared: Arc::downgrade(&self.shared),
        });
        table.insert(serial, Arc::downgrade(&k));
        Ok(k)
    }
}

/// One keyring.
pub struct Keyring {
    serial: i32,
    desc: Vec<u8>,
    uid: u32,
    gid: u32,
    perm: AtomicU32,
    /// The ID of the user namespace that made it.
    userns: u64,
    shared: Weak<Shared>,
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyring")
            .field("serial", &self.serial)
            .field("desc", &String::from_utf8_lossy(&self.desc))
            .finish_non_exhaustive()
    }
}

impl Drop for Keyring {
    fn drop(&mut self) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        {
            let mut q = shared.quota.lock();
            if let Some(e) = q.get_mut(&self.uid) {
                e.0 = e.0.saturating_sub(1);
                e.1 = e.1.saturating_sub(self.desc.len() as u32 + 1);
                if e.0 == 0 {
                    q.remove(&self.uid);
                }
            }
        }
        let mut table = shared.table.lock();
        if table
            .get(&self.serial)
            .is_some_and(|w| w.strong_count() == 0)
        {
            table.remove(&self.serial);
        }
    }
}

impl Keyring {
    pub fn serial(&self) -> i32 {
        self.serial
    }

    pub fn perm(&self) -> u32 {
        self.perm.load(Ordering::Relaxed)
    }

    /// The rights `ctx`'s thread has: its class's (owner by filesystem uid, the group's where that
    /// class holds any right and the thread is in the group, else the others'), with the
    /// possessor's beside when `possessed`.
    fn rights(&self, ctx: &ThreadContext, possessed: bool) -> u32 {
        let creds = ctx.thread.creds.get();
        let perm = self.perm();
        let mut r = if self.uid == creds.fsuid {
            perm >> 16
        } else if perm & 0x3f00 != 0
            && (self.gid == creds.fsgid || creds.groups.contains(&self.gid))
        {
            perm >> 8
        } else {
            perm
        };
        if possessed {
            r |= perm >> 24;
        }
        r & 0x3f
    }
}

/// The thread's part: its session keyring.
#[derive(Debug)]
pub struct ThreadKeys {
    pub session: Lock<Option<Arc<Keyring>>>,
}

impl Default for ThreadKeys {
    fn default() -> ThreadKeys {
        ThreadKeys {
            session: Lock::with_class(None, "session keyring"),
        }
    }
}

impl ThreadKeys {
    /// A new task's copy: the same session keyring.
    pub fn copy(&self) -> ThreadKeys {
        ThreadKeys {
            session: Lock::with_class(self.session.lock().clone(), "session keyring"),
        }
    }
}

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::KEYCTL, keyctl);
}

/// The thread's session keyring; made unnamed at its first use (charged to the quota unless
/// `overrun`).
fn session(ctx: &ThreadContext, overrun: bool) -> SysResult<Arc<Keyring>> {
    if let Some(k) = ctx.thread.proc.keys.session.lock().clone() {
        return Ok(k);
    }
    let k = ctx
        .kernel
        .proc
        .keys
        .make(ctx, UNNAMED, PERM_UNNAMED, overrun)?;
    drop(ctx.thread.proc.keys.session.swap(Some(Arc::clone(&k))));
    Ok(k)
}

/// A keyring a serial names, and whether the caller possesses it: the session keyring by its
/// special serial is; by its own serial, where the caller may search it as its possessor. The
/// group keyring and any other serial below 1 `EINVAL`; the other special serials `ENOSYS`; a
/// positive unknown serial `ENOKEY`. `create` makes the first session keyring past the quota.
fn lookup(ctx: &ThreadContext, serial: i32, create: bool) -> SysResult<(Arc<Keyring>, bool)> {
    match serial {
        KEY_SPEC_SESSION_KEYRING => Ok((session(ctx, create)?, true)),
        KEY_SPEC_GROUP_KEYRING => Err(Errno::EINVAL),
        KEY_SPEC_REQUESTOR_KEYRING..=-1 => Err(Errno::ENOSYS),
        s if s < 1 => Err(Errno::EINVAL),
        s => {
            let k = ctx.kernel.proc.keys.find(s).ok_or(Errno::ENOKEY)?;
            let mine = ctx
                .thread
                .proc
                .keys
                .session
                .lock()
                .as_ref()
                .is_some_and(|m| Arc::ptr_eq(m, &k));
            let possessed = mine && k.rights(ctx, true) & KEY_SEARCH != 0;
            Ok((k, possessed))
        }
    }
}

/// A keyring a serial names, with the rights `need` (`EACCES`).
fn lookup_with(
    ctx: &ThreadContext,
    serial: i32,
    create: bool,
    need: u32,
) -> SysResult<Arc<Keyring>> {
    let (k, possessed) = lookup(ctx, serial, create)?;
    if k.rights(ctx, possessed) & need != need {
        return Err(Errno::EACCES);
    }
    Ok(k)
}

/// `keyctl`.
pub fn keyctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let cmd = ctx.arg_u32(0);
    let (a2, a3, a4) = (ctx.arg(1), ctx.arg(2), ctx.arg(3));
    match cmd {
        KEYCTL_GET_KEYRING_ID => {
            let k = lookup_with(ctx, a2 as u32 as i32, a3 != 0, KEY_SEARCH)?;
            Ok(k.serial as u64)
        }
        KEYCTL_JOIN_SESSION_KEYRING => join(ctx, a2),
        KEYCTL_SETPERM => setperm(ctx, a2 as u32 as i32, a3 as u32),
        KEYCTL_DESCRIBE => describe(ctx, a2 as u32 as i32, a3, a4 as u32 as i32),
        _ => Err(Errno::ENOSYS),
    }
}

/// `KEYCTL_JOIN_SESSION_KEYRING`: a null name makes a new unnamed keyring (a thread's first may
/// pass the quota). A name above 4,095 bytes `EINVAL`, a leading `.` `EPERM`, an empty one
/// `EINVAL`, one that is not UTF-8 `EINVAL`. A keyring of that name that the caller's user
/// namespace made and the caller may search without possession is joined (0 when the thread holds
/// it already); else a new named keyring.
fn join(ctx: &ThreadContext, name_addr: u64) -> SysResult<u64> {
    let keys = &ctx.kernel.proc.keys;
    if name_addr == 0 {
        let first = ctx.thread.proc.keys.session.lock().is_none();
        let k = keys.make(ctx, UNNAMED, PERM_UNNAMED, first)?;
        let serial = k.serial;
        drop(ctx.thread.proc.keys.session.swap(Some(k)));
        return Ok(serial as u64);
    }
    let name = user::read_string(ctx, name_addr, KEY_MAX_DESC).map_err(|e| {
        if e == Errno::ENAMETOOLONG {
            Errno::EINVAL
        } else {
            e
        }
    })?;
    if name.first() == Some(&b'.') {
        return Err(Errno::EPERM);
    }
    if name.is_empty() || std::str::from_utf8(&name).is_err() {
        return Err(Errno::EINVAL);
    }
    let ns = crate::proc::userns::thread_userns_id(&ctx.thread);
    let found = keys
        .all()
        .into_iter()
        .find(|k| k.desc == name && k.userns == ns && k.rights(ctx, false) & KEY_SEARCH != 0);
    let k = match found {
        Some(k) => {
            let held = ctx
                .thread
                .proc
                .keys
                .session
                .lock()
                .as_ref()
                .is_some_and(|m| Arc::ptr_eq(m, &k));
            if held {
                return Ok(0);
            }
            k
        }
        None => keys.make(ctx, &name, PERM_NAMED, false)?,
    };
    let serial = k.serial;
    drop(ctx.thread.proc.keys.session.swap(Some(k)));
    Ok(serial as u64)
}

/// `KEYCTL_SETPERM`: a bit outside the classes' rights `EINVAL`; the set-attribute right; the
/// caller's filesystem uid as owner unless it holds `CAP_SYS_ADMIN` (`EACCES`).
fn setperm(ctx: &ThreadContext, serial: i32, perm: u32) -> SysResult<u64> {
    if perm & !KEY_PERM_ALL != 0 {
        return Err(Errno::EINVAL);
    }
    let k = lookup_with(ctx, serial, true, KEY_SETATTR)?;
    let creds = ctx.thread.creds.get();
    if k.uid != creds.fsuid && !creds.has(CAP_SYS_ADMIN) {
        return Err(Errno::EACCES);
    }
    k.perm.store(perm, Ordering::Relaxed);
    Ok(0)
}

/// `KEYCTL_DESCRIBE`: the view right; `keyring;uid;gid;perm;desc` with its NUL, the IDs in the
/// caller's namespace, copied only into a buffer that holds it all; answers its length.
fn describe(ctx: &ThreadContext, serial: i32, buf: u64, len: i32) -> SysResult<u64> {
    let k = lookup_with(ctx, serial, false, KEY_VIEW)?;
    let (uid, gid) = crate::proc::userns::ids_for(&ctx.thread, k.uid, k.gid);
    let mut text = format!("keyring;{};{};{:08x};", uid as i32, gid as i32, k.perm()).into_bytes();
    text.extend_from_slice(&k.desc);
    text.push(0);
    if buf != 0 && len >= 0 && len as usize >= text.len() {
        user::write(ctx, buf, &text)?;
    }
    Ok(text.len() as u64)
}

#[cfg(test)]
#[path = "keys.test.rs"]
mod tests;
