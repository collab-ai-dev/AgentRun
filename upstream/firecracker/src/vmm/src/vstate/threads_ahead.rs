// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Threads a process makes ahead of its build.
//!
//! Each seccomp install builds a program and takes per-CPU memory under one host-wide mutex; a
//! restore of a 2-vCPU guest with a two-queue root drive installed five filters on its path. A
//! process started with `--threads-ahead`, after the VM made ahead and before any filter is
//! installed, starts the first vCPU's thread, which registers the vCPU kick signal handler, and
//! one block worker's thread, which creates its epoll. Each then installs the filter of its kind
//! and waits on a condition variable; the process answers no request until both filters stand.
//! The first vCPU and the first block worker take the waiting thread and hand it their work; every
//! other vCPU and worker spawns its own. A thread nobody takes waits until the process ends. A
//! thread whose step or filter fails ends the process at start.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::seccomp::{BpfProgram, BpfThreadMap, apply_filter};

/// Errors of the threads made ahead.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum ThreadsAheadError {
    /// No seccomp filter of kind {0}
    NoFilter(&'static str),
    /// Cannot start the {0} thread: {1}
    Spawn(&'static str, std::io::Error),
    /// The {0} thread failed its step or its filter: {1}
    Step(&'static str, String),
}

/// A thread made ahead, waiting for its work.
#[derive(Debug)]
pub(crate) struct Waiting<W> {
    cell: Arc<(Mutex<Option<W>>, Condvar)>,
    join: JoinHandle<()>,
}

impl<W: Send + 'static> Waiting<W> {
    /// Hands the thread its work, and answers the thread's handle.
    pub(crate) fn hand(self, work: W) -> JoinHandle<()> {
        let (slot, ready) = &*self.cell;
        *slot.lock().expect("Poisoned lock") = Some(work);
        ready.notify_one();
        self.join
    }
}

/// Spawns a thread named `name` that runs `step`, installs `filter`, tells `ready`, then waits for
/// its work and runs `run` with what `step` made and the work.
pub(crate) fn spawn_waiting<S, T, W, R>(
    name: &'static str,
    filter: Arc<BpfProgram>,
    step: S,
    run: R,
) -> Result<(Waiting<W>, Receiver<Result<(), String>>), ThreadsAheadError>
where
    S: FnOnce() -> Result<T, String> + Send + 'static,
    W: Send + 'static,
    R: FnOnce(T, W) + Send + 'static,
{
    let cell: Arc<(Mutex<Option<W>>, Condvar)> = Arc::new((Mutex::new(None), Condvar::new()));
    let (tell, ready) = channel();
    let waiting = cell.clone();
    let join = thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            let made = match step() {
                Ok(made) => made,
                Err(err) => {
                    let _ = tell.send(Err(err));
                    return;
                }
            };
            if let Err(err) = apply_filter(&filter) {
                let _ = tell.send(Err(format!("seccomp: {err}")));
                return;
            }
            let _ = tell.send(Ok(()));
            let (slot, notified) = &*waiting;
            let mut work = slot.lock().expect("Poisoned lock");
            let work = loop {
                match work.take() {
                    Some(work) => break work,
                    None => work = notified.wait(work).expect("Poisoned lock"),
                }
            };
            run(made, work);
        })
        .map_err(|err| ThreadsAheadError::Spawn(name, err))?;
    Ok((Waiting { cell, join }, ready))
}

/// `--threads-ahead`: starts the first vCPU's thread and one block worker's, and waits until both
/// filters stand.
pub fn start(filters: &BpfThreadMap) -> Result<(), ThreadsAheadError> {
    let vcpu_filter = filters
        .get("vcpu")
        .cloned()
        .ok_or(ThreadsAheadError::NoFilter("vcpu"))?;
    let worker_filter = filters
        .get("blk_worker")
        .cloned()
        .ok_or(ThreadsAheadError::NoFilter("blk_worker"))?;
    let vcpu_ready = crate::vstate::vcpu::ahead::start(vcpu_filter)?;
    let worker_ready = crate::devices::virtio::block::virtio::worker_ahead::start(worker_filter)?;
    for (kind, ready) in [("vCPU", vcpu_ready), ("block worker", worker_ready)] {
        match ready.recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(ThreadsAheadError::Step(kind, err)),
            Err(_) => return Err(ThreadsAheadError::Step(kind, "the thread ended".into())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_waiting_thread_runs_its_work() {
        let (waiting, ready) = spawn_waiting(
            "fc_ahead_test",
            Arc::new(vec![]),
            || Ok(40),
            |made, work: u32| {
                assert_eq!(made + work, 42);
            },
        )
        .unwrap();
        ready.recv().unwrap().unwrap();
        waiting.hand(2).join().unwrap();
    }

    #[test]
    fn test_failed_step_is_reported() {
        let (_waiting, ready) = spawn_waiting(
            "fc_ahead_test",
            Arc::new(vec![]),
            || Err::<(), _>("no epoll".to_string()),
            |(), _work: ()| {},
        )
        .unwrap();
        assert_eq!(ready.recv().unwrap(), Err("no epoll".to_string()));
    }
}
