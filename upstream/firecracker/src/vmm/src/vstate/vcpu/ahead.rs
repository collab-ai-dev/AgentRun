// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The first vCPU's thread, made ahead of the build.
//!
//! It registers the vCPU kick signal handler and installs the vCPU filter as the process starts,
//! then waits for the first vCPU. That vCPU's thread makes no second install: its first action on
//! its VM is its move into the vCPU cgroup, under the filter, then it runs.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Barrier, Mutex};
use std::thread::JoinHandle;

use super::{VCPU_RTSIG_OFFSET, Vcpu, VcpuRunState};
use crate::seccomp::BpfProgram;
use crate::utils::signal::{register_signal_handler, sigrtmin};
use crate::vstate::threads_ahead::{ThreadsAheadError, Waiting, spawn_waiting};

type Work = Box<dyn FnOnce() + Send>;

static WAITING: Mutex<Option<Waiting<Work>>> = Mutex::new(None);

/// Starts the first vCPU's thread: it registers the kick signal handler and installs `filter`.
pub(crate) fn start(
    filter: Arc<BpfProgram>,
) -> Result<Receiver<Result<(), String>>, ThreadsAheadError> {
    let (waiting, ready) = spawn_waiting(
        "fc_vcpu 0",
        filter,
        || {
            extern "C" fn handle_signal(
                _: libc::c_int,
                _: *mut libc::siginfo_t,
                _: *mut libc::c_void,
            ) {
                std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            }
            register_signal_handler(sigrtmin() + VCPU_RTSIG_OFFSET, handle_signal)
                .map_err(|err| format!("kick signal handler: {err}"))
        },
        |(), work: Work| work(),
    )?;
    *WAITING.lock().expect("Poisoned lock") = Some(waiting);
    Ok(ready)
}

/// Whether `vcpu` takes the thread made ahead: it is the first, and a thread waits.
pub(crate) fn takes(vcpu: &Vcpu) -> bool {
    vcpu.kvm_vcpu.index == 0 && WAITING.lock().expect("Poisoned lock").is_some()
}

impl Vcpu {
    /// Runs the vCPU on the thread made ahead, which [`takes`] said waits: the thread's filter and
    /// kick handler stand already. Answers the thread's handle.
    pub(super) fn start_on_thread_ahead(self, barrier: Arc<Barrier>) -> JoinHandle<()> {
        let waiting = WAITING
            .lock()
            .expect("Poisoned lock")
            .take()
            .expect("a vCPU thread made ahead waits");
        let mut vcpu = self;
        waiting.hand(Box::new(move || {
            crate::vstate::vcpu_cgroup::move_current_thread();
            // Synchronization to make sure thread local data is initialized.
            barrier.wait();
            vcpu.run_under_filter();
        }))
    }

    /// The vCPU's run loop, under a filter that stands already.
    fn run_under_filter(&mut self) {
        let mut state = VcpuRunState::Paused;
        loop {
            state = match state {
                VcpuRunState::Running => self.running(),
                VcpuRunState::Paused => self.paused(),
                VcpuRunState::Finished => break,
            };
        }
    }
}
