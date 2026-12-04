use super::*;

#[test]
fn a_task_that_waits_runs_when_its_slot_is_filled() {
    let mut executor = Executor::new();
    let slot: Slot<u32> = Slot::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (wait, record) = (slot.wait(), Arc::clone(&seen));
    let id = executor.spawn("waiter", async move {
        let value = wait.await;
        record.lock().push(value);
    });
    assert!(executor.run());
    assert!(executor.running(id));
    assert!(seen.lock().is_empty());
    assert!(slot.fill(7));
    assert!(!slot.fill(8), "a slot is answered once");
    assert!(slot.is_filled());
    assert!(executor.run());
    assert!(!executor.running(id));
    assert_eq!(*seen.lock(), vec![7]);
    assert!(executor.is_empty());
    assert!(executor.polls() >= 2);
}

#[test]
fn tasks_woken_together_run_in_spawn_order() {
    let mut executor = Executor::new();
    let order = Arc::new(Mutex::new(Vec::new()));
    let slots: Vec<Slot<()>> = (0..4).map(|_| Slot::new()).collect();
    for (i, slot) in slots.iter().enumerate() {
        let (wait, order) = (slot.wait(), Arc::clone(&order));
        executor.spawn("ordered", async move {
            wait.await;
            order.lock().push(i);
        });
    }
    executor.run();
    for slot in slots.iter().rev() {
        slot.fill(());
    }
    executor.run();
    assert_eq!(*order.lock(), vec![0, 1, 2, 3]);
}

#[test]
fn an_aborted_process_drops_its_tasks() {
    let mut executor = Executor::new();
    let slot: Slot<()> = Slot::new();
    let wait = slot.wait();
    executor.spawn("forever", async move {
        wait.await;
    });
    executor.run();
    assert_eq!(executor.len(), 1);
    executor.abort_all();
    assert!(executor.is_empty());
    slot.fill(());
    assert!(executor.run());
}

#[test]
fn a_task_that_wakes_itself_for_ever_exhausts_the_budget() {
    struct Spin;
    impl Future for Spin {
        type Output = ();
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
    let mut executor = Executor::new();
    executor.spawn("spin", Spin);
    assert!(!executor.run());
}

#[test]
fn poll_once_answers_what_completes_at_once() {
    assert_eq!(poll_once(async { 5 }), Some(5));
    let slot: Slot<u8> = Slot::new();
    assert_eq!(poll_once(slot.wait()), None);
    slot.fill(1);
    assert_eq!(poll_once(slot.wait()), Some(1));
}
