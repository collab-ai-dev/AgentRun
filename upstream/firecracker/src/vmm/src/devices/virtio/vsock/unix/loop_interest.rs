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
//!
//! The loop watches the backend's own descriptors and knows each by its number. So the backend
//! closes none that the loop may still watch: it hands the owner over, which is closed once the
//! loop has forgotten the number. A number therefore never changes its owner within a turn, and
//! wanting it again within one costs no call where the loop has it as it is wanted.

use std::collections::VecDeque;
use std::collections::hash_map::HashMap;
use std::fmt::Debug;
use std::io;
use std::os::unix::io::RawFd;

use vmm_sys_util::epoll::{ControlOperation, EpollEvent, EventSet};

use crate::logger::{error, warn};

/// The loop that watches the descriptors.
pub trait Poller {
    /// Watches `fd` for `evset`.
    fn add(&mut self, fd: RawFd, evset: EventSet) -> Result<(), String>;
    /// Watches `fd`, which it knows, for `evset`.
    fn modify(&mut self, fd: RawFd, evset: EventSet) -> Result<(), String>;
    /// Forgets `fd`.
    fn remove(&mut self, fd: RawFd) -> Result<(), String>;
}

/// The descriptors a backend wants watched, and the events the loop reported on them.
#[derive(Debug, Default)]
pub struct LoopInterest {
    wanted: HashMap<RawFd, EventSet>,
    /// Descriptors whose wanted events may differ from what the loop has.
    changed: Vec<RawFd>,
    /// The owners of descriptors that the backend is done with.
    retired: Vec<Box<dyn Debug + Send>>,
    /// A loop was brought to what is wanted, and may watch any of it.
    watched: bool,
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
                self.changed.push(fd);
                self.ready.retain(|(ready, _)| *ready != fd);
            }
        }
        Ok(())
    }

    /// Wants `fd` no more, whether it was wanted or not.
    pub fn forget(&mut self, fd: RawFd) {
        let _ = self.ctl(ControlOperation::Delete, fd, EpollEvent::default());
    }

    /// Keeps the owner of a descriptor open until the loop has forgotten its number. Before there
    /// is a loop nothing knows it, and it is closed at once.
    pub fn retire(&mut self, owner: impl Debug + Send + 'static) {
        if self.watched {
            self.retired.push(Box::new(owner));
        }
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

    /// Whether the loop may have to change, or an owner waits to be closed.
    pub fn has_changes(&self) -> bool {
        !self.changed.is_empty() || !self.retired.is_empty()
    }

    /// Brings `poller`, which has the descriptors of `registered`, to what is wanted: removals
    /// first, then one call for each difference. Then it closes what was handed over. Answers
    /// the descriptors the loop refused, which it does not watch, and whether any was closed.
    pub fn sync(
        &mut self,
        registered: &mut HashMap<RawFd, EventSet>,
        poller: &mut impl Poller,
    ) -> (Vec<RawFd>, bool) {
        self.watched = true;
        let mut changed = std::mem::take(&mut self.changed);
        changed.sort_unstable();
        changed.dedup();
        for fd in &changed {
            if !self.wanted.contains_key(fd)
                && registered.remove(fd).is_some()
                && let Err(err) = poller.remove(*fd)
            {
                warn!("vsock: cannot remove descriptor {fd} from the event loop: {err}");
            }
        }
        let mut refused = Vec::new();
        for fd in &changed {
            let Some(want) = self.wanted.get(fd) else {
                continue;
            };
            let taken = match registered.get(fd) {
                Some(have) if have == want => continue,
                Some(_) => poller.modify(*fd, *want),
                None => poller.add(*fd, *want),
            };
            match taken {
                Ok(()) => {
                    registered.insert(*fd, *want);
                }
                Err(err) => {
                    error!("vsock: the event loop refused descriptor {fd}: {err}");
                    if registered.remove(fd).is_some() {
                        let _ = poller.remove(*fd);
                    }
                    refused.push(*fd);
                }
            }
        }
        // Its room is used again: a turn allocates nothing.
        changed.clear();
        self.changed = changed;
        let closed = !self.retired.is_empty();
        self.retired.clear();
        (refused, closed)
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

/// A loop of a test.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;

    /// What a loop was asked.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Call {
        Add(RawFd, EventSet),
        Modify(RawFd, EventSet),
        Remove(RawFd),
    }

    /// A loop that records its calls and refuses as many of the next adds as it is told.
    #[derive(Debug, Default)]
    pub(crate) struct FakeLoop {
        pub(crate) calls: Vec<Call>,
        pub(crate) refuse: usize,
    }

    impl FakeLoop {
        /// The calls since the last ask.
        pub(crate) fn take(&mut self) -> Vec<Call> {
            std::mem::take(&mut self.calls)
        }
    }

    impl Poller for FakeLoop {
        fn add(&mut self, fd: RawFd, evset: EventSet) -> Result<(), String> {
            self.calls.push(Call::Add(fd, evset));
            if self.refuse > 0 {
                self.refuse -= 1;
                return Err("refused by the test".to_string());
            }
            Ok(())
        }

        fn modify(&mut self, fd: RawFd, evset: EventSet) -> Result<(), String> {
            self.calls.push(Call::Modify(fd, evset));
            Ok(())
        }

        fn remove(&mut self, fd: RawFd) -> Result<(), String> {
            self.calls.push(Call::Remove(fd));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;

    use super::fake::{Call, FakeLoop};
    use super::*;

    fn event(evset: EventSet) -> EpollEvent {
        EpollEvent::new(evset, 0)
    }

    fn ctl(interest: &mut LoopInterest, op: ControlOperation, fd: RawFd, evset: EventSet) {
        interest.ctl(op, fd, event(evset)).unwrap();
    }

    #[test]
    fn test_one_call_for_each_difference() {
        let mut interest = LoopInterest::new().unwrap();
        let mut registered = HashMap::new();
        let mut poller = FakeLoop::default();
        let both = EventSet::IN | EventSet::OUT;
        ctl(&mut interest, ControlOperation::Add, 7, EventSet::IN);
        interest
            .ctl(ControlOperation::Add, 7, event(EventSet::IN))
            .unwrap_err();
        ctl(&mut interest, ControlOperation::Modify, 7, both);
        interest
            .ctl(ControlOperation::Modify, 8, event(EventSet::IN))
            .unwrap_err();
        assert!(interest.has_changes());
        assert_eq!(interest.sync(&mut registered, &mut poller), (vec![], false));
        assert_eq!(poller.take(), [Call::Add(7, both)]);
        assert!(!interest.has_changes());

        ctl(&mut interest, ControlOperation::Modify, 7, EventSet::IN);
        ctl(&mut interest, ControlOperation::Add, 9, EventSet::IN);
        interest.sync(&mut registered, &mut poller);
        assert_eq!(
            poller.take(),
            [Call::Modify(7, EventSet::IN), Call::Add(9, EventSet::IN)]
        );
        ctl(
            &mut interest,
            ControlOperation::Delete,
            9,
            EventSet::empty(),
        );
        interest.sync(&mut registered, &mut poller);
        assert_eq!(poller.take(), [Call::Remove(9)]);
        assert_eq!(registered, HashMap::from([(7, EventSet::IN)]));
    }

    /// A connection wants nothing while its data waits for a guest buffer, and its data again
    /// once it is delivered: within one turn that is no change of the loop.
    #[test]
    fn test_wanted_again_within_a_turn_costs_no_call() {
        let mut interest = LoopInterest::new().unwrap();
        let mut registered = HashMap::new();
        let mut poller = FakeLoop::default();
        ctl(&mut interest, ControlOperation::Add, 7, EventSet::IN);
        interest.sync(&mut registered, &mut poller);
        poller.take();

        interest.push_ready(7, EventSet::IN);
        ctl(
            &mut interest,
            ControlOperation::Delete,
            7,
            EventSet::empty(),
        );
        // The events of a descriptor that is wanted no more are gone.
        assert!(interest.ready.is_empty());
        ctl(&mut interest, ControlOperation::Add, 7, EventSet::IN);
        interest.sync(&mut registered, &mut poller);
        assert_eq!(poller.take(), []);

        ctl(
            &mut interest,
            ControlOperation::Delete,
            7,
            EventSet::empty(),
        );
        ctl(&mut interest, ControlOperation::Add, 7, EventSet::OUT);
        interest.sync(&mut registered, &mut poller);
        assert_eq!(poller.take(), [Call::Modify(7, EventSet::OUT)]);

        // The events reach the backend as those of an epoll.
        let mut events = [event(EventSet::empty()); 4];
        interest.push_ready(7, EventSet::OUT);
        assert_eq!(interest.wait(0, &mut events).unwrap(), 1);
        assert_eq!(events[0].fd(), 7);
        assert_eq!(events[0].event_set(), EventSet::OUT);
    }

    #[test]
    fn test_a_refused_descriptor_is_named_and_not_registered() {
        let mut interest = LoopInterest::new().unwrap();
        let mut registered = HashMap::new();
        let mut poller = FakeLoop {
            refuse: 1,
            ..FakeLoop::default()
        };
        // Noted twice, it is asked for once: a second add would be taken.
        ctl(&mut interest, ControlOperation::Add, 7, EventSet::IN);
        ctl(&mut interest, ControlOperation::Modify, 7, EventSet::OUT);
        assert_eq!(
            interest.sync(&mut registered, &mut poller),
            (vec![7], false)
        );
        assert!(registered.is_empty());
        interest.forget(7);
        interest.sync(&mut registered, &mut poller);
        assert_eq!(poller.take(), [Call::Add(7, EventSet::OUT)]);
        // The next owner of the number is a new one.
        ctl(&mut interest, ControlOperation::Add, 7, EventSet::IN);
        interest.sync(&mut registered, &mut poller);
        assert_eq!(poller.take(), [Call::Add(7, EventSet::IN)]);
    }

    #[test]
    fn test_an_owner_is_closed_once_the_loop_forgot_it() {
        let mut interest = LoopInterest::new().unwrap();
        let mut registered = HashMap::new();
        let mut poller = FakeLoop::default();
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        theirs.set_nonblocking(true).unwrap();
        let fd = ours.as_raw_fd();
        ctl(&mut interest, ControlOperation::Add, fd, EventSet::IN);
        interest.sync(&mut registered, &mut poller);
        interest.forget(fd);
        interest.retire(ours);
        // Open, and so its number is nobody else's.
        let mut byte = [0u8; 1];
        let err = theirs.read(&mut byte).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(interest.sync(&mut registered, &mut poller), (vec![], true));
        assert_eq!(theirs.read(&mut byte).unwrap(), 0);
        assert!(!interest.has_changes());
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
