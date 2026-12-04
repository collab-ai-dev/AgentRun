// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! One block worker's thread, made ahead of the build.
//!
//! It creates its epoll and installs the block worker filter as the process starts, then waits for
//! the first worker. It keeps the thread name it started with: its filter forbids renaming itself.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use vmm_sys_util::eventfd::EventFd;

use super::{ControlMsg, ControlResponse, run_worker_loop};
use crate::EventManager;
use crate::seccomp::BpfProgram;
use crate::vstate::threads_ahead::{ThreadsAheadError, Waiting, spawn_waiting};

type Work = Box<dyn FnOnce(EventManager) + Send>;

static WAITING: Mutex<Option<Waiting<Work>>> = Mutex::new(None);

/// Starts the block worker's thread: it creates its epoll and installs `filter`.
pub(crate) fn start(
    filter: Arc<BpfProgram>,
) -> Result<Receiver<Result<(), String>>, ThreadsAheadError> {
    let (waiting, ready) = spawn_waiting(
        "fc_blk_worker",
        filter,
        || EventManager::new().map_err(|err| format!("epoll: {err}")),
        |event_manager, work: Work| work(event_manager),
    )?;
    *WAITING.lock().expect("Poisoned lock") = Some(waiting);
    Ok(ready)
}

/// Runs the worker loop on the thread made ahead, where one waits: answers the thread's handle,
/// or gives the worker's channels back.
#[allow(clippy::type_complexity)]
pub(super) fn hand(
    control_evt: EventFd,
    from_vmm: Receiver<ControlMsg>,
    to_vmm: Sender<ControlResponse>,
) -> Result<JoinHandle<()>, (EventFd, Receiver<ControlMsg>, Sender<ControlResponse>)> {
    let Some(waiting) = WAITING.lock().expect("Poisoned lock").take() else {
        return Err((control_evt, from_vmm, to_vmm));
    };
    Ok(waiting.hand(Box::new(move |event_manager| {
        run_worker_loop(event_manager, control_evt, from_vmm, to_vmm)
    })))
}
