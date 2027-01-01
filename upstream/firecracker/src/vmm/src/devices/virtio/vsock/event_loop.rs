// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The vsock backend's descriptors in the VMM's event loop.
//!
//! A backend that owns no epoll ([`super::unix::LoopInterest`]) notes each descriptor whose wanted
//! events changed; the device brings the VMM's event loop to what the backend wants: removals
//! first, then one add or modify per difference, an equal one making no call. The loop watches the
//! backend's own descriptors, which stay open until the loop has forgotten them (the loop maps
//! events by descriptor number): a connection costs the VMM one descriptor. A callback of a
//! backend descriptor forwards only the events the backend still wants (and errors and hang-ups).
//! A descriptor the loop refuses ends its connection in the same turn: the guest gets the
//! connection's reset, and the host reads the end of its stream.
//!
//! Once the loop has told the device of a turn's end, the device serves its queues, interrupts the
//! guest and updates the loop once per turn, after the backend's events of the turn. The VMM's
//! loops tell the device after every turn that had work for it, before any request acts on the VM,
//! so a pause or a snapshot finds no unserved event. A device no turn end reaches serves its
//! queues in each callback.

use std::collections::HashMap;
use std::fmt::Debug;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};

use event_manager::{EventOps, Events};
use vmm_sys_util::epoll::EventSet;

use super::VsockBackend;
use super::device::{RXQ_INDEX, TXQ_INDEX, Vsock};
use super::unix::Poller;
use crate::devices::virtio::device::VirtioDevice;
use crate::logger::{error, warn};

/// The event data of a backend descriptor in the loop.
const BACKEND_FD: u32 = 5;

/// Whether the device had an event since the last turn's end. A VMM has one vsock device at most,
/// and the loop's thread alone writes this.
static OWED: Owed = Owed(AtomicBool::new(false));

/// Whether a turn that ends now has work for the vsock device, which is then looked for: a turn of
/// another device costs one load.
pub(crate) fn turn_is_owed() -> bool {
    OWED.take()
}

#[derive(Debug)]
struct Owed(AtomicBool);

impl Owed {
    fn owe(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn take(&self) -> bool {
        self.0.load(Ordering::Relaxed) && self.0.swap(false, Ordering::Relaxed)
    }
}

/// The device's side of the backend's descriptors in the loop.
#[derive(Debug, Default)]
pub struct LoopState {
    /// What the loop watches for the backend.
    registered: HashMap<RawFd, EventSet>,
    /// Turn ends reach the device.
    turns: bool,
    /// The backend took events this turn: the turn's end serves the queues.
    pending: bool,
}

impl Poller for EventOps<'_> {
    fn add(&mut self, fd: RawFd, evset: EventSet) -> Result<(), String> {
        EventOps::add(self, Events::with_data_raw(fd, BACKEND_FD, evset))
            .map_err(|err| err.to_string())
    }

    fn modify(&mut self, fd: RawFd, evset: EventSet) -> Result<(), String> {
        EventOps::modify(self, Events::with_data_raw(fd, BACKEND_FD, evset))
            .map_err(|err| err.to_string())
    }

    fn remove(&mut self, fd: RawFd) -> Result<(), String> {
        EventOps::remove(self, Events::empty_raw(fd)).map_err(|err| err.to_string())
    }
}

impl<B> Vsock<B>
where
    B: VsockBackend + Debug + 'static,
{
    /// The event data of a backend descriptor in the loop.
    pub(crate) const PROCESS_BACKEND_FD: u32 = BACKEND_FD;

    /// Whether the backend's descriptors are in the VMM's loop one by one.
    pub(crate) fn backend_in_loop(&mut self) -> bool {
        self.backend.loop_interest().is_some()
    }

    /// Whether turn ends reach the device.
    #[cfg(test)]
    pub(crate) fn takes_turns(&self) -> bool {
        self.event_loop.turns
    }

    /// Brings the loop to what the backend wants.
    pub(crate) fn sync_loop(&mut self, ops: &mut EventOps) {
        self.settle(ops);
    }

    /// Brings `poller` to what the backend wants, ends what it refuses, and does so again until
    /// nothing is left: a reset that the guest takes now ends its connection now.
    pub(crate) fn settle(&mut self, poller: &mut impl Poller) {
        while let Some(interest) = self.backend.loop_interest()
            && interest.has_changes()
        {
            let (refused, closed) = interest.sync(&mut self.event_loop.registered, poller);
            if closed {
                self.backend.closed();
            }
            if refused.is_empty() {
                continue;
            }
            for fd in refused {
                self.backend.give_up(fd);
            }
            if self.is_activated() && self.backend.has_pending_rx() {
                let used = self.serve_rx();
                self.interrupt(&used);
            }
        }
    }

    /// An event of the loop on the backend descriptor `fd`.
    pub(crate) fn notify_backend_fd(&mut self, fd: RawFd, evset: EventSet) -> Vec<u16> {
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
            used_queues.extend(self.serve_rx());
        }
        used_queues
    }

    fn serve_rx(&mut self) -> Vec<u16> {
        match self.process_rx() {
            Ok(true) => return vec![u16::try_from(RXQ_INDEX).unwrap_or(0)],
            Ok(false) => {}
            Err(err) => error!("vsock: cannot serve the rx queue: {err:?}"),
        }
        Vec::new()
    }

    fn interrupt(&self, used: &[u16]) {
        if let Err(err) = self.signal_used_queues(used) {
            error!("vsock: cannot signal the guest: {err:?}");
        }
    }

    /// At the end of each callback: a device no turn end reaches brings the loop up to date now.
    pub(crate) fn after_callback(&mut self, ops: &mut EventOps) {
        // The first tells the device that turn ends reach it.
        OWED.owe();
        if !self.event_loop.turns && self.backend_in_loop() {
            self.sync_loop(ops);
            if std::mem::take(&mut self.event_loop.pending) && self.is_activated() {
                let used = self.serve_queues();
                self.interrupt(&used);
            }
        }
    }

    /// The loop's turn ended: serve the queues once, interrupt the guest once, update the loop
    /// once.
    pub fn end_turn(&mut self, ops: &mut EventOps) {
        self.end_turn_of(ops);
    }

    pub(crate) fn end_turn_of(&mut self, poller: &mut impl Poller) {
        if !self.backend_in_loop() {
            return;
        }
        self.event_loop.turns = true;
        let mut pending = std::mem::take(&mut self.event_loop.pending);
        if self.is_activated() {
            pending |= self.backend.sweep();
            if pending {
                let used = self.serve_queues();
                self.interrupt(&used);
            }
        }
        self.settle(poller);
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
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};

    use event_manager::{EventManager, SubscriberOps};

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

        // Activated, the backend wants its host socket watched, and the timer of a blocked one.
        let mut event_manager = EventManager::new().unwrap();
        device.backend.activate().unwrap();
        let device = Arc::new(Mutex::new(device));
        let id = event_manager.add_subscriber(device.clone());
        let mut ops = event_manager.event_ops(id).unwrap();
        let mut device = device.lock().unwrap();
        device.sync_loop(&mut ops);
        let watched: Vec<RawFd> = device.event_loop.registered.keys().copied().collect();
        assert_eq!(watched.len(), 2);

        // A host connection makes the socket readable; the event reaches the backend, which
        // wants the accepted stream: the next sync adds it, itself and no copy.
        let _client = UnixStream::connect(&path).unwrap();
        for fd in watched {
            let used = device.notify_backend_fd(fd, EventSet::IN);
            assert!(used.is_empty());
        }
        device.sync_loop(&mut ops);
        assert_eq!(device.event_loop.registered.len(), 3);

        // A reset forgets every descriptor at the next sync.
        device.backend.reset();
        device.sync_loop(&mut ops);
        assert!(device.event_loop.registered.is_empty());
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
        assert!(!device.takes_turns());
        device.end_turn(&mut ops);
        assert!(device.takes_turns());
        // The turn's end brought the loop up to the backend's host socket and its timer.
        assert_eq!(device.event_loop.registered.len(), 2);
    }

    #[test]
    fn test_a_turn_is_owed_once() {
        let owed = Owed(AtomicBool::new(false));
        assert!(!owed.take());
        owed.owe();
        owed.owe();
        assert!(owed.take());
        assert!(!owed.take());
    }
}
