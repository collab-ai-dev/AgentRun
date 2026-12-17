//! User namespaces a tenant process makes, at the call boundary: the namespace a clone or an
//! `unshare` makes, the translation of the IDs a call takes and answers, the capability over a
//! namespace, and the `uid_map`, `gid_map` and `setgroups` files of `/proc/<pid>`.
//!
//! The model is [`crate::task::userns`]: a credential holds sentry IDs and its namespace; a thread
//! of the first namespace skips every translation after one load.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::platform::{Errno, SysResult};
use crate::task::cred::{CAP_SETGID, CAP_SETUID, CAP_SYS_ADMIN, Credentials};
use crate::task::userns::{
    self as model, FIRST_USERNS_ID, IdMap, MAP_WRITE_MAX, NsRef, UserNs, gid_munged, uid_munged,
};
use crate::task::{Process, Thread};

pub use crate::task::userns::OVERFLOW_ID;

/// The live made namespaces by ID, so a holder of an ID alone (a view's owner) finds one.
static BY_ID: Lock<BTreeMap<u64, Weak<UserNs>>> =
    Lock::with_class(BTreeMap::new(), "user namespaces by ID");

/// The ID of the user namespace of a thread's credentials.
pub fn thread_userns_id(thread: &Thread) -> u64 {
    model::id_of(&thread.creds.get().userns)
}

/// The live user namespace of `id`: none for the first, or for one that ended.
pub fn by_id(id: u64) -> Option<Arc<UserNs>> {
    if id == FIRST_USERNS_ID {
        return None;
    }
    BY_ID.lock().get(&id).and_then(Weak::upgrade)
}

/// Whether `creds` hold `cap` over the user namespace of ID `owner`. An owner that ended has no
/// descendant left, so only the first namespace's capability reaches it.
pub fn capable_over_id(creds: &Credentials, owner: u64, cap: u32) -> bool {
    if owner == FIRST_USERNS_ID {
        return creds.capable_over(&None, cap);
    }
    match by_id(owner) {
        Some(ns) => creds.capable_over(&Some(ns), cap),
        None => creds.has(cap),
    }
}

/// A user and a group of the sentry as `thread`'s namespace reads them.
pub fn ids_for(thread: &Thread, uid: u32, gid: u32) -> (u32, u32) {
    // Outside a child namespace every ID reads as itself.
    if !thread.creds.in_child_userns() {
        return (uid, gid);
    }
    let c = thread.creds.get();
    (uid_munged(&c.userns, uid), gid_munged(&c.userns, gid))
}

/// The sentry user a user ID of the caller names: `EINVAL` where its namespace maps none.
pub fn uid_in(ctx: &ThreadContext, id: u32) -> SysResult<u32> {
    let c = ctx.creds();
    if c.userns.is_none() {
        return Ok(id);
    }
    model::to_kernel_uid(&c.userns, id).ok_or(Errno::EINVAL)
}

/// The sentry group a group ID of the caller names: `EINVAL` where its namespace maps none.
pub fn gid_in(ctx: &ThreadContext, id: u32) -> SysResult<u32> {
    let c = ctx.creds();
    if c.userns.is_none() {
        return Ok(id);
    }
    model::to_kernel_gid(&c.userns, id).ok_or(Errno::EINVAL)
}

/// A sentry user as the caller reads it.
pub fn uid_out(ctx: &ThreadContext, id: u32) -> u32 {
    uid_munged(&ctx.creds().userns, id)
}

/// A sentry group as the caller reads it.
pub fn gid_out(ctx: &ThreadContext, id: u32) -> u32 {
    gid_munged(&ctx.creds().userns, id)
}

/// A new child of the caller's user namespace, owned by its effective user and group: a caller
/// inside a `chroot` `EPERM`; the model's own refusals (`ENOSPC` past the depth or the live bound,
/// `EPERM` for an unmapped owner).
pub fn make(ctx: &ThreadContext) -> SysResult<Arc<UserNs>> {
    if ctx.thread.fs.context.get().state().root.is_some() {
        return Err(Errno::EPERM);
    }
    let c = ctx.creds();
    let first_max = crate::pseudo::sysctl::first_max_user_namespaces(&ctx.kernel);
    let ns = UserNs::child_within(
        &c.userns,
        c.euid,
        c.egid,
        crate::fs::view::new_view_id(),
        first_max,
    )?;
    let mut by_id = BY_ID.lock();
    by_id.retain(|_, w| w.strong_count() > 0);
    by_id.insert(ns.id(), Arc::downgrade(&ns));
    Ok(ns)
}

/// The user namespace of a process: its leader's credentials', or a thread's.
fn userns_of(p: &Process, t: Option<&Arc<Thread>>) -> NsRef {
    match t {
        Some(t) => t.creds.get().userns.clone(),
        None => p.credentials().userns.clone(),
    }
}

/// The text of a map as a reader in namespace `reader` sees it: each line's lower IDs in the
/// reader's namespace, or in its parent's when the reader is in the map's own namespace.
fn map_text(map: &IdMap, ns: &Arc<UserNs>, reader: &NsRef, uid: bool) -> Vec<u8> {
    let lower_ns = if model::same(&Some(Arc::clone(ns)), reader) {
        ns.parent().clone()
    } else {
        reader.clone()
    };
    let mut o = String::new();
    for e in &map.extents {
        let lower = if uid {
            model::from_kernel_uid(&lower_ns, e.lower)
        } else {
            model::from_kernel_gid(&lower_ns, e.lower)
        };
        let _ = writeln!(
            o,
            "{:>10} {:>10} {:>10}",
            e.first,
            lower.unwrap_or(u32::MAX),
            e.count
        );
    }
    o.into_bytes()
}

/// `uid_map`, `gid_map` or `setgroups` of a process, read.
pub fn read_file(ctx: &ThreadContext, p: &Process, t: Option<&Arc<Thread>>, name: &str) -> Vec<u8> {
    let ns = userns_of(p, t);
    let Some(ns) = ns else {
        return match name {
            "setgroups" => b"allow\n".to_vec(),
            _ => b"         0          0 4294967295\n".to_vec(),
        };
    };
    let reader = ctx.creds().userns.clone();
    match name {
        "setgroups" => {
            if ns.setgroups_denied() {
                b"deny\n".to_vec()
            } else {
                b"allow\n".to_vec()
            }
        }
        "uid_map" => ns
            .uid_map()
            .map(|m| map_text(m, &ns, &reader, true))
            .unwrap_or_default(),
        _ => ns
            .gid_map()
            .map(|m| map_text(m, &ns, &reader, false))
            .unwrap_or_default(),
    }
}

/// A write of `uid_map`, `gid_map` or `setgroups` of a process, by `ctx`'s thread into a file
/// `opener` opened. The namespace is the process's at the write.
pub fn write_file(
    ctx: &ThreadContext,
    opener: &Credentials,
    p: &Process,
    t: Option<&Arc<Thread>>,
    name: &str,
    data: &[u8],
    offset: u64,
) -> SysResult<usize> {
    let Some(ns) = userns_of(p, t) else {
        return Err(Errno::EPERM);
    };
    if name == "setgroups" {
        return write_setgroups(ctx, &ns, data, offset);
    }
    let uid = name == "uid_map";
    // A writer in the namespace or its parent.
    if !model::same(&opener.userns, &Some(Arc::clone(&ns)))
        && !model::same(&opener.userns, ns.parent())
    {
        return Err(Errno::EPERM);
    }
    if offset != 0 || data.len() >= MAP_WRITE_MAX {
        return Err(Errno::EINVAL);
    }
    let _writes = ns.writes.lock();
    let written = if uid { ns.uid_map() } else { ns.gid_map() };
    if written.is_some() {
        return Err(Errno::EPERM);
    }
    if !opener.capable_over(&Some(Arc::clone(&ns)), CAP_SYS_ADMIN) {
        return Err(Errno::EPERM);
    }
    let map = IdMap::parse(data)?;
    if !map_permitted(ctx, opener, &ns, &map, uid) {
        return Err(Errno::EPERM);
    }
    // The lower IDs, in the parent's, become sentry IDs: each line inside one extent of the
    // parent's map.
    let parent = ns.parent();
    let mut kernel = IdMap::default();
    for e in &map.extents {
        let lower = match parent {
            None => Some(e.lower),
            Some(pn) => {
                let pm = if uid { pn.uid_map() } else { pn.gid_map() };
                pm.and_then(|m| m.down_range(e.lower, e.count))
            }
        };
        let lower = lower.ok_or(Errno::EPERM)?;
        kernel.extents.push(model::Extent { lower, ..*e });
    }
    ns.set_map(uid, kernel)?;
    Ok(data.len())
}

/// Whether a map may be written: one line of one ID mapping the opener's own effective user (or
/// group, after `setgroups` was denied) by the namespace's owner passes; else `CAP_SETUID` or
/// `CAP_SETGID` over the parent, held by both the opener and the writer.
fn map_permitted(
    ctx: &ThreadContext,
    opener: &Credentials,
    ns: &Arc<UserNs>,
    map: &IdMap,
    uid: bool,
) -> bool {
    let parent = ns.parent();
    if let [e] = map.extents.as_slice()
        && e.count == 1
        && ns.owner().0 == opener.euid
    {
        let id = if uid {
            model::to_kernel_uid(parent, e.lower)
        } else {
            model::to_kernel_gid(parent, e.lower)
        };
        if uid && id == Some(opener.euid) {
            return true;
        }
        if !uid && ns.setgroups_denied() && id == Some(opener.egid) {
            return true;
        }
    }
    let cap = if uid { CAP_SETUID } else { CAP_SETGID };
    ctx.creds().capable_over(parent, cap) && opener.capable_over(parent, cap)
}

/// `setgroups`: `allow` or `deny` (under 8 bytes, a trailing space or newline taken), by a writer
/// with `CAP_SYS_ADMIN` over the namespace; `deny` after the group map, or `allow` after `deny`,
/// `EPERM`.
fn write_setgroups(
    ctx: &ThreadContext,
    ns: &Arc<UserNs>,
    data: &[u8],
    offset: u64,
) -> SysResult<usize> {
    if offset != 0 || data.len() >= 8 {
        return Err(Errno::EINVAL);
    }
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    let text = &data[..end];
    let (allow, rest) = if let Some(r) = text.strip_prefix(b"allow") {
        (true, r)
    } else if let Some(r) = text.strip_prefix(b"deny") {
        (false, r)
    } else {
        return Err(Errno::EINVAL);
    };
    if !rest.iter().all(u8::is_ascii_whitespace) {
        return Err(Errno::EINVAL);
    }
    if !ctx
        .thread
        .creds
        .get()
        .capable_over(&Some(Arc::clone(ns)), CAP_SYS_ADMIN)
    {
        return Err(Errno::EPERM);
    }
    let _writes = ns.writes.lock();
    if allow {
        if ns.setgroups_denied() {
            return Err(Errno::EPERM);
        }
    } else {
        if ns.gid_map().is_some() {
            return Err(Errno::EPERM);
        }
        ns.deny_setgroups();
    }
    Ok(data.len())
}

/// Whether the caller may call `setgroups`: `CAP_SETGID` over its own namespace, and in a made
/// namespace a group map written with `setgroups` not denied.
pub fn may_setgroups(creds: &Credentials) -> bool {
    if !creds.has_own(CAP_SETGID) {
        return false;
    }
    match &creds.userns {
        None => true,
        Some(ns) => ns.gid_map().is_some() && !ns.setgroups_denied(),
    }
}

#[cfg(test)]
#[path = "userns.test.rs"]
mod tests;
