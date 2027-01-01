//! User namespaces that tenant processes make. They exist in the sentry alone: a credential holds
//! sentry IDs (the IDs of the first user namespace), and a call translates the IDs a process names
//! into sentry IDs at its start and the IDs it answers into the caller's namespace at its end. A
//! namespace's maps hold sentry IDs below, as the kernel keeps its maps, so one lookup translates
//! from any depth. The first namespace is no object: a credential with no namespace is in it, and
//! a thread there skips every translation after one load.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use crate::lock::Lock;
use crate::platform::{Errno, SysResult};

/// The ID of the first user namespace.
pub const FIRST_USERNS_ID: u64 = 0xEFFF_FFFD;
/// What an ID with no mapping reads as.
pub const OVERFLOW_ID: u32 = 65_534;
/// The deepest level a namespace may have below the first.
pub const MAX_LEVEL: u32 = 32;
/// Lines of one map, at most.
pub const MAX_EXTENTS: usize = 340;
/// Made user namespaces alive at once, at most.
pub const MAX_LIVE: usize = 1024;
/// A map write is shorter than one page.
pub const MAP_WRITE_MAX: usize = 4096;

/// One line of a map: `count` IDs from `first` of the namespace map to `lower` and on (sentry
/// IDs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub first: u32,
    pub lower: u32,
    pub count: u32,
}

/// A namespace's map of user or group IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdMap {
    pub extents: Vec<Extent>,
}

impl IdMap {
    /// The map of the first namespace: every ID to itself.
    pub fn identity() -> IdMap {
        IdMap {
            extents: vec![Extent {
                first: 0,
                lower: 0,
                count: u32::MAX,
            }],
        }
    }

    /// The ID below that namespace ID `id` maps to.
    pub fn down(&self, id: u32) -> Option<u32> {
        self.extents
            .iter()
            .find(|e| id >= e.first && id - e.first < e.count)
            .map(|e| e.lower + (id - e.first))
    }

    /// The namespace ID that the ID below `lower` reads as.
    pub fn up(&self, lower: u32) -> Option<u32> {
        self.extents
            .iter()
            .find(|e| lower >= e.lower && lower - e.lower < e.count)
            .map(|e| e.first + (lower - e.lower))
    }

    /// The first ID below of `count` IDs from `first`, when one extent holds them all.
    pub fn down_range(&self, first: u32, count: u32) -> Option<u32> {
        let last = first.checked_add(count - 1)?;
        self.extents
            .iter()
            .find(|e| first >= e.first && last - e.first < e.count)
            .map(|e| e.lower + (first - e.first))
    }

    /// Parses the text of a map write, in the parent's IDs: lines of `first lower count` in
    /// decimal digits alone, a count above 0, each range ending below 2^32, no overlap, at most
    /// 340 lines; the text ends at its first NUL. Any other text answers `EINVAL`.
    pub fn parse(text: &[u8]) -> SysResult<IdMap> {
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = &text[..end];
        let text = text.strip_suffix(b"\n").unwrap_or(text);
        let mut map = IdMap::default();
        for line in text.split(|&b| b == b'\n') {
            if map.extents.len() == MAX_EXTENTS {
                return Err(Errno::EINVAL);
            }
            let mut fields = line
                .split(|b| b.is_ascii_whitespace())
                .filter(|f| !f.is_empty());
            let mut number = || -> SysResult<u32> {
                let f = fields.next().ok_or(Errno::EINVAL)?;
                if !f.iter().all(u8::is_ascii_digit) {
                    return Err(Errno::EINVAL);
                }
                std::str::from_utf8(f)
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or(Errno::EINVAL)
            };
            let (first, lower, count) = (number()?, number()?, number()?);
            if fields.next().is_some() {
                return Err(Errno::EINVAL);
            }
            if first == u32::MAX || lower == u32::MAX {
                return Err(Errno::EINVAL);
            }
            if first.checked_add(count).is_none_or(|e| e <= first)
                || lower.checked_add(count).is_none_or(|e| e <= lower)
            {
                return Err(Errno::EINVAL);
            }
            let overlaps = map.extents.iter().any(|e| {
                let a = |s: u32, n: u32, t: u32, m: u32| s < t + m && t < s + n;
                a(first, count, e.first, e.count) || a(lower, count, e.lower, e.count)
            });
            if overlaps {
                return Err(Errno::EINVAL);
            }
            map.extents.push(Extent {
                first,
                lower,
                count,
            });
        }
        if map.extents.is_empty() {
            return Err(Errno::EINVAL);
        }
        Ok(map)
    }
}

/// The count of made namespaces alive.
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// A user namespace a tenant process made.
pub struct UserNs {
    id: u64,
    number: super::nsnum::NsNumber,
    /// None: the parent is the first namespace.
    parent: Option<Arc<UserNs>>,
    /// 1 for a child of the first.
    level: u32,
    /// The creator's effective user and group: sentry IDs.
    owner: u32,
    group: u32,
    uid_map: OnceLock<IdMap>,
    gid_map: OnceLock<IdMap>,
    /// `setgroups` was denied: inherited by children.
    setgroups_denied: AtomicBool,
    /// Its own limit of descendant user namespaces (`max_user_namespaces` in it).
    max: AtomicU64,
    /// The live descendants charged to it.
    charged: AtomicU64,
    /// Serializes the writes of the maps and of `setgroups`.
    pub writes: Lock<()>,
}

impl fmt::Debug for UserNs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UserNs")
            .field("id", &self.id)
            .field("level", &self.level)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl PartialEq for UserNs {
    fn eq(&self, other: &UserNs) -> bool {
        self.id == other.id
    }
}

impl Eq for UserNs {}

impl Drop for UserNs {
    fn drop(&mut self) {
        // Its charge on each ancestor goes with it.
        let mut cur = self.parent.as_ref();
        while let Some(a) = cur {
            a.charged.fetch_sub(1, Ordering::AcqRel);
            cur = a.parent.as_ref();
        }
        LIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Charges one new namespace to each made ancestor from `parent` up, within each one's own limit;
/// the first refusal takes back the charges it took and answers `ENOSPC`.
fn charge(parent: &NsRef) -> SysResult<()> {
    let mut taken: Vec<&Arc<UserNs>> = Vec::new();
    let mut cur = parent.as_ref();
    while let Some(a) = cur {
        if a.charged.fetch_add(1, Ordering::AcqRel) >= a.max.load(Ordering::Acquire) {
            a.charged.fetch_sub(1, Ordering::AcqRel);
            for t in taken {
                t.charged.fetch_sub(1, Ordering::AcqRel);
            }
            return Err(Errno::ENOSPC);
        }
        taken.push(a);
        cur = a.parent.as_ref();
    }
    Ok(())
}

/// Takes back one charge from each made ancestor from `parent` up.
fn uncharge(parent: &NsRef) {
    let mut cur = parent.as_ref();
    while let Some(a) = cur {
        a.charged.fetch_sub(1, Ordering::AcqRel);
        cur = a.parent.as_ref();
    }
}

/// A credential's user namespace: none is the first.
pub type NsRef = Option<Arc<UserNs>>;

/// The level of a namespace: 0 for the first.
pub fn level(ns: &NsRef) -> u32 {
    ns.as_ref().map_or(0, |n| n.level)
}

/// The ID of a namespace.
pub fn id_of(ns: &NsRef) -> u64 {
    ns.as_ref().map_or(FIRST_USERNS_ID, |n| n.id)
}

/// Whether two references name one namespace.
pub fn same(a: &NsRef, b: &NsRef) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl UserNs {
    /// A child of `parent`, owned by the sentry IDs `owner` and `group`, which the parent must map
    /// (`EPERM`); past the deepest level or the live bound `ENOSPC`.
    pub fn child(parent: &NsRef, owner: u32, group: u32, id: u64) -> SysResult<Arc<UserNs>> {
        UserNs::child_within(parent, owner, group, id, MAX_LIVE as u64)
    }

    /// [`UserNs::child`] where the first namespace allows `first_max` descendants: each made
    /// ancestor is charged within its own limit, and the first within the smaller of its limit
    /// and the live bound.
    pub fn child_within(
        parent: &NsRef,
        owner: u32,
        group: u32,
        id: u64,
        first_max: u64,
    ) -> SysResult<Arc<UserNs>> {
        let parent_level = level(parent);
        if parent_level >= MAX_LEVEL {
            return Err(Errno::ENOSPC);
        }
        if from_kernel_uid(parent, owner).is_none() || from_kernel_gid(parent, group).is_none() {
            return Err(Errno::EPERM);
        }
        charge(parent)?;
        if LIVE.fetch_add(1, Ordering::AcqRel) as u64 >= first_max.min(MAX_LIVE as u64) {
            LIVE.fetch_sub(1, Ordering::AcqRel);
            uncharge(parent);
            return Err(Errno::ENOSPC);
        }
        let denied = parent
            .as_ref()
            .is_some_and(|p| p.setgroups_denied.load(Ordering::Acquire));
        Ok(Arc::new(UserNs {
            id,
            number: Default::default(),
            parent: parent.clone(),
            level: parent_level + 1,
            owner,
            group,
            uid_map: OnceLock::new(),
            gid_map: OnceLock::new(),
            setgroups_denied: AtomicBool::new(denied),
            max: AtomicU64::new(i32::MAX as u64),
            charged: AtomicU64::new(0),
            writes: Lock::with_class((), "user namespace writes"),
        }))
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// The number `/proc/<pid>/ns/user` shows.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    /// Its own limit of descendant user namespaces.
    pub fn max(&self) -> u64 {
        self.max.load(Ordering::Acquire)
    }

    /// Sets its own limit of descendant user namespaces.
    pub fn set_max(&self, max: u64) {
        self.max.store(max, Ordering::Release);
    }

    pub fn level(&self) -> u32 {
        self.level
    }

    pub fn parent(&self) -> &NsRef {
        &self.parent
    }

    /// The creator's effective user and group, sentry IDs.
    pub fn owner(&self) -> (u32, u32) {
        (self.owner, self.group)
    }

    pub fn uid_map(&self) -> Option<&IdMap> {
        self.uid_map.get()
    }

    pub fn gid_map(&self) -> Option<&IdMap> {
        self.gid_map.get()
    }

    /// Sets a map once; a second set `EPERM`.
    pub fn set_map(&self, uid: bool, map: IdMap) -> SysResult<()> {
        let slot = if uid { &self.uid_map } else { &self.gid_map };
        slot.set(map).map_err(|_| Errno::EPERM)
    }

    pub fn setgroups_denied(&self) -> bool {
        self.setgroups_denied.load(Ordering::Acquire)
    }

    pub fn deny_setgroups(&self) {
        self.setgroups_denied.store(true, Ordering::Release);
    }

    /// Whether `ns` is this namespace or one of its descendants.
    pub fn holds(self: &Arc<UserNs>, ns: &NsRef) -> bool {
        let mut cur = ns.clone();
        while let Some(n) = cur {
            if Arc::ptr_eq(&n, self) {
                return true;
            }
            cur = n.parent.clone();
        }
        false
    }
}

/// The count of made namespaces alive.
pub fn live() -> usize {
    LIVE.load(Ordering::Acquire)
}

/// The sentry user a namespace ID of `ns` names.
pub fn to_kernel_uid(ns: &NsRef, id: u32) -> Option<u32> {
    match ns {
        None => (id != u32::MAX).then_some(id),
        Some(n) => n.uid_map.get()?.down(id),
    }
}

/// The sentry group a namespace ID of `ns` names.
pub fn to_kernel_gid(ns: &NsRef, id: u32) -> Option<u32> {
    match ns {
        None => (id != u32::MAX).then_some(id),
        Some(n) => n.gid_map.get()?.down(id),
    }
}

/// How `ns` reads a sentry user.
pub fn from_kernel_uid(ns: &NsRef, id: u32) -> Option<u32> {
    match ns {
        None => Some(id),
        Some(n) => n.uid_map.get()?.up(id),
    }
}

/// How `ns` reads a sentry group.
pub fn from_kernel_gid(ns: &NsRef, id: u32) -> Option<u32> {
    match ns {
        None => Some(id),
        Some(n) => n.gid_map.get()?.up(id),
    }
}

/// How `ns` reads a sentry user, the overflow ID where it maps none.
pub fn uid_munged(ns: &NsRef, id: u32) -> u32 {
    from_kernel_uid(ns, id).unwrap_or(OVERFLOW_ID)
}

/// How `ns` reads a sentry group, the overflow ID where it maps none.
pub fn gid_munged(ns: &NsRef, id: u32) -> u32 {
    from_kernel_gid(ns, id).unwrap_or(OVERFLOW_ID)
}

/// Whether credentials in namespace `mine` with effective user `euid` and effective set
/// `effective` hold `cap` over namespace `target`: their own namespace takes the effective bit;
/// an ancestor level fails; a child namespace whose owner is their effective user passes; else the
/// target's parent is tried.
pub fn capable_over(mine: &NsRef, euid: u32, effective: u64, target: &NsRef, cap: u32) -> bool {
    let mut ns = target.clone();
    loop {
        if same(&ns, mine) {
            return cap <= super::cred::CAP_LAST && effective & (1 << cap) != 0;
        }
        let Some(n) = ns else {
            return false;
        };
        if n.level <= level(mine) {
            return false;
        }
        if same(&n.parent, mine) && n.owner == euid {
            return true;
        }
        ns = n.parent.clone();
    }
}

#[cfg(test)]
#[path = "userns.test.rs"]
mod tests;
