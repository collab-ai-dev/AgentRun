// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Threads made ahead of the guest that runs on them.
//!
//! Installing a seccomp filter builds a program and allocates per-CPU memory
//! under a host-wide mutex, and every vCPU and device worker of a guest
//! installs one as it starts. A VMM asked to ahead of its guest starts threads
//! that each install the filter of its kind over the one it inherits and then
//! wait. A device that would spawn a thread of a kind, and a vCPU of a waiting
//! thread's index that has no CPU set and no core-scheduling cookie, take a
//! waiting thread instead, hand it their work and skip their own filter; the
//! thread that hands the work over names the thread. A kind with no waiting
//! thread spawns its own.

use std::cell::Cell;
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::{io, mem};

use log::{info, warn};
use seccompiler::{BpfProgram, apply_filter};

use crate::seccomp_filters::Thread;

/// The kinds of thread a VMM makes ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vcpu,
    Block,
    Net,
    NetCtl,
    Vsock,
    Rng,
    Balloon,
}

impl Kind {
    /// The kind of a device worker.
    pub fn of(thread: Thread) -> Option<Kind> {
        match thread {
            Thread::VirtioBlock => Some(Kind::Block),
            Thread::VirtioNet => Some(Kind::Net),
            Thread::VirtioNetCtl => Some(Kind::NetCtl),
            Thread::VirtioVsock => Some(Kind::Vsock),
            Thread::VirtioRng => Some(Kind::Rng),
            Thread::VirtioBalloon => Some(Kind::Balloon),
            _ => None,
        }
    }

    fn waiting_name(self) -> &'static str {
        match self {
            Kind::Vcpu => "vcpu-ahead",
            Kind::Block => "blk-ahead",
            Kind::Net => "net-ahead",
            Kind::NetCtl => "net-ctl-ahead",
            Kind::Vsock => "vsock-ahead",
            Kind::Rng => "rng-ahead",
            Kind::Balloon => "balloon-ahead",
        }
    }
}

type Work = Box<dyn FnOnce() + Send>;

enum State {
    Waiting,
    Work(Work),
    End,
}

struct Slot {
    state: Mutex<State>,
    handed: Condvar,
}

impl Slot {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn hand(&self, state: State) {
        *self.state() = state;
        self.handed.notify_one();
    }
}

/// A thread that installed its kind's filter and waits for work.
struct Waiting {
    kind: Kind,
    /// The vCPU index a vCPU thread waits for.
    index: u32,
    handle: JoinHandle<()>,
    slot: Arc<Slot>,
}

impl Waiting {
    fn run(self, name: Option<&str>, work: Work) -> JoinHandle<()> {
        self.slot.hand(State::Work(work));
        if let Some(name) = name {
            name_thread(&self.handle, name);
        }
        self.handle
    }

    fn end(self) {
        self.slot.hand(State::End);
        // A waiting thread holds nothing it must give back, so it is not
        // joined: it ends as soon as it is scheduled.
    }
}

#[cfg(target_os = "linux")]
fn name_thread(handle: &JoinHandle<()>, name: &str) {
    use std::os::unix::thread::JoinHandleExt;
    // The kernel keeps 15 bytes of a thread's name.
    let mut bytes: Vec<u8> = name.bytes().filter(|b| *b != 0).take(15).collect();
    bytes.push(0);
    // musl's pthread_t is a pointer, glibc's an integer.
    #[allow(clippy::unnecessary_cast)]
    let thread = handle.as_pthread_t() as libc::pthread_t;
    // SAFETY: the handle names a thread that has not been joined, and the
    // name is a NUL-terminated string that outlives the call.
    let ret = unsafe { libc::pthread_setname_np(thread, bytes.as_ptr().cast()) };
    if ret != 0 {
        info!(
            "A thread made ahead keeps its name: {}",
            io::Error::from_raw_os_error(ret)
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn name_thread(_handle: &JoinHandle<()>, _name: &str) {}

static POOL: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());

fn pool() -> MutexGuard<'static, Vec<Waiting>> {
    POOL.lock().unwrap_or_else(|p| p.into_inner())
}

thread_local! {
    static FILTERED: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread installed its kind's filter while it waited: work
/// handed to it skips its own.
pub fn filtered() -> bool {
    FILTERED.with(Cell::get)
}

fn take(kind: Kind, index: u32) -> Option<Waiting> {
    let mut pool = pool();
    let at = pool
        .iter()
        .position(|w| w.kind == kind && (kind != Kind::Vcpu || w.index == index))?;
    Some(pool.swap_remove(at))
}

/// Starts `count` threads of `kind`, each of which installs `filter` over the
/// filter it inherits and waits. Answers once every thread waits; fails, and
/// ends the threads it started, where a thread does not start or its filter
/// does not install. vCPU threads wait for the indexes after those already
/// waiting.
pub fn start(kind: Kind, count: u32, filter: &BpfProgram) -> io::Result<()> {
    let first_index = pool().iter().filter(|w| w.kind == kind).count() as u32;
    let mut started = Vec::new();
    let mut failure = None;
    for i in 0..count {
        let slot = Arc::new(Slot {
            state: Mutex::new(State::Waiting),
            handed: Condvar::new(),
        });
        let (ready_tx, ready_rx) = channel();
        let thread_slot = Arc::clone(&slot);
        let filter = filter.clone();
        let spawned = thread::Builder::new()
            .name(kind.waiting_name().to_string())
            .spawn(move || {
                let installed = if filter.is_empty() {
                    Ok(())
                } else {
                    apply_filter(&filter).map_err(|e| e.to_string())
                };
                let ready = installed.is_ok();
                ready_tx.send(installed).ok();
                if !ready {
                    return;
                }
                FILTERED.with(|f| f.set(true));
                let work = {
                    let mut state = thread_slot.state();
                    while matches!(*state, State::Waiting) {
                        state = thread_slot
                            .handed
                            .wait(state)
                            .unwrap_or_else(|p| p.into_inner());
                    }
                    mem::replace(&mut *state, State::End)
                };
                if let State::Work(work) = work {
                    work();
                }
            });
        let handle = match spawned {
            Ok(handle) => handle,
            Err(e) => {
                failure = Some(e);
                break;
            }
        };
        match ready_rx.recv() {
            Ok(Ok(())) => started.push(Waiting {
                kind,
                index: first_index + i,
                handle,
                slot,
            }),
            Ok(Err(e)) => {
                failure = Some(io::Error::other(format!(
                    "a {} thread's filter does not install: {e}",
                    kind.waiting_name()
                )));
                break;
            }
            Err(_) => {
                failure = Some(io::Error::other("a thread made ahead ended at its start"));
                break;
            }
        }
    }
    if let Some(e) = failure {
        for waiting in started {
            waiting.end();
        }
        return Err(e);
    }
    pool().extend(started);
    Ok(())
}

/// Ends every waiting thread: a Landlock ruleset the VMM applies would not
/// cover them.
pub fn end_all() {
    let ended: Vec<Waiting> = pool().drain(..).collect();
    if !ended.is_empty() {
        warn!("Ending {} threads made ahead", ended.len());
    }
    for waiting in ended {
        waiting.end();
    }
}

/// How many threads of `kind` wait.
pub fn waiting(kind: Kind) -> usize {
    pool().iter().filter(|w| w.kind == kind).count()
}

/// A thread spawned for a kind's work: a waiting thread of the kind where one
/// is, else a thread of its own.
pub struct Builder {
    waiting: Option<Waiting>,
    inner: thread::Builder,
    name: Option<String>,
}

impl Builder {
    /// A device worker's thread.
    pub fn device(thread: Thread) -> Self {
        Builder::of(Kind::of(thread).and_then(|kind| take(kind, 0)))
    }

    /// A vCPU's thread: a waiting one only for a vCPU of its index with no
    /// CPU set and no core-scheduling cookie.
    pub fn vcpu(index: u32, eligible: bool) -> Self {
        Builder::of(eligible.then(|| take(Kind::Vcpu, index)).flatten())
    }

    fn of(waiting: Option<Waiting>) -> Self {
        Builder {
            waiting,
            inner: thread::Builder::new(),
            name: None,
        }
    }

    #[must_use]
    pub fn name(mut self, name: String) -> Self {
        self.name = Some(name.clone());
        self.inner = self.inner.name(name);
        self
    }

    pub fn spawn<F>(self, work: F) -> io::Result<JoinHandle<()>>
    where
        F: FnOnce() + Send + 'static,
    {
        match self.waiting {
            Some(waiting) => Ok(waiting.run(self.name.as_deref(), Box::new(work))),
            None => self.inner.spawn(work),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    // The pool is the process's: one test touches it.
    #[test]
    fn work_runs_on_a_waiting_thread_of_its_kind() {
        start(Kind::Rng, 1, &Vec::new()).unwrap();
        start(Kind::Vcpu, 2, &Vec::new()).unwrap();
        assert_eq!(waiting(Kind::Rng), 1);
        assert_eq!(waiting(Kind::Vcpu), 2);

        let ran_filtered = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&ran_filtered);
        Builder::device(Thread::VirtioRng)
            .name("rng-worker".to_string())
            .spawn(move || flag.store(filtered(), Ordering::SeqCst))
            .unwrap()
            .join()
            .unwrap();
        assert!(
            ran_filtered.load(Ordering::SeqCst),
            "the work ran on the thread made ahead"
        );
        assert_eq!(waiting(Kind::Rng), 0);

        // A second worker of the kind spawns its own thread.
        let flag = Arc::clone(&ran_filtered);
        Builder::device(Thread::VirtioRng)
            .name("rng-worker".to_string())
            .spawn(move || flag.store(filtered(), Ordering::SeqCst))
            .unwrap()
            .join()
            .unwrap();
        assert!(!ran_filtered.load(Ordering::SeqCst));

        // A pinned vCPU spawns its own; vCPU 1 takes the thread of index 1.
        assert!(Builder::vcpu(0, false).waiting.is_none());
        let one = Builder::vcpu(1, true);
        assert_eq!(one.waiting.as_ref().map(|w| w.index), Some(1));
        one.spawn(|| ()).unwrap().join().unwrap();
        assert_eq!(waiting(Kind::Vcpu), 1);

        end_all();
        assert_eq!(waiting(Kind::Vcpu), 0);
        assert!(Builder::vcpu(0, true).waiting.is_none());
    }
}
