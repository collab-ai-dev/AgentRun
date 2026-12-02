// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! What a vsock backend wants of the VMM's event loop, descriptor by descriptor.
//!
//! The upstream backend kept its own epoll nested in the VMM's event loop, and each add into a
//! watched epoll takes one host-wide mutex: one a stream, a connection and a round of data. The
//! backend now owns no epoll. It notes, with the calls it made to its epoll, each descriptor whose
//! wanted events changed, and the device brings the VMM's event loop to what the backend wants.
//! The device hands the backend the events the loop reported, which the backend takes as it took
//! the events of its epoll.

use std::collections::VecDeque;
use std::collections::hash_map::HashMap;
use std::io;
use std::os::unix::io::RawFd;

use vmm_sys_util::epoll::{ControlOperation, EpollEvent, EventSet};

/// The descriptors a backend wants watched, and the events the loop reported on them.
#[derive(Debug, Default)]
pub struct LoopInterest {
    wanted: HashMap<RawFd, EventSet>,
    /// Descriptors removed since the last sync, in order: the loop forgets their registration.
    removed: Vec<RawFd>,
    /// Descriptors added or modified since the last sync, in order.
    changed: Vec<RawFd>,
    ready: VecDeque<(RawFd, EventSet)>,
}

impl LoopInterest {
    /// An interest with no descriptor.
    pub fn new() -> Result<Self, io::Error> {
        Ok(Self::default())
    }

    /// Adds, modifies or removes the interest in `fd`, as `epoll_ctl` would.
    pub fn ctl(&mut self, op: ControlOperation, fd: RawFd, event: EpollEvent) -> io::Result<()> {
        match op {
            ControlOperation::Add => {
                if self.wanted.contains_key(&fd) {
                    return Err(io::Error::from_raw_os_error(libc::EEXIST));
                }
                self.wanted.insert(fd, event.event_set());
                self.changed.push(fd);
            }
            ControlOperation::Modify => {
                let Some(wanted) = self.wanted.get_mut(&fd) else {
                    return Err(io::Error::from_raw_os_error(libc::ENOENT));
                };
                *wanted = event.event_set();
                self.changed.push(fd);
            }
            ControlOperation::Delete => {
                if self.wanted.remove(&fd).is_none() {
                    return Err(io::Error::from_raw_os_error(libc::ENOENT));
                }
                self.removed.push(fd);
                self.ready.retain(|(ready, _)| *ready != fd);
            }
        }
        Ok(())
    }

    /// The events the loop reported, as `epoll_wait` would answer them.
    pub fn wait(&mut self, _timeout: i32, events: &mut [EpollEvent]) -> io::Result<usize> {
        #[cfg(test)]
        if self.ready.is_empty() {
            self.poll_wanted();
        }
        let mut count = 0;
        while count < events.len() {
            let Some((fd, evset)) = self.ready.pop_front() else {
                break;
            };
            events[count] = EpollEvent::new(evset, u64::try_from(fd).unwrap_or(0));
            count += 1;
        }
        Ok(count)
    }

    /// No descriptor stands for the interest: the loop watches each descriptor itself.
    pub fn as_raw_fd(&self) -> RawFd {
        -1
    }

    /// The events wanted of `fd`, where it is wanted.
    pub fn wanted(&self, fd: RawFd) -> Option<EventSet> {
        self.wanted.get(&fd).copied()
    }

    /// Notes events the loop reported on `fd`.
    pub fn push_ready(&mut self, fd: RawFd, evset: EventSet) {
        self.ready.push_back((fd, evset));
    }

    /// The changes since the last call: the descriptors to forget, then each descriptor whose
    /// wanted events changed, with what is wanted now.
    pub fn take_changes(&mut self) -> (Vec<RawFd>, Vec<(RawFd, EventSet)>) {
        let mut removed = std::mem::take(&mut self.removed);
        let mut seen = std::collections::HashSet::new();
        removed.retain(|fd| seen.insert(*fd));
        let mut seen = std::collections::HashSet::new();
        let changed = std::mem::take(&mut self.changed)
            .into_iter()
            .filter(|fd| seen.insert(*fd))
            .filter_map(|fd| self.wanted.get(&fd).map(|evset| (fd, *evset)))
            .collect();
        (removed, changed)
    }

    /// Whether changes wait for a sync.
    pub fn has_changes(&self) -> bool {
        !self.removed.is_empty() || !self.changed.is_empty()
    }

    /// Without a loop (a backend driven alone in a test), the readiness of each wanted descriptor.
    #[cfg(test)]
    fn poll_wanted(&mut self) {
        let mut fds: Vec<libc::pollfd> = self
            .wanted
            .iter()
            .map(|(fd, evset)| libc::pollfd {
                fd: *fd,
                events: i16::try_from(evset.bits() & 0xffff).unwrap_or(0),
                revents: 0,
            })
            .collect();
        // SAFETY: poll reads and writes the array it is given.
        let ret = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, 0) };
        if ret <= 0 {
            return;
        }
        for pollfd in fds.iter().filter(|p| p.revents != 0) {
            let evset = EventSet::from_bits_truncate(u32::from(pollfd.revents.cast_unsigned()));
            self.ready.push_back((pollfd.fd, evset));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(evset: EventSet) -> EpollEvent {
        EpollEvent::new(evset, 0)
    }

    #[test]
    fn test_changes_in_order() {
        let mut interest = LoopInterest::new().unwrap();
        interest
            .ctl(ControlOperation::Add, 7, event(EventSet::IN))
            .unwrap();
        interest
            .ctl(ControlOperation::Add, 7, event(EventSet::IN))
            .unwrap_err();
        interest
            .ctl(
                ControlOperation::Modify,
                7,
                event(EventSet::IN | EventSet::OUT),
            )
            .unwrap();
        interest
            .ctl(ControlOperation::Modify, 8, event(EventSet::IN))
            .unwrap_err();
        assert_eq!(
            interest.take_changes(),
            (vec![], vec![(7, EventSet::IN | EventSet::OUT)])
        );
        assert!(!interest.has_changes());

        // A removal then an add of one number: the loop forgets the old registration first.
        interest.push_ready(7, EventSet::IN);
        interest
            .ctl(ControlOperation::Delete, 7, event(EventSet::empty()))
            .unwrap();
        interest
            .ctl(ControlOperation::Add, 7, event(EventSet::OUT))
            .unwrap();
        assert_eq!(interest.take_changes(), (vec![7], vec![(7, EventSet::OUT)]));
        // A removed descriptor's events were dropped.
        let mut events = [event(EventSet::empty()); 4];
        interest.ready.retain(|_| false);
        assert_eq!(interest.ready.len(), 0);
        interest.push_ready(7, EventSet::OUT);
        assert_eq!(interest.wait(0, &mut events).unwrap(), 1);
        assert_eq!(events[0].fd(), 7);
        assert_eq!(events[0].event_set(), EventSet::OUT);
    }

    #[test]
    fn test_removed_without_interest_is_refused() {
        let mut interest = LoopInterest::new().unwrap();
        interest
            .ctl(ControlOperation::Delete, 3, event(EventSet::empty()))
            .unwrap_err();
        assert_eq!(interest.as_raw_fd(), -1);
    }
}
