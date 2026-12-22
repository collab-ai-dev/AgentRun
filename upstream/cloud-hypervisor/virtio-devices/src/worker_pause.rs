// Copyright © 2026 AgentRun
//
// SPDX-License-Identifier: Apache-2.0

//! Which device workers still leave a pause, and which device is being paused.
//!
//! A device's pause sets one flag, writes one event and waits on a barrier for every worker. The
//! flag alone does not tell a worker one pause from the next: a worker that had not yet run since
//! the resume finds the flag set again by the next pause, stays parked, and never comes to that
//! pause's barrier. A worker that had not yet started takes the flag for a restore's, which no
//! barrier waits for. Either pause then never returns, and with it the thread that serves the
//! VMM's API. So a pause first waits until every worker left the last one, and a worker that
//! starts in a pause asks whether it is awaited.

use std::collections::BTreeMap;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Barrier, Condvar, Mutex, MutexGuard, PoisonError};

/// A device's pause, by the address of the barrier its workers share.
#[derive(Default)]
struct Pause {
    /// A pause waits on the barrier, or is about to.
    asked: bool,
    /// The workers that came to a barrier and have not left the pause.
    leaving: usize,
}

static PAUSES: Mutex<BTreeMap<usize, Pause>> = Mutex::new(BTreeMap::new());
static LEFT: Condvar = Condvar::new();

fn pauses() -> MutexGuard<'static, BTreeMap<usize, Pause>> {
    PAUSES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(barrier: &Barrier) -> usize {
    ptr::from_ref(barrier).addr()
}

fn update(key: usize, change: impl FnOnce(&mut Pause)) {
    let mut pauses = pauses();
    let pause = pauses.entry(key).or_default();
    change(pause);
    if !pause.asked && pause.leaving == 0 {
        pauses.remove(&key);
        LEFT.notify_all();
    }
}

/// A worker in a pause, until it is dropped: once the worker drained the pause's event.
pub(crate) struct Leaving(usize);

impl Drop for Leaving {
    fn drop(&mut self) {
        update(self.0, |pause| pause.leaving -= 1);
        LEFT.notify_all();
    }
}

/// A worker comes to a pause: called before it waits on the device's barrier.
pub(crate) fn enter(barrier: &Barrier) -> Leaving {
    let key = key(barrier);
    update(key, |pause| pause.leaving += 1);
    Leaving(key)
}

/// A pause that awaits its device's workers, until it is dropped.
pub(crate) struct Asked(usize);

impl Drop for Asked {
    fn drop(&mut self) {
        update(self.0, |pause| pause.asked = false);
    }
}

/// Starts a pause of a device that is not `paused`: returns once every worker left the last one.
/// A device already paused, or with no barrier, has no worker to wait for.
pub(crate) fn ask(paused: &AtomicBool, barrier: Option<&Barrier>) -> Option<Asked> {
    let key = key(barrier?);
    if paused.load(Ordering::SeqCst) {
        return None;
    }
    let mut pauses = LEFT
        .wait_while(pauses(), |pauses| {
            pauses.get(&key).is_some_and(|pause| pause.leaving > 0)
        })
        .unwrap_or_else(PoisonError::into_inner);
    pauses.entry(key).or_default().asked = true;
    Some(Asked(key))
}

/// Whether a pause awaits this device's workers at `barrier`.
pub(crate) fn is_asked(barrier: &Barrier) -> bool {
    pauses().get(&key(barrier)).is_some_and(|pause| pause.asked)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU8;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    use std::{io, thread};

    use seccompiler::SeccompAction;
    use virtio_queue::{Queue, QueueT};
    use vm_migration::Pausable;
    use vmm_sys_util::eventfd::{EFD_NONBLOCK, EventFd};

    use super::*;
    use crate::seccomp_filters::Thread;
    use crate::{
        EpollHelper, EpollHelperError, EpollHelperHandler, VirtioCommon, VirtioInterrupt,
        VirtioInterruptType,
    };

    struct NoInterrupt;
    impl VirtioInterrupt for NoInterrupt {
        fn trigger(&self, _: VirtioInterruptType) -> io::Result<()> {
            Ok(())
        }
        fn set_notifier(
            &self,
            _: u32,
            _: Option<EventFd>,
            _: &dyn hypervisor::Vm,
        ) -> io::Result<()> {
            Ok(())
        }
    }

    struct Idle;
    impl EpollHelperHandler for Idle {
        fn handle_event(
            &mut self,
            _: &mut EpollHelper,
            _: &epoll::Event,
        ) -> Result<(), EpollHelperError> {
            Ok(())
        }
    }

    /// An activated device whose `workers` workers each start `late` after it.
    fn device(workers: usize, late: Duration) -> VirtioCommon {
        let queues = vec![(
            0,
            Queue::new(16).unwrap(),
            EventFd::new(EFD_NONBLOCK).unwrap(),
        )];
        let mut common = VirtioCommon {
            paused_sync: Some(Arc::new(Barrier::new(workers + 1))),
            ..Default::default()
        };
        common.activate(&queues, Arc::new(NoInterrupt)).unwrap();
        for _ in 0..workers {
            let (kill_evt, pause_evt) = common.dup_eventfds().unwrap();
            let paused = Arc::clone(&common.paused);
            let paused_sync = Arc::clone(common.paused_sync.as_ref().unwrap());
            common
                .spawn_worker(
                    "idle",
                    &SeccompAction::Allow,
                    Thread::VirtioNet,
                    &EventFd::new(EFD_NONBLOCK).unwrap(),
                    Arc::new(AtomicU8::new(0)),
                    Arc::new(NoInterrupt),
                    move || {
                        thread::sleep(late);
                        EpollHelper::new(&kill_evt, &pause_evt)?.run(
                            &paused,
                            &paused_sync,
                            &mut Idle,
                        )
                    },
                )
                .unwrap();
        }
        common
    }

    fn returns(what: &str, work: impl FnOnce() + Send + 'static) {
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            work();
            done.send(()).unwrap();
        });
        finished
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("{what} did not return"));
    }

    #[test]
    fn a_pause_asked_right_after_a_resume_returns() {
        returns("a pause right after a resume", || {
            let mut common = device(3, Duration::ZERO);
            thread::sleep(Duration::from_millis(50));
            for _ in 0..500 {
                common.pause().unwrap();
                common.resume().unwrap();
            }
            common.pause().unwrap();
            common.reset();
        });
    }

    #[test]
    fn a_pause_asked_before_the_workers_started_returns() {
        returns("a pause before the workers started", || {
            let mut common = device(2, Duration::from_millis(50));
            common.pause().unwrap();
            // A device already paused answers at once.
            common.pause().unwrap();
            common.resume().unwrap();
            common.pause().unwrap();
            common.reset();
        });
    }

    #[test]
    fn a_worker_that_starts_in_a_restored_device_stays_parked_until_the_resume() {
        returns("the restored device", || {
            let mut common = device(2, Duration::from_millis(20));
            // What a restore sets: paused, with no pause that awaits a worker.
            common.paused.store(true, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(60));
            assert!(!is_asked(common.paused_sync.as_ref().unwrap()));
            common.resume().unwrap();
            common.pause().unwrap();
            common.reset();
        });
    }
}
