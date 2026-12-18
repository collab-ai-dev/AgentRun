use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use tokio::runtime::Handle;

use super::BlockingLane;

/// A gate blocking threads wait at until it opens, counting those that started.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    started: AtomicUsize,
}

impl Gate {
    fn pass(&self) {
        self.started.fetch_add(1, Ordering::SeqCst);
        let mut open = self.open.lock();
        while !*open {
            self.opened.wait(&mut open);
        }
    }

    fn open(&self) {
        *self.open.lock() = true;
        self.opened.notify_all();
    }

    fn started(&self) -> usize {
        self.started.load(Ordering::SeqCst)
    }
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..500 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("the condition never held");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_past_the_lane_s_permits_queues_as_a_task_and_holds_no_thread() {
    let lane = BlockingLane::new(2);
    let gate = Arc::new(Gate::default());
    let mut runs = Vec::new();
    for n in 0..5usize {
        let (lane, gate) = (lane.clone(), Arc::clone(&gate));
        runs.push(tokio::spawn(async move {
            lane.run(&Handle::current(), move || {
                gate.pass();
                n
            })
            .await
        }));
    }
    until(|| gate.started() == 2).await;
    // The other three wait for a permit as tasks: none was handed a thread.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(gate.started(), 2, "only the lane's permits run");
    assert_eq!(lane.free(), 0);
    gate.open();
    let mut answered = Vec::new();
    for run in runs {
        answered.push(run.await.unwrap().unwrap());
    }
    assert_eq!(answered, vec![0, 1, 2, 3, 4]);
    assert_eq!(gate.started(), 5);
    assert_eq!(lane.free(), 2, "every permit went back");
}

#[tokio::test]
async fn a_permit_is_held_while_its_work_runs_after_its_caller_left() {
    let lane = BlockingLane::new(1);
    let gate = Arc::new(Gate::default());
    let held = Arc::clone(&gate);
    let caller = tokio::spawn({
        let lane = lane.clone();
        async move { lane.run(&Handle::current(), move || held.pass()).await }
    });
    until(|| gate.started() == 1).await;
    caller.abort();
    let _ = caller.await;
    assert_eq!(lane.free(), 0, "the work still runs on its thread");
    gate.open();
    until(|| lane.free() == 1).await;
}

#[test]
fn a_lane_has_at_least_one_permit() {
    assert_eq!(BlockingLane::new(0).permits(), 1);
    assert_eq!(BlockingLane::new(4).permits(), 4);
}
