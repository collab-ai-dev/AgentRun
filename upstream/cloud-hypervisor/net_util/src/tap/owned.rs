// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A TAP queue its owner set up before the VMM took it.
//!
//! Every TUN command but a few takes the host's routing lock, and a burst of
//! restores that each attach to their TAP by its commands waits there for
//! most of its time. A manager that lends each restored NIC one queue it
//! attached itself, with the 12-byte virtio header and the checksum, TSO4,
//! TSO6 and UFO offloads set, and that keeps its own copy, says so with
//! `net_queues_owned`. A device made from such a queue then sends no
//! `TUNGETIFF`, `TUNSETIFF`, `TUNSETVNETHDRSZ` or attach `TUNSETQUEUE`: it
//! only sets the descriptor non-blocking, and names the TAP `fd:`, which no
//! interface can be named. It sends `TUNSETOFFLOAD` only when its guest acks
//! fewer than those four offloads, and from then on every offload change. A
//! detach is always sent. A NIC added to a booting VM sends upstream's
//! commands.

use std::ffi::CString;
use std::fs::File;
use std::io::Error as IoError;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::{Error, Result, Tap};

/// The offloads the owner set on the queue.
pub(crate) const OWNER_OFFLOADS: u32 =
    libc::TUN_F_CSUM | libc::TUN_F_TSO4 | libc::TUN_F_TSO6 | libc::TUN_F_UFO;
/// The flags the TAP holds are still the owner's.
const PRISTINE: u32 = 1 << 31;

static IN_FORCE: AtomicBool = AtomicBool::new(false);

/// Whether NICs made from now on take owned queues: set for the length of a
/// restore that says so.
pub fn set_in_force(owned: bool) {
    IN_FORCE.store(owned, Ordering::SeqCst);
}

pub(super) fn in_force() -> bool {
    IN_FORCE.load(Ordering::SeqCst)
}

/// The offload flags an owned queue holds; none for a queue the VMM set up.
#[derive(Clone, Debug, Default)]
pub(super) struct Offloads(Option<Arc<AtomicU32>>);

impl Offloads {
    fn owned() -> Self {
        Offloads(Some(Arc::new(AtomicU32::new(PRISTINE | OWNER_OFFLOADS))))
    }

    pub(super) fn is_owned(&self) -> bool {
        self.0.is_some()
    }

    /// Whether a change of the offloads to `flags` is sent, and records it.
    pub(super) fn must_send(&self, flags: u32) -> bool {
        let Some(held) = &self.0 else {
            return true;
        };
        let before = held.load(Ordering::SeqCst);
        if before & PRISTINE != 0 && flags & OWNER_OFFLOADS == OWNER_OFFLOADS {
            return false;
        }
        held.store(flags, Ordering::SeqCst);
        true
    }
}

/// A device's TAP from an owned queue.
pub(super) fn from_file(tap_file: File) -> Result<Tap> {
    // SAFETY: fcntl on a descriptor this function owns, with no pointer.
    let ret = unsafe {
        let flags = libc::fcntl(tap_file.as_raw_fd(), libc::F_GETFL);
        if flags < 0 {
            flags
        } else {
            libc::fcntl(
                tap_file.as_raw_fd(),
                libc::F_SETFL,
                flags | libc::O_NONBLOCK,
            )
        }
    };
    if ret < 0 {
        return Err(Error::ConfigureTap(IoError::last_os_error()));
    }
    Ok(Tap {
        tap_file,
        if_name: CString::from(c"fd:"),
        offloads: Offloads::owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_owned_queue_sends_only_a_change_below_the_owners_offloads() {
        let owned = Offloads::owned();
        assert!(!owned.must_send(OWNER_OFFLOADS));
        assert!(!owned.must_send(OWNER_OFFLOADS | libc::TUN_F_TSO_ECN));
        assert!(owned.must_send(libc::TUN_F_CSUM));
        // From then on every change is sent.
        assert!(owned.must_send(OWNER_OFFLOADS));
        assert!(owned.is_owned());

        let set_up = Offloads::default();
        assert!(set_up.must_send(OWNER_OFFLOADS));
        assert!(!set_up.is_owned());
    }

    #[test]
    fn an_owned_queue_is_named_by_no_interface() {
        let file = File::open("/dev/null").unwrap();
        let tap = from_file(file).unwrap();
        assert_eq!(tap.if_name_as_str(), "fd:");
        // SAFETY: F_GETFL takes no pointer.
        let flags = unsafe { libc::fcntl(tap.tap_file.as_raw_fd(), libc::F_GETFL) };
        assert_ne!(flags & libc::O_NONBLOCK, 0);
    }
}
