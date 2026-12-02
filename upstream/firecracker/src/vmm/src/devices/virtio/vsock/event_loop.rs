// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The vsock backend's descriptors in the VMM's event loop.
//!
//! A backend that owns no epoll ([`super::unix::LoopInterest`]) notes each descriptor whose wanted
//! events changed; the device brings the VMM's event loop to what the backend wants: removals
//! first, then one add or modify per difference, an equal one making no call. The loop watches a
//! duplicate of each descriptor the device owns, so a descriptor the backend is done with stays
//! open until the loop has forgotten it (the loop maps events by descriptor number). A callback of
//! a backend descriptor forwards only the events the backend still wants (and errors and
//! hang-ups). A descriptor the loop refuses ends its connection: the backend gets an error on it,
//! and the guest the connection's reset.
//!
//! Once the loop has told the device of a turn's end, the device serves its queues, interrupts the
//! guest and updates the loop once per turn, after the backend's events of the turn. The VMM's
//! loops tell the device after every turn, before any request acts on the VM, so a pause or a
//! snapshot finds no unserved event. A device no turn end reaches serves its queues in each
//! callback.

use std::collections::HashMap;
use std::fmt::Debug;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use event_manager::{EventOps, Events};
use vmm_sys_util::epoll::EventSet;

use super::VsockBackend;
use super::device::{RXQ_INDEX, TXQ_INDEX, Vsock};
use crate::devices::virtio::device::VirtioDevice;
use crate::logger::{error, warn};

/// The device's side of the backend's descriptors in the loop.
#[derive(Debug, Default)]
pub struct LoopState {
    /// The duplicate the loop watches for each backend descriptor, and its events.
    by_fd: HashMap<RawFd, (OwnedFd, EventSet)>,
    /// The backend descriptor of each duplicate.
    by_dup: HashMap<RawFd, RawFd>,
    /// Turn ends reach the device.
    turns: bool,
    /// The backend took events this turn: the turn's end serves the queues.
    pending: bool,
}

fn duplicate(fd: RawFd) -> std::io::Result<OwnedFd> {
    // SAFETY: F_DUPFD_CLOEXEC on a descriptor the backend holds open.
    let dup = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if dup < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just made and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(dup) })
}

impl<B> Vsock<B>
where
    B: VsockBackend + Debug + 'static,
{
    /// The event data of a backend descriptor in the loop.
    pub(crate) const PROCESS_BACKEND_FD: u32 = 5;

    /// Whether the backend's descriptors are in the VMM's loop one by one.
    pub(crate) fn backend_in_loop(&mut self) -> bool {
        self.backend.loop_interest().is_some()
    }

    /// Brings the loop to what the backend wants: removals first, then adds and modifies.
    pub(crate) fn sync_loop(&mut self, ops: &mut EventOps) {
        let Some(interest) = self.backend.loop_interest() else {
            return;
        };
        if !interest.has_changes() {
            return;
        }
        let (removed, changed) = interest.take_changes();
        let state = &mut self.event_loop;
        for fd in removed {
            if let Some((dup, _)) = state.by_fd.remove(&fd) {
                state.by_dup.remove(&dup.as_raw_fd());
                if let Err(err) = ops.remove(Events::empty_raw(dup.as_raw_fd())) {
                    warn!("vsock: cannot remove descriptor {fd} from the event loop: {err}");
                }
            }
        }
        let mut refused = Vec::new();
        for (fd, evset) in changed {
            match state.by_fd.get_mut(&fd) {
                Some((_, have)) if *have == evset => {}
                Some((dup, have)) => {
                    let event =
                        Events::with_data_raw(dup.as_raw_fd(), Self::PROCESS_BACKEND_FD, evset);
                    match ops.modify(event) {
                        Ok(()) => *have = evset,
                        Err(err) => refused.push((fd, err.to_string())),
                    }
                }
                None => {
                    let dup = match duplicate(fd) {
                        Ok(dup) => dup,
                        Err(err) => {
                            refused.push((fd, err.to_string()));
                            continue;
                        }
                    };
                    let event =
                        Events::with_data_raw(dup.as_raw_fd(), Self::PROCESS_BACKEND_FD, evset);
                    match ops.add(event) {
                        Ok(()) => {
                            state.by_dup.insert(dup.as_raw_fd(), fd);
                            state.by_fd.insert(fd, (dup, evset));
                        }
                        Err(err) => refused.push((fd, err.to_string())),
                    }
                }
            }
        }
        if refused.is_empty() {
            return;
        }
        let Some(interest) = self.backend.loop_interest() else {
            return;
        };
        for (fd, err) in &refused {
            error!("vsock: the event loop refused descriptor {fd}: {err}; ending its connection");
            interest.push_ready(*fd, EventSet::ERROR | EventSet::HANG_UP);
        }
        self.backend.notify(EventSet::IN);
        self.event_loop.pending = true;
    }

    /// An event of the loop on the duplicate `dup` of a backend descriptor.
    pub(crate) fn notify_backend_fd(&mut self, dup: RawFd, evset: EventSet) -> Vec<u16> {
        let Some(&fd) = self.event_loop.by_dup.get(&dup) else {
            return Vec::new();
        };
        let Some(interest) = self.backend.loop_interest() else {
            return Vec::new();
        };
        let Some(wanted) = interest.wanted(fd) else {
            // The backend is done with the descriptor; the loop forgets it at the next sync.
            return Vec::new();
        };
        let forwarded = evset & (wanted | EventSet::ERROR | EventSet::HANG_UP);
        if forwarded.is_empty() {
            return Vec::new();
        }
        interest.push_ready(fd, forwarded);
        self.backend.notify(EventSet::IN);
        if self.event_loop.turns || !self.is_activated() {
            self.event_loop.pending = true;
            return Vec::new();
        }
        self.serve_queues()
    }

    /// Serves the queues after the backend took events: TX the backend may now take, then RX.
    fn serve_queues(&mut self) -> Vec<u16> {
        let mut used_queues = Vec::new();
        match self.process_tx() {
            Ok(true) => used_queues.push(u16::try_from(TXQ_INDEX).unwrap_or(0)),
            Ok(false) => {}
            Err(err) => error!("vsock: cannot serve the tx queue: {err:?}"),
        }
        if self.backend.has_pending_rx() {
            match self.process_rx() {
                Ok(true) => used_queues.push(u16::try_from(RXQ_INDEX).unwrap_or(0)),
                Ok(false) => {}
                Err(err) => error!("vsock: cannot serve the rx queue: {err:?}"),
            }
        }
        used_queues
    }

    /// At the end of each callback: a device no turn end reaches brings the loop up to date now.
    pub(crate) fn after_callback(&mut self, ops: &mut EventOps) {
        if !self.event_loop.turns && self.backend_in_loop() {
            self.sync_loop(ops);
            if std::mem::take(&mut self.event_loop.pending) && self.is_activated() {
                let used = self.serve_queues();
                if let Err(err) = self.signal_used_queues(&used) {
                    error!("vsock: cannot signal the guest: {err:?}");
                }
            }
        }
    }

    /// The loop's turn ended: serve the queues once, interrupt the guest once, update the loop
    /// once.
    pub fn end_turn(&mut self, ops: &mut EventOps) {
        if !self.backend_in_loop() {
            return;
        }
        self.event_loop.turns = true;
        if std::mem::take(&mut self.event_loop.pending) && self.is_activated() {
            let used = self.serve_queues();
            if let Err(err) = self.signal_used_queues(&used) {
                error!("vsock: cannot signal the guest: {err:?}");
            }
        }
        self.sync_loop(ops);
        // A refusal found by the sync serves the queues at the next turn's end.
    }

    /// After a reset: wake the receive queue so the descriptors the backend retired close at the
    /// next callback.
    pub(crate) fn wake_after_reset(&self) {
        if let Err(err) = self.queue_events[RXQ_INDEX].write(1) {
            warn!("vsock: cannot wake the rx queue after a reset: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::{UnixListener, UnixStream};

    use event_manager::{EventManager, SubscriberOps};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::devices::virtio::vsock::VsockUnixBackend;
    use crate::devices::virtio::vsock::test_utils::TestContext;

    #[test]
    fn test_unix_backend_is_in_the_loop() {
        let dir = vmm_sys_util::tempdir::TempDir::new().unwrap();
        let path = dir.as_path().join("v.sock");
        let backend = VsockUnixBackend::new(3, path.to_str().unwrap().to_string()).unwrap();
        let mut device = Vsock::new(3, backend).unwrap();
        assert!(device.backend_in_loop());

        // Activated, the backend wants its host socket watched: the loop gets a duplicate of it.
        let mut event_manager = EventManager::new().unwrap();
        device.backend.activate().unwrap();
        let device = Arc::new(Mutex::new(device));
        let id = event_manager.add_subscriber(device.clone());
        {
            let mut ops = event_manager.event_ops(id).unwrap();
            let mut device = device.lock().unwrap();
            device.sync_loop(&mut ops);
            assert_eq!(device.event_loop.by_fd.len(), 1);
            let (dup, evset) = device.event_loop.by_fd.values().next().unwrap();
            assert_eq!(*evset, EventSet::IN);
            let dup = dup.as_raw_fd();
            assert_eq!(device.event_loop.by_dup.len(), 1);

            // A host connection makes the duplicate readable; the event reaches the backend.
            let _client = UnixStream::connect(&path).unwrap();
            let used = device.notify_backend_fd(dup, EventSet::IN);
            assert!(used.is_empty());
            // The accepted stream is wanted now; the next sync adds it.
            device.sync_loop(&mut ops);
            assert_eq!(device.event_loop.by_fd.len(), 2);

            // A reset forgets every descriptor at the next sync.
            device.backend.reset();
            device.sync_loop(&mut ops);
            assert!(device.event_loop.by_fd.is_empty());
            assert!(device.event_loop.by_dup.is_empty());
        }
        let _ = UnixListener::bind(dir.as_path().join("unused"));
    }

    #[test]
    fn test_test_backend_owns_its_epoll() {
        let mut ctx = TestContext::new();
        assert!(!ctx.device.backend_in_loop());
    }

    #[test]
    fn test_turn_end_reaches_the_device() {
        let dir = vmm_sys_util::tempdir::TempDir::new().unwrap();
        let path = dir.as_path().join("v.sock");
        let backend = VsockUnixBackend::new(3, path.to_str().unwrap().to_string()).unwrap();
        let mut device = Vsock::new(3, backend).unwrap();
        device.backend.activate().unwrap();
        let mut event_manager = EventManager::new().unwrap();
        let device = Arc::new(Mutex::new(device));
        let id = event_manager.add_subscriber(device.clone());
        let mut ops = event_manager.event_ops(id).unwrap();
        let mut device = device.lock().unwrap();
        device.end_turn(&mut ops);
        assert!(device.event_loop.turns);
        // The turn's end brought the loop up to the backend's host socket.
        assert_eq!(device.event_loop.by_fd.len(), 1);
    }
}
