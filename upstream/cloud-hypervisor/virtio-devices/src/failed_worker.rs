// Copyright © 2026 AgentRun
//
// SPDX-License-Identifier: Apache-2.0

//! What a device worker does once its loop ended on an error.
//!
//! A device's pause waits on a barrier for every worker the device was activated with. A worker
//! that returned leaves that barrier one short for good, and the pause never returns: the whole
//! VMM stops answering. A failed worker therefore stays until its device is reset or dropped. It
//! serves no queue, and it acknowledges each pause.

use std::io;
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;

use log::error;
use vmm_sys_util::eventfd::EventFd;

use crate::epoll_helper::{
    EPOLL_HELPER_EVENT_KILL, EPOLL_HELPER_EVENT_PAUSE, EpollHelper, EpollHelperError,
};
use crate::worker_pause;

/// What a failed worker of one device goes on answering.
pub(crate) struct FailedWorker {
    pub(crate) kill_evt: EventFd,
    pub(crate) pause_evt: EventFd,
    pub(crate) paused: Arc<AtomicBool>,
    pub(crate) paused_sync: Arc<Barrier>,
}

impl FailedWorker {
    /// Acknowledges the device's pauses until its kill event. A pause asked before the worker
    /// failed is still in its event, so it is acknowledged too.
    pub(crate) fn stay(&self) {
        if let Err(e) = self.answer() {
            error!("a failed device worker no longer answers a pause: {e:?}");
        }
    }

    fn answer(&self) -> Result<(), EpollHelperError> {
        let helper = EpollHelper::new(&self.kill_evt, &self.pause_evt)?;
        let mut events = [epoll::Event::new(epoll::Events::empty(), 0); 2];
        loop {
            let ready = match epoll::wait(helper.as_raw_fd(), -1, &mut events) {
                Ok(ready) => ready,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(EpollHelperError::Wait(e)),
            };
            let told = |event: u16| events[..ready].iter().any(|e| e.data as u16 == event);
            if told(EPOLL_HELPER_EVENT_KILL) {
                return Ok(());
            }
            if told(EPOLL_HELPER_EVENT_PAUSE) {
                let _leaving = worker_pause::enter(&self.paused_sync);
                self.paused_sync.wait();
                while self.paused.load(Ordering::SeqCst) {
                    thread::park();
                }
                // Drained once resumed, as every worker of the device does.
                let _ = self.pause_evt.read();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU8;
    use std::sync::mpsc;
    use std::time::Duration;

    use seccompiler::SeccompAction;
    use virtio_queue::{Queue, QueueT};
    use vm_migration::Pausable;
    use vmm_sys_util::eventfd::EFD_NONBLOCK;

    use super::*;
    use crate::seccomp_filters::Thread;
    use crate::{DEVICE_NEEDS_RESET, VirtioCommon, VirtioInterrupt, VirtioInterruptType};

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

    /// A pause returns while a worker of the device has failed, again after a resume, and the
    /// device still resets.
    #[test]
    fn a_device_with_a_failed_worker_pauses_resumes_and_resets() {
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let queue_evt = EventFd::new(EFD_NONBLOCK).unwrap();
            let queues = vec![(0, Queue::new(16).unwrap(), queue_evt)];
            let mut common = VirtioCommon {
                paused_sync: Some(Arc::new(Barrier::new(2))),
                ..Default::default()
            };
            common.activate(&queues, Arc::new(NoInterrupt)).unwrap();
            let status = Arc::new(AtomicU8::new(0));
            common
                .spawn_worker(
                    "failing",
                    &SeccompAction::Allow,
                    Thread::VirtioNet,
                    &EventFd::new(EFD_NONBLOCK).unwrap(),
                    Arc::clone(&status),
                    Arc::new(NoInterrupt),
                    || Err(EpollHelperError::IoError(io::Error::from_raw_os_error(77))),
                )
                .unwrap();
            for _ in 0..3 {
                common.pause().unwrap();
                common.resume().unwrap();
            }
            assert_ne!(status.load(Ordering::SeqCst) & DEVICE_NEEDS_RESET as u8, 0);
            common.pause().unwrap();
            common.reset();
            done.send(()).unwrap();
        });
        finished
            .recv_timeout(Duration::from_secs(10))
            .expect("the device's pause, resume or reset did not return");
    }
}
