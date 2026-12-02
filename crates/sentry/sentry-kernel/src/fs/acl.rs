//! The user and group IDs inside a POSIX ACL's value: the guest keeps sentry IDs; a caller in a
//! user namespace reads and writes its own, as Linux translates them at the xattr boundary.

use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::task::userns::{NsRef, gid_munged, to_kernel_gid, to_kernel_uid, uid_munged};

/// The value's header: the version, 4 bytes.
const HEADER: usize = 4;
/// One entry: the tag (2 bytes), the permissions (2) and the ID (4).
const ENTRY: usize = 8;
const ACL_USER: u16 = 0x02;
const ACL_GROUP: u16 = 0x08;

/// Whether `name` is one of the two ACL names.
pub fn is_acl(name: &[u8]) -> bool {
    name == b"system.posix_acl_access" || name == b"system.posix_acl_default"
}

fn entries(value: &mut [u8]) -> impl Iterator<Item = (u16, &mut [u8])> {
    value
        .get_mut(HEADER..)
        .unwrap_or_default()
        .chunks_exact_mut(ENTRY)
        .map(|e| (u16::from_le_bytes([e[0], e[1]]), e))
}

fn id_of(e: &[u8]) -> u32 {
    u32::from_le_bytes([e[4], e[5], e[6], e[7]])
}

fn set_id(e: &mut [u8], id: u32) {
    e[4..8].copy_from_slice(&id.to_le_bytes());
}

/// The value the guest answered, its IDs as the caller's namespace reads them (the overflow ID
/// where it maps none).
pub fn ids_out(ns: &NsRef, value: &mut [u8]) {
    if ns.is_none() {
        return;
    }
    for (tag, e) in entries(value) {
        match tag {
            ACL_USER => set_id(e, uid_munged(ns, id_of(e))),
            ACL_GROUP => set_id(e, gid_munged(ns, id_of(e))),
            _ => {}
        }
    }
}

/// The value a caller wrote, its IDs read in the caller's namespace: an ID it maps to no sentry
/// user or group `EINVAL`.
pub fn ids_in(ns: &NsRef, value: &mut [u8]) -> SysResult<()> {
    if ns.is_none() {
        return Ok(());
    }
    for (tag, e) in entries(value) {
        let id = match tag {
            ACL_USER => to_kernel_uid(ns, id_of(e)).ok_or(Errno::EINVAL)?,
            ACL_GROUP => to_kernel_gid(ns, id_of(e)).ok_or(Errno::EINVAL)?,
            _ => continue,
        };
        set_id(e, id);
    }
    Ok(())
}

/// The caller's user namespace.
pub fn caller_ns(ctx: &ThreadContext) -> NsRef {
    ctx.thread.creds.get().userns.clone()
}

#[cfg(test)]
#[path = "acl.test.rs"]
mod tests;
