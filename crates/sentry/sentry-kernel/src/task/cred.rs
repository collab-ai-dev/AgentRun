//! Credentials: a thread's IDs, groups and capability sets, and the change rule the core checks
//! at each call by generation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::lock::Lock;
use crate::platform::{Errno, FileIdentity, SysResult};

pub const CAP_CHOWN: u32 = 0;
pub const CAP_DAC_OVERRIDE: u32 = 1;
pub const CAP_DAC_READ_SEARCH: u32 = 2;
pub const CAP_FOWNER: u32 = 3;
pub const CAP_FSETID: u32 = 4;
pub const CAP_KILL: u32 = 5;
pub const CAP_SETGID: u32 = 6;
pub const CAP_SETUID: u32 = 7;
pub const CAP_SETPCAP: u32 = 8;
pub const CAP_NET_BIND_SERVICE: u32 = 10;
pub const CAP_IPC_LOCK: u32 = 14;
pub const CAP_IPC_OWNER: u32 = 15;
pub const CAP_SYS_CHROOT: u32 = 18;
pub const CAP_SYS_PTRACE: u32 = 19;
pub const CAP_SYS_ADMIN: u32 = 21;
pub const CAP_SYS_RESOURCE: u32 = 24;
/// The highest capability number: 41 capabilities, 0 to 40.
pub const CAP_LAST: u32 = 40;

/// The sixteen capabilities of a root tenant process, which the sentry honors.
pub const ROOT_CAPS: u64 = (1 << CAP_CHOWN)
    | (1 << CAP_DAC_OVERRIDE)
    | (1 << CAP_DAC_READ_SEARCH)
    | (1 << CAP_FOWNER)
    | (1 << CAP_FSETID)
    | (1 << CAP_KILL)
    | (1 << CAP_SETGID)
    | (1 << CAP_SETUID)
    | (1 << CAP_SETPCAP)
    | (1 << CAP_NET_BIND_SERVICE)
    | (1 << CAP_SYS_CHROOT)
    | (1 << CAP_SYS_PTRACE)
    | (1 << CAP_SYS_ADMIN)
    | (1 << CAP_SYS_RESOURCE)
    | (1 << CAP_IPC_OWNER)
    | (1 << CAP_IPC_LOCK);

/// The capabilities a file identity carries: the six the sentry keeps for the guest kernel's file
/// checks.
pub const FILE_IDENTITY_CAPS: u64 = 0x41f;

/// Securebits: `NOROOT` 1, `NO_SETUID_FIXUP` 4, `KEEP_CAPS` 16, `NO_CAP_AMBIENT_RAISE` 64.
pub const SECUREBITS_ALL: u32 = 0x555;
/// The lock bit of each securebit.
pub const SECUREBITS_LOCKS: u32 = 0xaaa;

/// The five capability sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapSets {
    pub bounding: u64,
    pub effective: u64,
    pub permitted: u64,
    pub inheritable: u64,
    pub ambient: u64,
}

/// A thread's credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credentials {
    pub ruid: u32,
    pub euid: u32,
    pub suid: u32,
    pub fsuid: u32,
    pub rgid: u32,
    pub egid: u32,
    pub sgid: u32,
    pub fsgid: u32,
    /// Sorted, without repeats.
    pub groups: Arc<[u32]>,
    pub caps: CapSets,
    pub securebits: u32,
    pub no_new_privs: bool,
    /// The user namespace the capabilities count in: none is the first.
    pub userns: super::userns::NsRef,
}

impl Credentials {
    /// Root with the root capabilities: the sentry's process 1.
    pub fn root() -> Credentials {
        Credentials::of_user(0, 0, &[], root_sets(), false)
    }

    fn of_user(uid: u32, gid: u32, groups: &[u32], caps: CapSets, nnp: bool) -> Credentials {
        Credentials {
            ruid: uid,
            euid: uid,
            suid: uid,
            fsuid: uid,
            rgid: gid,
            egid: gid,
            sgid: gid,
            fsgid: gid,
            groups: sorted(groups).into(),
            caps,
            securebits: 0,
            no_new_privs: nnp,
            userns: None,
        }
    }

    /// The credentials of a spawned process: root gets the root capabilities in its effective and
    /// permitted sets, every bounding set is the root set, and given sets are masked by it. An
    /// effective set outside the permitted, or an ambient set outside permitted and inheritable,
    /// answers `EINVAL`. Where the sentry runs as the tenant's one user, the user, the group and
    /// the sorted groups must be that user's (`EPERM`), and the process holds no capability in
    /// any set and has `no_new_privs`.
    pub fn for_spawn(
        uid: u32,
        gid: u32,
        groups: &[u32],
        given: Option<CapSets>,
        no_new_privs: bool,
        one_user: Option<&FileIdentity>,
    ) -> SysResult<Credentials> {
        if let Some(user) = one_user {
            if uid != user.fsuid || gid != user.fsgid || sorted(groups) != sorted(&user.groups) {
                return Err(Errno::EPERM);
            }
            return Ok(Credentials::of_user(
                uid,
                gid,
                groups,
                CapSets::default(),
                true,
            ));
        }
        let caps = match given {
            Some(g) => {
                let c = CapSets {
                    bounding: g.bounding & ROOT_CAPS,
                    effective: g.effective & ROOT_CAPS,
                    permitted: g.permitted & ROOT_CAPS,
                    inheritable: g.inheritable & ROOT_CAPS,
                    ambient: g.ambient & ROOT_CAPS,
                };
                if c.effective & !c.permitted != 0
                    || c.ambient & !(c.permitted & c.inheritable) != 0
                {
                    return Err(Errno::EINVAL);
                }
                CapSets {
                    bounding: ROOT_CAPS,
                    ..c
                }
            }
            None if uid == 0 => root_sets(),
            None => CapSets {
                bounding: ROOT_CAPS,
                ..CapSets::default()
            },
        };
        Ok(Credentials::of_user(uid, gid, groups, caps, no_new_privs))
    }

    /// The identity the guest kernel's file checks see. The capabilities of a namespace a process
    /// made count for no file of the guest kernel.
    pub fn file_identity(&self) -> FileIdentity {
        FileIdentity {
            fsuid: self.fsuid,
            fsgid: self.fsgid,
            groups: self.groups.to_vec(),
            caps: if self.userns.is_some() {
                0
            } else {
                self.caps.effective & FILE_IDENTITY_CAPS
            },
        }
    }

    /// Whether the effective set holds `cap` in the first user namespace.
    pub fn has(&self, cap: u32) -> bool {
        self.userns.is_none() && self.has_own(cap)
    }

    /// Whether the effective set holds `cap` over the credentials' own user namespace.
    pub fn has_own(&self, cap: u32) -> bool {
        cap <= CAP_LAST && self.caps.effective & (1 << cap) != 0
    }

    /// Whether the credentials hold `cap` over user namespace `target`.
    pub fn capable_over(&self, target: &super::userns::NsRef, cap: u32) -> bool {
        super::userns::capable_over(&self.userns, self.euid, self.caps.effective, target, cap)
    }

    /// The sentry user that is root of the credentials' namespace; none maps it while the
    /// namespace has no user map.
    pub fn root_uid(&self) -> u32 {
        super::userns::to_kernel_uid(&self.userns, 0).unwrap_or(NO_ID)
    }

    /// The credentials of entering user namespace `ns`: every capability in the effective,
    /// permitted and bounding sets, none inheritable or ambient, keep-caps and the securebits
    /// cleared.
    pub fn entering(&self, ns: Arc<super::userns::UserNs>) -> Credentials {
        let mut n = self.clone();
        n.caps = CapSets {
            bounding: ALL_CAPS,
            effective: ALL_CAPS,
            permitted: ALL_CAPS,
            inheritable: 0,
            ambient: 0,
        };
        n.securebits = 0;
        n.userns = Some(ns);
        n
    }
}

/// `SECBIT_NOROOT`.
pub const SECBIT_NOROOT: u32 = 1;
/// `SECBIT_NO_SETUID_FIXUP`.
pub const SECBIT_NO_SETUID_FIXUP: u32 = 4;
/// `SECBIT_KEEP_CAPS`.
pub const SECBIT_KEEP_CAPS: u32 = 16;
/// `SECBIT_NO_CAP_AMBIENT_RAISE`.
pub const SECBIT_NO_CAP_AMBIENT_RAISE: u32 = 64;
/// The capabilities a filesystem ID change moves: `CHOWN`, `DAC_OVERRIDE`, `DAC_READ_SEARCH`,
/// `FOWNER`, `FSETID`, `LINUX_IMMUTABLE`, `MKNOD`, `MAC_OVERRIDE`.
pub const FS_CAPS: u64 = 0x1f | (1 << 9) | (1 << 27) | (1 << 32);
/// Every capability.
pub const ALL_CAPS: u64 = (1 << (CAP_LAST + 1)) - 1;
/// An ID of -1: "unchanged".
pub const NO_ID: u32 = u32::MAX;

/// What an exec decides of the credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecCreds {
    pub creds: Credentials,
    /// `AT_SECURE`.
    pub secure: bool,
    /// An effective ID changed.
    pub id_changed: bool,
}

impl Credentials {
    /// Whether any of the three user IDs is `root`.
    fn any_root(&self, root: u32) -> bool {
        self.ruid == root || self.euid == root || self.suid == root
    }

    /// The kernel's fix-ups after a change of user IDs from `old`, unless
    /// `SECBIT_NO_SETUID_FIXUP`: leaving root in all three clears permitted and effective
    /// (unless keep-caps) and always the ambient set; leaving it in the effective ID clears
    /// effective; returning to it there sets effective to permitted.
    fn fix_setuid(&mut self, old: &Credentials) {
        if self.securebits & SECBIT_NO_SETUID_FIXUP != 0 {
            return;
        }
        let root = old.root_uid();
        if old.any_root(root) && !self.any_root(root) {
            if self.securebits & SECBIT_KEEP_CAPS == 0 {
                self.caps.permitted = 0;
                self.caps.effective = 0;
            }
            self.caps.ambient = 0;
        }
        if old.euid == root && self.euid != root {
            self.caps.effective = 0;
        }
        if old.euid != root && self.euid == root {
            self.caps.effective = self.caps.permitted;
        }
        self.fix_fsuid(old.fsuid);
    }

    /// Leaving root as filesystem user clears the filesystem capabilities from effective;
    /// returning adds them back from permitted.
    fn fix_fsuid(&mut self, old_fsuid: u32) {
        if self.securebits & SECBIT_NO_SETUID_FIXUP != 0 {
            return;
        }
        let root = self.root_uid();
        if old_fsuid == root && self.fsuid != root {
            self.caps.effective &= !FS_CAPS;
        }
        if old_fsuid != root && self.fsuid == root {
            self.caps.effective |= self.caps.permitted & FS_CAPS;
        }
    }

    /// `setuid`.
    pub fn set_uid(&self, uid: u32) -> SysResult<Credentials> {
        if uid == NO_ID {
            return Err(Errno::EINVAL);
        }
        let mut n = self.clone();
        if self.has_own(CAP_SETUID) {
            (n.ruid, n.euid, n.suid) = (uid, uid, uid);
        } else if uid == self.ruid || uid == self.suid {
            n.euid = uid;
        } else {
            return Err(Errno::EPERM);
        }
        n.fsuid = n.euid;
        n.fix_setuid(self);
        Ok(n)
    }

    /// `setreuid`.
    pub fn set_reuid(&self, r: u32, e: u32) -> SysResult<Credentials> {
        let cap = self.has_own(CAP_SETUID);
        let mut n = self.clone();
        if r != NO_ID {
            if !cap && r != self.ruid && r != self.euid {
                return Err(Errno::EPERM);
            }
            n.ruid = r;
        }
        if e != NO_ID {
            if !cap && e != self.ruid && e != self.euid && e != self.suid {
                return Err(Errno::EPERM);
            }
            n.euid = e;
        }
        if r != NO_ID || (e != NO_ID && e != self.ruid) {
            n.suid = n.euid;
        }
        n.fsuid = n.euid;
        n.fix_setuid(self);
        Ok(n)
    }

    /// `setresuid`: with no change, the effective ID equal to the filesystem ID too, the credentials
    /// stay whole.
    pub fn set_resuid(&self, r: u32, e: u32, s: u32) -> SysResult<Credentials> {
        let cap = self.has_own(CAP_SETUID);
        let ok = |v: u32| v == NO_ID || cap || v == self.ruid || v == self.euid || v == self.suid;
        if !ok(r) || !ok(e) || !ok(s) {
            return Err(Errno::EPERM);
        }
        if (r == NO_ID || r == self.ruid)
            && (e == NO_ID || (e == self.euid && e == self.fsuid))
            && (s == NO_ID || s == self.suid)
        {
            return Ok(self.clone());
        }
        let mut n = self.clone();
        if r != NO_ID {
            n.ruid = r;
        }
        if e != NO_ID {
            n.euid = e;
        }
        if s != NO_ID {
            n.suid = s;
        }
        n.fsuid = n.euid;
        n.fix_setuid(self);
        Ok(n)
    }

    /// `setgid`.
    pub fn set_gid(&self, gid: u32) -> SysResult<Credentials> {
        if gid == NO_ID {
            return Err(Errno::EINVAL);
        }
        let mut n = self.clone();
        if self.has_own(CAP_SETGID) {
            (n.rgid, n.egid, n.sgid) = (gid, gid, gid);
        } else if gid == self.rgid || gid == self.sgid {
            n.egid = gid;
        } else {
            return Err(Errno::EPERM);
        }
        n.fsgid = n.egid;
        Ok(n)
    }

    /// `setregid`.
    pub fn set_regid(&self, r: u32, e: u32) -> SysResult<Credentials> {
        let cap = self.has_own(CAP_SETGID);
        let mut n = self.clone();
        if r != NO_ID {
            if !cap && r != self.rgid && r != self.egid {
                return Err(Errno::EPERM);
            }
            n.rgid = r;
        }
        if e != NO_ID {
            if !cap && e != self.rgid && e != self.egid && e != self.sgid {
                return Err(Errno::EPERM);
            }
            n.egid = e;
        }
        if r != NO_ID || (e != NO_ID && e != self.rgid) {
            n.sgid = n.egid;
        }
        n.fsgid = n.egid;
        Ok(n)
    }

    /// `setresgid`.
    pub fn set_resgid(&self, r: u32, e: u32, s: u32) -> SysResult<Credentials> {
        let cap = self.has_own(CAP_SETGID);
        let ok = |v: u32| v == NO_ID || cap || v == self.rgid || v == self.egid || v == self.sgid;
        if !ok(r) || !ok(e) || !ok(s) {
            return Err(Errno::EPERM);
        }
        if (r == NO_ID || r == self.rgid)
            && (e == NO_ID || (e == self.egid && e == self.fsgid))
            && (s == NO_ID || s == self.sgid)
        {
            return Ok(self.clone());
        }
        let mut n = self.clone();
        if r != NO_ID {
            n.rgid = r;
        }
        if e != NO_ID {
            n.egid = e;
        }
        if s != NO_ID {
            n.sgid = s;
        }
        n.fsgid = n.egid;
        Ok(n)
    }

    /// `setfsuid`: the new credentials, or none when the ID is not allowed.
    pub fn set_fsuid(&self, uid: u32) -> Option<Credentials> {
        if uid == NO_ID {
            return None;
        }
        let allowed = uid == self.ruid
            || uid == self.euid
            || uid == self.suid
            || uid == self.fsuid
            || self.has_own(CAP_SETUID);
        if !allowed || uid == self.fsuid {
            return None;
        }
        let mut n = self.clone();
        n.fsuid = uid;
        n.fix_fsuid(self.fsuid);
        Some(n)
    }

    /// `setfsgid`.
    pub fn set_fsgid(&self, gid: u32) -> Option<Credentials> {
        if gid == NO_ID {
            return None;
        }
        let allowed = gid == self.rgid
            || gid == self.egid
            || gid == self.sgid
            || gid == self.fsgid
            || self.has_own(CAP_SETGID);
        if !allowed || gid == self.fsgid {
            return None;
        }
        let mut n = self.clone();
        n.fsgid = gid;
        Some(n)
    }

    /// `setgroups`: needs `CAP_SETGID`; the groups are kept sorted.
    pub fn set_groups(&self, groups: &[u32]) -> SysResult<Credentials> {
        if !self.has_own(CAP_SETGID) {
            return Err(Errno::EPERM);
        }
        let mut n = self.clone();
        n.groups = sorted(groups).into();
        Ok(n)
    }

    /// `capset` of the caller's own sets: bits past the last capability are dropped. A new
    /// permitted outside the old, effective outside permitted, inheritable outside the old
    /// inheritable and permitted without `CAP_SETPCAP`, or outside inheritable and bounding:
    /// `EPERM`. Ambient is masked to permitted and inheritable.
    pub fn set_caps(
        &self,
        effective: u64,
        permitted: u64,
        inheritable: u64,
    ) -> SysResult<Credentials> {
        let (e, p, i) = (
            effective & ALL_CAPS,
            permitted & ALL_CAPS,
            inheritable & ALL_CAPS,
        );
        let old = &self.caps;
        if p & !old.permitted != 0 || e & !p != 0 {
            return Err(Errno::EPERM);
        }
        if !self.has_own(CAP_SETPCAP) && i & !(old.inheritable | old.permitted) != 0 {
            return Err(Errno::EPERM);
        }
        if i & !(old.inheritable | old.bounding) != 0 {
            return Err(Errno::EPERM);
        }
        let mut n = self.clone();
        n.caps.effective = e;
        n.caps.permitted = p;
        n.caps.inheritable = i;
        n.caps.ambient &= p & i;
        Ok(n)
    }

    /// The credentials of an exec of a file owned by `(uid, gid)` with `mode`, whose set-ID bits
    /// count when `honor_setid` (not `nosuid`, no `no_new_privs`). `unsafe_exec` names a thread
    /// with `no_new_privs`, a shared filesystem context, or a tracer without the right. The
    /// honored capabilities of root are `honored` (the sixteen of a root tenant).
    pub fn for_exec(
        &self,
        file_uid: u32,
        file_gid: u32,
        mode: u32,
        honor_setid: bool,
        unsafe_exec: bool,
        honored: u64,
    ) -> ExecCreds {
        let old = self;
        // The caller's namespace must map both the file's owner and its group.
        let honor_setid = honor_setid
            && super::userns::from_kernel_uid(&self.userns, file_uid).is_some()
            && super::userns::from_kernel_gid(&self.userns, file_gid).is_some();
        let mut n = self.clone();
        n.securebits &= !SECBIT_KEEP_CAPS;
        if honor_setid && mode & 0o4000 != 0 {
            n.euid = file_uid;
        }
        if honor_setid && mode & 0o2000 != 0 && mode & 0o010 != 0 {
            n.egid = file_gid;
        }
        let id_changed = n.euid != old.euid || n.egid != old.egid;
        if id_changed {
            n.caps.ambient = 0;
        }
        let root_uid = n.root_uid();
        let root = (n.euid == root_uid || n.ruid == root_uid) && n.securebits & SECBIT_NOROOT == 0;
        let mut permitted = if root {
            (n.caps.inheritable | n.caps.bounding) & honored
        } else {
            0
        };
        permitted |= n.caps.ambient;
        let gained = permitted & !old.caps.permitted != 0;
        if (id_changed || gained) && unsafe_exec {
            if !old.has_own(CAP_SETUID) || old.no_new_privs {
                n.euid = n.ruid;
                n.egid = n.rgid;
            }
            permitted &= old.caps.permitted;
        }
        n.caps.permitted = permitted;
        n.caps.effective = if root && n.euid == root_uid {
            permitted
        } else {
            n.caps.ambient
        };
        n.caps.ambient &= n.caps.permitted;
        n.suid = n.euid;
        n.fsuid = n.euid;
        n.sgid = n.egid;
        n.fsgid = n.egid;
        let id_changed = n.euid != old.euid || n.egid != old.egid;
        let secure = id_changed
            || n.euid != old.ruid
            || n.egid != old.rgid
            || (n.ruid != root_uid
                && (n.euid == root_uid || n.caps.permitted & !n.caps.ambient != 0));
        ExecCreds {
            creds: n,
            secure,
            id_changed,
        }
    }

    /// Whether a change from `self` to `new` makes the process not dumpable: an effective or
    /// filesystem ID changed, or the new permitted set is not within the old.
    pub fn change_drops_dumpable(&self, new: &Credentials) -> bool {
        self.euid != new.euid
            || self.egid != new.egid
            || self.fsuid != new.fsuid
            || self.fsgid != new.fsgid
            || !self.permitted_holds(new)
    }

    /// Whether `new`'s permitted set lies within this one's: within one namespace a subset;
    /// across namespaces, this namespace is the parent of one in the new one's line that this
    /// effective user owns.
    fn permitted_holds(&self, new: &Credentials) -> bool {
        if super::userns::same(&self.userns, &new.userns) {
            return new.caps.permitted & !self.caps.permitted == 0;
        }
        let mut ns = new.userns.clone();
        while let Some(n) = ns {
            if super::userns::same(n.parent(), &self.userns) && n.owner().0 == self.euid {
                return true;
            }
            ns = n.parent().clone();
        }
        false
    }
}

fn root_sets() -> CapSets {
    CapSets {
        bounding: ROOT_CAPS,
        effective: ROOT_CAPS,
        permitted: ROOT_CAPS,
        ..CapSets::default()
    }
}

fn sorted(groups: &[u32]) -> Vec<u32> {
    let mut g = groups.to_vec();
    g.sort_unstable();
    g.dedup();
    g
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A thread's credentials with their ID and generation. A change gives a new ID from a global
/// counter when anything changed, and always raises the generation; the core compares the
/// generation, not the content, at each call.
#[derive(Debug)]
pub struct ThreadCreds {
    creds: Lock<Arc<Credentials>>,
    id: AtomicU64,
    generation: AtomicU64,
    in_child_userns: AtomicBool,
}

impl ThreadCreds {
    pub fn new(creds: Arc<Credentials>) -> ThreadCreds {
        let child = creds.userns.is_some();
        ThreadCreds {
            creds: Lock::new(creds),
            id: AtomicU64::new(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            generation: AtomicU64::new(1),
            in_child_userns: AtomicBool::new(child),
        }
    }

    /// The current credentials.
    #[track_caller]
    pub fn get(&self) -> Arc<Credentials> {
        Arc::clone(&self.creds.lock())
    }

    /// Stores new credentials; answers the old ones, to drop unlocked.
    #[track_caller]
    pub fn commit(&self, new: Arc<Credentials>) -> Arc<Credentials> {
        let changed = *self.get() != *new;
        self.set_in_child_userns(new.userns.is_some());
        let old = self.creds.swap(new);
        if changed {
            self.id
                .store(NEXT_ID.fetch_add(1, Ordering::Relaxed), Ordering::Release);
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
        old
    }

    /// Stores new credentials under a new ID whatever their content (an exec, a new task's
    /// own); answers the old ones, to drop unlocked.
    #[track_caller]
    pub fn commit_fresh(&self, new: Arc<Credentials>) -> Arc<Credentials> {
        self.set_in_child_userns(new.userns.is_some());
        let old = self.creds.swap(new);
        self.id
            .store(NEXT_ID.fetch_add(1, Ordering::Relaxed), Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        old
    }

    /// Takes `other`'s credential ID: a new thread of the same process shares its creator's.
    pub fn adopt_id(&self, other: &ThreadCreds) {
        self.id.store(other.id(), Ordering::Release);
    }

    /// The generation the core compares at each call.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// The ID of the content, equal for two threads only while their credentials are one.
    pub fn id(&self) -> u64 {
        self.id.load(Ordering::Acquire)
    }

    pub fn in_child_userns(&self) -> bool {
        self.in_child_userns.load(Ordering::Acquire)
    }

    pub fn set_in_child_userns(&self, v: bool) {
        self.in_child_userns.store(v, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "cred.test.rs"]
mod tests;
