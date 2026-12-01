//! Deterministic polling of the admin worker's futures. The worker's jobs are `async` and call
//! their peers through traits; here every peer answers in process, either at once or when a
//! simulated event fills a [`Slot`]. A task runs only when it was woken, tasks woken together run
//! in the order they were spawned, and nothing runs on another thread, so a seed replays the same
//! polls.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use parking_lot::Mutex;

type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

struct Task {
    name: &'static str,
    future: BoxFuture,
}

struct TaskWaker {
    id: u64,
    woken: Arc<Mutex<BTreeSet<u64>>>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.woken.lock().insert(self.id);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.lock().insert(self.id);
    }
}

/// The most polls one [`Executor::run`] makes: a task that wakes itself for ever is a stalled
/// run, not an endless one.
pub const POLL_BUDGET: usize = 100_000;

/// The tasks of one simulated process.
pub struct Executor {
    tasks: BTreeMap<u64, Task>,
    woken: Arc<Mutex<BTreeSet<u64>>>,
    next: u64,
    polls: u64,
}

impl std::fmt::Debug for Executor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Executor")
            .field(
                "tasks",
                &self.tasks.values().map(|t| t.name).collect::<Vec<_>>(),
            )
            .field("polls", &self.polls)
            .finish()
    }
}

impl Default for Executor {
    fn default() -> Self {
        Executor::new()
    }
}

impl Executor {
    /// No task.
    pub fn new() -> Self {
        Executor {
            tasks: BTreeMap::new(),
            woken: Arc::new(Mutex::new(BTreeSet::new())),
            next: 0,
            polls: 0,
        }
    }

    /// Spawns a task, woken at once; answers its ID.
    pub fn spawn(
        &mut self,
        name: &'static str,
        future: impl Future<Output = ()> + Send + 'static,
    ) -> u64 {
        self.next += 1;
        let id = self.next;
        self.tasks.insert(
            id,
            Task {
                name,
                future: Box::pin(future),
            },
        );
        self.woken.lock().insert(id);
        id
    }

    /// Whether a task has not finished.
    pub fn running(&self, id: u64) -> bool {
        self.tasks.contains_key(&id)
    }

    /// Tasks not finished.
    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    /// Whether every task finished.
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Polls made since the start.
    pub fn polls(&self) -> u64 {
        self.polls
    }

    /// Drops every task: the process died, and what it awaited is never answered.
    pub fn abort_all(&mut self) {
        self.tasks.clear();
        self.woken.lock().clear();
    }

    /// Polls woken tasks, lowest ID first, until none is woken; answers whether the budget held.
    pub fn run(&mut self) -> bool {
        let mut budget = POLL_BUDGET;
        loop {
            let next = {
                let mut woken = self.woken.lock();
                woken.pop_first()
            };
            let Some(id) = next else {
                return true;
            };
            if budget == 0 {
                return false;
            }
            budget -= 1;
            let Some(mut task) = self.tasks.remove(&id) else {
                continue;
            };
            self.polls += 1;
            let waker = Waker::from(Arc::new(TaskWaker {
                id,
                woken: Arc::clone(&self.woken),
            }));
            let mut cx = Context::from_waker(&waker);
            if task.future.as_mut().poll(&mut cx).is_pending() {
                self.tasks.insert(id, task);
            }
        }
    }
}

struct SlotInner<T> {
    value: Option<T>,
    waker: Option<Waker>,
    filled: bool,
}

/// A one-shot answer a simulated event gives an awaiting task. Cloning shares it.
pub struct Slot<T> {
    inner: Arc<Mutex<SlotInner<T>>>,
}

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Slot {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> std::fmt::Debug for Slot<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot")
            .field("filled", &self.inner.lock().filled)
            .finish()
    }
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot::new()
    }
}

impl<T> Slot<T> {
    /// An empty slot.
    pub fn new() -> Self {
        Slot {
            inner: Arc::new(Mutex::new(SlotInner {
                value: None,
                waker: None,
                filled: false,
            })),
        }
    }

    /// Answers the slot once and wakes its task; a second answer is dropped.
    pub fn fill(&self, value: T) -> bool {
        let waker = {
            let mut inner = self.inner.lock();
            if inner.filled {
                return false;
            }
            inner.filled = true;
            inner.value = Some(value);
            inner.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        true
    }

    /// Whether the slot was answered.
    pub fn is_filled(&self) -> bool {
        self.inner.lock().filled
    }

    /// The future of the answer.
    pub fn wait(&self) -> SlotWait<T> {
        SlotWait {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// The future of a [`Slot`]'s answer.
pub struct SlotWait<T> {
    inner: Arc<Mutex<SlotInner<T>>>,
}

impl<T> std::fmt::Debug for SlotWait<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlotWait").finish_non_exhaustive()
    }
}

impl<T> Future for SlotWait<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut inner = self.inner.lock();
        match inner.value.take() {
            Some(value) => Poll::Ready(value),
            None => {
                inner.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Polls `future` once: its answer when it completes at once, `None` when it would wait.
/// For calls whose peers answer in process with no simulated delay.
pub fn poll_once<F: Future>(future: F) -> Option<F::Output> {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

#[cfg(test)]
#[path = "exec.test.rs"]
mod tests;
